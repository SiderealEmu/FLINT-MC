//! The levels of a tick side by side: the overworld, the Nether and the End, each on a core of
//! its own.
//!
//! In vanilla the levels tick one after another, and each finds what those before it did. But
//! what they do hardly ever has to do with each other. So each level that ticks gets a
//! simulation of its own for that time (`Sim`, with the level, its players, its tickets and
//! copies of what nobody changes meanwhile), and all of them go at once. What they share is
//! handed from one to the next in vanilla's order (`Relay`):
//!
//! - What a level only seldom needs of the server (`Baton`: scores, advancements, maps...) is
//!   fetched when it is first asked for. That waits until the levels before are through. So each
//!   finds it as in vanilla, without any code having to know.
//! - A level that has to do with another one (somebody steps through a portal) takes the whole
//!   server for itself (`Sim::reach`): the levels before are through by then, and those after it
//!   go first if they are what it is about.
//! - Random sequences (loot) are waited for in the same way (`sequences::Gate`). Areas of a level
//!   draw from forks of them.
//! - Numbers of entities are given out in turns (`stride`), and each level has its own dice.
//! - What everybody is told is told to the players of other levels once all are through.
//!
//! The same is done with one core, only that one thread goes from level to level. So the outcome
//! never depends on how many there are.
//!
//! When a tick is likely to have something travel, or a command to run, the levels tick one after
//! another as ever (`Sim::keeps_apart`): then what goes into the next level still has its turn
//! there in the same tick.

use super::levels::Level;
use super::*;
use crate::game::crew::crew;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;
use crate::plugin::changes::Heard;
use crate::plugin::{BlockCause, Ev, Evs, Plugins};
use parking_lot::{Condvar, Mutex, MutexGuard};
use std::cell::{OnceCell, RefCell};
use std::ops::{Deref, DerefMut};

/// What all levels share and one of them has at a time.
pub(super) struct Baton<T: Shared> {
    here: OnceCell<Box<T>>,
    from: Option<(Arc<Relay>, usize)>,
}

/// Where the server keeps it.
pub(super) trait Shared: Sized {
    fn of(s: &mut Sim) -> &mut Baton<Self>;
}

macro_rules! shared {
    ($($t:ty: $field:ident),*) => {
        $(impl Shared for $t {
            fn of(s: &mut Sim) -> &mut Baton<Self> {
                &mut s.$field
            }
        })*

        impl Sim {
            /// Everything that is fetched when it is needed comes from there.
            fn fetches_from(&mut self, from: Option<(Arc<Relay>, usize)>) {
                $(self.$field.from = from.clone();)*
                self.plugins.all.from = from;
            }

            /// What was fetched goes back to the server.
            fn hand_back(&mut self, whole: &mut Sim) {
                $(if let Some(t) = self.$field.here.take() {
                    let _ = whole.$field.here.set(t);
                })*
                if self.plugins.running && let Some(t) = self.plugins.all.here.take() {
                    let _ = whole.plugins.all.here.set(t);
                }
            }
        }
    };
}

shared!(commands::CmdState: cmd, super::super::map::Maps: maps, gateway::Gateways: gateways, Cooldowns: item_cooldowns);

impl<T: Shared + Default> Default for Baton<T> {
    fn default() -> Baton<T> {
        Baton::new(T::default())
    }
}

impl<T: Shared> Baton<T> {
    pub fn new(t: T) -> Baton<T> {
        Baton { here: OnceCell::from(Box::new(t)), from: None }
    }

    /// It is somewhere else.
    pub fn away() -> Baton<T> {
        Baton { here: OnceCell::new(), from: None }
    }

    /// It would have to be fetched.
    pub fn is_away(&self) -> bool {
        self.here.get().is_none()
    }

    #[cold]
    fn fetch(&self) -> Box<T> {
        let (relay, me) = self.from.as_ref().expect("somebody has what all levels share");
        let mut s = relay.my_turn(*me);
        let whole = s.whole.as_mut().expect("it was waited for");
        T::of(whole).here.take().expect("whoever had it has handed it back")
    }
}

impl<T: Shared> Deref for Baton<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        self.here.get_or_init(|| self.fetch())
    }
}

impl<T: Shared> DerefMut for Baton<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        if self.here.get().is_none() {
            let _ = self.here.set(self.fetch());
        }
        self.here.get_mut().expect("it was just fetched")
    }
}

/// The plugins, as a simulation has them.
#[derive(Default)]
pub(super) struct PluginsHere {
    /// All levels share them.
    all: Baton<Plugins>,
    /// Events some plugin wants, and whether there are plugins at all: known without
    /// having them.
    wanted: Evs,
    running: bool,
    /// Which changes of blocks they hear of.
    heard: Arc<Heard>,
    /// Why blocks are changing right now (the tick phase the game is in; None: a player's
    /// action or a command), for `on-block-change`.
    pub cause: Option<BlockCause>,
    /// What those changes come from, for `get-origin`.
    pub behind: crate::plugin::Behind,
    /// A block the plugins already said may break (its drops come first, then the block
    /// goes): the change that follows is not asked about again.
    pub approved: Option<[i32; 3]>,
    /// Where a player clicked on a block, while the server handles that click.
    pub clicked: Option<crate::plugin::BlockClick>,
    /// That is where an item used in the air will act (a bucket, a boat).
    pub aimed: bool,
    /// The projectile that is hitting something and what plugins keep on it: it is in no
    /// list of entities while it flies.
    pub hitting: Option<(i32, crate::nbt::Compound)>,
    /// The entity behind the explosion about to happen, when it is already gone (TNT).
    pub exploding: Option<Box<crate::plugin::Entity>>,
    /// What a mob drops that is dying right now.
    pub dying: Option<Box<crate::plugin::DyingMob>>,
    /// Who is using bone meal right now.
    pub gardener: Option<i32>,
    /// A plugin kept the hopper that has its turn from moving something.
    pub hopper_kept: bool,
    /// The plugin a player is breaking a block for right now.
    pub breaking_for: Option<String>,
    /// The blow that is falling on somebody right now.
    pub blow: Option<super::plugin_fights::Blow>,
}

