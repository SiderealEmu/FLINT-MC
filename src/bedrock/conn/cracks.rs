//! Digging as a Bedrock client shows it and tells of it: the cracks in blocks, which it draws
//! by itself from a pace it is given, and what its actions mean for the game.

use std::collections::HashMap;

use super::*;

type At = (i32, i32, i32);

/// Cracks the client shows in a block.
struct Crack {
    /// Whose they are.
    by: i32,
    /// How far they were and how long the whole block takes, as the game last said.
    stage: i8,
    ticks: u16,
    /// The block changed under them: the next word of them begins them again.
    anew: bool,
}

/// What a client is told of the cracks in a block: the level event and its data.
pub(super) type CrackWord = (i32, At, i32);

/// The blocks with cracks in them. Everybody cracks one block at a time, as on Java, whose
/// clients keep the cracks by who makes them; a Bedrock client keeps them by block, so it has
/// to be told when somebody goes on to another one.
#[derive(Default)]
pub(super) struct Cracks {
    at: HashMap<At, Crack>,
}

/// The pace of cracks (65535 is a whole block in a tick) that have come to `stage` in a block
/// of so many ticks. The client counts from nothing at the start and so has to be faster if
/// they are on their way: so many ticks that is, of which it may make up for half the time.
/// (Those that have only begun start from nothing, however far their first tick got: the ticks
/// are rounded up, a shovel is through grass in 2.25 and shown to be in 3.) What never breaks
/// shows no cracks.
fn pace(ticks: u16, stage: i8, late: u16) -> i32 {
    let (ticks, stage) = (ticks as i32, stage as i32);
    if ticks == 0 {
        return 0;
    }
    let left = if stage * (ticks - 1) <= 10 { ticks } else { (ticks * (10 - stage) / 10).max(1) };
    65535 / (left - (late as i32).min(left / 2))
}

impl Cracks {
    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    pub fn contains(&self, at: At) -> bool {
        self.at.contains_key(&at)
    }

    pub fn clear(&mut self) {
        self.at.clear();
    }

    /// `Event::BreakProgress`, for all places of a block that takes several. `late` is how many
    /// ticks the client is behind with its own dig until it hears of it.
    pub fn told(&mut self, by: i32, places: &[At], stage: i8, ticks: u16, late: u16) -> Vec<CrackWord> {
        let on = (0..10).contains(&stage);
        let mut words: Vec<CrackWord> = self.at.extract_if(|at, c| c.by == by && !(on && places.contains(at))).map(|(at, _)| (LEVEL_EVENT_STOP_CRACK, at, 0)).collect();
        if !on {
            return words;
        }
        // (A plugin's machine works out its pace anew at each step.)
        let machine = by <= crate::plugin::MACHINE;
        for &at in places {
            let begins = match self.at.get(&at) {
                None => true,
                // Two at one block: the first one's are shown until that one is done.
                Some(c) if c.by != by => continue,
                Some(c) if c.anew => true,
                Some(c) if machine || c.ticks != ticks => false,
                // The same block, hit anew.
                Some(c) if stage < c.stage => true,
                Some(_) => {
                    self.at.insert(at, Crack { by, stage, ticks, anew: false });
                    continue;
                }
            };
            self.at.insert(at, Crack { by, stage, ticks, anew: false });
            words.push(match begins {
                true => (LEVEL_EVENT_START_CRACK, at, pace(ticks, if machine { 0 } else { stage }, late)),
                false => (LEVEL_EVENT_UPDATE_CRACK, at, pace(ticks, 0, late)),
            });
        }
        words
    }

    /// The block there is another one now. Cracks go with a block that is gone, and a machine
    /// may have put another one in its place; a player digs on.
    pub fn changed(&mut self, at: At, air: bool) -> Option<CrackWord> {
        let c = self.at.get_mut(&at)?;
        if !air && c.by > crate::plugin::MACHINE {
            c.anew = true;
            return None;
        }
        self.at.remove(&at);
        Some((LEVEL_EVENT_STOP_CRACK, at, 0))
    }
}

