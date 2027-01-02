//! A level in areas. Players who are far apart have nothing to do with each other: what one of
//! them sets off never gets to the other within a tick. So a level with many players over a wide
//! land is taken apart, and each part has its turn on a core of its own (`apart.rs`, which does
//! the same with whole levels).
//!
//! What makes an area is where players are, and which chunks tickets keep going, never how many
//! cores there are: the land that ticks around a player or a ticket, and some more so that
//! nothing gets over its edge within a tick. Players whose land touches, or who can see each
//! other, are in the same area. Between two areas there is always land in which nothing ticks.
//! What is in no area stays with the level itself, as does what a level has only one of.
//!
//! Each area is a `Level` of its own over the same land (`world::areas`): its mobs and items, its
//! machines, its scheduled ticks. When players come near each other their areas become one before
//! the next tick, and what leaves an area's land goes to whoever has the land it came to.
//! Whoever walks on gets other land now and then, also between two ticks. Only the areas whose land
//! changes by that trade what is in them (`Sim::trade`), and the others stay as they are.

use super::levels::Level;
use super::*;
use crate::world::areas::{Split, TILE};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hash};

/// The levels of all areas, that of what is in none of them first. (One that is not here is being
/// taken apart, or has its turn.)
pub(super) type Levels = [Option<Box<Level>>];

type P = [i32; 3];

/// Who gets what when land changes hands.
pub(super) struct Deal<'a> {
    /// Who has a chunk from now on. None: whoever has it now.
    pub land: &'a dyn Fn((i32, i32)) -> Option<usize>,
    /// The entities and players that go somewhere else.
    pub who: FxHashMap<i32, usize>,
    /// Everything and everybody goes there (and `land` and `who` say nothing else).
    pub all: Option<usize>,
}

impl Deal<'_> {
    #[inline]
    pub fn at(&self, p: P) -> Option<usize> {
        (self.land)((p[0] >> 4, p[2] >> 4))
    }

    #[inline]
    pub fn one(&self, id: i32) -> Option<usize> {
        self.all.or_else(|| self.who.get(&id).copied())
    }

    /// What of a map is about places.
    pub fn map<V, S: BuildHasher>(&self, from: &mut HashMap<P, V, S>, to: &mut Levels, there: fn(&mut Level) -> &mut HashMap<P, V, S>) {
        self.keyed(from, |p| self.at(*p), to, there);
    }

    /// The same for a map by something else.
    pub fn keyed<K: Eq + Hash, V, S: BuildHasher>(&self, from: &mut HashMap<K, V, S>, whose: impl Fn(&K) -> Option<usize>, to: &mut Levels, there: fn(&mut Level) -> &mut HashMap<K, V, S>) {
        if let Some(a) = self.all {
            let there = there(here(to, a));
            if there.is_empty() {
                std::mem::swap(there, from);
            } else {
                there.extend(from.drain());
            }
            return;
        }
        for (k, v) in from.extract_if(|k, _| whose(k).is_some()) {
            let a = whose(&k).expect("it goes");
            there(here(to, a)).insert(k, v);
        }
        // (One of them may have got the room that all had together, in exchange for its own.)
        fit(from);
        to.iter_mut().flatten().for_each(|l| fit(there(l)));
    }

    pub fn tree<V>(&self, from: &mut BTreeMap<P, V>, to: &mut Levels, there: fn(&mut Level) -> &mut BTreeMap<P, V>) {
        for (p, v) in from.extract_if(.., |p, _| self.at(*p).is_some()) {
            let a = self.at(p).expect("it goes");
            there(here(to, a)).insert(p, v);
        }
    }

    /// What of a list is about places. The rest stays in order, and so does what goes.
    pub fn list<T>(&self, from: &mut Vec<T>, at: impl Fn(&T) -> P, to: &mut Levels, there: fn(&mut Level) -> &mut Vec<T>) {
        if !from.is_empty() {
            self.part(from, |t| self.at(at(t)), to, there);
        }
    }

    /// The same for what is about entities.
    pub fn ids<T>(&self, from: &mut Vec<T>, id: impl Fn(&T) -> i32, to: &mut Levels, there: fn(&mut Level) -> &mut Vec<T>) {
        if !from.is_empty() {
            self.part(from, |t| self.one(id(t)), to, there);
        }
    }

    fn part<T>(&self, from: &mut Vec<T>, whose: impl Fn(&T) -> Option<usize>, to: &mut Levels, there: fn(&mut Level) -> &mut Vec<T>) {
        for t in from.extract_if(.., |t| whose(t).is_some()) {
            let a = whose(&t).expect("it goes");
            there(here(to, a)).push(t);
        }
    }
}

/// A table with much more room than it needs gives it back.
fn fit<K: Eq + Hash, V, S: BuildHasher>(t: &mut HashMap<K, V, S>) {
    if t.capacity() > 64 + 4 * t.len() {
        t.shrink_to(t.len() + t.len() / 2);
    }
}

pub(super) fn here(to: &mut Levels, a: usize) -> &mut Level {
    to[a].as_mut().expect("it is here")
}

impl Level {
    /// Everything on land that others have from now on, and everybody there, goes to them. `land`
    /// says who has a chunk; `players` are those who go along, with where they go. `all`: nothing
    /// stays here, and that is where it goes. `gets`: whose land is another from now on (nothing changes
    /// for the others, and what they have worked out still holds).
    pub(super) fn hand_over(&mut self, land: &dyn Fn((i32, i32)) -> Option<usize>, players: &[(i32, usize)], all: Option<usize>, to: &mut Levels, gets: &dyn Fn(usize) -> bool) {
        let mut deal = Deal { land, who: players.iter().copied().collect(), all };
        match all {
            Some(a) => {
                let there = here(to, a);
                there.mobs.list.adopt(self.mobs.list.hand_all());
                there.entities.adopt(self.entities.hand_all());
            }
            None => self.hand_over_entities(&mut deal, to),
        }
        let deal = &deal;
        self.containers.hand_over(deal, to);
        deal.map(&mut self.openers, to, |l| &mut l.openers);
        self.tickers.hand_over(deal, to);
        self.containers.in_order(&self.tickers);
        self.ticking.retain(|p| deal.at(*p).map(|a| here(to, a).ticking.insert(*p)).is_none());
        self.eng.hand_over(deal, to);
        self.mobs.hand_over(deal, to);
        self.bx.hand_over(deal, to);
        if let Some(a) = land((0, 0))
            && self.fight.is_some()
        {
            here(to, a).fight = self.fight.take();
        }
        // (Something may stand on land of others already.)
        let came: Vec<usize> = if all.is_none() { deal.who.values().copied().collect::<std::collections::BTreeSet<_>>().into_iter().collect() } else { Vec::new() };
        for l in to.iter_mut().enumerate().filter(|(a, _)| gets(*a) || came.binary_search(a).is_ok()).filter_map(|(_, l)| l.as_mut()) {
            l.any_moved |= self.any_moved;
            l.look_again();
        }
        self.look_again();
    }

