//! Which chunks players are being sent, so that the generator can stop working on the
//! others (`pipeline::Pipeline::tidy`).
//!
//! Each connection holds a `Viewer` and names its view before it asks for the chunks in it.
//! Chunks asked for with `java_chunk_ready` / `bedrock_chunk_ready` are only made while they
//! are inside such a view: once every player has moved on, the request is dropped, and a
//! player who comes back asks again.

use super::{ChunkPos, World};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Chunks in the order they are sent, nearest first and each once. (`World::chunks_ready` tells
/// of a chunk when it is made and again when its packet is: both are often heard together.)
pub fn nearest_first(list: &mut Vec<ChunkPos>, center: ChunkPos) {
    list.sort_unstable_by_key(|p| ((p.x - center.x).pow(2) + (p.z - center.z).pow(2), p.x, p.z));
    list.dedup();
}

/// What one player is being sent: the chunks around `center`.
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct View {
    pub center: ChunkPos,
    pub radius: i32,
    /// Java's shape (vanilla's `ChunkTrackingView`), else a square.
    pub java: bool,
    /// How far the player sees, chunks as seen from afar included (`world::far`).
    pub far: i32,
    /// When a player in a hurry came into the chunk they are in (`Viewer::hurries`).
    #[serde(with = "ago")]
    pub hurried: Option<Instant>,
    /// How many chunks the player went lately, and which way (up to `LATELY`).
    pub way: [i32; 2],
}

/// So many chunks tell where somebody goes who does not go straight along them.
const LATELY: i32 = 16;

impl View {
    /// What a Java player with this view distance has: one chunk further than it, as the client
    /// only draws a chunk that has its neighbours, with the corners rounded off.
    pub fn java(center: ChunkPos, radius: i32) -> View {
        View { center, radius, java: true, far: radius, hurried: None, way: [0; 2] }
    }

    /// The same view for a player who sees `far` chunks, those past `radius` from afar.
    pub fn seeing(self, far: i32) -> View {
        View { far: far.max(self.radius), ..self }
    }

    /// Whether the player crosses the land faster than it may be made.
    pub fn hurries(&self) -> bool {
        self.hurried.is_some_and(|t| t.elapsed() < HURRY)
    }

    /// Whether the player will come near `p` if they go on as they went: it, or a chunk beside it, will
    /// be shown as it really is.
    pub fn makes_for(&self, p: ChunkPos) -> bool {
        let [wx, wz] = self.way.map(i64::from);
        let (dx, dz) = ((p.x - self.center.x) as i64, (p.z - self.center.z) as i64);
        let went = wx * wx + wz * wz;
        // (A few chunks may be there and back.)
        went >= 16 && dx * wx + dz * wz > 0 && (dx * wz - dz * wx).pow(2) <= (self.radius as i64 + 3).pow(2) * went
    }

    /// Whether `p` is in the view or at most `margin` chunks outside it.
    #[inline]
    pub fn has(&self, p: ChunkPos, margin: i32) -> bool {
        let (dx, dz) = ((p.x - self.center.x).abs(), (p.z - self.center.z).abs());
        if !self.java {
            return dx.max(dz) <= self.radius + margin;
        }
        let (dx, dz) = ((dx - 2 - margin).max(0) as i64, (dz - 2 - margin).max(0) as i64);
        dx * dx + dz * dz < self.radius as i64 * self.radius as i64
    }

    /// The same for all the player sees, chunks as seen from afar included.
    #[inline]
    pub fn sees(&self, p: ChunkPos, margin: i32) -> bool {
        View { radius: self.far, ..*self }.has(p, margin)
    }

    /// The square of how far `p` is from the player, in chunks.
    #[inline]
    pub fn distance(&self, p: ChunkPos) -> u64 {
        let (dx, dz) = ((p.x - self.center.x) as i64, (p.z - self.center.z) as i64);
        (dx * dx + dz * dz) as u64
    }

    /// Every chunk of a Java player's view, nearest first.
    pub fn chunks(&self) -> Vec<ChunkPos> {
        let r = self.radius + 1;
        let c = self.center;
        let mut all: Vec<ChunkPos> = (-r..=r).flat_map(|z| (-r..=r).map(move |x| ChunkPos { x: c.x + x, z: c.z + z })).filter(|&p| self.has(p, 0)).collect();
        all.sort_by_key(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2));
        all
    }
}

