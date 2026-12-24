//! Which blocks each plugin follows (`follow-blocks`), and where they are in the land that is in
//! play. The game says what is at a place now, and what there is to tell comes out of the
//! difference: so it does not matter what did it, and nothing is told twice.

use super::BlockNews;
use crate::world::dim::Dim;
use crate::world::follow::States;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

/// So many blocks one plugin can follow at a time, in the land that is in play.
pub const MOST: usize = if cfg!(test) { 2_000 } else { 100_000 };

type Place = [i32; 3];
type ChunkAt = (Dim, i32, i32);

/// Something a plugin is told of a block it follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    pub dim: Dim,
    pub pos: Place,
    /// The block, or what it was when it is gone.
    pub state: u16,
    pub news: BlockNews,
}

struct Follower {
    wants: States,
    /// What it was told of so far: less than it wants right after it asked for more.
    told: States,
    /// It hears of blocks that turn into another state of theirs.
    turns: bool,
    /// How many of those it wants are known.
    many: usize,
    news: Vec<Told>,
}

#[derive(Default)]
pub struct Follows {
    by: BTreeMap<String, Follower>,
    /// Where followed blocks are.
    known: BTreeMap<ChunkAt, BTreeMap<Place, u16>>,
    /// Somebody follows others than before: all chunks are to be looked at.
    pub anew: bool,
}

impl Follows {
    /// What a plugin follows from now on, instead of what it followed before.
    pub fn follow(&mut self, plugin: &str, wants: States, turns: bool) {
        self.anew = true;
        if wants.is_empty() {
            self.by.remove(plugin);
            return;
        }
        let f =
            self.by.entry(plugin.into()).or_insert_with(|| Follower { wants: States::default(), told: States::default(), turns, many: 0, news: Vec::new() });
        // (What it gives up is forgotten, and told as new if it asks for it again.)
        f.told = f.told.without(&f.told.without(&wants));
        f.news.retain(|n| wants.has(n.state));
        (f.wants, f.turns) = (wants, turns);
    }

    /// All plugins begin anew.
    pub fn clear(&mut self) {
        *self = Follows { anew: !self.by.is_empty(), ..Follows::default() };
    }

    pub fn any(&self) -> bool {
        !self.by.is_empty()
    }

    /// Whatever some plugin follows. Known places of other blocks are forgotten.
    pub fn all(&mut self) -> States {
        let all = self.all_states();
        for places in self.known.values_mut() {
            places.retain(|_, s| all.has(*s));
        }
        self.known.retain(|_, places| !places.is_empty());
        for f in self.by.values_mut() {
            f.many = self.known.values().flat_map(|p| p.values()).filter(|&&s| f.wants.has(s)).count();
        }
        all
    }

    /// Whatever some plugin follows, as `all` said last.
    pub fn all_states(&self) -> States {
        let mut all = States::default();
        self.by.values().for_each(|f| all.add_all(&f.wants));
        all
    }

    /// What is in a chunk that is in play: all followed blocks of it.
    pub fn chunk(&mut self, at: ChunkAt, found: Vec<(Place, u16)>) {
        let now: BTreeMap<Place, u16> = found.into_iter().collect();
        let gone: Vec<Place> = self.known.get(&at).map_or(Vec::new(), |k| k.keys().filter(|p| !now.contains_key(*p)).copied().collect());
        gone.into_iter().for_each(|p| self.place(at.0, p, None));
        now.into_iter().for_each(|(p, state)| self.place(at.0, p, Some(state)));
    }

    /// What is at a place in a chunk that is in play: `None` for a block nobody follows.
    pub fn place(&mut self, dim: Dim, pos: Place, now: Option<u16>) {
        let at = (dim, pos[0] >> 4, pos[2] >> 4);
        let was = match now {
            Some(state) => self.known.entry(at).or_default().insert(pos, state),
            None => {
                let places = self.known.get_mut(&at);
                let was = places.and_then(|p| p.remove(&pos));
                if self.known.get(&at).is_some_and(|p| p.is_empty()) {
                    self.known.remove(&at);
                }
                was
            }
        };
        if was != now {
            self.tell(dim, pos, was, now, BlockNews::Gone);
        }
    }