    /// Those on land that others have go to them, and are noted in `deal`.
    fn hand_over_entities(&mut self, deal: &mut Deal, to: &mut Levels) {
        let land = deal.land;
        // Whoever sits on something goes where that goes, whatever chunk they are in.
        let chunk = |p: [f64; 3]| (p[0].floor() as i32 >> 4, p[2].floor() as i32 >> 4);
        let mut seated: Vec<(i32, i32)> = Vec::new();
        deal.who.reserve(self.mobs.list.len() + self.entities.len());
        for (&id, m) in self.mobs.list.iter() {
            match m.vehicle {
                Some(v) => seated.push((id, v)),
                None => _ = land(chunk(m.pos)).map(|a| deal.who.insert(id, a)),
            }
        }
        for (&id, e) in self.entities.iter() {
            match e.ride.as_ref().and_then(|r| r.vehicle) {
                Some(v) => seated.push((id, v)),
                None => _ = land(chunk(e.pos)).map(|a| deal.who.insert(id, a)),
            }
        }
        seated.sort_unstable();
        let on: FxHashMap<i32, i32> = seated.iter().copied().collect();
        for &(id, v) in &seated {
            let mut under = v;
            // (Saved stacks may be odd: nobody sits on itself for ever.)
            for _ in 0..64 {
                let Some(&next) = on.get(&under) else { break };
                under = next;
            }
            if let Some(a) = deal.one(under) {
                deal.who.insert(id, a);
            }
        }
        let mut ids: Vec<(usize, i32)> = deal.who.iter().map(|(&id, &a)| (a, id)).collect();
        ids.sort_unstable();
        for some in ids.chunk_by(|a, b| a.0 == b.0) {
            let there = here(to, some[0].0);
            let of = || some.iter().map(|s| s.1);
            there.mobs.list.adopt(self.mobs.list.hand_out(of()));
            there.entities.adopt(self.entities.hand_out(of()));
        }
    }

    /// Nothing that was worked out about who and what is here holds any more.
    fn look_again(&mut self) {
        self.tickers_seen = u32::MAX;
        self.item_index = (u64::MAX, HashMap::new());
        self.eng.living.forget();
        self.eng.ties.forget();
        self.mobs.look_again();
    }

    /// The dice of a new area. (Thrown by this thread's.)
    fn new_dice(&mut self) {
        self.dice = fastrand::u64(..);
        self.mobs.rng = mob::Rng::seeded(fastrand::u64(..));
    }

    /// A level for one of the areas of this one. (`new_dice` come with the next tick.)
    fn beside(&self, world: Arc<World>) -> Level {
        let mut l = Level::new(world, fastrand::u64(..));
        l.mobs = self.mobs.beside();
        l.tickers.same_rounds(&self.tickers);
        l.containers.clock = self.containers.clock;
        // (All clocks are the same one.)
        l.entities.sections.clock = self.entities.sections.clock.clone();
        l.mobs.list.sections.clock = l.entities.sections.clock.clone();
        l
    }

    /// An area has given back all that was in its land: and now what belongs to no place.
    fn after(&mut self, of: &mut Level) {
        self.any_moved |= std::mem::take(&mut of.any_moved);
        self.mobs.after(&mut of.mobs);
        self.eng.recent.after(&mut of.eng.recent);
    }
}

/// How plugins look at levels right now (`Sim::plugins_may_look`).
#[derive(Default)]
pub(super) struct Looks {
    /// They may at any moment.
    open: bool,
    /// The level that is together since one has, and the area that has its turn.
    together: Option<(Dim, usize)>,
    /// The levels have their ticks right now.
    pub in_level: bool,
    /// This one is counted already (`Sides::looks`).
    counted: bool,
    /// Between two ticks: what a plugin does right now has to do with the active area of this level
    /// and nothing else, so `enter` leaves the areas alone.
    stay: Option<Dim>,
    /// Between two ticks: a plugin asks about everybody in a level, and whoever answers goes through
    /// its areas one by one. So `enter` leaves the areas of all levels alone.
    over: bool,
    /// Tests: what a plugin does when a level or an area begins its tick.
    #[cfg(test)]
    pub at_turn: Option<fn(&mut Sim)>,
}

/// Mobs of other areas, as natural spawning counts them (`mobs/spawner.rs`).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Census {
    pub mobs: [i32; 8],
    /// The chunks around players.
    pub chunks: i32,
}

impl Census {
    pub fn add(&mut self, o: &Census) {
        self.mobs.iter_mut().zip(o.mobs).for_each(|(a, b)| *a += b);
        self.chunks += o.chunks;
    }
    fn without(mut self, o: &Census) -> Census {
        self.mobs.iter_mut().zip(o.mobs).for_each(|(a, b)| *a -= b);
        self.chunks -= o.chunks;
        self
    }
}

/// A piece of land: tiles from the first to the last, both included.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Tiles {
    x: (i32, i32),
    z: (i32, i32),
}

impl Tiles {
    /// All tiles of the chunks up to `r` away from this one.
    fn around(c: (i32, i32), r: i32) -> Tiles {
        let of = |v: i32| ((v - r).div_euclid(TILE), (v + r).div_euclid(TILE));
        Tiles { x: of(c.0), z: of(c.1) }
    }
    fn grown(self, by: i32) -> Tiles {
        Tiles { x: (self.x.0 - by, self.x.1 + by), z: (self.z.0 - by, self.z.1 + by) }
    }
    fn holds(&self, o: &Tiles) -> bool {
        self.x.0 <= o.x.0 && o.x.1 <= self.x.1 && self.z.0 <= o.z.0 && o.z.1 <= self.z.1
    }
    fn meets(&self, o: &Tiles) -> bool {
        self.x.0 <= o.x.1 && o.x.0 <= self.x.1 && self.z.0 <= o.z.1 && o.z.0 <= self.z.1
    }
    fn each(self) -> impl Iterator<Item = ChunkPos> {
        (self.x.0..=self.x.1).flat_map(move |x| (self.z.0..=self.z.1).map(move |z| ChunkPos { x, z }))
    }
}

/// More areas than this have no use: whoever is over goes in with others.
const MOST: usize = 32;
/// With fewer mobs than this a level stays whole.
const LEAST_MOBS: usize = 200;

/// What land an area needs, in chunks from what keeps it going.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Reach {
    /// Around a player.
    player: i32,
    /// How far players may see blocks.
    view: i32,
}

/// What `Areas` were found from.
#[derive(Clone, PartialEq, Debug)]
struct Seen {
    reach: Reach,
    /// All `Forced::version`s.
    tickets: u64,
}

/// The land each player had, and how the level was split.
type Before = (BTreeMap<i32, Tiles>, Arc<Split>);

/// How a level is split.
pub(super) struct Areas {
    /// The level's own world, and those of all areas, that of what is in none of them first.
    whole: Arc<World>,
    worlds: Vec<Arc<World>>,
    split: Arc<Split>,
    /// The levels of the areas. None: it is where the level itself would be, or has its turn.
    pub parts: Vec<Option<Box<Level>>>,
    pub forced: Vec<commands::forceload::Forced>,
    /// Which area is where the level itself would be. None: that is there, whole, and all the
    /// others have nothing. (Between two ticks a level stays as it is: whoever needs all of it
    /// puts it together, and the next tick takes it apart again.)
    pub here: Option<usize>,
    /// Players who see blocks of an area that is not theirs, by area.
    onlookers: Vec<Arc<[i32]>>,
    /// The land each player has (a little more than they need, so that not every step counts).
    lands: BTreeMap<i32, Tiles>,
    seen: Seen,
    /// `lands` and `split` as they were in the last tick, if somebody has left theirs since then. (Which
    /// areas the next tick has is only up to where everybody is when it begins.)
    last: Option<Before>,
    /// The areas that are new since the last tick. They get their dice when one begins, if it has a use
    /// for them: what there was for a moment between two ticks leaves no trace.
    made: Vec<usize>,
    /// What stands in for an area's level for a moment.
    spare: Option<Box<Level>>,
}