/// A moment, for another machine: how long ago it was.
mod ago {
    use super::*;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(t: &Option<Instant>, s: S) -> Result<S::Ok, S::Error> {
        t.map(|t| t.elapsed().as_millis() as u64).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Instant>, D::Error> {
        Ok(Option::<u64>::deserialize(d)?.and_then(|ms| Instant::now().checked_sub(Duration::from_millis(ms))))
    }
}

/// The views of one world's players, by an id of their own.
#[derive(Default)]
pub(super) struct Views(Mutex<(u64, HashMap<u64, View>)>);

impl Views {
    pub fn all(&self) -> Vec<View> {
        self.0.lock().1.values().copied().collect()
    }

    /// Whether some player's view has its centre within `r` chunks.
    pub fn near(&self, p: ChunkPos, r: i32) -> bool {
        self.0.lock().1.values().any(|v| (v.center.x - p.x).abs().max((v.center.z - p.z).abs()) <= r)
    }

    /// A view from now on, in place of the one with this id. Its id, and what that was.
    pub fn put(&self, id: Option<u64>, view: View) -> (u64, Option<View>) {
        let mut v = self.0.lock();
        let id = id.unwrap_or_else(|| {
            v.0 += 1;
            v.0
        });
        let was = v.1.insert(id, view);
        (id, was)
    }

    pub fn remove(&self, id: u64) {
        self.0.lock().1.remove(&id);
    }

    pub fn contain(&self, p: ChunkPos) -> bool {
        self.0.lock().1.values().any(|v| v.has(p, 0))
    }

    /// The square of how far the chunk is from the nearest player who sees it, if only from afar.
    /// None: nobody does.
    pub fn seen_at(&self, p: ChunkPos) -> Option<u64> {
        self.0.lock().1.values().filter(|v| v.sees(p, 0)).map(|v| v.distance(p)).min()
    }
}

impl World {
    /// What its players see.
    pub fn seen_by(&self) -> Vec<View> {
        self.views.all()
    }
}

/// One player's view, taken back when dropped.
#[derive(Default)]
pub struct Viewer {
    at: Option<(Arc<World>, u64)>,
    /// The chunk the player is in, and since when.
    center: Option<(ChunkPos, Instant)>,
    /// They came into it soon after they had come into the one before.
    fast: bool,
    /// Where they were lately (`View::way`).
    from: Option<ChunkPos>,
}

/// Who is in the next chunk within this time is in a hurry: 16 blocks a second, which is faster
/// than anyone runs and slower than one flies.
const HURRY: Duration = Duration::from_secs(1);

impl Viewer {
    /// The player is sent the chunks within `radius` of `center` in `world` from now on (and
    /// no longer those of the view named before). Call it before asking for the chunks.
    pub fn look(&mut self, world: &Arc<World>, center: ChunkPos, radius: i32) {
        self.look_far(world, center, radius, radius);
    }

    /// `look` for a player who is shown chunks as far as `far`, those past `radius` as they
    /// look from afar.
    pub fn look_far(&mut self, world: &Arc<World>, center: ChunkPos, radius: i32, far: i32) {
        self.see(world, View { center, radius, java: false, far, hurried: None, way: [0; 2] }.seeing(far));
    }

    /// Whether the player crosses the land faster than it may be made: what they pass is better
    /// shown as it looks from afar than not at all.
    pub fn hurries(&self) -> bool {
        self.fast && self.center.is_some_and(|(_, since)| since.elapsed() < HURRY)
    }