    /// A chunk left play.
    pub fn away(&mut self, at: ChunkAt) {
        for (pos, state) in self.known.remove(&at).unwrap_or_default() {
            self.tell(at.0, pos, Some(state), None, BlockNews::Away);
        }
    }

    /// The chunks with followed blocks in dimensions other than these.
    pub fn elsewhere(&self, open: &[Dim]) -> Vec<ChunkAt> {
        let mut found = Vec::new();
        let mut next = self.known.keys().next();
        while let Some(&(dim, ..)) = next {
            if !open.contains(&dim) {
                found.extend(self.known.range((dim, i32::MIN, i32::MIN)..=(dim, i32::MAX, i32::MAX)).map(|(at, _)| *at));
            }
            next = self.known.range((Excluded((dim, i32::MAX, i32::MAX)), Unbounded)).next().map(|(at, _)| at);
        }
        found
    }

    fn tell(&mut self, dim: Dim, pos: Place, was: Option<u16>, now: Option<u16>, left: BlockNews) {
        let r = crate::data::blocks::registry();
        for f in self.by.values_mut() {
            let wanted = |s: Option<u16>| s.is_some_and(|s| f.wants.has(s)) as usize;
            f.many = (f.many + wanted(now)).saturating_sub(wanted(was));
            let of = |s: Option<u16>| s.filter(|&s| f.told.has(s));
            let mut say = |state, news| f.news.push(Told { dim, pos, state, news });
            match (of(was), of(now)) {
                (Some(a), Some(b)) if std::ptr::eq(r.block_of(a), r.block_of(b)) => {
                    if f.turns {
                        say(b, BlockNews::Turned);
                    }
                }
                (a, b) => {
                    if let Some(a) = a {
                        say(a, left);
                    }
                    if let Some(b) = b {
                        say(b, BlockNews::Here);
                    }
                }
            }
        }
    }

    /// A plugin that follows more blocks than it may, with how many it has.
    pub fn too_many(&self) -> Option<(String, usize)> {
        self.by.iter().find(|(_, f)| f.many > MOST).map(|(id, f)| (id.clone(), f.many))
    }