impl Areas {
    /// The areas that have land, and what is left over.
    pub fn taken(&self) -> Vec<u16> {
        let mut all: Vec<u16> = self.split.tiles.values().copied().chain([0]).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    pub fn onlookers(&self, area: u16) -> Arc<[i32]> {
        self.onlookers[area as usize].clone()
    }

    /// Whether all that player `id` needs around this chunk is in their area.
    fn has_land(&self, id: i32, c: (i32, i32)) -> bool {
        self.lands.get(&id).is_some_and(|l| l.holds(&Tiles::around(c, self.seen.reach.player)))
    }

    fn area_of(&self, c: (i32, i32)) -> usize {
        self.split.area(ChunkPos { x: c.0, z: c.1 })
    }

    /// The level goes to its areas, or what some of them had before does (`gets`: to these, which have
    /// nothing now). What is in none of them stays where it is.
    fn deal_out(&mut self, all: &mut Box<Level>, forced: &mut commands::forceload::Forced, players: &[(i32, usize)], gets: &dyn Fn(usize) -> bool) {
        let of = self.worlds.len();
        // (Which dice these areas have until they get their own follows from the level's.)
        let dice = fastrand::get_seed();
        fastrand::seed(all.dice);
        self.parts.resize_with(of, || None);
        self.forced.resize_with(of, Default::default);
        // (All of them save to the same files, and there is only one who may have those open.)
        all.mobs.store_of(&self.whole);
        for a in 1..of {
            if self.parts[a].is_none() {
                self.made.push(a);
            }
            let l = self.parts[a].get_or_insert_with(|| Box::new(all.beside(self.worlds[a].clone())));
            l.world.clone_from(&self.worlds[a]);
            if gets(a) {
                l.eng.recent.goes_beside(&all.eng.recent);
            } else {
                l.eng.recent.looks_on(&all.eng.recent);
            }
        }
        all.eng.recent.lend();
        fastrand::seed(dice);
        let split = self.split.clone();
        let land = |c: (i32, i32)| Some(split.area(ChunkPos { x: c.0, z: c.1 })).filter(|&a| a > 0);
        let away: Vec<_> = players.iter().copied().filter(|p| p.1 > 0).collect();
        all.hand_over(&land, &away, None, &mut self.parts, gets);
        forced.hand_over(land, &mut self.forced);
        all.world.clone_from(&self.worlds[0]);
        self.whole.count_anew();
        self.here = Some(0);
    }

    /// Before each tick of the areas: what belongs to no place is with one of them, or the same for
    /// all. `level` and `forced` are what is where the level itself would be.
    fn agree(&mut self, level: &mut Box<Level>, forced: &mut commands::forceload::Forced, players: &[(i32, usize)]) {
        let at = self.here.expect("it is in areas");
        std::mem::swap(&mut self.forced[at], forced);
        // (All of them are here for this.)
        self.parts[at] = Some(std::mem::replace(level, self.spare.take().unwrap_or_else(|| Box::new(Level::blank(self.whole.clone())))));
        self.know_the_same();
        let all = &mut self.parts;
        let [zero, rest @ ..] = &mut all[..] else { unreachable!("there are areas") };
        let zero = zero.as_mut().expect("it is here");
        // (Thrown by the level's own dice.)
        let dice = fastrand::get_seed();
        fastrand::seed(zero.dice);
        self.made.sort_unstable();
        self.made.drain(..).for_each(|a| here(rest, a - 1).new_dice());
        // Whoever comes to a level's players by chance comes to one of all of them.
        let to = (!players.is_empty()).then(|| players[fastrand::usize(..players.len())].1);
        zero.dice = fastrand::get_seed();
        fastrand::seed(dice);
        if let Some(a) = zero.mobs.besieged().map(|c| self.split.area(ChunkPos { x: c.0, z: c.1 })).or(to).filter(|&a| a > 0) {
            zero.mobs.lend_visitors(&mut here(rest, a - 1).mobs);
        }
        self.spare = Some(std::mem::replace(level, self.parts[at].take().expect("it was just put there")));
        std::mem::swap(&mut self.forced[at], forced);
    }

    /// A tick begins that has so many areas. The level is whole, or those that are over have nothing any more.
    fn no_more_than(&mut self, areas: usize) {
        self.made.retain(|&a| a <= areas);
        self.parts.truncate(areas + 1);
        self.forced.truncate(areas + 1);
    }

    /// What belongs to no place is with the first of them, and all know the same of it. (All of them
    /// are here.)
    fn know_the_same(&mut self) {
        let of = self.worlds.len();
        let mut counted = Census::default();
        // (What a level has never counted is not in the picture either.)
        self.parts.iter().skip(1).flatten().for_each(|l| counted.add(&l.mobs.counted));
        let all = &mut self.parts;
        let ([zero, rest @ ..], [first, others @ ..]) = (&mut all[..], &mut self.forced[..]) else { unreachable!("there are areas") };
        let zero = zero.as_mut().expect("it is here");
        for l in rest.iter_mut().flatten() {
            zero.mobs.follows(&mut l.mobs);
        }
        for (i, l) in rest.iter_mut().flatten().enumerate() {
            l.mobs.goes_beside(&zero.mobs, i + 1, of);
            l.mobs.census = counted.without(&l.mobs.counted);
            l.eng.tick_all = zero.eng.tick_all;
            others[i].goes_beside(first);
        }
    }

    /// The other way round, for the first area and those that `gives` says. All areas have to be here.
    fn take_back(&mut self, gives: &dyn Fn(usize) -> bool) -> (Box<Level>, commands::forceload::Forced) {
        let mut all = self.parts[0].take();
        let mut forced = std::mem::take(&mut self.forced[0]);
        for (_, l) in self.parts.iter_mut().enumerate().skip(1).filter(|(a, _)| !gives(*a)) {
            l.as_mut().expect("nobody has its turn").eng.recent.lets_go();
        }
        for a in (1..self.parts.len()).filter(|&a| gives(a)) {
            let mut l = self.parts[a].take().expect("nobody has its turn");
            l.hand_over(&|_| Some(0), &[], Some(0), std::slice::from_mut(&mut all), &|_| true);
            here(std::slice::from_mut(&mut all), 0).after(&mut l);
            self.parts[a] = Some(l);
            self.forced[a].hand_over(|_| Some(0), std::slice::from_mut(&mut forced));
            forced.after(&mut self.forced[a]);
        }
        let mut all = all.expect("it was just there");
        all.world.clone_from(&self.whole);
        all.eng.recent.whole_again();
        self.whole.count_anew();
        self.here = None;
        (all, forced)
    }
}

impl Sim {
    /// Which part of a level is where the level itself would be.
    pub(super) fn area_here(&self, d: Dim) -> u16 {
        self.areas.get(d.index()).and_then(|a| a.as_ref()?.here).unwrap_or(0) as u16
    }

