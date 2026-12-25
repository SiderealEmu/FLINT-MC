//! Light that plugins show, kept lit for Java clients.
//!
//! A client works out the light round its blocks by itself, but what the server says of the light
//! in a chunk takes the place of that. It does so late: the client puts it into a queue, takes
//! some of it at each frame, and lays it over what it worked out in that frame
//! (`ClientLevel.pollLightUpdates`, `LayerLightSectionStorage.markNewInconsistencies` of 26.4.1).
//! The server's light knows nothing of what only this player is shown, and so a shown lamp would
//! stand in the dark from then on, however soon after the chunk the client is told of it.
//!
//! The client looks at the light of a block again when the block changes. So the lights near a
//! chunk whose light was sent are told once more, a moment later: first one level darker, then as
//! they are. That goes through what is round them too, beyond the edges of their chunk, and one
//! level is not to be seen. When the client is done with its queue it does not say, so it happens
//! a few times, further and further apart.

use super::Play;
use crate::data::java_blocks::shown;
use crate::game::mirage::Mirages;
use crate::java::packets::cb;
use crate::world::{ChunkPos, light};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// When the lights are told of again, counted from the step before.
const STEPS: [Step; 6] = [Step::darker(250), Step::whole(), Step::darker(1_300), Step::whole(), Step::darker(5_000), Step::whole()];

struct Step {
    after: Duration,
    /// Whether it is told of as one level darker than it is.
    darker: bool,
}

impl Step {
    const fn darker(ms: u64) -> Self {
        Self { after: Duration::from_millis(ms), darker: true }
    }

    /// Long enough after the other for a client to have drawn a frame in between.
    const fn whole() -> Self {
        Self { after: Duration::from_millis(150), darker: false }
    }
}

/// Shown lights that the client may have in the dark, with the step that is next, when it is due,
/// and whether light was sent again meanwhile.
#[derive(Default)]
pub(super) struct Relight {
    lights: BTreeMap<[i32; 3], (usize, Instant, bool)>,
    /// The first of them is due then.
    next: Option<Instant>,
}

impl Relight {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The client was sent light that may lie over that of the one at `pos`.
    fn add(&mut self, pos: [i32; 3], now: Instant) {
        let (step, due, again) = self.lights.entry(pos).or_insert((0, now + STEPS[0].after, false));
        *again = *step > 0;
        self.next = Some(self.next.map_or(*due, |next| next.min(*due)));
    }

    /// Those to tell of now, and which of them as darker.
    fn due(&mut self, now: Instant) -> Vec<([i32; 3], bool)> {
        let mut out = Vec::new();
        if self.next.is_none_or(|t| now < t) {
            return out;
        }
        let mut first: Option<Instant> = None;
        self.lights.retain(|&pos, (step, due, again)| {
            if now < *due {
                first = Some(first.map_or(*due, |t| t.min(*due)));
                return true;
            }
            let darker = STEPS[*step].darker;
            out.push((pos, darker));
            // (Not from the start while it is still darker than it should be.)
            *step = if std::mem::take(again) && !darker { 0 } else { *step + 1 };
            let Some(next) = STEPS.get(*step) else { return false };
            *due = now + next.after;
            first = Some(first.map_or(*due, |t| t.min(*due)));
            true
        });
        self.next = first;
        out
    }

    pub fn next_due(&self) -> Option<Instant> {
        self.next
    }
}

/// The shown lights that the light of this chunk has to do with: lights in it and in those beside
/// it, and blocks in it that a client has give light.
fn near(mirages: &Mirages, chunk: ChunkPos) -> Vec<[i32; 3]> {
    let beside = |p: &[i32; 3]| {
        let c = ChunkPos::of_block(p[0], p[2]);
        c.x.abs_diff(chunk.x) <= 1 && c.z.abs_diff(chunk.z) <= 1
    };
    let mut out: Vec<_> = mirages.lights.keys().copied().filter(beside).collect();
    out.extend(mirages.in_chunk(chunk).filter(|(_, state)| light::emission(shown(*state)) > 0).map(|(pos, _)| pos));
    out
}

impl Play {
    /// The client was sent light of this chunk.
    pub(super) fn light_sent(&mut self, chunk: ChunkPos, now: Instant) {
        if self.mirages.lights.is_empty() && self.mirages.no_blocks() {
            return;
        }
        for pos in near(&self.mirages, chunk) {
            self.relight.add(pos, now);
        }
    }

    pub(super) fn relight_turn(&mut self, now: Instant) {
        let due = self.relight.due(now);
        if due.is_empty() {
            return;
        }
        let (mut lights, mut blocks) = (Vec::new(), Vec::new());
        for (pos, darker) in due {
            let Some(state) = self.mirages.now_at(pos, &self.world) else { continue };
            if let Some(light) = self.mirages.light_in(pos, state, darker) {
                lights.push((pos, light));
            } else if !darker && self.mirages.at(pos).is_some() {
                blocks.push((pos, state));
            }
        }
        self.tell_blocks(&lights);
        // Of these there is no darker one: they are away for a moment, within one frame.
        if !blocks.is_empty() {
            self.c.send(cb::BUNDLE_DELIMITER, |_| {});
            self.tell_blocks(&blocks.iter().map(|(pos, _)| (*pos, crate::data::generated::AIR)).collect::<Vec<_>>());
            self.tell_blocks(&blocks);
            self.c.send(cb::BUNDLE_DELIMITER, |_| {});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is told of the light at 0, 0, 0 in the 10 s from `from` on, looked at every 50 ms: when, and whether
    /// as darker.
    fn told(r: &mut Relight, from: Instant, mut light: impl FnMut(&mut Relight, Instant, u64)) -> Vec<(u64, bool)> {
        let mut out = Vec::new();
        for ms in (0..10_000).step_by(50) {
            let now = from + Duration::from_millis(ms);
            light(r, now, ms);
            out.extend(r.due(now).into_iter().map(|(_, darker)| (ms, darker)));
        }
        out
    }

    #[test]
    fn a_light_is_told_of_a_few_times_after_that_of_its_chunk() {
        let (mut r, start) = (Relight::default(), Instant::now());
        let once = told(&mut r, start, |r, now, ms| {
            if ms == 0 {
                r.add([0; 3], now)
            }
        });
        assert_eq!(once, [(250, true), (400, false), (1700, true), (1850, false), (6850, true), (7000, false)]);
        assert!(r.next_due().is_none());
        // Light that comes in between: from the start again, but never left darker than it is.
        let twice = told(&mut r, start, |r, now, ms| {
            if ms == 0 || ms == 300 {
                r.add([0; 3], now)
            }
        });
        assert_eq!(twice[..4], [(250, true), (400, false), (650, true), (800, false)]);
        // Light that keeps coming does not put it off for ever.
        let always = told(&mut r, start, |r, now, _| r.add([0; 3], now));
        assert!(always.len() > 40 && always.chunks(2).all(|c| c[0].1 && c.get(1).is_none_or(|c| !c.1)), "{always:?}");
    }
}
