//! Dimensions in the simulation. One simulation runs every dimension: the active level's
//! state (its world, entities, mobs, block entities, update engine) sits in the `Sim` fields
//! the rest of the game code uses, and the other levels wait in `Sim::levels` until a player,
//! a message or the tick needs them. Switching is a handful of pointer swaps. (For most ticks each
//! level gets a simulation of its own: apart.rs.)
//!
//! Players are kept in one map for everyone (commands, chat and the tab list see all of
//! them), but iterating it only yields the active level's players, so world events,
//! mob AI and block entities only ever see the players of their own dimension.
use super::*;
use crate::replay::record::{Tape, To};
use crate::world::dim::Dim;
use std::collections::hash_map::{Iter, Keys, Values, ValuesMut};

/// `Players::area` for something that has to do with the players of a level in all its areas, but
/// with nothing else in it.
pub(super) const EVERY: u16 = u16::MAX;

/// Every online player, iterated by level (see the module comment).
pub(super) struct Players {
    map: rustc_hash::FxHashMap<i32, Player>,
    /// Those lent out to be changed (`moblist.rs`).
    pub touched: super::moblist::Touched,
    /// The active level.
    pub dim: Dim,
    /// Which part of it is active, while it is in areas (areas.rs). 0 otherwise.
    pub area: u16,
    /// Each level's sleep status (bed.rs).
    pub sleep: Vec<super::bed::SleepCount>,
    /// Those online who are in other simulations (apart.rs).
    #[cfg(test)]
    pub elsewhere: Option<Arc<Vec<super::apart::Away>>>,
    /// What everyone is told is taken down here while a recording is made (replays.rs).
    pub tape: Option<Arc<Tape>>,
    /// Who may have a name, by its hash (`small_hash`): made when a name is looked for (`named`),
    /// forgotten when somebody comes or goes.
    names: std::sync::OnceLock<Names>,
}

#[derive(Default)]
struct Names {
    by_hash: rustc_hash::FxHashMap<u64, smallvec::SmallVec<[i32; 2]>>,
    /// Which letters they begin with: nobody has to look further for `#counter`.
    first: [u64; 4],
    /// Some begin with a sign (`score_map.rs`).
    signs: bool,
}

impl Names {
    /// Where the first letter of a name stands in `first`, in small letters.
    fn first(name: &str) -> (usize, u64) {
        let c = name.as_bytes().first().map_or(0, u8::to_ascii_lowercase);
        (c as usize / 64, 1 << (c % 64))
    }

    fn add(&mut self, name: &str, id: i32) {
        let (i, bit) = Self::first(name);
        self.first[i] |= bit;
        self.signs |= super::commands::begins_with_sign(name);
        self.by_hash.entry(small_hash(name)).or_default().push(id);
    }

    fn get(&self, name: &str) -> &[i32] {
        let (i, bit) = Self::first(name);
        if self.first[i] & bit == 0 { &[] } else { self.by_hash.get(&small_hash(name)).map_or(&[], |ids| ids) }
    }
}

/// A hash of a name that is the same in capitals and in small letters.
fn small_hash(name: &str) -> u64 {
    use std::hash::Hasher;
    let mut h = rustc_hash::FxHasher::default();
    for part in name.as_bytes().chunks(8) {
        let mut eight = [0; 8];
        eight[..part.len()].copy_from_slice(part);
        // (This bit is all that tells a capital from a small letter. That a few signs become one
        // as well does no harm.)
        h.write_u64(u64::from_le_bytes(eight) | 0x2020_2020_2020_2020);
    }
    h.finish()
}

impl std::ops::Index<&i32> for Players {
    type Output = Player;
    fn index(&self, id: &i32) -> &Player {
        &self.map[id]
    }
}