    /// Decide in which areas the levels tick that are about to. `apart`: they may at all. The
    /// levels themselves stay whole for now.
    pub(super) fn find_areas(&mut self, dims: &[Dim], apart: bool) {
        self.areas.resize_with(self.levels.len().max(self.areas.len()), || None);
        for d in Dim::all() {
            let i = d.index();
            if apart && dims.contains(&d) && self.may_split(d) {
                // (As if nobody had looked since the last tick.)
                let last = self.areas[i].as_mut().and_then(|a| a.last.take());
                if !self.split_level(d, last, true) {
                    self.make_whole(d);
                }
            } else if self.areas[i].is_some() {
                self.make_whole(d);
            }
        }
    }

    /// The land of a level is not split any more.
    pub(super) fn make_whole(&mut self, d: Dim) {
        debug_assert!(self.apart.is_none());
        if self.scattered(d) {
            self.be_whole(d);
        }
        if let Some(a) = self.areas.get_mut(d.index()).and_then(Option::take) {
            a.whole.divide(Default::default(), 0);
        }
    }

    /// Whether a level has nothing in it that goes for all of it.
    fn may_split(&self, d: Dim) -> bool {
        if self.sides.whole || self.sides.looked_at_often() || self.plugins_look_all_the_time() || self.replays.stages.contains(&d) {
            return false;
        }
        // (Once it is split a few less will do.)
        let least = if self.areas[d.index()].is_some() { LEAST_MOBS / 2 } else { LEAST_MOBS };
        let mobs: Vec<&mobs::Mobs> = self.mobs_of(d).collect();
        !mobs.is_empty() && (self.sides.split_small || mobs.iter().map(|m| m.list.len()).sum::<usize>() >= least) && mobs.iter().all(|m| m.shades.were_read())
    }

    /// Whether each moving structure of a level has all the land it can touch in one area, as those
    /// are to be. (It stops who runs into it and takes along who stands on it, far from its middle.) One
    /// that a plugin sends a long way in the next tick may arrive on anybody's land.
    pub(super) fn structures_fit(&self, d: Dim, area: impl Fn(ChunkPos) -> usize) -> bool {
        // (So far what comes near it may come in a tick.)
        const AROUND: f64 = 16.0;
        self.mobs_of(d).all(|mobs| {
            mobs.moving.keys().filter_map(|id| mobs.list.get(id)).all(|m| {
                let Some(s) = mob::decor::moving::of(m) else { return true };
                let far = s.radius() + AROUND;
                let chunk = |v: f64| (v / 16.0).floor() as i32;
                let of = |v: f64| (chunk(v - far).div_euclid(TILE), chunk(v + far).div_euclid(TILE));
                let mut land = Tiles { x: of(m.pos[0]), z: of(m.pos[2]) }.each().map(&area);
                let first = land.next();
                !mob::decor::moving::rushes(m.pos, mob::decor::moving::next_pos(m)) && !mobs.solids.leapt(m.id, m.pos) && land.all(|a| Some(a) == first)
            })
        })
    }

    fn reach_of_players(&self, d: Dim) -> Reach {
        let view = self.worlds.opened(d).map_or(self.s.view_distance, |w| self.view_in(&w));
        let sim = self.s.simulation_distance;
        let pct = self.cmd.admin.settings.entity_broadcast_range_percentage;
        // The furthest that anything is shown, and players.
        let shown = |chunks: i32| (chunks * pct).div_euclid(100).saturating_add(1).min(view);
        let (things, players) = (shown(16), shown(mobs::PLAYER_TRACKING));
        let most = [
            // What ticks, its neighbours, and nothing gets further than that within a tick.
            sim + 3,
            // Entities stand there (`update_entity_chunks`).
            view.min(10) + 3,
            // Where new ones come (`spawner.rs`).
            sim.max(view).min(8) + 3,
            // Whoever sees something of another area is in it.
            (things + sim + 4) / 2,
            players / 2 + 1,
        ];
        Reach { player: most.into_iter().max().unwrap_or(0), view }
    }

    /// Find the areas of a level, if they are not those it has. `last`: what there was in the last tick,
    /// if that is not what there is now. `in_tick`: one begins. False: it has to be whole.
    fn split_level(&mut self, d: Dim, last: Option<Before>, in_tick: bool) -> bool {
        let i = d.index();
        let seen = Seen { reach: self.reach_of_players(d), tickets: self.forced_in(d).map(|f| f.version).sum() };
        let mut players: Vec<(i32, (i32, i32))> = self.players.within_reach().filter(|p| p.snap.dim == d).map(|p| (p.snap.id, p.chunk())).collect();
        players.sort_unstable();
        let need = |c: (i32, i32)| Tiles::around(c, seen.reach.player);
        let mut lands = BTreeMap::new();
        let mut same = false;
        if let Some(a) = &self.areas[i]
            && a.seen.reach == seen.reach
        {
            let before = last.as_ref().map_or(&a.lands, |l| &l.0);
            same = last.is_none() && a.seen == seen && a.lands.len() == players.len();
            for &(id, c) in &players {
                match before.get(&id).filter(|l| l.holds(&need(c))) {
                    Some(l) => _ = lands.insert(id, *l),
                    None => same = false,
                }
            }
        }
        if same && self.all_at_home(d) && self.structures_fit(d, |t| self.areas[i].as_ref().map_or(0, |a| a.split.area(ChunkPos { x: t.x * TILE, z: t.z * TILE }))) {
            return true;
        }
        for &(id, c) in &players {
            lands.entry(id).or_insert_with(|| need(c).grown(1));
        }
        // What tickets keep going, and where dragons are fought, whether anybody is there or not.
        let mut held: Vec<Tiles> = self.forced_in(d).flat_map(|f| f.held()).map(|c| Tiles::around(c, 2)).collect();
        if d.has_dragon_fight() {
            held.push(Tiles::around((0, 0), super::dragon_fight::ARENA_RADIUS + 3));
        }
        held.sort_unstable();
        held.dedup();
        let islands = islands(lands.values().copied().map(|l| (l, true)).chain(held.into_iter().map(|l| (l, false))).collect());
        if islands.len() < 2 {
            return false;
        }
        let tiles = number(islands, last.as_ref().map(|l| &*l.1).or(self.areas[i].as_ref().map(|a| &*a.split)));
        if !self.structures_fit(d, |t| tiles.get(&t).map_or(0, |&a| a as usize)) {
            return false;
        }
        let areas = tiles.values().copied().max().unwrap_or(0) as usize;
        // Who sees land that is not theirs.
        let mut onlookers = vec![Vec::new(); areas + 1];
        for (id, l) in &lands {
            let mine = tiles[&ChunkPos { x: l.x.0, z: l.z.0 }] as usize;
            let far = l.grown((seen.reach.view + 2 - seen.reach.player).max(0).div_euclid(TILE) + 1);
            let mut others: Vec<u16> = if l.holds(&far) { Vec::new() } else { far.each().filter_map(|t| tiles.get(&t).copied()).collect() };
            others.sort_unstable();
            others.dedup();
            others.into_iter().filter(|&a| a as usize != mine).for_each(|a| onlookers[a as usize].push(*id));
        }
        let onlookers = onlookers.into_iter().map(Into::into).collect();
        if let Some(a) = &mut self.areas[i] {
            (a.lands, a.seen, a.onlookers) = (lands, seen, onlookers);
            // (Between two ticks nobody is given up: the next one may have a use for them again.)
            let areas = if in_tick { areas } else { areas.max(a.worlds.len() - 1) };
            a.onlookers.resize_with(areas + 1, Default::default);
            // (As a rule it is the same land for all, though somebody has moved.)
            if a.split.tiles != tiles || a.worlds.len() != areas + 1 || !self.all_at_home(d) {
                let whole = !self.scattered(d);
                self.with_aside(d, |s| if whole { s.divide_anew(d, tiles, areas, in_tick) } else { s.trade(d, tiles, areas, in_tick) });
            }
            return true;
        }
        let whole = self.worlds.get(d);
        let worlds = whole.divide(tiles, areas);
        let split = whole.split().expect("it was just split");
        self.areas[i] = Some(Box::new(Areas { whole, worlds, split, parts: Vec::new(), forced: Vec::new(), here: None, onlookers, lands, seen, last: None, made: Vec::new(), spare: None }));
        true
    }