    /// `look` for a view of any shape.
    pub fn see(&mut self, world: &Arc<World>, view: View) {
        let now = Instant::now();
        if self.center.is_none_or(|(c, _)| c != view.center) || self.at.as_ref().is_none_or(|(w, _)| !Arc::ptr_eq(w, world)) {
            // (Not here: some may have to be read from the disk.)
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                let world = world.clone();
                rt.spawn_blocking(move || world.fetch_around(view.center));
            }
        }
        match self.center {
            Some((c, _)) if c == view.center => {}
            Some((c, since)) => {
                // (Further at once is a teleport.)
                let step = (c.x - view.center.x).abs().max((c.z - view.center.z).abs());
                self.fast = step <= 4 && now.duration_since(since) < HURRY;
                self.center = Some((view.center, now));
                self.from = self.from.filter(|_| step <= 4);
            }
            None => self.center = Some((view.center, now)),
        }
        let from = self.from.get_or_insert(view.center);
        let mut way = [view.center.x - from.x, view.center.z - from.z];
        if way.iter().any(|w| w.abs() > LATELY) {
            way = way.map(|w| w / 2);
            *from = ChunkPos { x: view.center.x - way[0], z: view.center.z - way[1] };
        }
        let view = View { hurried: self.center.filter(|_| self.fast).map(|(_, since)| since), way, ..view };
        if self.at.as_ref().is_some_and(|(w, _)| !Arc::ptr_eq(w, world)) {
            self.leave();
        }
        let (id, was) = world.views.put(self.at.as_ref().map(|a| a.1), view);
        if was != Some(view) {
            world.view_behind(id, Some(view));
        }
        self.at = Some((world.clone(), id));
    }