impl PluginsHere {
    #[inline]
    pub fn wants(&self, ev: Ev) -> bool {
        self.all.here.get().map_or(self.wanted.has(ev), |p| p.wants(ev))
    }
    /// Which changes of blocks somebody hears of, if anybody does and can right now.
    #[inline]
    pub fn hear_changes(&self) -> Option<&Heard> {
        self.wants(Ev::BlockChange).then(|| self.all.here.get().map_or(&*self.heard, |p| &p.heard))
    }
    /// The same with why blocks change just now, for a helper that thinks ahead (blocks_ahead.rs):
    /// where it would have to ask plugins it must not go on.
    pub fn listeners(&self) -> (Option<BlockCause>, Option<Arc<Heard>>) {
        (self.cause, self.hear_changes().map(|_| self.all.here.get().map_or(&self.heard, |p| &p.heard).clone()))
    }
    /// In such a helper.
    pub fn listens_like(&mut self, (cause, heard): &(Option<BlockCause>, Option<Arc<Heard>>)) {
        self.cause = *cause;
        self.all.listens(heard.as_ref());
    }
    #[inline]
    pub fn subscribed(&self, ev: Ev) -> bool {
        self.all.here.get().map_or(self.wanted.has(ev), |p| p.subscribed(ev))
    }
    #[inline]
    pub fn running(&self) -> bool {
        self.all.here.get().map_or(self.running, |p| p.running())
    }
    #[inline]
    pub fn busy(&self) -> bool {
        self.all.here.get().is_some_and(|p| p.busy())
    }

    /// What is being done goes on in another simulation.
    fn passes_to(&mut self, other: &mut PluginsHere) {
        use std::mem::swap;
        swap(&mut self.cause, &mut other.cause);
        swap(&mut self.behind, &mut other.behind);
        swap(&mut self.approved, &mut other.approved);
        swap(&mut self.clicked, &mut other.clicked);
        swap(&mut self.aimed, &mut other.aimed);
        swap(&mut self.hitting, &mut other.hitting);
        swap(&mut self.exploding, &mut other.exploding);
        swap(&mut self.dying, &mut other.dying);
        swap(&mut self.gardener, &mut other.gardener);
        swap(&mut self.hopper_kept, &mut other.hopper_kept);
        swap(&mut self.breaking_for, &mut other.breaking_for);
        swap(&mut self.blow, &mut other.blow);
    }

    /// Before the levels tick on their own. Without plugins each has a set of none.
    fn keep_up_with(&mut self, of: &PluginsHere) {
        (self.wanted, self.running, self.heard) = (of.all.wanted(), of.all.running(), of.all.heard.clone());
        if self.running {
            self.all.here = OnceCell::new();
        } else if self.all.here.get().is_none() {
            self.all = Baton::default();
        }
    }
}

impl From<Plugins> for PluginsHere {
    fn from(p: Plugins) -> PluginsHere {
        PluginsHere { all: Baton::new(p), ..Default::default() }
    }
}

impl Deref for PluginsHere {
    type Target = Plugins;
    #[inline]
    fn deref(&self) -> &Plugins {
        &self.all
    }
}

impl DerefMut for PluginsHere {
    #[inline]
    fn deref_mut(&mut self) -> &mut Plugins {
        &mut self.all
    }
}

impl Shared for Plugins {
    fn of(s: &mut Sim) -> &mut Baton<Plugins> {
        &mut s.plugins.all
    }
}

/// How far a level is with its tick.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum At {
    /// Nobody has begun with it.
    Waits,
    Goes,
    /// It lets those after it go first.
    Stands,
    Done,
}

/// What has its turn on its own: a level, or an area of one (areas.rs; 0: the level as it is, or
/// what of it is in no area).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Part {
    pub dim: Dim,
    pub area: u16,
}

/// All that belongs to a part, in or out of a simulation.
struct Piece {
    part: Part,
    level: Box<Level>,
    forced: commands::forceload::Forced,
    waypoints: commands::waypoint::LevelWaypoints,
    sleep: bed::SleepCount,
    players: Vec<Player>,
}

/// An event that others are to have when all are through.
type Told = (Arc<Event>, Whom);

enum Whom {
    /// The players of these.
    Of(Vec<Part>),
    /// These, or those of them who play this edition.
    These(Arc<[i32]>, Option<Edition>),
}

struct Places {
    at: Vec<At>,
    /// What is in no simulation right now.
    pieces: Vec<Option<Piece>>,
    /// The server itself, while no level has it.
    whole: Option<Box<Sim>>,
    /// The next number for an entity, once all are through.
    next_id: i32,
    told: Vec<Told>,
    /// How often a level took the whole server.
    reached: u64,
    /// Levels that something has crossed from one area to another in (`Sim::has_strays`).
    strays: Vec<Dim>,
    /// A level broke down: nobody has to wait for it any more.
    broken: bool,
}

impl Places {
    fn before_are_through(&self, me: usize) -> bool {
        self.at[..me].iter().all(|a| matches!(a, At::Done | At::Stands))
    }
}

/// Where levels that tick side by side meet.
pub(super) struct Relay {
    places: Mutex<Places>,
    moved: Condvar,
    /// What ticks, in vanilla's order.
    parts: Vec<Part>,
    /// A simulation for each of them.
    sims: Vec<Mutex<Option<Box<Sim>>>>,
    /// The players of each have their own turns there too, and it ends its tick.
    to_the_end: bool,
    /// How long they had to wait for each other, all together (µs).
    waited: std::sync::atomic::AtomicU64,
    /// The sooner its turn, the later a level begins: those after it are through by then (tests).
    #[cfg(test)]
    tardy: bool,
}