    /// The kind of block of which there is the most among those a plugin follows.
    pub fn most(&self, plugin: &str) -> Option<&'static str> {
        let wants = &self.by.get(plugin)?.wants;
        let mut many: BTreeMap<&'static str, usize> = BTreeMap::new();
        for &s in self.known.values().flat_map(|p| p.values()).filter(|&&s| wants.has(s)) {
            *many.entry(crate::data::blocks::registry().block_of(s).name).or_default() += 1;
        }
        many.into_iter().max_by_key(|m| m.1).map(|m| m.0)
    }

    /// What there is to tell, plugin by plugin.
    pub fn news(&mut self) -> Vec<(String, Vec<Told>)> {
        for f in self.by.values_mut() {
            let fresh = f.wants.without(&f.told);
            if fresh.is_empty() {
                continue;
            }
            for (&(dim, ..), places) in &self.known {
                let here = places.iter().filter(|(_, s)| fresh.has(**s));
                f.news.extend(here.map(|(&pos, &state)| Told { dim, pos, state, news: BlockNews::Here }));
            }
            f.told = f.wants.clone();
        }
        let list = self.by.iter_mut().filter(|(_, f)| !f.news.is_empty());
        list.map(|(id, f)| (id.clone(), std::mem::take(&mut f.news))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use BlockNews::*;

    fn of(names: &[&str]) -> States {
        let mut states = States::default();
        for n in names {
            let b = registry().block(n).unwrap();
            (b.base..b.base + b.state_count()).for_each(|s| states.add(s));
        }
        states
    }

    #[allow(clippy::type_complexity)]
    fn told(f: &mut Follows) -> Vec<(String, Vec<(Place, u16, BlockNews)>)> {
        f.news().into_iter().map(|(id, n)| (id, n.into_iter().map(|t| (t.pos, t.state, t.news)).collect())).collect()
    }

    #[test]
    fn each_plugin_hears_of_its_own_blocks() {
        let r = registry();
        let (lamp, bell) = (r.block("redstone_lamp").unwrap().base, r.block("bell").unwrap().base);
        let d = Dim::Overworld;
        let mut f = Follows::default();
        f.follow("a", of(&["redstone_lamp", "bell"]), true);
        f.follow("b", of(&["redstone_lamp"]), false);
        assert!(f.anew && f.all().has(bell));
        let [p, q] = [[1, 5, 2], [3, 5, 2]];
        f.chunk((d, 0, 0), vec![(p, lamp), (q, bell)]);
        assert_eq!(told(&mut f), [("a".into(), vec![(p, lamp, Here), (q, bell, Here)]), ("b".into(), vec![(p, lamp, Here)])]);
        // The same again is no news.
        f.chunk((d, 0, 0), vec![(p, lamp), (q, bell)]);
        f.place(d, p, Some(lamp));
        assert!(f.news().is_empty());
        // It is lit: only one of them asked for that.
        f.place(d, p, Some(lamp + 1));
        assert_eq!(told(&mut f), [("a".into(), vec![(p, lamp + 1, Turned)])]);
        // A bell in its place, and nothing in the bell's.
        f.place(d, p, Some(bell));
        f.place(d, q, None);
        assert_eq!(told(&mut f), [("a".into(), vec![(p, lamp + 1, Gone), (p, bell, Here), (q, bell, Gone)]), ("b".into(), vec![(p, lamp + 1, Gone)])]);
        f.away((d, 0, 0));
        assert_eq!(told(&mut f), [("a".into(), vec![(p, bell, Away)])]);
        assert!(f.elsewhere(&[]).is_empty());
        for dim in [Dim::Overworld, Dim::Nether, Dim::End] {
            f.place(dim, p, Some(bell));
            f.place(dim, [-99, 5, 0], Some(bell));
        }
        assert_eq!(f.elsewhere(&[Dim::Overworld, Dim::End]), [(Dim::Nether, -7, 0), (Dim::Nether, 0, 0)]);
        assert_eq!((f.elsewhere(&[]).len(), f.elsewhere(&[Dim::Overworld, Dim::Nether, Dim::End]).len()), (6, 0));
    }

    #[test]
    fn who_asks_for_more_hears_of_what_is_there() {
        let r = registry();
        let (lamp, bell) = (r.block("redstone_lamp").unwrap().base, r.block("bell").unwrap().base);
        let d = Dim::Nether;
        let mut f = Follows::default();
        f.follow("a", of(&["redstone_lamp"]), true);
        let p = [[1, 5, 2], [40, 5, 2]];
        f.place(d, p[0], Some(lamp));
        assert_eq!(told(&mut f).len(), 1);
        f.follow("b", of(&["redstone_lamp", "bell"]), true);
        f.all();
        f.place(d, p[1], Some(bell));
        assert_eq!(told(&mut f), [("b".into(), vec![(p[0], lamp, Here), (p[1], bell, Here)])]);
        // One kind less, then again.
        f.follow("b", of(&["bell"]), true);
        f.all();
        f.place(d, p[0], None);
        assert_eq!(told(&mut f), [("a".into(), vec![(p[0], lamp, Gone)])]);
        f.follow("b", of(&["bell", "redstone_lamp"]), true);
        f.follow("a", States::default(), true);
        assert!(f.any() && !f.all().is_empty());
        f.place(d, p[0], Some(lamp));
        assert_eq!(told(&mut f), [("b".into(), vec![(p[0], lamp, Here)])]);
        assert_eq!((f.too_many(), f.most("b")), (None, Some("redstone_lamp")));
        f.clear();
        assert!(f.anew && !f.any() && f.all().is_empty());
    }
}