    /// `f` while a level is with the others, whether it is the active one or not.
    fn with_aside(&mut self, d: Dim, f: impl FnOnce(&mut Sim)) {
        if d == self.dim() {
            self.put_aside(f);
            self.players.area = 0;
        } else {
            f(self);
        }
    }

    /// Land changes hands while a level is whole.
    fn divide_anew(&mut self, d: Dim, tiles: FxHashMap<ChunkPos, u16>, areas: usize, in_tick: bool) {
        let i = d.index();
        let a = self.areas[i].as_mut().expect("it has areas");
        a.worlds = a.whole.divide(tiles, areas);
        a.split = a.whole.split().expect("it was just split");
        if in_tick {
            a.no_more_than(areas);
        }
    }

    /// Land changes hands while a level is in its areas. Only those whose land or players are not what they
    /// were are put together, and get what is theirs from now on: as a rule one out of many, when
    /// somebody has walked on.
    fn trade(&mut self, d: Dim, tiles: FxHashMap<ChunkPos, u16>, areas: usize, in_tick: bool) {
        let i = d.index();
        let mut a = self.areas[i].take().expect("it is in areas");
        let at = a.here.expect("it is in areas");
        a.parts[at] = Some(self.levels[i].take().expect("a level in areas is open"));
        a.forced[at] = std::mem::take(&mut self.forced.by_dim[i]);
        // Whose land or players are others from now on. (What is in none belongs to them as well.)
        let mut other = vec![false; a.parts.len().max(areas + 1)];
        other[0] = true;
        let old = &a.split.tiles;
        for (t, &was) in old {
            let is = tiles.get(t).copied().unwrap_or(0);
            if is != was {
                (other[was as usize], other[is as usize]) = (true, true);
            }
        }
        tiles.iter().filter(|(t, _)| !old.contains_key(t)).for_each(|(_, &is)| other[is as usize] = true);
        let mut players = Vec::new();
        for p in self.players.level_mut(d) {
            let c = p.chunk();
            let is = tiles.get(&ChunkPos { x: c.0.div_euclid(TILE), z: c.1.div_euclid(TILE) }).copied().unwrap_or(0);
            if is != p.area {
                (other[p.area as usize], other[is as usize]) = (true, true);
            }
            p.area = is;
            players.push((p.snap.id, is as usize));
        }
        players.retain(|p| other[p.1]);
        players.sort_unstable();
        let (mut all, mut forced) = a.take_back(&|a| other[a]);
        // (Or somebody is in another area than before, and that is all.)
        if a.split.tiles != tiles || a.worlds.len() != areas + 1 {
            a.worlds = a.whole.divide(tiles, areas);
            a.split = a.whole.split().expect("it was just split");
        }
        if in_tick {
            a.no_more_than(areas);
        }
        a.deal_out(&mut all, &mut forced, &players, &|a| other[a]);
        (a.parts[0], a.forced[0]) = (Some(all), forced);
        a.know_the_same();
        self.levels[i] = a.parts[0].take();
        self.forced.by_dim[i] = std::mem::take(&mut a.forced[0]);
        self.areas[i] = Some(a);
    }

    /// Everything in a level goes to its areas. The level must not be the active one.
    pub(super) fn deal_out(&mut self, d: Dim) {
        let i = d.index();
        let Some(mut a) = self.areas.get_mut(i).and_then(|a| a.take_if(|a| a.here.is_none())) else { return };
        let mut players = Vec::new();
        for p in self.players.level_mut(d) {
            p.area = a.area_of(p.chunk()) as u16;
            players.push((p.snap.id, p.area as usize));
        }
        players.sort_unstable();
        let mut all = self.levels[i].take().expect("a level that ticks is open");
        a.deal_out(&mut all, &mut self.forced.by_dim[i], &players, &|_| true);
        a.agree(&mut all, &mut self.forced.by_dim[i], &players);
        self.levels[i] = Some(all);
        self.areas[i] = Some(a);
    }

    /// The same for a level that may be in its areas still, from the last tick.
    pub(super) fn deal_out_or_agree(&mut self, d: Dim) {
        let i = d.index();
        if !self.scattered(d) {
            return self.deal_out(d);
        }
        let Some(mut a) = self.areas[i].take() else { return };
        let mut players: Vec<(i32, usize)> = self.players.within_reach().filter(|p| p.snap.dim == d).map(|p| (p.snap.id, p.area as usize)).collect();
        players.sort_unstable();
        a.agree(self.levels[i].as_mut().expect("a level that ticks is open"), &mut self.forced.by_dim[i], &players);
        self.areas[i] = Some(a);
    }

    /// Whether a level is in its areas right now.
    #[inline]
    pub(super) fn scattered(&self, d: Dim) -> bool {
        self.areas.get(d.index()).is_some_and(|a| a.as_ref().is_some_and(|a| a.here.is_some()))
    }

    /// Whether all players of a level are in the areas that have the land they stand on.
    pub(super) fn all_at_home(&self, d: Dim) -> bool {
        let Some(a) = self.areas[d.index()].as_ref().filter(|a| a.here.is_some()) else { return true };
        self.players.within_reach().filter(|p| p.snap.dim == d).all(|p| a.area_of(p.chunk()) == p.area as usize)
    }

    /// The parts of a level that are not where the level itself would be.
    fn other_parts(&self, d: Dim) -> impl Iterator<Item = &Level> {
        self.areas.get(d.index()).and_then(|a| a.as_ref()).filter(|a| a.here.is_some()).into_iter().flat_map(|a| a.parts.iter().flatten()).map(|l| &**l)
    }

    /// The mobs of a level, by the areas it is in just now. (None: it is not open.)
    pub(super) fn mobs_of(&self, d: Dim) -> impl Iterator<Item = &mobs::Mobs> {
        let first = if d == self.dim() { Some(&self.mobs) } else { self.levels[d.index()].as_ref().map(|l| &l.mobs) };
        first.into_iter().chain(self.other_parts(d).map(|l| &l.mobs))
    }

    /// Every level that is open but not the active one, whole or in parts, with those parts of the
    /// active one that are not here.
    pub(super) fn others_stored(&self) -> impl Iterator<Item = (Dim, &Level)> {
        Dim::all().flat_map(|d| self.levels[d.index()].as_deref().into_iter().chain(self.other_parts(d)).map(move |l| (d, l)))
    }