    fn leave(&mut self) {
        if let Some((w, id)) = self.at.take() {
            w.views.remove(id);
            w.view_behind(id, None);
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.leave();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{GenOptions, chunk::Chunk};

    /// A chunk that was told of twice is sent once.
    #[test]
    fn each_chunk_once_and_the_nearest_first() {
        let at = |x, z| ChunkPos { x, z };
        let mut list = vec![at(5, 0), at(0, 1), at(3, 4), at(1, 0), at(0, 1), at(5, 0), at(4, 3), at(3, 4)];
        nearest_first(&mut list, at(0, 0));
        assert_eq!(list, [at(0, 1), at(1, 0), at(3, 4), at(4, 3), at(5, 0)]);
    }

    fn world(name: &str, threads: usize) -> Option<(std::path::PathBuf, Arc<World>)> {
        if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
            eprintln!("skipped: no vanilla data");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("flint-view-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads, far: None, generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        Some((dir, w))
    }

    /// Who flies on comes near what lies ahead, not what they pass or leave behind.
    #[test]
    fn who_goes_on_comes_near_what_is_ahead() {
        let mut v = View::java(ChunkPos { x: 100, z: 50 }, 10);
        let at = |x, z| ChunkPos { x: 100 + x, z: 50 + z };
        assert!(!v.makes_for(at(20, 0)), "they stand");
        v.way = [2, 1];
        assert!(!v.makes_for(at(20, 0)), "they walk about");
        v.way = [16, 0];
        assert!(v.makes_for(at(30, 0)) && v.makes_for(at(30, 13)) && v.makes_for(at(30, -13)));
        assert!(!v.makes_for(at(30, 14)) && !v.makes_for(at(-20, 0)) && !v.makes_for(at(0, 20)));
        v.way = [-9, 9];
        assert!(v.makes_for(at(-20, 20)) && v.makes_for(at(-29, 11)));
        assert!(!v.makes_for(at(-30, 10)) && !v.makes_for(at(20, 20)) && !v.makes_for(at(20, -20)));
    }

    /// Counted on a vanilla server for view distances 3, 6 and 10.
    #[test]
    fn java_views_are_as_big_as_vanillas() {
        let c = ChunkPos { x: -7, z: 30 };
        for (r, n) in [(2, 49), (3, 81), (6, 213), (10, 473), (32, 3725)] {
            let v = View::java(c, r);
            let all = v.chunks();
            assert_eq!(all.len(), n, "view distance {r}");
            assert!(all[0] == c && all.iter().all(|&p| v.has(p, 0) && v.has(p, 1)));
            assert!(!v.has(ChunkPos { x: c.x + r + 2, z: c.z }, 0) && v.has(ChunkPos { x: c.x + r + 2, z: c.z }, 1));
        }
    }

    fn square(c: ChunkPos, r: i32) -> Vec<ChunkPos> {
        (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| ChunkPos { x: c.x + dx, z: c.z + dz })).collect()
    }

    /// Ask once for every chunk of the view, as a connection does. How many were ready.
    fn ask(w: &Arc<World>, c: ChunkPos, r: i32) -> usize {
        square(c, r).into_iter().filter(|p| w.java_chunk_ready(*p).is_some()).count()
    }

    /// Wait, without asking again, until `done` says so.
    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let t = Instant::now();
        while !done() {
            assert!(t.elapsed() < Duration::from_secs(120), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn stats(w: &World) -> (usize, usize) {
        w.gen_pipeline().unwrap().stats()
    }

    /// Blocks that differ between two makings of the same chunks (the order in which
    /// neighbours are decorated is up to the threads, so a few always do).
    fn differing(a: &World, b: &World, list: &[ChunkPos]) -> usize {
        let get = |w: &World, p: ChunkPos| -> Arc<Chunk> { w.chunk_if_loaded(p).unwrap() };
        list.iter()
            .map(|&p| {
                let (a, b) = (get(a, p), get(b, p));
                a.sections.iter().zip(b.sections.iter()).map(|(a, b)| (0..4096).filter(|&i| a.blocks.get(i) != b.blocks.get(i)).count()).sum::<usize>()
            })
            .sum()
    }

    /// Who crosses chunk after chunk is in a hurry, until they stand still or are elsewhere at once.
    #[test]
    fn who_flies_is_in_a_hurry() {
        let Some((dir, w)) = world("hurry", 1) else { return };
        let mut v = Viewer::default();
        let mut go = |x: i32| {
            v.look(&w, ChunkPos { x, z: 0 }, 2);
            let there = w.views.all()[0].hurries();
            assert_eq!(there, v.hurries(), "its view says so too");
            there
        };
        assert!(!go(0));
        assert!(go(1) && go(2));
        // (Its view changes for another reason.)
        assert!(go(2));
        assert!(!go(100), "a teleport");
        assert!(go(101));
        std::thread::sleep(HURRY + Duration::from_millis(50));
        assert!(!go(101));
        // One step after a rest is no hurry.
        assert!(!go(102));
        w.stop_generation();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Chunks a player has left behind are not made, and a player who comes back gets the
    /// same chunks as one who never left.
    #[test]
    fn left_behind_chunks_are_called_off() {
        let Some((dir, w)) = world("left", 2) else { return };
        let (here, away) = (ChunkPos { x: 40, z: -30 }, ChunkPos { x: 4000, z: 4000 });
        // Many more chunks than the threads have under way at once: these come in all together, and
        // of a small view nothing is left to call off once the first ones are there.
        const FAR: i32 = 10;
        let list = square(here, FAR);
        let all = list.len();
        let before = w.loaded_chunks();
        let mut v = Viewer::default();
        v.look(&w, here, FAR);
        assert_eq!(ask(&w, here, FAR), 0);
        // Leave when the work is well under way.
        wait("no chunk was made", || w.loaded_chunks() >= before + 10);
        v.look(&w, away, 0);
        wait("the requests were never called off", || stats(&w).1 == 0);
        let made = list.iter().filter(|p| w.is_loaded(**p)).count();
        assert!(made < all, "every chunk was made for nobody");
        // (The world hears of it a moment after the pipeline has let go.)
        wait("chunks were still marked as asked for", || w.pending.iter().all(|s| s.lock().is_empty()));
        // What stays is the rim of the chunks that were made, not the whole square.
        w.unload_idle(1000);
        let (left, _) = stats(&w);
        eprintln!("{made} chunks made, {left} kept for later");
        // Back again, now to stay.
        v.look(&w, here, FAR);
        ask(&w, here, FAR);
        wait("a chunk never came", || list.iter().all(|p| w.is_loaded(*p)));
        let Some((dir2, calm)) = world("calm", 2) else { return };
        let mut v2 = Viewer::default();
        v2.look(&calm, here, FAR);
        ask(&calm, here, FAR);
        wait("a chunk never came", || list.iter().all(|p| calm.is_loaded(*p)));
        let n = differing(&w, &calm, &list);
        eprintln!("{n} blocks of {} differ from an undisturbed world", all * 384 * 256);
        assert!(n < all * 384 * 256 / 500, "{n} blocks differ");
        w.stop_generation();
        calm.stop_generation();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// A player moving to and fro asks for each chunk of a new view once; whatever is called
    /// off meanwhile, no chunk of the view they end up with is forgotten.
    #[test]
    fn no_chunk_in_view_is_lost() {
        let Some((dir, w)) = world("lost", 2) else { return };
        let mut v = Viewer::default();
        let mut c = ChunkPos { x: 100, z: 100 };
        for i in 0..120 {
            c = ChunkPos { x: 100 + [0, 3, 9, 4][i % 4] + (i as i32 / 40) * 5, z: 100 + (i as i32 % 7) };
            v.look(&w, c, 3);
            ask(&w, c, 3);
            if i % 3 == 0 {
                let w = w.clone();
                std::thread::spawn(move || w.gen_pipeline().unwrap().tidy());
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        wait("a chunk in view never came", || square(c, 3).iter().all(|p| w.is_loaded(*p)));
        wait("requests were left over", || stats(&w).1 == 0);
        // The same with chunks going to disk and being read back all the time.
        for i in 0..240 {
            c = ChunkPos { x: 100 + (i as i32 * 7) % 23, z: 100 + (i as i32 * 5) % 17 };
            v.look(&w, c, 3);
            ask(&w, c, 3);
            if i % 8 == 0 {
                w.unload_idle(0);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        // (Asking again does not make up for a lost request: it is still marked as asked.)
        wait("a chunk in view never came back", || ask(&w, c, 3) == 49);
        wait("requests were left over", || stats(&w).1 == 0);
        w.stop_generation();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the game itself asks for is made with no player near.
    #[test]
    fn the_games_own_requests_stand() {
        let Some((dir, w)) = world("own", 1) else { return };
        let list = square(ChunkPos { x: -60, z: 20 }, 1);
        for p in &list {
            w.load_if_ready(*p);
        }
        wait("a chunk the game asked for never came", || {
            w.gen_pipeline().unwrap().tidy();
            list.iter().all(|p| w.is_loaded(*p))
        });
        // And a wait for one chunk ends however often requests are called off.
        let p = ChunkPos { x: -200, z: 20 };
        assert!(w.java_chunk_ready(p).is_none());
        w.gen_pipeline().unwrap().tidy();
        assert!(w.read_chunk(p, |c| c.highest_non_empty_section().is_some()));
        w.stop_generation();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Players flying apart over new land and then gone: how much of their view was there on
    /// the way, and what stays in memory. FLINT_FLIGHT=players,blocks per second.
    /// `cargo test --release flight -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn flight() {
        let Some((dir, w)) = world("flight", 3) else { return };
        let arg = std::env::var("FLINT_FLIGHT").unwrap_or("10,40".into());
        let (n, speed) = arg.split_once(',').map(|(n, s)| (n.parse::<usize>().unwrap(), s.parse::<f64>().unwrap() / 16.0)).unwrap();
        let mut ready = w.chunks_ready();
        let mut players: Vec<(Viewer, ChunkPos)> = (0..n).map(|_| (Viewer::default(), ChunkPos { x: i32::MAX, z: 0 })).collect();
        let report = |what: String| {
            let (slots, wanted) = stats(&w);
            eprintln!("{what}: {} chunks loaded, {slots} in the pipeline, {wanted} asked for, {} MB", w.loaded_chunks(), crate::world::pipeline::tests::rss_kb() / 1024);
        };
        let (mut in_view, mut too_late, mut next) = (0, 0, 5);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(45) {
            let out = start.elapsed().as_secs_f64() * speed;
            for (i, (v, at)) in players.iter_mut().enumerate() {
                let a = i as f64 * std::f64::consts::TAU / n as f64;
                let c = ChunkPos { x: (a.cos() * out) as i32, z: (a.sin() * out) as i32 };
                if c != *at {
                    *at = c;
                    v.look(&w, c, 10);
                    ask(&w, c, 10);
                }
                w.keep_loaded(c, 11);
            }
            while let Ok(p) = ready.try_recv() {
                if w.views.contain(p) { in_view += 1 } else { too_late += 1 }
            }
            if start.elapsed().as_secs() >= next {
                let there = |r: i32| {
                    let all: Vec<ChunkPos> = players.iter().flat_map(|(_, c)| square(*c, r)).collect();
                    all.iter().filter(|p| w.is_loaded(**p)).count() * 100 / all.len()
                };
                report(format!("{next} s, {} % of the views there, {} % within 5 chunks", there(10), there(5)));
                w.unload_idle(20);
                next += 5;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("{in_view} chunks came in time, {too_late} too late");
        drop(players);
        for _ in 0..3 {
            std::thread::sleep(Duration::from_secs(4));
            w.unload_idle(3);
        }
        report("12 s after they left".into());
        w.stop_generation();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