impl Players {
    pub fn new() -> Self {
        Players { map: Default::default(), touched: Default::default(), dim: Dim::Overworld, area: 0, sleep: Dim::every().map(|_| Default::default()).collect(), tape: None, names: Default::default(), #[cfg(test)] elsewhere: None }
    }

    // ----- recordings -----

    /// An event goes to those of the active level whom it concerns. Whoever sends one event to
    /// many players says so here.
    #[inline]
    pub fn overhear(&self, ev: &Arc<Event>) {
        if let Some(t) = &self.tape {
            t.take(To::Level(self.dim), ev);
        }
    }
    /// An event goes to everyone online.
    #[inline]
    pub fn overhear_all(&self, ev: &Arc<Event>) {
        if let Some(t) = &self.tape {
            t.take(To::All, ev);
        }
    }

    // ----- any player, whatever their dimension -----

    #[inline]
    #[track_caller]
    pub fn get(&self, id: &i32) -> Option<&Player> {
        #[cfg(test)]
        if !self.map.contains_key(id) && self.elsewhere.as_ref().is_some_and(|e| e.iter().any(|p| p.id == *id)) {
            missed(&format!("player {id} is in another level"));
        }
        self.map.get(id)
    }
    /// The same, but if they are in another level it may be that they are not found (apart.rs).
    #[inline]
    pub fn get_near(&self, id: &i32) -> Option<&Player> {
        self.map.get(id)
    }
    /// A player of the active level (and of the area of it that is active).
    #[inline]
    pub fn get_here(&self, id: &i32) -> Option<&Player> {
        self.map.get(id).filter(|p| p.snap.dim == self.dim && (p.area == self.area || self.area == EVERY))
    }
    #[inline]
    pub fn get_mut(&mut self, id: &i32) -> Option<&mut Player> {
        self.touched.one(*id);
        // (Only tests give somebody another name.)
        #[cfg(test)]
        self.names.take();
        self.map.get_mut(id)
    }
    /// The same, for what concerns nobody else: their age, how long they are protected, whom they have been
    /// shown. The log does not tell of it, so nobody looks at them anew for it: neither the picture mobs
    /// think with (`picture.rs`) nor what is kept of selectors (`roster.rs`) may read what is changed here.
    #[inline]
    pub fn get_mut_aside(&mut self, id: &i32) -> Option<&mut Player> {
        self.map.get_mut(id)
    }
    #[inline]
    #[track_caller]
    pub fn contains_key(&self, id: &i32) -> bool {
        self.get(id).is_some()
    }
    pub fn insert(&mut self, id: i32, mut p: Player) -> Option<Player> {
        p.tape.clone_from(&self.tape);
        self.touched.one(id);
        self.names.take();
        self.map.insert(id, p)
    }
    pub fn remove(&mut self, id: &i32) -> Option<Player> {
        self.touched.one(*id);
        self.names.take();
        self.map.remove(id)
    }
    /// Everyone online that this simulation has: only the players of its own level while levels
    /// tick side by side (apart.rs).
    pub fn within_reach(&self) -> Values<'_, i32, Player> {
        self.map.values()
    }
    /// The players of a level, or of one of its areas, leave this simulation.
    pub fn drain_level(&mut self, d: Dim, area: u16, to: &mut Vec<Player>) {
        self.touched.all();
        self.names.take();
        to.extend(self.map.extract_if(|_, p| p.snap.dim == d && p.area == area).map(|(_, p)| p));
    }
    /// The players of a level, in whichever area, to say which one they are in.
    pub fn level_mut(&mut self, d: Dim) -> impl Iterator<Item = &mut Player> {
        self.touched.all();
        self.map.values_mut().filter(move |p| p.snap.dim == d)
    }
    /// Tests: nobody may look for the players of other levels where they are not.
    #[inline]
    #[track_caller]
    fn complete(&self) {
        #[cfg(test)]
        if self.elsewhere.is_some() {
            missed("everybody online is asked for in a simulation that has one level");
        }
    }
    /// Everyone online, in every dimension.
    #[track_caller]
    pub fn all(&self) -> Values<'_, i32, Player> {
        self.complete();
        self.map.values()
    }
    fn names(&self) -> &Names {
        self.names.get_or_init(|| {
            let mut names = Names::default();
            self.map.iter().for_each(|(&id, p)| names.add(&p.snap.name, id));
            names
        })
    }
    /// Whether anybody online has a name that begins with a sign.
    pub fn any_sign(&self) -> bool {
        self.names().signs
    }
    /// Who is online by this name, in capitals or small letters (`PlayerList.getPlayerByName`): of
    /// several the first in the list of players. Data packs ask this for every score of a made-up
    /// name, so it does not look at everybody.
    #[track_caller]
    pub fn named(&self, name: &str) -> Option<&Player> {
        self.complete();
        let names = self.names();
        let is = |p: &&Player| p.snap.name.eq_ignore_ascii_case(name);
        let found = names.get(name).iter().filter_map(|id| self.map.get(id)).filter(is).min_by_key(|p| p.online_place());
        #[cfg(test)]
        assert_eq!(found.map(|p| p.snap.id), self.map.values().filter(is).min_by_key(|p| p.online_place()).map(|p| p.snap.id), "the index of names is old");
        found
    }
    pub fn all_mut(&mut self) -> ValuesMut<'_, i32, Player> {
        self.touched.all();
        self.map.values_mut()
    }
    pub fn all_ids(&self) -> Keys<'_, i32, Player> {
        self.map.keys()
    }
    /// Everybody in the order of the list of players: as they joined, but who died and came
    /// back since stands at the end.
    #[track_caller]
    pub fn online(&self) -> Vec<&Player> {
        self.complete();
        let mut all: Vec<&Player> = self.map.values().collect();
        all.sort_unstable_by_key(|p| p.online_place());
        all
    }
    /// Have player `id`'s connection (None: everyone's) send what it was told so far.
    pub fn ring(&self, id: Option<i32>) {
        match id {
            Some(id) => {
                if let Some(p) = self.map.get(&id) {
                    p.tx.ring();
                }
            }
            None => self.map.values().for_each(|p| p.tx.ring()),
        }
    }
    /// How many are online, in every dimension.
    #[track_caller]
    pub fn total(&self) -> usize {
        self.complete();
        self.map.len()
    }
    /// Nobody online at all.
    #[track_caller]
    pub fn nobody(&self) -> bool {
        self.complete();
        self.map.is_empty()
    }
    /// Whether anyone is in a dimension.
    #[track_caller]
    pub fn any_in(&self, d: Dim) -> bool {
        self.complete();
        self.map.values().any(|p| p.snap.dim == d)
    }

    // ----- the active level's players -----

    pub fn values(&self) -> Here<'_> {
        Here { it: self.map.iter(), dim: self.dim, area: self.area }
    }
    pub fn values_mut(&mut self) -> HereMut<'_> {
        self.touched.all();
        HereMut { it: self.map.values_mut(), dim: self.dim, area: self.area }
    }
    /// The same, for what the log does not tell of (see `get_mut_aside`).
    pub fn values_mut_aside(&mut self) -> HereMut<'_> {
        HereMut { it: self.map.values_mut(), dim: self.dim, area: self.area }
    }
    pub fn keys(&self) -> HereKeys<'_> {
        HereKeys(self.iter())
    }
    pub fn iter(&self) -> HereIter<'_> {
        HereIter { it: self.map.iter(), dim: self.dim, area: self.area }
    }
    pub fn len(&self) -> usize {
        self.values().count()
    }
    pub fn is_empty(&self) -> bool {
        self.values().next().is_none()
    }
}