impl Relay {
    fn wait_until(&self, there: impl Fn(&Places) -> bool) -> MutexGuard<'_, Places> {
        let mut s = self.places.lock();
        while !there(&s) {
            assert!(!s.broken, "another level broke down");
            self.moved.wait(&mut s);
        }
        s
    }

    /// Wait until the levels before this one are through, and the server is there.
    fn my_turn(&self, me: usize) -> MutexGuard<'_, Places> {
        self.wait_for(|s| s.whole.is_some() && s.before_are_through(me))
    }

    /// `wait_until`, and count how long that took.
    fn wait_for(&self, there: impl Fn(&Places) -> bool) -> MutexGuard<'_, Places> {
        let began = std::time::Instant::now();
        let s = self.wait_until(there);
        self.waited.fetch_add(began.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        s
    }

    /// The same without the server.
    fn let_those_before_finish(&self, me: usize) {
        drop(self.wait_for(|s| s.before_are_through(me)));
    }

    /// Tick the next level that nobody has begun with, on this thread: false if there is none.
    fn tick_next(&self) -> bool {
        /// Whoever waits for a level that broke down has to know.
        struct Watch<'a>(&'a Relay, bool);
        impl Drop for Watch<'_> {
            fn drop(&mut self) {
                if !self.1 {
                    self.0.places.lock().broken = true;
                    self.0.moved.notify_all();
                }
            }
        }
        let (me, piece) = {
            let mut s = self.places.lock();
            let Some(me) = s.at.iter().position(|a| *a == At::Waits) else { return false };
            s.at[me] = At::Goes;
            (me, s.pieces[me].take().expect("nobody has begun with it"))
        };
        let mut watch = Watch(self, false);
        #[cfg(test)]
        if self.tardy {
            std::thread::sleep(std::time::Duration::from_millis(2 * (self.parts.len() - 1 - me) as u64));
        }
        let mut sim = self.sims[me].lock().take().expect("it is for this level");
        let began = std::time::Instant::now();
        sim.begin(piece);
        sim.tick_one_level(true);
        if self.to_the_end {
            let d = sim.dim();
            sim.players_have_their_turns(&[d], true);
            sim.finish_level();
        }
        sim.end();
        sim.apart_took = began.elapsed().as_secs_f32() * 1000.0;
        *self.sims[me].lock() = Some(sim);
        watch.1 = true;
        true
    }
}

/// What a simulation knows that has only one of the levels.
pub(super) struct Apart {
    relay: Arc<Relay>,
    me: usize,
    /// It has the whole server now, but for the levels in `out`.
    whole: bool,
    /// What is somewhere else.
    out: Vec<Part>,
    /// Its level is in areas, and it has one of them.
    split: bool,
    /// All of its level is together for now (`Sim::with_whole_level`).
    pub all_of_it: bool,
    /// Those in other areas who see what blocks change here.
    onlookers: Arc<[i32]>,
    pub seen: Seen,
    /// The simulation it was before it took the whole server.
    was: Option<Box<Sim>>,
    /// What stands in for its level in that one.
    pub husk: Option<Box<Level>>,
    /// What everybody is to be told.
    told: RefCell<Vec<Told>>,
    /// Who is online in other levels.
    pub away: Arc<Vec<Away>>,
}

impl Apart {
    /// This has an area of a level.
    pub fn in_areas(&self) -> bool {
        self.split
    }

    /// The level it has an area of, unless all of that is together anyway.
    pub fn area_of(&self) -> Option<Dim> {
        (self.split && self.whole && !self.all_of_it).then(|| self.relay.parts[self.me].dim)
    }

    /// Whether it goes on with its area whenever it comes to level `d`.
    pub fn has_area_of(&self, d: Dim) -> bool {
        self.split && !self.all_of_it && self.relay.parts[self.me].dim == d
    }
}

/// What a level knows of a player who may be in another one, as the tick began.
#[derive(Clone)]
pub(super) struct Away {
    pub id: i32,
    /// Their advancements.
    pub got: Option<Arc<commands::advcmd::Got>>,
    /// Their client has not heard all of those.
    pub adv_news: bool,
    uuid: Uuid,
    name: Arc<str>,
    team: Option<Arc<str>>,
    /// Dead, and not on the way out of the End.
    dead: bool,
    /// The body is out of the world (`Player::body_gone`).
    gone: bool,
}

/// What nobody changes while the levels are apart, from what is only fetched when needed.
#[derive(Clone)]
pub(super) struct Seen {
    /// `max-chained-neighbor-updates`.
    pub chain_limit: i32,
    /// `entity-broadcast-range-percentage`.
    pub range_pct: i32,
    /// Nobody has a score.
    pub no_holders: bool,
    /// Some score follows a statistic.
    pub stat_objectives: bool,
    /// An objective follows players' health, food, air, armour or experience.
    pub player_objectives: bool,
    /// Nobody has a border for themself.
    pub common_borders: bool,
    /// Nobody has a gateway open.
    pub no_gateways: bool,
    /// What advancements listen for.
    pub trig: Arc<commands::triggers::Triggers>,
    /// Mobs `/waypoint` gave another icon.
    pub by_hand: Arc<[i32]>,
    pub sides: Arc<commands::scoreboard::Sides>,
    /// The time of the world in this tick.
    pub now: u64,
    /// The five days of `--demo` are over.
    pub demo_over: bool,
}

/// What the server keeps for this from tick to tick.
#[derive(Default)]
pub(super) struct Sides {
    /// By their places in the row.
    sims: Vec<Option<Box<Sim>>>,
    /// What stands in for the active level.
    husk: Option<Box<Level>>,
    /// What stands in for the server while the levels have it between them.
    spare: Option<Box<Sim>>,
    /// Never on more than one thread (tests).
    pub alone: bool,
    /// Never at all (tests).
    pub never: bool,
    /// Levels are never split into areas (tests), or however little there is in them.
    pub whole: bool,
    pub split_small: bool,
    /// How many ticks went side by side, and how often a level had to take the whole server.
    pub ticks: u64,
    pub reached: u64,
    /// When a level has to take the whole server in most ticks (as a rule for a plugin that wants to hear of
    /// something), the levels tick one after another for a while.
    rest: Spells,
    /// Never (tests).
    pub restless: bool,
    /// The same for areas, when plugins look at whole levels in most ticks and they have to be put together.
    looked: Spells,
    /// How much sooner (ms) a tick in areas was done lately than their turns one after another would
    /// have been.
    saves: f32,
    /// What came of `rest` and of `looked` for this tick (`find_rest`).
    rests: (bool, bool),
    /// How often plugins looked at whole levels in this tick (or would have, had they been in
    /// areas), and in the last.
    pub looks: u32,
    pub looked_before: u32,
}

impl Sides {
    /// Whether levels, and whether areas, go without each other in this tick. That hangs on how long things took,
    /// and the numbers of new entities hang on it: a game that is played again has to come to the same.
    pub fn find_rest(&mut self, tick: u64) {
        self.rests = crate::journal::told(|| {
            // (Tests can't wait for a slow machine: a game that is written down has such times by itself.)
            let slow = cfg!(test) && crate::journal::here().is_some_and(|j| j.writes()) && tick % 48 >= 32;
            (self.rest.rests(tick) || slow, self.looked.rests(tick))
        });
    }

    /// Areas were put together for a plugin in this tick, which took so long (ms).
    pub fn looked_at(&mut self, tick: u64, took: f32) {
        // (To take them apart again takes as long.)
        self.looked.tick(tick, if self.saves > 0.0 { 2.0 * took / self.saves } else { 1.0 }, HALF);
    }