    /// The mobs and the other entities of a level, by the areas it is in just now. (None: it is not
    /// open.)
    pub(super) fn lists_of(&self, d: Dim) -> Vec<(&moblist::MobList, &moblist::LightList)> {
        let first = if d == self.dim() { Some((&self.mobs.list, &self.entities)) } else { self.levels[d.index()].as_ref().map(|l| (&l.mobs.list, &l.entities)) };
        first.into_iter().chain(self.other_parts(d).map(|l| (&l.mobs.list, &l.entities))).collect()
    }

    /// The tickets of a level, by the areas it is in just now.
    pub(super) fn forced_in(&self, d: Dim) -> impl Iterator<Item = &commands::forceload::Forced> {
        let others = self.areas.get(d.index()).and_then(|a| a.as_ref()).filter(|a| a.here.is_some()).into_iter().flat_map(|a| a.forced.iter());
        std::iter::once(&self.forced.by_dim[d.index()]).chain(others)
    }

    /// Calls `f` with the tickets of every level, and of every area.
    pub(super) fn each_forced(&mut self, mut f: impl FnMut(Dim, &mut commands::forceload::Forced)) {
        for d in Dim::every() {
            f(d, &mut self.forced.by_dim[d.index()]);
            if let Some(a) = self.areas.get_mut(d.index()).and_then(|a| a.as_mut()).filter(|a| a.here.is_some()) {
                a.forced.iter_mut().for_each(|t| f(d, t));
            }
        }
    }

    /// Whether tickets keep any chunk of a level going.
    pub(super) fn any_forced(&self, d: Dim) -> bool {
        self.forced_in(d).any(|f| f.any())
    }

    /// Between two ticks: area `area` of a level that is in areas becomes what is active.
    pub(super) fn enter_area(&mut self, d: Dim, area: usize) {
        debug_assert!(self.apart.is_none() && self.scattered(d));
        let (i, from) = (d.index(), self.dim());
        if from == d {
            if self.players.area as usize == area {
                return;
            }
            let a = self.areas[i].as_mut().expect("it is in areas");
            let mut l = a.parts[area].take().expect("nobody has its turn");
            let was = a.here.replace(area).expect("it is in areas");
            a.forced[was] = std::mem::replace(&mut self.forced.by_dim[i], std::mem::take(&mut a.forced[area]));
            self.swap_level(&mut l);
            self.areas[i].as_mut().expect("it is in areas").parts[was] = Some(l);
        } else {
            let a = self.areas[i].as_mut().expect("it is in areas");
            let was = a.here.expect("it is in areas");
            if was != area {
                let l = a.parts[area].take();
                a.parts[was] = std::mem::replace(&mut self.levels[i], l);
                a.forced[was] = std::mem::replace(&mut self.forced.by_dim[i], std::mem::take(&mut a.forced[area]));
                a.here = Some(area);
            }
            let mut l = self.levels[i].take().expect("nobody has its turn");
            self.swap_level(&mut l);
            self.levels[from.index()] = Some(l);
        }
        (self.players.dim, self.players.area) = (d, area as u16);
        self.rules_here();
        self.forced.active = i;
    }

    /// Make a level the active one for something that has nothing to do with what is in it: as it is,
    /// whole or with any of its areas.
    pub(super) fn enter_lightly(&mut self, d: Dim) {
        match self.areas.get(d.index()).and_then(|a| a.as_ref()?.here) {
            Some(a) if self.apart.is_none() => self.enter_area(d, a),
            _ => self.enter(d),
        }
    }

    /// Calls `f` for each area that a level is in right now, or once for all of it.
    pub(super) fn in_each_area(&mut self, d: Dim, mut f: impl FnMut(&mut Sim)) {
        if self.apart.is_some() || !self.scattered(d) {
            self.enter(d);
            return f(self);
        }
        for a in 0..self.areas[d.index()].as_ref().map_or(0, |a| a.parts.len()) {
            self.enter_area(d, a);
            f(self);
        }
    }

    /// The area that player `id` is in for certain, with all that is around them.
    pub(super) fn home_of(&self, id: i32) -> Option<(Dim, usize)> {
        let p = self.players.get_near(&id)?;
        let a = self.areas.get(p.snap.dim.index())?.as_ref().filter(|a| a.here.is_some())?;
        let c = p.chunk();
        (a.has_land(id, c) && a.area_of(c) == p.area as usize).then_some((p.snap.dim, p.area as usize))
    }

    /// A player has moved between two ticks. Whoever is not in their own area any more has to hear of
    /// everything around them all the same: they get the land they came to, with all that is there.
    /// (Land changes hands at the same moment when the level is whole just now: what is due on it is
    /// numbered by area.)
    pub(super) fn may_have_left_home(&mut self, id: i32) {
        let Some(d) = self.players.get_near(&id).map(|p| p.snap.dim) else { return };
        let Some(a) = self.areas.get(d.index()).and_then(|a| a.as_ref()) else { return };
        let scattered = a.here.is_some();
        let at_home = if scattered { self.home_of(id).is_some() } else { self.players.get_near(&id).is_some_and(|p| a.has_land(id, p.chunk())) };
        if at_home {
            return;
        }
        let a = self.areas[d.index()].as_mut().expect("it has areas");
        let last = a.last.take().unwrap_or_else(|| (a.lands.clone(), a.split.clone()));
        let split = self.split_level(d, Some(last.clone()), false);
        if let Some(a) = &mut self.areas[d.index()] {
            a.last = Some(last);
        }
        if scattered && (!split || self.home_of(id).is_none()) {
            self.be_whole(d);
        }
    }

    /// What is active right now, to come back to it (`go_back`).
    pub(super) fn place(&self) -> (Dim, u16) {
        (self.dim(), self.players.area)
    }

    /// Back to what was active before.
    pub(super) fn go_back(&mut self, (d, area): (Dim, u16)) {
        if self.apart.is_none() && self.scattered(d) {
            self.enter_area(d, area as usize);
        } else {
            self.enter(d);
        }
    }

    /// Whether something is on for plugins that goes through whole levels in every tick.
    fn plugins_look_all_the_time(&self) -> bool {
        let p = &self.plugins;
        let still = p.disguises.is_empty() && p.screens.scenes.is_empty();
        p.running() && !still
    }

    /// A plugin is about to look at what is in a level: all of them are whole for that until the
    /// next tick. When that happens again and again, they stay whole for a while.
    pub(super) fn whole_for_plugins(&mut self) {
        if self.looks.in_level && self.looks.open && !std::mem::replace(&mut self.looks.counted, true) {
            self.sides.looks += 1;
        }
        if let Some(a) = &self.apart {
            // (Whoever lends the game to a plugin has the whole server: `with_plugins`.)
            let Some(d) = a.area_of().filter(|_| self.looks.open) else { return };
            if self.areas[d.index()].as_ref().is_some_and(|a| a.here.is_some()) {
                self.enter(d);
                let at = self.puts_together(d);
                self.looks.together = Some((d, at));
            }
            return;
        }
        if !Dim::all().any(|d| self.scattered(d)) {
            return;
        }
        let began = std::time::Instant::now();
        self.all_whole();
        self.sides.looked_at(self.tick, began.elapsed().as_secs_f32() * 1000.0);
    }

    /// Say that what comes has to do with nothing but the active area of this level.
    pub(super) fn stay_in(&mut self, d: Option<Dim>) {
        (self.looks.stay, self.looks.over) = (d, false);
    }