/// Somebody looked for players where they cannot be found. (With `MISSES` set it is only said: to
/// see all places where it happens in one run.)
#[cfg(test)]
#[track_caller]
fn missed(what: &str) {
    static SAID: parking_lot::Mutex<std::collections::BTreeSet<String>> = parking_lot::Mutex::new(std::collections::BTreeSet::new());
    assert!(std::env::var_os("MISSES").is_some(), "{what}");
    let at = std::panic::Location::caller().to_string();
    if SAID.lock().insert(at.clone()) {
        eprintln!("MISS {at}: {what}");
    }
}

/// The active level's players.
#[derive(Clone)]
pub(super) struct Here<'a> {
    it: Iter<'a, i32, Player>,
    dim: Dim,
    area: u16,
}

impl<'a> Iterator for Here<'a> {
    type Item = &'a Player;
    fn next(&mut self) -> Option<&'a Player> {
        self.it.by_ref().map(|(_, p)| p).find(|p| p.snap.dim == self.dim && (p.area == self.area || self.area == EVERY))
    }
}

/// The active level's players, with their ids.
#[derive(Clone)]
pub(super) struct HereIter<'a> {
    it: Iter<'a, i32, Player>,
    dim: Dim,
    area: u16,
}

impl<'a> Iterator for HereIter<'a> {
    type Item = (&'a i32, &'a Player);
    fn next(&mut self) -> Option<(&'a i32, &'a Player)> {
        let (d, a) = (self.dim, self.area);
        self.it.by_ref().find(|(_, p)| p.snap.dim == d && (p.area == a || a == EVERY))
    }
}