    /// Whether plugins look at the levels so often that areas are not worth it right now.
    pub fn looked_at_often(&self) -> bool {
        !self.restless && (self.rests.1 || self.looked_before > MANY_LOOKS)
    }
}

/// How much of what is gained by ticks side by side is lost to something in the way. When it is too much,
/// it is better to do without them for a while.
#[derive(Default)]
struct Spells {
    /// The part that was lost lately (0 to 1), and the last tick of which that was said.
    lost: f32,
    newest: u64,
    /// Nothing side by side for so long, and until then.
    long: u64,
    until: u64,
}

/// More than this is too much: ticks in which areas wait for each other all the time take
/// twice as long as those of a whole level, whose mobs think on every core.
const TOO_MUCH: f32 = 0.2;
/// Where it is known how much was gained and how much of that is lost again: areas are worth it as long
/// as a good part is left.
const HALF: f32 = 0.5;

impl Spells {
    /// So much was lost in this tick; `most`: more than this is too much.
    fn tick(&mut self, tick: u64, lost: f32, most: f32) {
        // (Ticks nobody spoke of had nothing in the way.)
        self.lost = self.lost * (31.0f32 / 32.0).powi((tick - self.newest).min(1000) as i32) + lost.min(1.0) / 32.0;
        self.newest = tick;
        if self.lost > most {
            // (Again soon after the last time.)
            self.long = if tick < self.until + 200 { (self.long * 2).clamp(80, 640) } else { 80 };
            self.until = tick + self.long;
            self.lost = 0.0;
        }
    }

    fn rests(&self, tick: u64) -> bool {
        tick < self.until
    }
}

/// Putting the areas together and making them again costs as much as they save. So does
/// having them put together that often within a tick.
const MANY_LOOKS: u32 = 4;

/// Less than this (ms) is not worth waking somebody for.
const LEAST_MS: f32 = 0.25;

impl Sim {
    /// Whether this simulation has only some of the levels, and what it knows of the rest.
    #[inline]
    pub(super) fn knows(&self) -> Option<&Seen> {
        self.apart.as_ref().filter(|a| !a.whole).map(|a| &a.seen)
    }

    /// The same while it has not fetched what commands share either.
    #[inline]
    pub(super) fn without_cmd(&self) -> Option<&Apart> {
        self.apart.as_deref().filter(|a| !a.whole && self.cmd.is_away())
    }

    /// What there is in these levels that can have its turn on its own.
    pub(super) fn parts(&self, dims: &[Dim]) -> Vec<Part> {
        let of = |d: &Dim| self.areas.get(d.index()).and_then(|a| a.as_ref()).map_or_else(|| vec![0], |a| a.taken());
        dims.iter().flat_map(|d| of(d).into_iter().map(|area| Part { dim: *d, area })).collect()
    }

