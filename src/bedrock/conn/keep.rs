//! Land the client keeps. A Bedrock game stores the parts of chunks it was sent (the client blob
//! cache), each under the hash of its bytes, for as long as there is room, also after it left. So
//! a chunk need only be named to it: by the hashes of its sub-chunks and of its biomes. The client
//! answers which it lacks, and those it is sent. Until then it has no such chunk, and is told of
//! nothing that happens there. What changed meanwhile is made up for when the chunk has come.

use super::*;
use crate::world::encode::BedrockChunk;
use crate::world::far::FarChunk;

/// How many chunks may be named before the client has said what it lacks of them. (At most 25
/// parts each: what a client can speak of at once, 4,095.)
const MOST: usize = 160;
/// How long a client may take that has never said anything, and one that has. The former is
/// then sent land as ever for good, the latter the chunk in question.
const SILENT: Duration = Duration::from_secs(5);
const SLOW: Duration = Duration::from_secs(20);
/// Who still lacks a part so long after it was sent did not ask for it twice in a row (as
/// clients do for two chunks with the same part): it is gone again.
const GONE: Duration = Duration::from_secs(5);
/// How long parts can be asked for after the chunk they were named in is there.
const LATER: Duration = Duration::from_secs(10);
/// The most hashes that are read of one answer.
const MOST_HASHES: u32 = 4096;

struct Coming {
    chunk: Arc<BedrockChunk>,
    shown: Option<Arc<FarChunk>>,
    since: Instant,
    /// The parts the client has not spoken of, and those it lacks.
    open: Vec<u64>,
    lacks: Vec<u64>,
    /// It is to be sent anew, whatever became of it.
    stale: bool,
}

#[derive(Default)]
pub(super) struct Keep {
    /// The client says it can keep land, and Flint makes use of it.
    pub offered: bool,
    pub on: bool,
    /// It answered before.
    answers: bool,
    coming: FxHashMap<ChunkPos, Coming>,
    /// Those it has spoken of, in the order they were named in: they go when there is room.
    due: VecDeque<ChunkPos>,
    /// Parts that were asked for of chunks that are out of view by now. They are sent all the
    /// same: the client does not ask again when it comes back to them.
    owed: VecDeque<(Arc<BedrockChunk>, Vec<u64>)>,
    /// Chunks that are there since then.
    before: VecDeque<(Instant, Arc<BedrockChunk>)>,
    /// When which parts were sent.
    sent: FxHashMap<u64, Instant>,
    /// Chunks the client has and is to have anew: as a whole, so that there is no moment
    /// without them.
    again: FxHashSet<ChunkPos>,
    /// More chunks could be named than were.
    more: bool,
}

impl Keep {
    pub fn is_coming(&self, p: &ChunkPos) -> bool {
        self.coming.contains_key(p)
    }

    /// The client has none of the chunks any more.
    pub fn clear(&mut self) {
        self.retain(|_| false);
    }

    pub fn retain(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        let now = Instant::now();
        for (_, c) in self.coming.extract_if(|p, _| !keep(p)) {
            if !c.lacks.is_empty() {
                self.owed.push_back((c.chunk.clone(), c.lacks));
            }
            self.before.push_back((now, c.chunk));
        }
        self.due.retain(|p| keep(p));
        self.again.retain(|p| keep(p));
    }

    /// Every chunk in view is to come as a whole.
    pub fn all_again(&mut self, c: ChunkPos, r: i32) {
        if self.on {
            self.again.extend((-r..=r).flat_map(|z| (-r..=r).map(move |x| ChunkPos { x: c.x + x, z: c.z + z })));
        }
    }

    /// Whether the chunk may only be named, or None if not now. (`more` are about to be.)
    pub fn may_name(&mut self, p: &ChunkPos, more: usize) -> Option<bool> {
        if !self.on || self.again.contains(p) {
            return Some(false);
        }
        if self.coming.len() + more >= MOST {
            self.more = true;
            return None;
        }
        Some(true)
    }