/// The active level's player ids.
#[derive(Clone)]
pub(super) struct HereKeys<'a>(HereIter<'a>);

impl<'a> Iterator for HereKeys<'a> {
    type Item = &'a i32;
    fn next(&mut self) -> Option<&'a i32> {
        self.0.next().map(|(id, _)| id)
    }
}

pub(super) struct HereMut<'a> {
    it: ValuesMut<'a, i32, Player>,
    dim: Dim,
    area: u16,
}

impl<'a> Iterator for HereMut<'a> {
    type Item = &'a mut Player;
    fn next(&mut self) -> Option<&'a mut Player> {
        let (d, a) = (self.dim, self.area);
        self.it.by_ref().find(|p| p.snap.dim == d && (p.area == a || a == EVERY))
    }
}

impl<'a> IntoIterator for &'a Players {
    type Item = (&'a i32, &'a Player);
    type IntoIter = HereIter<'a>;
    fn into_iter(self) -> HereIter<'a> {
        self.iter()
    }
}

/// A level that is not the active one: the `Sim` fields it swaps with.
pub(super) struct Level {
    pub(super) world: Arc<World>,
    pub(super) entities: super::moblist::LightList,
    pub(super) containers: super::Containers,
    pub(super) openers: HashMap<[i32; 3], u16>,
    pub(super) tickers: super::tickers::Tickers,
    pub(super) ticking: rustc_hash::FxHashSet<[i32; 3]>,
    pub(super) tickers_seen: u32,
    pub(super) item_index: (u64, HashMap<[i32; 3], Vec<i32>>),
    pub(super) eng: update::Engine,
    pub(super) mobs: mobs::Mobs,
    pub(super) any_moved: bool,
    pub(super) bx: interact::State,
    pub(super) fight: Option<Box<super::dragon_fight::Fight>>,
    /// Where its dice (`fastrand`) stand: what happens in one level does not change what is
    /// thrown in another.
    pub(super) dice: u64,
}

impl Level {
    /// `dice`: where its dice begin.
    pub(super) fn new(world: Arc<World>, dice: u64) -> Level {
        let (mobs, mut entities) = (mobs::Mobs::default(), super::moblist::LightList::default());
        entities.sections.clock = mobs.list.sections.clock.clone();
        Level {
            world,
            entities,
            containers: Default::default(),
            openers: HashMap::new(),
            tickers: Default::default(),
            ticking: Default::default(),
            tickers_seen: u32::MAX,
            item_index: (u64::MAX, HashMap::new()),
            eng: update::Engine { rand_value: fastrand::i32(..), ..Default::default() },
            mobs,
            any_moved: false,
            bx: Default::default(),
            fight: None,
            dice,
        }
    }

    /// What stands in for a level for a while. (Nobody's dice are thrown for it.)
    pub(super) fn blank(world: Arc<World>) -> Level {
        let dice = fastrand::get_seed();
        let l = Level::new(world, 0);
        fastrand::seed(dice);
        l
    }
}

impl Sim {
    /// Swap a stored level with the active one.
    pub(super) fn swap_level(&mut self, l: &mut Level) {
        use std::mem::swap;
        self.near.forget();
        swap(&mut self.world, &mut l.world);
        swap(&mut self.entities, &mut l.entities);
        swap(&mut self.containers, &mut l.containers);
        swap(&mut self.openers, &mut l.openers);
        swap(&mut self.tickers, &mut l.tickers);
        swap(&mut self.ticking, &mut l.ticking);
        swap(&mut self.tickers_seen, &mut l.tickers_seen);
        swap(&mut self.item_index, &mut l.item_index);
        swap(&mut self.eng, &mut l.eng);
        swap(&mut self.mobs, &mut l.mobs);
        swap(&mut self.any_moved, &mut l.any_moved);
        swap(&mut self.bx, &mut l.bx);
        swap(&mut self.fight, &mut l.fight);
        let dice = fastrand::get_seed();
        fastrand::seed(std::mem::replace(&mut l.dice, dice));
    }

    /// The active level.
    #[inline]
    pub(super) fn dim(&self) -> Dim {
        self.players.dim
    }

    /// Whether the active level has blocks at height `y` (`Level.isInsideBuildHeight`).
    #[inline]
    pub(super) fn in_height(&self, y: i32) -> bool {
        self.dim().contains_y(y)
    }