    /// Tick these, each in a simulation of its own. `to_the_end`: with the turns of their players and
    /// `finish_level`.
    pub(super) fn tick_side_by_side(&mut self, parts: &[Part], to_the_end: bool) {
        // (Nobody sleeps, but it has to be noticed when they begin to.)
        let split: Vec<Dim> = Dim::all().filter(|d| self.areas.get(d.index()).is_some_and(Option::is_some)).collect();
        for &d in &split {
            self.in_all_areas(d, |s| s.sleep_level_tick());
        }
        self.enter_lightly(Dim::Overworld);
        let n = parts.len() as i32;
        let mut sides = std::mem::take(&mut self.sides);
        sides.sims.resize_with(parts.len().max(sides.sims.len()), || None);
        self.waypoints_before_levels();
        let now = self.world.game_time() + 1;
        self.others_follow(now);
        let seen = Seen {
            chain_limit: self.cmd.admin.settings.max_chained_neighbor_updates,
            demo_over: self.demo_is_over(now),
            range_pct: self.cmd.admin.settings.entity_broadcast_range_percentage,
            no_holders: self.cmd.scores.no_holders(),
            stat_objectives: self.has_stat_objectives(),
            player_objectives: self.cmd.scores.follows_players(),
            common_borders: self.cmd.borders.none_own(),
            no_gateways: self.gateways.is_empty(),
            trig: self.cmd.adv.trig.clone(),
            by_hand: self.cmd.waypoints.by_hand().into(),
            sides: self.cmd.scores.sides.clone(),
            now,
        };
        let away = Arc::new(self.players.all().map(|p| Away { id: p.snap.id, got: self.cmd.adv.got(p.snap.id).cloned(), adv_news: self.cmd.adv.has_news(p.snap.id), uuid: p.snap.uuid, name: p.snap.name.clone(), team: p.team.clone(), dead: p.dead && !p.portal.won_game, gone: p.body_gone() }).collect::<Vec<_>>());
        let mut slow: Vec<f32> = Vec::new();
        let sims: Vec<Box<Sim>> = (0..parts.len())
            .map(|i| {
                let mut s = sides.sims[i].take().unwrap_or_else(|| Box::new(Sim::side(self)));
                slow.push(s.apart_took);
                s.keep_up_with(self);
                s
            })
            .collect();
        // Out of this simulation and into pieces.
        let mut husk = sides.husk.take().unwrap_or_else(|| Box::new(Level::blank(self.world.clone())));
        self.swap_level(&mut husk);
        self.levels[Dim::Overworld.index()] = Some(husk);
        split.iter().for_each(|&d| self.deal_out_or_agree(d));
        let pieces: Vec<Option<Piece>> = parts.iter().map(|&p| Some(self.take_out(p))).collect();
        let onlookers = |p: &Part| self.areas.get(p.dim.index()).and_then(|a| a.as_ref()).map(|a| a.onlookers(p.area));
        let onlookers: Vec<Option<Arc<[i32]>>> = parts.iter().map(onlookers).collect();
        // Whoever is left is in a level that does not tick.
        let next_id = self.next_id;
        let mut whole = sides.spare.take().unwrap_or_else(|| Box::new(Sim::side(self)));
        std::mem::swap(self, &mut *whole);
        let sequences = whole.sequences.clone();
        if !split.is_empty() {
            sequences.split(parts.len());
        }
        let relay = Arc::new(Relay {
            places: Mutex::new(Places { at: vec![At::Waits; parts.len()], pieces, whole: Some(whole), next_id, told: Vec::new(), reached: 0, strays: Vec::new(), broken: false }),
            moved: Condvar::new(),
            to_the_end,
            waited: Default::default(),
            parts: parts.to_vec(),
            sims: sims.into_iter().map(|s| Mutex::new(Some(s))).collect(),
            #[cfg(test)]
            tardy: !sides.alone && self.tick % 3 == 0,
        });
        for (me, s) in relay.sims.iter().enumerate() {
            if let Some(s) = &mut *s.lock() {
                (s.next_id, s.stride) = (next_id.wrapping_add(me as i32).max(1), n);
                s.fetches_from(Some((relay.clone(), me)));
                let at = relay.clone();
                s.sequences = Arc::new(if split.is_empty() { sequences.behind(move || at.let_those_before_finish(me)) } else { sequences.fork(me) });
                let out = parts.iter().copied().enumerate().filter(|o| o.0 != me).map(|o| o.1).collect();
                let (split, onlookers) = (onlookers[me].is_some(), onlookers[me].clone().unwrap_or_default());
                s.apart = Some(Box::new(Apart { relay: relay.clone(), me, whole: false, out, split, all_of_it: false, onlookers, seen: seen.clone(), was: None, husk: None, told: Default::default(), away: away.clone() }));
            }
        }
        let rest = slow.iter().sum::<f32>() - slow.iter().fold(0.0f32, |a, &b| a.max(b));
        let began = std::time::Instant::now();
        if !sides.alone && crew().helpers() > 0 && (rest > LEAST_MS || cfg!(test)) {
            crew().run_long(&|_| while relay.tick_next() {});
        } else {
            while relay.tick_next() {}
        }
        // Everything back in its place.
        let mut s = relay.wait_until(|s| s.whole.is_some() && s.at.iter().all(|a| *a == At::Done));
        let mut spare = s.whole.take().expect("it was waited for");
        std::mem::swap(self, &mut *spare);
        sides.spare = Some(spare);
        self.sequences.join();
        self.next_id = s.next_id;
        sides.reached += s.reached;
        let waited = relay.waited.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1e6;
        if waited > 0.0 {
            // (Of what as many cores could have done meanwhile.)
            let cores = parts.len().min(crew().helpers() + 1) as f32;
            sides.rest.tick(self.tick, waited / (began.elapsed().as_secs_f32() * cores).max(1e-6), TOO_MUCH);
        }
        if !split.is_empty() {
            let turns: f32 = relay.sims.iter().filter_map(|s| s.lock().as_ref().map(|s| s.apart_took)).sum();
            let saves = turns - (waited + began.elapsed().as_secs_f32()) * 1000.0;
            // (One tick says little: any of them can meet with something slow.)
            sides.saves = if sides.saves == 0.0 { saves } else { sides.saves + (saves - sides.saves) / 8.0 };
        }
        for piece in s.pieces.iter_mut().filter_map(Option::take) {
            self.put_in(piece);
        }
        for (ev, whom) in std::mem::take(&mut s.told) {
            match whom {
                Whom::Of(parts) => {
                    let about = plugin_players::shows(&ev);
                    for p in self.players.all().filter(|p| parts.contains(&Part { dim: p.snap.dim, area: p.area }) && about.is_none_or(|id| !p.cannot_see.contains(&id))) {
                        let _ = p.tx.send(ev.clone());
                    }
                }
                Whom::These(ids, only) => {
                    for p in ids.iter().filter_map(|id| self.players.get(id)).filter(|p| only.is_none_or(|e| p.snap.edition == e)) {
                        let _ = p.tx.send(ev.clone());
                    }
                }
            }
        }
        // (Whatever went far in one leap is with whoever has the land it came to from the next tick on.)
        for &d in &split {
            if s.strays.contains(&d) || !self.all_at_home(d) {
                self.join_areas(d);
            }
        }
        drop(s);
        let mut husk = self.levels[Dim::Overworld.index()].take().expect("the overworld always ticks");
        self.swap_level(&mut husk);
        self.players.area = self.area_here(Dim::Overworld);
        self.players.touched.all();
        sides.husk = Some(husk);
        for (i, sim) in relay.sims.iter().enumerate() {
            if let Some(mut sim) = sim.lock().take() {
                sim.fetches_from(None);
                sim.sequences = sequences.clone();
                self.adv_later.append(&mut sim.adv_later);
                if let Some(l) = &mut sim.log {
                    l.write_up();
                }
                sides.sims[i] = Some(sim);
            }
        }
        sides.ticks += 1;
        self.sides = sides;
        // Everybody in a level is on the bar, in whichever area.
        for d in split {
            self.shades_of_areas(d);
            self.in_all_areas(d, |s| s.tick_waypoints());
        }
    }

    /// Something that has to do with all players of a level, but not with its land, or with what is
    /// on it.
    pub(super) fn in_all_areas(&mut self, d: Dim, f: impl FnOnce(&mut Sim)) {
        self.enter_lightly(d);
        let area = std::mem::replace(&mut self.players.area, levels::EVERY);
        f(self);
        if self.players.area == levels::EVERY {
            self.players.area = area;
        }
    }

    /// A simulation for one level: what is shared it has to fetch.
    fn side(of: &Sim) -> Sim {
        let rules = super::super::rules::Rules::plain();
        let mut s = Sim::bare(of.worlds.clone(), of.online.clone(), of.s.clone(), None, rules, Arc::new(super::super::sequences::Sequences::new(0)), of.time.clone(), None);
        s.gateways = Baton::away();
        s.item_cooldowns = Baton::away();
        s
    }

    /// What no level changes is as in the server itself.
    fn keep_up_with(&mut self, of: &Sim) {
        (self.tick, self.turns_due, self.arrivals) = (of.tick, of.turns_due, of.arrivals);
        self.s.clone_from(&of.s);
        self.rules.follow(&of.rules);
        self.rules_from_elsewhere();
        self.time.clone_from(&of.time);
        self.plugins.keep_up_with(&of.plugins);
        // (Recordings go on: each event says which level it was in.)
        self.players.tape.clone_from(&of.players.tape);
        self.replays.stages.clone_from(&of.replays.stages);
        self.replays.watchers = of.replays.watchers;
        self.blocks.never = of.blocks.never;
        match &of.log {
            Some(l) if self.log.is_none() => self.log = Some(Box::new(l.aside())),
            Some(_) => {}
            None => self.log = None,
        }
        self.forced.by_dim.resize_with(of.forced.by_dim.len(), Default::default);
        self.players.sleep.resize_with(of.players.sleep.len(), Default::default);
        #[cfg(test)]
        {
            self.land.all_wait = of.land.all_wait;
            self.land.looks_up_at_once = of.land.looks_up_at_once;
            self.looks.at_turn = of.looks.at_turn;
        }
    }