    pub fn named(&mut self, p: ChunkPos, chunk: &Arc<BedrockChunk>, shown: Option<Arc<FarChunk>>) {
        let mut open = chunk.names().hashes.clone();
        open.sort_unstable();
        open.dedup();
        self.coming.insert(p, Coming { chunk: chunk.clone(), shown, since: Instant::now(), open, lacks: Vec::new(), stale: false });
    }

    /// It was sent as a whole.
    pub fn whole(&mut self, p: &ChunkPos) {
        self.again.remove(p);
    }
}

impl Conn {
    /// `CLIENT_CACHE_STATUS`
    pub(super) fn keeps_land(&mut self, r: &mut Reader) -> io::Result<()> {
        let keeps = r.bool().map_err(derr)?;
        // (The players of a split screen are sent land as ever: their answers name nobody.)
        self.keep.offered = keeps;
        self.keep.on = keeps && self.cfg.bedrock.client_cache && self.split.sub == 0;
        Ok(())
    }

    /// The client has the chunk, or is about to, and must get it anew.
    pub(super) fn chunk_again(&mut self, p: &ChunkPos) -> bool {
        if let Some(c) = self.keep.coming.get_mut(p) {
            c.stale = true;
        }
        self.loaded.remove(p) && {
            if self.keep.on {
                self.keep.again.insert(*p);
            }
            true
        }
    }

    /// `CLIENT_CACHE_BLOB_STATUS`: which of the parts named to it the client lacks and which it has.
    pub(super) fn land_known(&mut self, r: &mut Reader) -> io::Result<()> {
        let mut said = FxHashMap::default();
        for lacks in [true, false] {
            let n = r.uvar().map_err(derr)?;
            if n > MOST_HASHES {
                return Err(err("too many parts of chunks spoken of"));
            }
            for _ in 0..n {
                said.insert(r.u64_le().map_err(derr)?, lacks);
            }
        }
        if !self.keep.on {
            return Ok(());
        }
        self.keep.answers = true;
        let mut known = Vec::new();
        for (p, c) in self.keep.coming.iter_mut().filter(|(_, c)| !c.open.is_empty()) {
            let lacks = &mut c.lacks;
            c.open.retain(|h| {
                let Some(l) = said.get(h) else { return true };
                if *l {
                    lacks.push(*h);
                }
                false
            });
            if c.open.is_empty() {
                known.push((c.since, *p));
            }
        }
        known.sort_unstable_by_key(|(since, p)| (*since, p.x, p.z));
        self.keep.due.extend(known.into_iter().map(|k| k.1));
        self.late_parts(&said);
        self.land_due();
        Ok(())
    }

    /// Parts the client lacks that no chunk on its way has. The same answer may have come for
    /// another chunk with the same part, and that was sent since. If not, it is now.
    fn late_parts(&mut self, said: &FxHashMap<u64, bool>) {
        let now = Instant::now();
        while self.keep.before.front().is_some_and(|(t, _)| now - *t > LATER) {
            self.keep.before.pop_front();
        }
        self.keep.sent.retain(|_, t| now - *t <= LATER);
        let coming: FxHashSet<u64> = self.keep.coming.values().flat_map(|c| c.lacks.iter().copied()).collect();
        let late: Vec<u64> = said.iter().filter(|(h, lacks)| **lacks && self.keep.sent.get(h).is_none_or(|t| now - *t > GONE) && !coming.contains(h)).map(|(h, _)| *h).collect();
        for h in late {
            let Some((_, chunk)) = self.keep.before.iter().find(|(_, c)| c.names().hashes.contains(&h)).cloned() else { continue };
            self.send_parts(&chunk, &[h]);
        }
    }