    /// The points of interest of a level, if it is open (`ServerLevel.getPoiManager` of
    /// `server.getLevel(dimension)`).
    pub(super) fn poi_of(&mut self, d: Dim) -> Option<&mut crate::game::mob::poi::Poi> {
        if self.apart.is_some() && d != self.dim() {
            self.reach(Some(d));
        }
        if d == self.dim() { Some(&mut *self.mobs.poi) } else { self.levels[d.index()].as_mut().map(|l| &mut *l.mobs.poi) }
    }

    /// Make `d` the active level, all of it, opening its world the first time.
    #[track_caller]
    pub(super) fn enter(&mut self, d: Dim) {
        let from = self.dim();
        if self.looks_over()
            && let Some(a) = self.areas.get(d.index()).and_then(|a| a.as_ref()?.here)
        {
            return self.enter_area(d, a);
        }
        if from == d {
            if self.apart.is_none() && self.scattered(d) && !self.stays_in(d) {
                self.be_whole(d);
            }
            return;
        }
        if self.apart.is_some() {
            self.reach(Some(d));
        }
        // (A plugin can have removed the world the caller came from.)
        let d = if d.there() { d } else { Dim::Overworld };
        if from == d {
            return;
        }
        // (Whoever ticks an area comes back to that, and to nothing else.)
        let area = self.apart.as_ref().is_some_and(|a| a.has_area_of(d));
        if !area && self.scattered(d) {
            self.be_whole(d);
        }
        debug_assert!(!area || self.scattered(d), "the areas of {d:?} are gone");
        self.switch(d);
    }

    /// Another level becomes the active one as it is, whole or with the area of it that is here.
    pub(super) fn switch(&mut self, d: Dim) {
        let from = self.dim();
        if from == d {
            return;
        }
        let mut l = match self.levels[d.index()].take() {
            Some(l) => l,
            None => Box::new(Level::new(self.worlds.get(d), fastrand::u64(..))),
        };
        self.swap_level(&mut l);
        self.levels[from.index()] = Some(l);
        self.players.dim = d;
        self.rules_here();
        self.players.area = self.area_here(d);
        self.forced.active = d.index();
    }

    /// Make the level of player `id` the active one (nothing happens for unknown ids). If it is in
    /// areas right now, only theirs.
    #[track_caller]
    pub(super) fn enter_player(&mut self, id: i32) {
        if self.apart.is_none()
            && let Some((d, area)) = self.home_of(id)
        {
            return self.enter_area(d, area);
        }
        if let Some(d) = self.players.get(&id).map(|p| p.snap.dim) {
            self.enter(d);
        }
    }

    /// Whether a level ticks: the overworld always (vanilla keeps it ticking), the others
    /// while someone is in them or tickets (`/forceload`, portals, ender pearls) keep some
    /// of their chunks going.
    pub(super) fn level_ticks(&self, d: Dim) -> bool {
        // (A plugin's new world is waited for only when somebody is in it.)
        d == Dim::Overworld || self.players.any_in(d) || (self.any_forced(d) && !self.worlds.opening(d))
    }

    /// Whether a level that doesn't tick still has entities or working blocks in memory.
    pub(super) fn level_unsettled(&self, d: Dim) -> bool {
        // (One in areas has ticked just now.)
        self.levels[d.index()].as_ref().is_some_and(|l| !(l.mobs.is_settled() && l.entities.is_empty() && l.tickers.is_empty()))
    }

    /// The last player has left the active level and nothing keeps its chunks going: its entities
    /// and working blocks go back into their chunks, as they do in a chunk everyone leaves.
    pub(super) fn settle_level(&mut self) {
        self.put_mobs_away();
        self.refresh_tickers();
    }

    /// Every level that is open (active or stored).
    pub(super) fn open_levels(&self) -> Vec<Dim> {
        Dim::every().filter(|&d| (d == self.dim() || self.levels[d.index()].is_some()) && d.there()).collect()
    }

    /// Whether a level that is not the active one is known to have neither players nor entities.
    pub(super) fn nobody_in(&self, d: Dim) -> bool {
        let empty = |l: &Level| l.mobs.list.is_empty() && l.entities.is_empty();
        d != self.dim() && self.levels[d.index()].as_ref().is_some_and(|l| empty(l)) && !self.players.all().any(|p| p.snap.dim == d)
    }

