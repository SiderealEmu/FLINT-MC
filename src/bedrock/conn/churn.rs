//! Cubes of 16 blocks that go on changing, as the ground under a heap of TNT does for some seconds.
//!
//! A Bedrock game draws a changed cube anew when it comes to it, and begins again when the cube
//! changes meanwhile. So where blocks change tick after tick it may show nothing of it before
//! all is over. A cube that has been changing for a while is therefore asked for at once, some times a
//! second: what is there by then can be seen. Few of them in a tick, as that is work
//! the device does between two frames, and those first that have waited longest, then the nearest.

use super::*;
use crate::net::tune::Class;

/// How long a cube changes before the client is asked to draw it at once, and how long until the next time.
const WAITS: Duration = Duration::from_millis(200);
/// One that was left alone for so long is being drawn without being asked for.
const RESTED: Duration = Duration::from_millis(250);
/// How many are asked for in a tick: of a strong device, and of any other.
const STRONG: usize = 6;
const OTHERS: usize = 3;

type Cube = [i32; 3];

#[derive(Default)]
pub(super) struct Churn {
    cubes: rustc_hash::FxHashMap<Cube, Changes>,
}

struct Changes {
    /// Since when it has been changing, or when it was last asked for.
    since: Instant,
    last: Instant,
}

impl Churn {
    /// These cubes change now. Which of them (by number) are to be drawn at once, if `most` may be
    /// and the player is in the cube `eye`.
    fn changed(&mut self, now: Instant, cubes: impl Iterator<Item = Cube>, eye: Cube, most: usize) -> Vec<usize> {
        self.cubes.retain(|_, c| now - c.last < RESTED);
        let mut due = Vec::new();
        for (i, cube) in cubes.enumerate() {
            let c = self.cubes.entry(cube).or_insert(Changes { since: now, last: now });
            c.last = now;
            if now - c.since >= WAITS {
                let far: i64 = (0..3).map(|k| (cube[k] as i64 - eye[k] as i64).pow(2)).sum();
                due.push((c.since, far, cube, i));
            }
        }
        due.sort_unstable();
        due.truncate(most);
        for d in &due {
            self.cubes.insert(d.2, Changes { since: now, last: now });
        }
        due.into_iter().map(|d| d.3).collect()
    }

    pub fn clear(&mut self) {
        self.cubes.clear();
    }
}

impl Conn {
    /// Many blocks change, of which the client is told next: ask it to draw at once what has been changing for
    /// a while. (One block of a cube is enough, and it is the first it hears of.)
    pub(super) fn draw_churned(&mut self, m: &crate::game::ManyBlocks) {
        let tuner = &self.tune.tuner;
        let most = if tuner.class() == Class::High { STRONG } else { OTHERS };
        let most = (most / tuner.profile().entity_every.max(1) as usize).max(1);
        let eye = [self.pos.x, self.pos.y + EYE, self.pos.z].map(|v| (v / 16.0).floor() as i32);
        let seen = || m.sections.iter().filter(|s| self.loaded.contains(&ChunkPos { x: s.section[0], z: s.section[2] }));
        let due = self.churn.changed(Instant::now(), seen().map(|s| s.section), eye, most);
        if due.is_empty() {
            return;
        }
        let seen: Vec<_> = seen().collect();
        for i in due {
            let s = seen[i];
            let plain = s.blocks.iter().map(|b| (s.pos(b.0), b.1, b.2)).find(|&(at, state, layer)| {
                let covered = self.decor.frame_at.contains_key(&at.into()) || self.border.hides(at);
                !covered && !self.falls.contains_key(&at) && self.plainly_told(at, state, layer)
            });
            if let Some((at, state, _)) = plain {
                self.send(UPDATE_BLOCK, |b| put_prompt(b, at, data::java_to_bedrock()[state as usize], false));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(50);

    /// How often each of these cubes is asked for in the ticks `of`.
    fn asked(cubes: &[Cube], of: std::ops::Range<u32>, most: usize, changes: impl Fn(u32) -> bool) -> Vec<Vec<u32>> {
        let (mut churn, start) = (Churn::default(), Instant::now());
        let mut asked = vec![Vec::new(); cubes.len()];
        for t in of.filter(|t| changes(*t)) {
            let due = churn.changed(start + TICK * t, cubes.iter().copied(), [0; 3], most);
            assert!(due.len() <= most);
            due.into_iter().for_each(|i| asked[i].push(t));
        }
        asked
    }

    #[test]
    fn a_cube_that_goes_on_changing_is_drawn_some_times_a_second() {
        assert_eq!(asked(&[[0, 1, 2]], 0..14, 6, |_| true), [[4, 8, 12]]);
        // What changes once, or now and then, is left to the client.
        assert_eq!(asked(&[[0, 1, 2]], 0..40, 6, |t| t % 6 == 0), [[0u32; 0]]);
    }

    /// The nearest first, but all in their turn.
    #[test]
    fn all_have_their_turn() {
        let cubes: Vec<Cube> = (0..40).rev().map(|x| [x, 0, 0]).collect();
        let asked = asked(&cubes, 0..41, 3, |_| true);
        let first: Vec<u32> = asked.iter().rev().map(|a| a[0]).collect();
        assert_eq!(first[..7], [4, 4, 4, 5, 5, 5, 6]);
        assert!(asked.iter().all(|a| (2..=3).contains(&a.len())), "{asked:?}");
    }
}