    /// Say that what comes only looks, and that it does so in each area of a level (`in_each_area`).
    pub(super) fn look_over(&mut self) {
        debug_assert!(self.apart.is_none());
        (self.looks.stay, self.looks.over) = (None, true);
    }

    #[inline]
    pub(super) fn looks_over(&self) -> bool {
        self.looks.over && self.apart.is_none()
    }

    pub(super) fn stays_in(&self, d: Dim) -> bool {
        self.looks.stay == Some(d)
    }

    /// Whether an entity is with those that are active.
    pub(super) fn stands_here(&self, id: i32) -> bool {
        self.players.get_here(&id).is_some() || self.entities.contains_key(&id) || self.mobs.list.get(&id).is_some_and(|m| !m.removed)
    }

    /// Between two ticks: go to all that is around a block, only to its area if that has all of it.
    pub(super) fn enter_around(&mut self, d: Dim, p: [i32; 3], far: f64) {
        let at = [p[0] as f64, p[2] as f64];
        if !self.goes_between(d, at.map(|v| v - far), at.map(|v| v + far)) || self.dim() != d {
            self.enter(d);
        }
    }

    /// In the middle of a tick, with the whole server at hand: whether a player is in another area of the
    /// level this simulation has an area of. That one is not entered: whoever is around them would not hear of
    /// what is done to them.
    fn next_door(&self, id: i32) -> bool {
        let Some(d) = self.apart.as_ref().and_then(|a| a.area_of()) else { return false };
        self.players.get_near(&id).is_some_and(|p| p.snap.dim == d && p.area != self.area_here(d))
    }

    /// Go to the area an entity is in, to do something with it that nothing else feels. False: it is
    /// not there, or in a tick it may be with others.
    pub(super) fn goes_to(&mut self, id: i32) -> bool {
        let has = |mobs: &moblist::MobList, light: &moblist::LightList| light.contains_key(&id) || mobs.get(&id).is_some_and(|m| !m.removed);
        if self.apart.is_some() {
            return self.players.get_near(&id).is_some() && !self.next_door(id) || has(&self.mobs.list, &self.entities);
        }
        if self.players.get_near(&id).is_some() {
            self.enter_player(id);
            return true;
        }
        if has(&self.mobs.list, &self.entities) {
            return true;
        }
        for d in self.open_levels() {
            if d != self.dim() && self.levels[d.index()].as_ref().is_some_and(|l| has(&l.mobs.list, &l.entities)) {
                self.enter_lightly(d);
            } else if let Some(a) = self.areas.get(d.index()).and_then(|a| a.as_ref()).filter(|a| a.here.is_some())
                && let Some(area) = a.parts.iter().position(|l| l.as_ref().is_some_and(|l| has(&l.mobs.list, &l.entities)))
            {
                self.enter_area(d, area);
            } else {
                continue;
            }
            return true;
        }
        false
    }

    /// Go to the area that has all the land between two places (x and z) and around them, if there is
    /// one. (In a tick: whether it is this one.)
    pub(super) fn goes_between(&mut self, d: Dim, from: [f64; 2], to: [f64; 2]) -> bool {
        // (So far something may stick out from where it is.)
        const AROUND: f64 = 16.0;
        /// In tiles: 16,384 blocks.
        const WIDEST: i32 = 256;
        let chunk = |v: f64| (v / 16.0).floor() as i32;
        let (low, high) = (from.map(|v| chunk(v - AROUND)), to.map(|v| chunk(v + AROUND)));
        let land = Tiles { x: (low[0].div_euclid(TILE), high[0].div_euclid(TILE)), z: (low[1].div_euclid(TILE), high[1].div_euclid(TILE)) };
        // (A plugin may name any two places. Nobody looks through half a world for whose it is.)
        let wide = |(a, b): (i32, i32)| b.saturating_sub(a) > WIDEST;
        if (wide(land.x) || wide(land.z)) && (self.apart.is_some() || self.scattered(d)) {
            return false;
        }
        if self.apart.is_some() {
            return d == self.dim() && land.each().all(|t| self.world.is_ours(ChunkPos { x: t.x * TILE, z: t.z * TILE }));
        }
        let Some(a) = self.areas.get(d.index()).and_then(|a| a.as_ref()).filter(|a| a.here.is_some()) else { return true };
        let area = a.area_of((low[0], low[1]));
        if !land.each().all(|t| a.area_of((t.x * TILE, t.z * TILE)) == area) {
            return false;
        }
        self.enter_area(d, area);
        true
    }

    /// All moving structures there are, wherever.
    pub(super) fn all_structures(&self) -> Vec<i32> {
        let mut ids = Vec::new();
        for d in self.open_levels() {
            for mobs in self.mobs_of(d) {
                ids.extend(mobs.moving.keys().copied().filter(|id| mobs.list.get(id).is_some_and(|m| !m.removed)));
            }
        }
        ids.sort_unstable();
        ids
    }

    /// All levels are whole again (between two ticks).
    #[cold]
    #[track_caller]
    pub(super) fn all_whole(&mut self) {
        for d in Dim::all() {
            if self.scattered(d) {
                self.be_whole(d);
            }
        }
    }

    /// A level that is in areas is put together (between two ticks).
    #[track_caller]
    pub(super) fn be_whole(&mut self, d: Dim) {
        #[cfg(any(test, debug_assertions))]
        note_joined(std::panic::Location::caller());
        self.with_aside(d, |s| s.join_areas(d));
    }

    /// Whether something of an area that has had its turn is on land of others now.
    pub(super) fn has_strays(&self) -> bool {
        let w = &self.world;
        let away = |p: [f64; 3]| !w.is_ours(ChunkPos::of_block(p[0].floor() as i32, p[2].floor() as i32));
        let mobs = &self.mobs.list;
        // (Whoever rides goes with what they ride.)
        mobs.busy().any(|(_, m)| m.vehicle.is_none() && away(m.pos)) || mobs.rest.chunks().any(|(x, z)| !w.is_ours(ChunkPos { x, z })) || self.entities.busy().any(|(_, e)| e.ride.as_ref().is_none_or(|r| r.vehicle.is_none()) && away(e.pos))
            || self.entities.rest.chunks().any(|(x, z)| !w.is_ours(ChunkPos { x, z }))
    }

    /// The level is whole again, if it was in areas. It must not be the active one, and nobody
    /// may have his turn in it.
    pub(super) fn join_areas(&mut self, d: Dim) {
        let i = d.index();
        let Some(mut a) = self.areas.get_mut(i).and_then(|a| a.take_if(|a| a.here.is_some())) else { return };
        self.players.level_mut(d).for_each(|p| p.area = 0);
        let at = a.here.expect("it is some area's");
        a.parts[at] = Some(self.levels[i].take().expect("the active level is put aside before it is joined"));
        a.forced[at] = std::mem::take(&mut self.forced.by_dim[i]);
        let (all, forced) = a.take_back(&|_| true);
        self.levels[i] = Some(all);
        self.forced.by_dim[i] = forced;
        self.areas[i] = Some(a);
    }