    /// The levels where players see the bar of a dragon fight.
    pub(super) fn levels_with_fighters(&self) -> Vec<Dim> {
        let fought = |f: &Option<Box<super::dragon_fight::Fight>>| f.as_ref().is_some_and(|f| !f.bar_players.is_empty());
        let stored = self.others_stored().filter(|(_, l)| fought(&l.fight)).map(|(d, _)| d.index());
        let here = fought(&self.fight).then(|| self.dim().index());
        let on: Vec<usize> = stored.chain(here).collect();
        if on.is_empty() { Vec::new() } else { Dim::all().filter(|d| on.contains(&d.index())).collect() }
    }

    /// The level entity `id` is in: a player's dimension, or the open level holding this
    /// non-player entity (`None`: no such entity anywhere).
    pub(super) fn ent_level(&self, id: i32) -> Option<Dim> {
        if let Some(p) = self.players.get(&id) {
            return Some(p.snap.dim);
        }
        if self.entities.contains_key(&id) || self.mobs.list.contains_key(&id) {
            return Some(self.dim());
        }
        let there = self.others_stored().find(|(_, l)| l.entities.contains_key(&id) || l.mobs.list.contains_key(&id)).map(|(d, _)| d);
        there.or_else(|| self.light_went_from(id))
    }

    /// A mob in whatever level it is, the active one first.
    pub(super) fn mob_anywhere(&self, id: i32) -> Option<&super::mob::Mob> {
        let away = || self.others_stored().find_map(|(_, l)| l.mobs.list.get(&id));
        self.mobs.list.get(&id).or_else(away).map(|m| &**m)
    }

    /// The same for an item, an orb, a falling block or lit TNT.
    pub(super) fn light_anywhere(&self, id: i32) -> Option<&super::Entity> {
        self.light_ent(id).or_else(|| self.others_stored().find_map(|(_, l)| l.entities.get(&id)))
    }

    /// Run `f` with entity `id`'s level active, then go back to the level that was active
    /// (vanilla commands act on each entity in its own level). Unknown ids run here.
    #[track_caller]
    pub(super) fn in_ent_level<R>(&mut self, id: i32, f: impl FnOnce(&mut Sim) -> R) -> R {
        let back = self.place();
        if self.players.get_near(&id).is_some() {
            self.enter_player(id);
        } else if !self.mobs.list.contains_key(&id)
            && !self.entities.contains_key(&id)
            && let Some(d) = self.ent_level(id)
        {
            self.enter(d);
        }
        let r = f(self);
        self.go_back(back);
        r
    }

    /// Write what commands leave behind, and the chunks that tickets keep.
    pub(super) fn save_cmd(&mut self) {
        self.cmd.save();
        self.forced.save();
        self.perms_kept();
    }

    /// Run `f` in every open level, then go back to the level that was active.
    #[track_caller]
    pub(super) fn each_level(&mut self, mut f: impl FnMut(&mut Sim)) {
        let back = self.place();
        for d in self.open_levels() {
            self.enter(d);
            f(self);
        }
        self.go_back(back);
    }

    /// Send an event to everyone online, in every dimension.
    pub(super) fn broadcast_all(&self, ev: Event) {
        let ev = Arc::new(ev);
        let about = plugin_players::shows(&ev);
        self.players.overhear_all(&ev);
        for p in self.players.within_reach().filter(|p| about.is_none_or(|id| !p.cannot_see.contains(&id))) {
            let _ = p.tx.send(ev.clone());
        }
        self.tell_machines(&ev);
        self.tell_others_later(&ev);
    }

    /// Move a player to `pos` in another dimension (vanilla `ServerPlayer.teleport` to
    /// another level): screens close, mining and eating stop, the old level's mobs forget
    /// the player, and the client loads the new dimension. `respawn`: the player died and
    /// comes back to life there (the caller has reset their health and the like).
    pub(super) fn change_dimension(&mut self, id: i32, to: Dim, pos: Pos, respawn: bool) {
        self.change_dimension_by(id, to, pos, (pos, 0), if respawn { Crossing::Rebirth } else { Crossing::Journey });
    }