/// The block a player digs, as the client's actions tell.
#[derive(Default)]
pub(super) struct Digging {
    at: Option<At>,
    /// The ticks it was dug, for the sound of the blows.
    pub blows: u32,
}

impl Digging {
    /// What the player was at before a live update, which their client goes on with.
    pub fn going_on(busy: &crate::game::Busy) -> Digging {
        Digging { at: busy.dig.map(|d| d.at.into()), blows: 0 }
    }

    /// What an action on a block means for the game. `started` is the block that was started
    /// in this very packet.
    ///
    /// The client goes on to the next block with a start or with ContinueDestroyBlock and does
    /// not always give up the one before; it also says that it gives it up when it has long
    /// begun with the next, which stays as it is then. For a block it has only just started, or
    /// digs already, it may say ContinueDestroyBlock too.
    pub fn read(&mut self, action: i32, at: At, started: &mut Option<At>) -> Option<Dig> {
        match action {
            ACTION_CONTINUE_DESTROY_BLOCK if self.at == Some(at) => Some(Dig::Side),
            ACTION_START_BREAK if *started == Some(at) => None,
            // (Blows at another block than the one that is dug: it went on without a word.)
            ACTION_CRACK_BREAK if started.is_some() || self.at.is_none_or(|b| b == at) => None,
            ACTION_START_BREAK | ACTION_CONTINUE_DESTROY_BLOCK | ACTION_CRACK_BREAK => {
                *started = Some(at);
                *self = Digging { at: Some(at), blows: 0 };
                Some(Dig::Start)
            }
            ACTION_ABORT_BREAK => {
                if self.at.is_some_and(|b| b != at) {
                    return None;
                }
                self.at = None;
                Some(Dig::Abort)
            }
            ACTION_PREDICT_DESTROY_BLOCK => {
                self.at = None;
                Some(Dig::Finish)
            }
            _ => None,
        }
    }