    /// A part with all that belongs to it. It must not be the active level.
    fn take_out(&mut self, part: Part) -> Piece {
        let (d, i) = (part.dim, part.dim.index());
        let mut players = Vec::new();
        self.players.drain_level(d, part.area, &mut players);
        // (All areas know how many sleep. The bar is the level's.)
        let sleep = self.players.sleep[i];
        let split = self.areas.get_mut(i).and_then(|a| a.as_mut()).filter(|a| a.here.is_some());
        let whole = split.is_none();
        let (level, forced) = match split {
            Some(a) if a.here != Some(part.area as usize) => (a.parts[part.area as usize].take(), std::mem::take(&mut a.forced[part.area as usize])),
            _ => (self.levels[i].take(), std::mem::take(&mut self.forced.by_dim[i])),
        };
        let level = level.unwrap_or_else(|| Box::new(Level::new(self.worlds.get(d), fastrand::u64(..))));
        Piece { part, level, forced, waypoints: if whole { self.cmd.waypoints.take_level(d) } else { Default::default() }, sleep, players }
    }

    /// The other way round.
    fn put_in(&mut self, p: Piece) {
        let i = p.part.dim.index();
        match self.areas.get_mut(i).and_then(|a| a.as_mut()).filter(|a| a.here.is_some()) {
            Some(a) if a.here != Some(p.part.area as usize) => {
                a.parts[p.part.area as usize] = Some(p.level);
                a.forced[p.part.area as usize] = p.forced;
            }
            Some(_) => {
                self.levels[i] = Some(p.level);
                self.forced.by_dim[i] = p.forced;
            }
            None => {
                self.levels[i] = Some(p.level);
                self.forced.by_dim[i] = p.forced;
                self.cmd.waypoints.put_level(p.part.dim, p.waypoints);
                self.players.sleep[i] = p.sleep;
            }
        }
        for p in p.players {
            self.players.insert(p.snap.id, p);
        }
    }

    /// This simulation gets its level.
    fn begin(&mut self, mut p: Piece) {
        let (d, i) = (p.part.dim, p.part.dim.index());
        self.swap_level(&mut p.level);
        (self.players.dim, self.players.area) = (d, p.part.area);
        self.rules_here();
        self.forced.active = i;
        self.forced.by_dim[i] = p.forced;
        self.players.sleep[i] = p.sleep;
        self.waypoints_here = p.waypoints;
        for p in p.players {
            self.players.insert(p.snap.id, p);
        }
        self.players.touched.all();
        #[cfg(test)]
        {
            self.players.elsewhere = self.apart.as_ref().map(|a| a.away.clone());
        }
        if let Some(a) = &mut self.apart {
            a.husk = Some(p.level);
        }
    }

    /// The tick of its level is over: what it has goes back to where the levels meet.
    fn end(&mut self) {
        if self.apart.as_ref().is_some_and(|a| a.whole) {
            self.give_up_whole(At::Done);
            return;
        }
        let Some(mut a) = self.apart.take() else { return };
        let strays = a.split && self.has_strays();
        let piece = self.leave_level(&mut a);
        self.sequences.hand_in();
        let fetched = self.has_fetched();
        let mut s = if fetched { a.relay.my_turn(a.me) } else { a.relay.places.lock() };
        if let Some(whole) = &mut s.whole {
            self.hand_back(whole);
        }
        s.next_id = s.next_id.max(self.next_id.wrapping_sub(self.stride - 1));
        s.told.append(a.told.get_mut());
        if strays && !s.strays.contains(&piece.part.dim) {
            s.strays.push(piece.part.dim);
        }
        s.pieces[a.me] = Some(piece);
        s.at[a.me] = At::Done;
        drop(s);
        a.relay.moved.notify_all();
    }

    fn has_fetched(&self) -> bool {
        self.plugins.running && self.plugins.all.here.get().is_some() || self.cmd.here.get().is_some() || self.maps.here.get().is_some() || self.gateways.here.get().is_some() || self.item_cooldowns.here.get().is_some()
    }

    /// This simulation has no level any more.
    fn leave_level(&mut self, a: &mut Apart) -> Piece {
        let (d, i) = (self.dim(), self.dim().index());
        let mut level = a.husk.take().expect("it was put aside for this");
        self.swap_level(&mut level);
        let mut players = Vec::new();
        self.players.drain_level(d, self.players.area, &mut players);
        self.players.touched.all();
        Piece {
            part: a.relay.parts[a.me],
            level,
            forced: std::mem::take(&mut self.forced.by_dim[i]),
            waypoints: std::mem::take(&mut self.waypoints_here),
            sleep: self.players.sleep[i],
            players,
        }
    }

    /// Something is about to happen that has to do with level `d`, or with any (`None`). When
    /// this simulation has only its own level, it takes the whole server for itself: from then
    /// on, and until the end of its tick, all is as if the levels ticked one after another.
    #[cold]
    pub(super) fn reach(&mut self, d: Option<Dim>) {
        while let Some(a) = &self.apart {
            if !a.whole {
                self.take_whole();
            } else if d.map_or(!a.out.is_empty(), |d| a.out.iter().any(|o| o.dim == d)) {
                self.let_others_go_first();
            } else {
                return;
            }
        }
    }

    /// The same for the level that player `u` is in, if it is another one.
    pub(super) fn reach_player(&mut self, u: Uuid) {
        if !self.players.within_reach().any(|p| p.snap.uuid == u) && self.elsewhere(u).is_some() {
            self.reach(None);
        }
    }

    /// The same, by id: whoever is hurt or killed by a player asks a lot about them.
    pub(super) fn reach_doer(&mut self, id: Option<i32>) {
        if let Some(id) = id
            && self.players.get_near(&id).is_none()
            && self.is_online(id)
        {
            self.reach(None);
        }
    }

    /// Somebody online who is not within reach.
    fn elsewhere(&self, u: Uuid) -> Option<&Away> {
        self.apart.as_ref()?.away.iter().find(|p| p.uuid == u)
    }