    /// `change_dimension` with what the client is told: a position of which the parts in the
    /// bits (`Relative`) add to its own, so that it keeps its speed and angle.
    pub(super) fn change_dimension_by(&mut self, id: i32, to: Dim, pos: Pos, told: (Pos, u16), why: Crossing) {
        self.enter_player(id);
        let Some(from) = self.players.get(&id).map(|p| p.snap.dim) else { return };
        if from == to {
            return;
        }
        self.waypoints_told();
        // Leave the old level (and whatever the player rode there).
        self.remove_vehicle(id);
        self.close_screen(id, true);
        self.cease_using(id);
        self.mobs.seen.remove(&id);
        self.mobs.grips.remove(&id);
        self.mobs.shades.forget(id);
        if self.mobs.solids.feet.remove(&id).is_some_and(|f| f.stands_still()) {
            self.broadcast(Event::StandsAboard { id, on: false });
        }
        // (What was over their head stays behind; there is another where they come to.)
        if let Some(p) = self.players.get_mut(&id) {
            p.lid = None;
        }
        self.mobs.seen_entities.remove(&id);
        self.debug.forget(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dig.take().is_some() | p.late_dig.take().is_some() {
            self.broadcast(Event::BreakProgress { by: id, x: 0, y: 0, z: 0, stage: -1, ticks: 0 });
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let was = p.feet();
        self.arrivals = self.arrivals.wrapping_add(1);
        p.place.level = Some((self.next_id.wrapping_sub(1), self.arrivals));
        p.snap.dim = to;
        // (It is whole when somebody comes: `enter`.)
        p.area = 0;
        p.snap.pos = pos;
        p.moved = false;
        if why == Crossing::Rebirth {
            p.end_fall();
        }
        p.new_body();
        // Portal cooldowns hold until the client has arrived (vanilla `isChangingDimension`).
        p.portal.changing = true;
        p.sees.clear();
        log::info!("{} went to {} at {:.1} {:.1} {:.1}", p.snap.name, to.key(), pos.x, pos.y, pos.z);
        self.take_body(id);
        // Arrive in the new one.
        self.enter(to);
        self.mobs.look_now = true;
        let sky = self.under_new_sky(id);
        let Some(p) = self.players.get(&id) else { return };
        let (time, weather) = (Self::time_for(p, self.time_told_in(to)), self.weather_for(p));
        let border = self.border_event(id, to);
        self.tell_rules_there(id, from, to);
        let Some(p) = self.players.get_mut(&id) else { return };
        let change = DimChange { dim: to, world: self.world.clone(), pos, told, gamemode: p.gamemode, own: p.spawn_info(), why, time, weather };
        p.send(Event::ChangeDimension(Box::new(change)));
        if let Some(sky) = sky {
            p.send(Event::Weather(sky));
        }
        if why != Crossing::Journey {
            // The new body's data for the player itself, as vanilla's new player sends it.
            p.send(Event::Look { id, look: p.snap.look.clone() });
        }
        // `PlayerList.sendLevelInfo`: every level has a border of its own.
        p.send(border);
        if let Some(p) = self.players.get(&id) {
            self.mirages_there(p, to);
        }
        self.plugins.skins.has_new_body(id);
        // The client starts the new dimension with nothing (Java's keeps the attributes of a player on a journey).
        let kept = self.players.get_mut(&id).filter(|p| why == Crossing::Journey && p.snap.edition == Edition::Java).map(|p| std::mem::take(&mut p.attrs_sent));
        self.tell_all_about_them(id);
        if let Some((p, kept)) = self.players.get_mut(&id).zip(kept) {
            p.attrs_sent = kept;
        }
        self.tick_rate_sync(id);
        self.track_players();
        self.send_post_effects(id);
        if why != Crossing::Rebirth {
            self.adv_changed_dimension(id, from, to, was);
        }
        self.flush();
        self.plugin_change_dimension(id, from);
    }

    /// Everything about a player goes out to them again, since their client has a new body for them
    /// (vanilla resends abilities, experience, health and effects).
    pub(super) fn tell_all_about_them(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.inv.all_dirty();
        p.health_dirty = true;
        p.xp_dirty = true;
        p.attrs_sent.clear();
        p.attrs_changed = true;
        // (Full breath is what a client begins with.)
        if p.env.air != crate::game::player::MAX_AIR {
            p.env.air_sent = -1;
        }
        p.send(Event::SelectSlot(p.inv.selected as u8));
        for e in &p.effects {
            p.send(Event::EffectSet { effect: e.id, amplifier: e.amplifier, duration: e.duration, flags: e.java_flags(false), new: true });
        }
    }
}