    /// The player went on to something that is no block to the game: the block they gave up
    /// with it, if any.
    pub fn leave(&mut self) -> Option<At> {
        self.at.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: At = (1, 60, 1);
    const B: At = (1, 61, 1);
    use super::{LEVEL_EVENT_START_CRACK as BEGIN, LEVEL_EVENT_STOP_CRACK as END, LEVEL_EVENT_UPDATE_CRACK as PACE};

    /// After a live update the client says no more than before it: the dig does not begin anew.
    #[test]
    fn a_dig_goes_on_after_a_live_update() {
        let on = crate::game::DigOn { at: [A.0, A.1, A.2], ..Default::default() };
        let mut d = Digging::going_on(&crate::game::Busy { dig: Some(on), ..Default::default() });
        assert!(d.read(ACTION_CRACK_BREAK, A, &mut None).is_none());
        assert!(matches!(d.read(ACTION_CONTINUE_DESTROY_BLOCK, A, &mut None), Some(Dig::Side)));
        assert!(matches!(d.read(ACTION_PREDICT_DESTROY_BLOCK, A, &mut None), Some(Dig::Finish)));
        let mut idle = Digging::going_on(&Default::default());
        assert!(matches!(idle.read(ACTION_CONTINUE_DESTROY_BLOCK, A, &mut None), Some(Dig::Start)));
    }

    #[test]
    fn cracks_go_along_to_the_next_block() {
        let mut c = Cracks::default();
        assert_eq!(c.told(5, &[A], 0, 60, 0), [(BEGIN, A, 1092)]);
        assert_eq!(c.told(5, &[A], 1, 60, 0), []);
        // The next block without a word about the first, and back.
        assert_eq!(c.told(5, &[B], 0, 60, 0), [(END, A, 0), (BEGIN, B, 1092)]);
        assert_eq!(c.told(5, &[A], 0, 60, 0), [(END, B, 0), (BEGIN, A, 1092)]);
        // The same one hit anew.
        assert_eq!(c.told(5, &[A], 4, 60, 0), []);
        assert_eq!(c.told(5, &[A], 0, 60, 0), [(BEGIN, A, 1092)]);
        // Another pace: a better tool, or a jump, with which Java's count falls back.
        assert_eq!(c.told(5, &[A], 3, 60, 0), []);
        assert_eq!(c.told(5, &[A], 0, 300, 0), [(PACE, A, 218)]);
        assert_eq!(c.told(5, &[A], 4, 60, 0), [(PACE, A, 1092)]);
        // An end that names no place, as when somebody leaves the world.
        assert_eq!(c.told(5, &[(0, 0, 0)], -1, 0, 0), [(END, A, 0)]);
        assert!(c.is_empty());
    }

    #[test]
    fn two_at_one_block() {
        let mut c = Cracks::default();
        c.told(5, &[A], 0, 60, 0);
        assert_eq!(c.told(6, &[A], 0, 60, 0), []);
        assert_eq!(c.told(5, &[B], 0, 60, 0).len(), 2);
        assert_eq!(c.told(6, &[A], 5, 60, 0), [(BEGIN, A, 65535 / 30)], "half of it is left");
    }

    #[test]
    fn cracks_when_the_block_changes() {
        let mut c = Cracks::default();
        c.told(5, &[A], 0, 60, 0);
        // Redstone ore lights up.
        assert_eq!(c.changed(A, false), None);
        assert_eq!(c.told(5, &[A], 5, 60, 0), [(BEGIN, A, 65535 / 30)]);
        assert_eq!(c.changed(A, false), None);
        assert_eq!(c.told(5, &[B], 0, 60, 0)[0], (END, A, 0));
        assert_eq!(c.changed(B, true), Some((END, B, 0)));
        assert_eq!(c.told(5, &[B], -1, 0, 0), []);
        // A machine's go with the block, whatever comes.
        c.told(crate::plugin::MACHINE - 1, &[A], 3, 40, 0);
        assert!(c.changed(A, false).is_some() && c.is_empty());
    }

    #[test]
    fn cracks_make_up_for_the_way() {
        assert_eq!((pace(60, 0, 3), pace(60, 5, 0), pace(3, 3, 0)), (65535 / 57, 65535 / 30, 65535 / 3));
        assert_eq!((pace(8, 0, 20), pace(1, 0, 20), pace(0, 0, 3)), (65535 / 4, 65535, 0));
    }

    #[test]
    fn what_the_actions_mean() {
        let mut d = Digging::default();
        let mut packet = |acts: &[(i32, At)]| {
            let mut started = None;
            acts.iter().map(|&(a, at)| d.read(a, at, &mut started)).collect::<Vec<_>>()
        };
        use super::{ACTION_ABORT_BREAK as ABORT, ACTION_CONTINUE_DESTROY_BLOCK as ON, ACTION_CRACK_BREAK as CRACK, ACTION_PREDICT_DESTROY_BLOCK as DONE, ACTION_START_BREAK as START};
        // Both at once are one start, in either order.
        assert_eq!(packet(&[(START, A), (ON, A), (CRACK, A)]), [Some(Dig::Start), Some(Dig::Side), None]);
        // On to the next; the first is given up only then, which is no news.
        assert_eq!(packet(&[(ON, B), (START, B), (ABORT, A), (CRACK, B)]), [Some(Dig::Start), None, None, None]);
        assert_eq!(packet(&[(ABORT, A), (ON, B)]), [None, Some(Dig::Side)]);
        // Blows alone tell that it went on as well, but do not start a first block or hinder
        // its start.
        assert_eq!(packet(&[(CRACK, A), (CRACK, B)]), [Some(Dig::Start), None]);
        assert_eq!(packet(&[(ABORT, A), (CRACK, A)]), [Some(Dig::Abort), None]);
        assert_eq!(packet(&[(ON, A)]), [Some(Dig::Start)]);
        // The same block hit anew.
        assert_eq!(packet(&[(START, A)]), [Some(Dig::Start)]);
        assert_eq!(packet(&[(DONE, A), (ON, B)]), [Some(Dig::Finish), Some(Dig::Start)]);
        assert_eq!(packet(&[(ABORT, B)]), [Some(Dig::Abort)]);
        assert_eq!(packet(&[(ABORT, B)]), [Some(Dig::Abort)]);
    }
}