    /// The name and the team of a player, wherever they are.
    pub(super) fn name_and_team(&self, u: Uuid) -> Option<(&Arc<str>, Option<&Arc<str>>)> {
        let here = self.players.within_reach().find(|p| p.snap.uuid == u).map(|p| (&p.snap.name, p.team.as_ref()));
        here.or_else(|| self.elsewhere(u).map(|p| (&p.name, p.team.as_ref())))
    }

    /// The same by id.
    pub(super) fn side_of(&self, id: i32) -> Option<(&Arc<str>, Option<&Arc<str>>)> {
        let here = self.players.get_near(&id).map(|p| (&p.snap.name, p.team.as_ref()));
        here.or_else(|| self.apart.as_ref()?.away.iter().find(|p| p.id == id).map(|p| (&p.name, p.team.as_ref())))
    }

    /// Who a player is that is online, wherever they are.
    pub(super) fn uuid_and_name(&self, id: i32) -> Option<(Uuid, Arc<str>)> {
        let here = self.players.get_near(&id).map(|p| (p.snap.uuid, p.snap.name.clone()));
        here.or_else(|| self.apart.as_ref()?.away.iter().find(|p| p.id == id).map(|p| (p.uuid, p.name.clone())))
    }

    /// The id of a player, wherever they are.
    pub(super) fn online_by_uuid(&self, u: Uuid) -> Option<i32> {
        self.players.within_reach().find(|p| p.snap.uuid == u).map(|p| p.snap.id).or_else(|| self.elsewhere(u).map(|p| p.id))
    }

    /// The player an `EntityReference` of vanilla's finds, wherever they are: nobody who has left, whose
    /// body is gone, or who reads the End's poem. (Of those in other levels it is known how the
    /// tick began for them.)
    pub(super) fn body_by_uuid(&self, u: Uuid) -> Option<i32> {
        match self.players.within_reach().find(|p| p.snap.uuid == u) {
            Some(p) => (!p.body_gone()).then_some(p.snap.id),
            None => self.elsewhere(u).filter(|p| !p.gone).map(|p| p.id),
        }
    }

    /// Whether this is a player who is online, wherever they are.
    pub(super) fn is_online(&self, id: i32) -> bool {
        self.players.get_near(&id).is_some() || self.apart.as_ref().is_some_and(|a| a.away.iter().any(|p| p.id == id))
    }

    /// Whether a player who is online, wherever they are, is dead (and not on the way out of the
    /// End). Of those in other levels it is known how the tick began for them.
    pub(super) fn dead_online(&self, u: Uuid) -> Option<bool> {
        let here = self.players.within_reach().find(|p| p.snap.uuid == u).map(|p| p.dead && !p.portal.won_game);
        here.or_else(|| self.elsewhere(u).map(|p| p.dead))
    }

    /// What is being done goes on in the other simulation.
    fn change_places(&mut self, other: &mut Sim) {
        use std::mem::swap;
        swap(self, other);
        swap(&mut self.doer, &mut other.doer);
        swap(&mut self.loan, &mut other.loan);
        swap(&mut self.block_answered, &mut other.block_answered);
        swap(&mut self.click, &mut other.click);
        swap(&mut self.looks, &mut other.looks);
        if let (Some(a), Some(b)) = (&mut self.log, &mut other.log) {
            a.changes_places(b);
        }
        self.plugins.passes_to(&mut other.plugins);
    }

    fn take_whole(&mut self) {
        let Some(mut a) = self.apart.take() else { return };
        let own = self.leave_level(&mut a);
        let relay = a.relay.clone();
        let mut s = relay.my_turn(a.me);
        s.reached += 1;
        let mut whole = s.whole.take().expect("it was waited for");
        self.sequences.hand_in();
        whole.sequences.take_over(a.me + 1);
        self.hand_back(&mut whole);
        let (next_id, stride) = (self.next_id, self.stride);
        self.adv_later.drain(..).for_each(|l| whole.adv_later.push(l));
        if let Some(l) = &mut self.log {
            l.write_up();
        }
        self.change_places(&mut whole);
        a.was = Some(whole);
        a.whole = true;
        (self.next_id, self.stride) = (next_id, stride);
        self.pick_up(s, a, own, false);
    }

    /// The whole server is here: with it the levels before this one and, once they had to go
    /// first, those after it. (One that merely happens to be through already stays where it is:
    /// what is within reach, and which numbers entities get, must not depend on who was quicker.)
    fn pick_up(&mut self, mut s: MutexGuard<Places>, mut a: Box<Apart>, own: Piece, all: bool) {
        let (d, area) = (own.part.dim, own.part.area);
        if let Some(a) = self.areas.get_mut(d.index()).and_then(|a| a.as_mut()) {
            a.here = Some(area as usize);
        }
        self.put_in(own);
        a.out.clear();
        for i in 0..s.at.len() {
            match s.at[i] {
                At::Done | At::Stands if i < a.me || all && i != a.me => {
                    let p = s.pieces[i].take().expect("nobody has it");
                    self.put_in(p);
                }
                _ if i != a.me => a.out.push(a.relay.parts[i]),
                _ => {}
            }
        }
        if a.out.is_empty() {
            // Nobody else gives out numbers any more.
            (self.next_id, self.stride) = (s.next_id.max(self.next_id), 1);
        }
        drop(s);
        // From the husk into the level.
        let mut l = self.levels[d.index()].take().expect("it was just put there");
        self.swap_level(&mut l);
        a.husk = Some(l);
        (self.players.dim, self.players.area) = (d, area);
        self.rules_here();
        self.forced.active = d.index();
        self.players.touched.all();
        #[cfg(test)]
        {
            self.players.elsewhere = (!a.out.is_empty()).then(|| a.away.clone());
        }
        self.apart = Some(a);
    }