    /// Send what the client lacks of the chunks it has spoken of, as far as there is room, and
    /// what belongs to those that are there now.
    pub(super) fn land_due(&mut self) {
        let mut there = Vec::new();
        let mut anew = Vec::new();
        while !(self.keep.due.is_empty() && self.keep.owed.is_empty()) && self.chunk_room() {
            let Some(p) = self.keep.due.pop_front() else {
                let (chunk, lacks) = self.keep.owed.pop_front().expect("one of them has something");
                let lacks: Vec<u64> = lacks.into_iter().filter(|h| !self.keep.sent.contains_key(h)).collect();
                if !lacks.is_empty() {
                    self.send_parts(&chunk, &lacks);
                }
                continue;
            };
            let Some(c) = self.keep.coming.remove(&p) else { continue };
            // (What was sent since it was named is there by the time the client looks.)
            let lacks: Vec<u64> = c.lacks.iter().filter(|h| self.keep.sent.get(h).is_none_or(|t| *t < c.since)).copied().collect();
            if !lacks.is_empty() {
                self.send_parts(&c.chunk, &lacks);
            }
            self.keep.before.push_back((Instant::now(), c.chunk.clone()));
            self.chunks_sent(1);
            self.loaded.insert(p);
            let as_it_is = !c.stale && (c.shown.is_some() || self.world.bedrock_is_still(p, &c.chunk));
            self.unveil.sent(p, c.shown);
            self.bared.sent(p, &c.chunk.hiding);
            if as_it_is {
                there.push(p);
            } else {
                self.chunk_again(&p);
                anew.push(p);
            }
        }
        if !(self.keep.due.is_empty() && self.keep.owed.is_empty()) && !self.tune.blocked {
            self.chunks_held();
        }
        if !there.is_empty() {
            self.chunks_there(&there);
        }
        if !anew.is_empty() {
            // (Those that are not ready yet follow, as chunks the client lacks.)
            self.send_chunks(&anew);
        }
        if std::mem::take(&mut self.keep.more) {
            self.send_missing();
        }
    }

    fn send_parts(&mut self, chunk: &BedrockChunk, lacks: &[u64]) {
        let now = Instant::now();
        self.keep.sent.extend(lacks.iter().map(|h| (*h, now)));
        // Other chunks named by now have these parts too: nobody says so once more.
        for (p, c) in self.keep.coming.iter_mut().filter(|(_, c)| !c.open.is_empty()) {
            c.open.retain(|h| !lacks.contains(h));
            if c.open.is_empty() {
                self.keep.due.push_back(*p);
            }
        }
        self.flush_batch();
        let out = chunk.parts(lacks, self.level);
        self.send_sealed(out);
    }

    /// When `keep_turn` has something to do next.
    pub(super) fn keep_deadline(&self) -> Option<Instant> {
        let limit = if self.keep.answers { SLOW } else { SILENT };
        self.keep.coming.values().filter(|c| !c.open.is_empty()).map(|c| c.since + limit).min()
    }

    /// Runs after every turn of the connection's loop.
    pub(super) fn keep_turn(&mut self) {
        if self.keep.coming.is_empty() && self.keep.owed.is_empty() {
            return;
        }
        self.land_due();
        let now = Instant::now();
        if self.keep_deadline().is_none_or(|t| now < t) {
            return;
        }
        // (On a slow line it may not even know of them.)
        if self.link.backlog() > 4096 {
            self.keep.coming.values_mut().for_each(|c| c.since = now);
            return;
        }
        if !self.keep.answers {
            log::info!("{}: the client says it keeps land but does not answer; it is sent all of it", self.name);
            self.keep.on = false;
        }
        let late: Vec<ChunkPos> = self.keep.coming.iter().filter(|(_, c)| !c.open.is_empty() && (!self.keep.on || now - c.since >= SLOW)).map(|(p, _)| *p).collect();
        for p in late {
            log::debug!("{}: said nothing of the land it was named at {p:?}: it is sent all of it", self.name);
            if let Some(c) = self.keep.coming.remove(&p) {
                self.keep.before.push_back((now, c.chunk));
            }
            self.keep.again.insert(p);
        }
        self.send_missing();
    }
}