    /// Something that has to do with all of a level, wherever in it: while the level is in areas
    /// it is put together for that, once all others are through.
    pub(super) fn with_whole_level<R>(&mut self, f: impl FnOnce(&mut Sim) -> R) -> R {
        let d = self.dim();
        if self.apart.as_ref().is_some_and(|a| a.in_areas()) {
            self.reach(None);
        }
        let i = d.index();
        if self.areas.get(i).is_none_or(|a| a.as_ref().is_none_or(|a| a.here.is_none())) {
            return f(self);
        }
        if self.apart.is_none() {
            // (It stays whole until the next tick.)
            self.put_aside(|s| s.join_areas(d));
            self.players.area = 0;
            return f(self);
        }
        let at = self.puts_together(d);
        let r = f(self);
        self.goes_apart_again(d, at);
        r
    }

    /// The whole level is with the area that has its turn, which has the server: gives the area.
    fn puts_together(&mut self, d: Dim) -> usize {
        let i = d.index();
        let at = self.areas[i].as_ref().and_then(|a| a.here).expect("it is in areas");
        self.put_aside(|s| s.join_areas(d));
        self.players.area = 0;
        self.what_goes_on(i, at);
        self.apart.as_mut().expect("it has an area").all_of_it = true;
        at
    }

    fn goes_apart_again(&mut self, d: Dim, at: usize) {
        let i = d.index();
        self.enter(d);
        self.what_goes_on(i, at);
        self.apart.as_mut().expect("it has an area").all_of_it = false;
        self.put_aside(|s| {
            s.deal_out(d);
            if at > 0 && let Some(a) = &mut s.areas[i] {
                a.parts[0] = s.levels[i].take();
                s.levels[i] = a.parts[at].take();
                a.forced[0] = std::mem::take(&mut s.forced.by_dim[i]);
                s.forced.by_dim[i] = std::mem::take(&mut a.forced[at]);
                a.here = Some(at);
            }
        });
        self.players.area = at as u16;
    }

    /// The updates under way in area `at` go on in the level that was put together, and back.
    fn what_goes_on(&mut self, i: usize, at: usize) {
        use std::mem::swap;
        // (The first area became the level.)
        let Some(l) = self.areas[i].as_mut().filter(|_| at > 0).and_then(|a| a.parts[at].as_mut()) else { return };
        let (a, b) = (&mut self.eng, &mut l.eng);
        swap(&mut a.upd, &mut b.upd);
        swap(&mut a.no_wire_signal, &mut b.no_wire_signal);
        swap(&mut a.pistons.handling_tick, &mut b.pistons.handling_tick);
    }

    /// Work that plugins hear a lot of. When one of them looks at the level the first time, all of
    /// it stays together until the end of this, not for that moment only: with thousands of blocks
    /// that change, putting it together for each would take many seconds.
    pub(super) fn plugins_may_look<R>(&mut self, f: impl FnOnce(&mut Sim) -> R) -> R {
        let outer = std::mem::replace(&mut self.looks.open, true);
        let r = f(self);
        self.looks.open = outer;
        if !outer {
            self.looks.counted = false;
            if let Some((d, at)) = self.looks.together.take() {
                self.goes_apart_again(d, at);
            }
        }
        r
    }

    /// Do something with the active level while it is with the others.
    fn put_aside(&mut self, f: impl FnOnce(&mut Sim)) {
        let i = self.dim().index();
        let mut husk = self.apart.as_mut().and_then(|a| a.husk.take()).unwrap_or_else(|| Box::new(Level::blank(self.worlds.overworld.clone())));
        self.swap_level(&mut husk);
        self.levels[i] = Some(husk);
        f(self);
        let mut level = self.levels[i].take().expect("it was put back");
        self.swap_level(&mut level);
        if let Some(a) = &mut self.apart {
            a.husk = Some(level);
        }
    }
}

/// Who has put levels together between two ticks, and how often (`JOINS=1` tells).
#[cfg(any(test, debug_assertions))]
fn note_joined(at: &'static std::panic::Location<'static>) {
    static SAID: parking_lot::Mutex<BTreeMap<String, u32>> = parking_lot::Mutex::new(BTreeMap::new());
    if std::env::var_os("JOINS").is_some() {
        let mut said = SAID.lock();
        let n = said.entry(at.to_string()).or_default();
        *n += 1;
        if n.is_power_of_two() {
            eprintln!("JOIN {at} {n}");
        }
    }
}

/// The islands that some land makes: whatever touches is one, and so is what has less than a whole
/// tile between it. (With what counts more: that of players.)
fn islands(mut land: Vec<(Tiles, bool)>) -> Vec<Vec<(Tiles, bool)>> {
    land.sort_unstable();
    land.dedup();
    let mut of: Vec<usize> = (0..land.len()).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    let mut open: Vec<usize> = Vec::new();
    for i in 0..land.len() {
        let near = land[i].0.grown(1);
        open.retain(|&o| land[o].0.x.1 >= near.x.0);
        for &o in &open {
            if near.meets(&land[o].0) {
                let (a, b) = (root(&mut of, i), root(&mut of, o));
                of[a.max(b)] = a.min(b);
            }
        }
        open.push(i);
    }
    let mut all = BTreeMap::<usize, Vec<(Tiles, bool)>>::new();
    for i in 0..land.len() {
        all.entry(root(&mut of, i)).or_default().push(land[i]);
    }
    all.into_values().collect()
}

/// Which area each tile of these islands is in: that which it was in before, as far as possible, and
/// no more of them than are of use.
fn number(islands: Vec<Vec<(Tiles, bool)>>, before: Option<&Split>) -> FxHashMap<ChunkPos, u16> {
    struct Island {
        tiles: Vec<ChunkPos>,
        weight: usize,
        /// How much of it each area had.
        had: Vec<(usize, u16)>,
    }
    let mut all: Vec<Island> = islands
        .into_iter()
        .map(|land| {
            let weight = land.iter().map(|l| if l.1 { 10 } else { 1 }).sum();
            let mut tiles: Vec<ChunkPos> = land.into_iter().flat_map(|l| l.0.each()).collect();
            tiles.sort_unstable_by_key(|t| (t.x, t.z));
            tiles.dedup();
            let mut had = BTreeMap::<u16, usize>::new();
            for a in tiles.iter().filter_map(|t| before?.tiles.get(t)) {
                *had.entry(*a).or_default() += 1;
            }
            let mut had: Vec<(usize, u16)> = had.into_iter().map(|(a, n)| (n, a)).collect();
            had.sort_unstable_by_key(|h| (std::cmp::Reverse(h.0), h.1));
            Island { tiles, weight, had }
        })
        .collect();
    all.sort_by_key(|i| (std::cmp::Reverse(i.weight), i.tiles[0].x, i.tiles[0].z));
    let total: usize = all.iter().map(|i| i.weight).sum();
    // Each its own while there are enough of them. Else none gets much more than its share.
    let most = if all.len() <= MOST { 0 } else { total / MOST + total / MOST / 4 };
    let mut loads = [0; MOST + 1];
    let mut tiles = FxHashMap::default();
    for i in all {
        let fits = |a: usize, loads: &[usize]| loads[a] == 0 || loads[a] + i.weight <= most;
        let old = i.had.iter().map(|h| h.1 as usize).find(|&a| a <= MOST && fits(a, &loads));
        let a = old.unwrap_or_else(|| (1..=MOST).min_by_key(|&a| (loads[a], a)).expect("there are some"));
        loads[a] += i.weight.max(1);
        tiles.extend(i.tiles.into_iter().map(|t| (t, a as u16)));
    }
    tiles
}