    /// The server goes back to where the levels meet, with every level that is here.
    fn give_up_whole(&mut self, at: At) {
        let Some(mut a) = self.apart.take() else { return };
        let Part { dim: d, area } = a.relay.parts[a.me];
        self.switch(d);
        let mut husk = a.husk.take().expect("it was put aside for this");
        self.swap_level(&mut husk);
        self.levels[d.index()] = Some(husk);
        // (Whoever wanted to see all of a level has put it together.)
        Dim::all().for_each(|o| self.deal_out(o));
        let mut pieces = Vec::new();
        for (i, &p) in a.relay.parts.iter().enumerate() {
            if !a.out.contains(&p) {
                pieces.push((i, self.take_out(p)));
            }
        }
        if area > 0 && let Some(a) = self.areas.get_mut(d.index()).and_then(|a| a.as_mut()) {
            a.here = Some(0);
        }
        #[cfg(test)]
        {
            self.players.elsewhere = None;
        }
        (self.players.dim, self.players.area) = (Dim::Overworld, 0);
        self.rules_here();
        self.forced.active = Dim::Overworld.index();
        self.players.touched.all();
        let (next_id, stride) = (self.next_id, self.stride);
        let mut was = a.was.take().expect("it was put aside for this");
        self.change_places(&mut was);
        let mut s = a.relay.places.lock();
        s.whole = Some(was);
        s.next_id = s.next_id.max(next_id.wrapping_sub(stride - 1));
        s.told.append(a.told.get_mut());
        for (i, p) in pieces {
            s.pieces[i] = Some(p);
        }
        s.at[a.me] = at;
        drop(s);
        a.relay.moved.notify_all();
        a.whole = false;
        if at != At::Done {
            self.apart = Some(a);
        }
    }

    fn let_others_go_first(&mut self) {
        self.give_up_whole(At::Stands);
        let Some(mut a) = self.apart.take() else { return };
        let relay = a.relay.clone();
        while relay.tick_next() {}
        let mut s = relay.wait_until(|s| s.whole.is_some() && s.at[a.me + 1..].iter().all(|a| *a == At::Done));
        s.at[a.me] = At::Goes;
        let own = s.pieces[a.me].take().expect("it was left there");
        let mut whole = s.whole.take().expect("it was waited for");
        self.change_places(&mut whole);
        a.was = Some(whole);
        a.whole = true;
        self.pick_up(s, a, own, true);
    }

    /// An event for everybody: the players of other levels hear of it when those are through.
    pub(super) fn tell_others_later(&self, ev: &Arc<Event>) {
        if let Some(a) = self.apart.as_ref().filter(|a| !a.out.is_empty()) {
            a.told.borrow_mut().push((ev.clone(), Whom::Of(a.out.clone())));
        }
    }

    /// Something for certain players, wherever they are: who has just left for another level or area hears of it
    /// when those are through. (Apart from a `Sim`, for whoever has borrowed the rest of that.)
    pub(super) fn tell_wherever(players: &levels::Players, apart: &Option<Box<Apart>>, whom: &[i32], ev: Event) {
        let ev = Arc::new(ev);
        let (near, far): (Vec<i32>, Vec<i32>) = whom.iter().partition(|id| players.get_near(id).is_some());
        for p in near.iter().filter_map(|id| players.get_near(id)) {
            let _ = p.tx.send(ev.clone());
        }
        if let Some(a) = apart.as_ref().filter(|_| !far.is_empty()) {
            a.told.borrow_mut().push((ev, Whom::These(far.into(), None)));
        }
    }

    /// Something that players see of a chunk they have: those in other areas who have it hear of it
    /// when all are through.
    /// (`only`: those who play that edition.)
    pub(super) fn tell_onlookers(&self, ev: &Arc<Event>, only: Option<Edition>) {
        let whom = match &self.apart {
            // (All players are here.)
            Some(a) if a.all_of_it => return,
            Some(a) => &a.onlookers,
            // (Between two ticks.)
            None => match self.areas.get(self.dim().index()) {
                Some(Some(a)) if a.here.is_some() => &a.onlookers(self.players.area),
                _ => return,
            },
        };
        if !whom.is_empty()
            && matches!(**ev, Event::BlockChanged { .. } | Event::BlocksChanged(_) | Event::ManyBlocks(..) | Event::BlockLight(_) | Event::BlockEntityData { .. } | Event::ChunksAgain(_) | Event::BlockAction { .. } | Event::BedrockFalls(_))
        {
            match &self.apart {
                Some(a) => a.told.borrow_mut().push((ev.clone(), Whom::These(whom.clone(), only))),
                None => whom.iter().filter_map(|id| self.players.get(id)).filter(|p| only.is_none_or(|e| p.snap.edition == e)).for_each(|p| _ = p.tx.send(ev.clone())),
            }
        }
    }

    /// Whether the levels that tick may do so side by side: nothing is on that is likely to have
    /// them meet.
    pub(super) fn keeps_apart(&self, dims: &[Dim]) -> bool {
        if self.sides.never || (self.sides.rests.0 && !self.sides.restless) || self.debug.watched() || !self.cmd.cameras.is_empty() || !self.cmd.rising.is_empty() || self.cmd.gametest.active() || crate::game::enchant_fx::any() {
            return false;
        }
        // Whole nights are slept through at once, and scheduled functions are about to run.
        let now = self.worlds.overworld.game_time() + 1;
        if self.players.sleep.iter().any(|s| s.sleeping > 0) || self.cmd.fns.due_by(now as i64) {
            return false;
        }
        dims.iter().enumerate().all(|(i, &d)| {
            let lists = self.lists_of(d);
            // (It is opened first.)
            let Some(world) = self.worlds.opened(d).filter(|_| !lists.is_empty()) else { return false };
            let world = &*world;
            let last = i + 1 == dims.len();
            // (From the last level things only go to those that are through.)
            !world.block_due(now, commands::cmdblock::is_command_block)
                && lists.iter().all(|(mobs, lights)| {
                    mobs.of_kind(ty::COMMAND_BLOCK_MINECART).next().is_none()
                        && (last || !mobs.values().any(|m| m.portal.inside.is_some() || pj::sim_ticked(m.ty) && flies_at_portal(world, m.pos, m.vel)))
                        && (last || !lights.values().any(|e| e.portal.inside.is_some() || matches!(e.body, Body::Falling(_)) && flies_at_portal(world, e.pos, e.vel)))
                })
        })
    }
}

/// Whether something that flies may be in a portal by the end of its next move.
fn flies_at_portal(world: &World, pos: [f64; 3], vel: [f64; 3]) -> bool {
    if vel == [0.0; 3] {
        return false;
    }
    let lo: [i32; 3] = std::array::from_fn(|i| (pos[i].min(pos[i] + vel[i]) - 1.0).floor() as i32);
    let hi: [i32; 3] = std::array::from_fn(|i| ((pos[i].max(pos[i] + vel[i]) + 1.0).floor() as i32).min(lo[i] + 24));
    (lo[0]..=hi[0]).any(|x| (lo[2]..=hi[2]).any(|z| (lo[1]..=hi[1]).any(|y| world.loaded_block(x, y, z).is_some_and(|b| b != 0 && mob::portal::kind_of(mob::blocks::special(b)).is_some()))))
}
