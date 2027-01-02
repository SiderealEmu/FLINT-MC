//! Displays that take over from others on Java clients. Plugins and data packs draw smoke, sparks and
//! other things that move with displays that live for some ticks: some go, others come, and many of
//! those look just like one that went. To a client such a one can be the old one, put somewhere else.
//! So instead of taking one away and showing another (some 145 bytes) it is told a move (12 bytes).
//! One that goes and that nobody takes over from at once is kept by clients for a moment if more of
//! its looks have come lately: they are told to draw it from no distance at all, and how far it is to be
//! seen again with that move (12 bytes each).
//!
//! What is drawn is the same: only what a client was told bit for bit the same of counts as alike, a
//! display without a glide is where it is put at once (`AbstractInterpolationHandler.interpolateTo`
//! with no steps), and how far one is seen is asked anew for each picture
//! (`Display.shouldRenderAtSqrDistance`). The client has another number (and uuid) for the newcomer from
//! then on, which its connection keeps (`conn::shown::Bodies`). Where that would show, or might, it gets a
//! body of its own: `wants_its_own`.

use crate::game::mob::Mob;
use crate::game::mob::track;
use crate::game::mob::types_gen::{base, meta};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::hash::{Hash, Hasher};

/// For so many ticks those that went wait for others, and looks that came are expected to come again.
const WAIT: u64 = 24;
/// At most so many of those that went in a tick, of those that wait, and of those that look alike, are
/// looked at.
const MOST: usize = 4096;
const WAITING: usize = 512;
const ALIKE: usize = 64;

/// One that went, as its viewers have it.
#[derive(Debug)]
pub struct Left {
    id: i32,
    pub at: [f64; 3],
    looks: Vec<u8>,
    since: u64,
}

/// What came lately, by what it looks like (its hash), and where.
#[derive(Debug)]
pub struct Came {
    looks: u64,
    pub at: [f64; 3],
    since: u64,
}

/// Who can take over from whom in a level.
#[derive(Debug, Default)]
pub struct StandIns {
    pub left: Vec<Left>,
    pub came: Vec<Came>,
}

/// Who takes over from whom in a tick.
#[derive(Default)]
pub struct Pairs {
    /// By the newcomer's id: that of the one that went, and where its viewers have it.
    pub by: FxHashMap<i32, (i32, [f64; 3])>,
    /// Those that went just now and have somebody in their place, or wait for somebody.
    pub freed: FxHashSet<i32>,
    /// Those of them that wait.
    pub waiting: FxHashSet<i32>,
}

/// Everything there is to see of a display but where it is: its type, how it is turned, and its data as
/// it goes to clients. `None`: one that no other can stand in for, nor it for another.
fn looks(m: &Mob) -> Option<Vec<u8>> {
    let plain = m.t.is_a(base::DISPLAY) && m.tracker.started && m.body.is_none() && !m.looks_like_a_person() && super::moving::lead(m).is_none();
    let glides = || [meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION].iter().any(|d| m.data.int(*d) != 0);
    if !plain || wants_its_own(m) || glides() {
        return None;
    }
    let data = m.data.snapshot();
    let mut b = Vec::with_capacity(96);
    b.extend_from_slice(&m.ty.to_le_bytes());
    b.extend_from_slice(&m.yaw.to_le_bytes());
    b.extend_from_slice(&m.pitch.to_le_bytes());
    crate::java::mobs::entity_data(&mut b, 0, &data, data.set);
    Some(b)
}

fn hash(looks: &[u8]) -> u64 {
    let mut h = FxHasher::default();
    looks.hash(&mut h);
    h.finish()
}

/// Whether there is more to it than what it looks like: who sits on it or what it sits on, which is told
/// by its number, and its team, which clients know by its uuid.
pub fn wants_its_own(m: &Mob) -> bool {
    m.vehicle.is_some() || !m.passengers.is_empty() || !m.tracker.passengers.is_empty() || m.tracker.was_riding || m.team.is_some() || m.leash.is_some()
}

impl StandIns {
    /// It goes: what it leaves for others, if its viewers know all there is to know of it.
    pub fn leaves(&mut self, m: &Mob, now: u64) {
        if self.left.len() < MOST
            && m.tracker.ticks > 0
            && m.data.dirty == 0
            && !m.tracker.force
            && m.tracker.early.is_empty()
            && track::pack_degrees(m.yaw) == m.tracker.yaw
            && track::pack_degrees(m.pitch) == m.tracker.pitch
            && let Some(looks) = looks(m)
        {
            self.left.push(Left { id: m.id, at: m.tracker.base, looks, since: now });
        }
    }

    /// Nobody is there to see any of it.
    pub fn forget(&mut self) {
        self.left.clear();
        self.came.clear();
    }

    /// For each of those that came in this tick one that went and looked just like it: the nearest that
    /// went in this tick, or else of those that wait.
    pub fn pairs<'a>(&mut self, now: u64, came: impl Iterator<Item = &'a Mob>) -> Pairs {
        self.left.retain(|l| now.saturating_sub(l.since) < WAIT);
        self.came.retain(|c| now.saturating_sub(c.since) < WAIT);
        let mut pairs = Pairs::default();
        let mut newcomers = came.filter(|m| m.tracker.ticks == 0 && m.t.is_a(base::DISPLAY)).peekable();
        if newcomers.peek().is_none() && self.left.is_empty() {
            return pairs;
        }
        let mut free: FxHashMap<&[u8], Vec<usize>> = FxHashMap::default();
        for (i, l) in self.left.iter().enumerate() {
            free.entry(&l.looks).or_default().push(i);
        }
        let mut lately: FxHashMap<u64, ([f64; 3], u64)> = self.came.iter().map(|c| (c.looks, (c.at, c.since))).collect();
        let (mut asked, mut taken) = (FxHashSet::default(), vec![false; self.left.len()]);
        for m in newcomers {
            let Some(looks) = looks(m).filter(|_| asked.insert(m.id)) else { continue };
            let to = m.tracker.base;
            lately.insert(hash(&looks), (to, now));
            let Some(list) = free.get_mut(&looks[..]) else { continue };
            let far = |l: &Left| (l.since != now, (0..3).map(|k| (l.at[k] - to[k]).powi(2)).sum::<f64>());
            let near = (list.len().saturating_sub(ALIKE)..list.len())
                .map(|n| (n, &self.left[list[n]]))
                .filter(|(_, l)| !track::too_far(l.at, to, &Default::default()))
                .map(|(n, l)| (n, far(l)))
                .min_by(|(_, a), (_, b)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            if let Some((n, _)) = near {
                let i = list.swap_remove(n);
                taken[i] = true;
                pairs.by.insert(m.id, (self.left[i].id, self.left[i].at));
            }
        }
        let mut i = 0;
        let mut waiting = self.left.iter().filter(|l| l.since != now).count();
        self.left.retain(|l| {
            let (new, taken) = (l.since == now, taken[i]);
            i += 1;
            // (Those that come now are looked for among the ones that went in this tick first: what is
            // left over waits, if more like it may come.)
            let waits = !taken && (!new || waiting < WAITING && lately.contains_key(&hash(&l.looks)));
            if new && waits {
                waiting += 1;
                pairs.waiting.insert(l.id);
            }
            if new && (taken || waits) {
                pairs.freed.insert(l.id);
            }
            waits
        });
        self.came = lately.into_iter().map(|(looks, (at, since))| Came { looks, at, since }).collect();
        if self.came.len() > WAITING {
            self.came.sort_unstable_by_key(|c| (std::cmp::Reverse(c.since), c.looks));
            self.came.truncate(WAITING);
        }
        pairs
    }
}
