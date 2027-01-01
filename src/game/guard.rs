//! What the anti-cheat keeps of a player (sim/guard.rs has the checks, docs/anti-cheat.md the
//! reasons): the clock of its client, what the client has seen of the world, how it moves, and
//! what was wrong lately. The rules are those of `[anticheat]` in flint.toml.

use crate::memory::slim;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What happens to something no client does by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Act {
    /// It is not looked for.
    #[default]
    Off,
    /// It is written to the log, and goes through.
    Watch,
    /// It does not happen: the player is put back, the blow or the block does not count.
    Correct,
}

/// `[anticheat]`.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub movement: Act,
    pub combat: Act,
    pub blocks: Act,
    /// The most that happens to Bedrock players, whatever the three say.
    pub bedrock: Act,
    /// Times what a client may be off by.
    pub tolerance: f64,
    pub tell_operators: bool,
    /// So many corrections within a minute and the player is thrown out (0: never).
    pub kick_after: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules::OFF
    }
}

impl Rules {
    pub const OFF: Rules = Rules { movement: Act::Off, combat: Act::Off, blocks: Act::Off, bedrock: Act::Off, tolerance: 1.0, tell_operators: false, kick_after: 0 };
    #[cfg(test)]
    pub const ON: Rules = Rules { movement: Act::Correct, combat: Act::Correct, blocks: Act::Correct, bedrock: Act::Watch, tolerance: 1.0, tell_operators: true, kick_after: 0 };

    pub fn any(&self) -> bool {
        [self.movement, self.combat, self.blocks].iter().any(|a| *a != Act::Off)
    }
}

/// The ticks of a client, as its connection counts them, and what the game knows of that. The
/// game takes every move for a tick, and hears only when that is not so (`ToGame::Clock`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ClientClock {
    now: u32,
    told: u32,
    /// The client says when a tick is over (Java before 1.21.2 does not).
    ticks: bool,
}

impl ClientClock {
    /// So long nothing is said of a client that does nothing.
    const QUIET: u32 = 10;

    /// A tick of the client is over (Java), or begins (Bedrock). What the game should hear.
    pub fn tick(&mut self) -> Option<u32> {
        self.ticks = true;
        self.now = self.now.wrapping_add(1);
        if self.now.wrapping_sub(self.told) > Self::QUIET { self.tell() } else { None }
    }

    /// The client moved; what the game has to hear before that.
    pub fn moves(&mut self) -> Option<u32> {
        let next = self.told.wrapping_add(1);
        if !self.ticks {
            self.now = next;
        }
        let news = if next == self.now { None } else { self.tell_as(self.now.wrapping_sub(1)) };
        self.told = self.now;
        news
    }

    /// The client did something else for which its time counts.
    pub fn acts(&mut self) -> Option<u32> {
        if self.now == self.told { None } else { self.tell() }
    }

    fn tell(&mut self) -> Option<u32> {
        self.told = self.now;
        Some(self.now)
    }

    fn tell_as(&mut self, at: u32) -> Option<u32> {
        self.told = at;
        Some(at)
    }
}

/// The time a client has had for its ticks. A client that stood still, or whose connection did,
/// catches up later; over time none is faster than the clock.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    owed: f32,
    at: Option<Instant>,
}

impl Default for Pace {
    fn default() -> Self {
        Pace { owed: Pace::START, at: None }
    }
}

impl Pace {
    const START: f32 = 40.0;
    /// What is owed for good; the rest is forgotten, a tick a second.
    const KEPT: f32 = 20.0;
    const MOST: f32 = 620.0;
    /// Ticks a second: 20, and a little for clocks that differ.
    const RATE: f32 = 20.5;

    /// The client went on by `ticks`; how many of them there was no time for.
    pub fn spend(&mut self, ticks: u32, now: Instant) -> f32 {
        if let Some(at) = self.at.replace(now) {
            let gone = now.saturating_duration_since(at).as_secs_f32();
            self.owed = (self.owed + gone * Self::RATE).min(Self::MOST);
            if self.owed > Self::KEPT {
                self.owed = (self.owed - gone).max(Self::KEPT);
            }
        }
        self.owed -= ticks as f32;
        let over = (-self.owed).max(0.0);
        self.owed = self.owed.max(0.0);
        over
    }

    /// The client has just answered a question of `ticks` ago, and everything before that is
    /// here: it cannot be further behind. (Time in which it did nothing at all is gone.)
    pub fn answered(&mut self, ticks: f32) {
        self.owed = self.owed.min(Self::KEPT + ticks);
    }

    /// How many ticks the client is behind.
    pub fn behind(&self) -> f32 {
        (self.owed - Self::KEPT).max(0.0)
    }
}

/// What decides how a client can move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// `movement_speed`, sprinting.
    pub speed: f64,
    pub jump: f64,
    pub gravity: f64,
    pub step: f64,
    /// The speed levitation lifts at; below 0: none.
    pub lift: f64,
    pub water: f64,
    pub air_drag: f32,
    pub friction: f32,
    pub glides: bool,
    pub dolphin: bool,
    /// May fly, bounces off walls and the like: nothing to say.
    pub free: bool,
}

impl Limits {
    /// Whatever of the two lets the client do more.
    pub fn or(&self, o: &Limits) -> Limits {
        Limits {
            speed: self.speed.max(o.speed),
            jump: self.jump.max(o.jump),
            gravity: self.gravity.min(o.gravity),
            step: self.step.max(o.step),
            lift: self.lift.max(o.lift),
            water: self.water.max(o.water),
            air_drag: self.air_drag.min(o.air_drag),
            friction: self.friction.min(o.friction),
            glides: self.glides | o.glides,
            dolphin: self.dolphin | o.dolphin,
            free: self.free | o.free,
        }
    }
}

/// A push the client was told of. When it gets there it explains one move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Push {
    /// The speed is this now.
    Set([f64; 3]),
    /// It is this much more.
    Add([f64; 3]),
    /// Up to so much faster in any direction (a riptide trident).
    Burst(f64),
    /// Moved by some way of its own (a teleport that leaves the speed).
    Loose,
}

/// Where a player was in order.
#[derive(Clone, Copy, Debug)]
pub struct Good {
    pub at: [f64; 3],
    pub up: f64,
    /// How far it had fallen by then (`Player.fall_distance`).
    pub fell: f64,
    pub clock: u32,
    pub dim: crate::world::dim::Dim,
}

/// What goes wrong, for the reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Speed,
    Flight,
    Pace,
    Landing,
    Walls,
    Reach,
    ThroughWall,
    ManyAtOnce,
    DigSpeed,
    HiddenBlock,
    FarSide,
}

impl Wrong {
    pub const COUNT: usize = 11;

    pub fn text(self) -> &'static str {
        match self {
            Wrong::Speed => "moves faster than the game allows",
            Wrong::Flight => "stays up in the air",
            Wrong::Pace => "runs the game faster than real time",
            Wrong::Landing => "says it stands on the ground in the middle of a fall",
            Wrong::Walls => "moves through blocks",
            Wrong::Reach => "hits from too far away",
            Wrong::ThroughWall => "hits through walls",
            Wrong::ManyAtOnce => "hits more than one target at once",
            Wrong::DigSpeed => "digs faster than the tool allows",
            Wrong::HiddenBlock => "digs or uses blocks behind others",
            Wrong::FarSide => "clicks sides of blocks it cannot see",
        }
    }
}

/// How often something was wrong.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    pub count: u32,
    /// Within the last minute, which began at this tick.
    pub lately: u32,
    pub since: u64,
    pub logged: Option<u64>,
    pub told: Option<u64>,
}

/// How a player moves, as far as the client's own word goes.
#[derive(Clone, Copy, Debug)]
pub struct Moves {
    /// How far the last move went.
    pub vel: [f64; 3],
    /// The speed a sneaker held back at an edge may still have.
    pub held: f64,
    /// How fast it would have fallen in the last two moves, had nothing stopped it.
    pub fell: [f64; 2],
    /// The client said that it stood on something after its last two moves.
    pub ground: [bool; 2],
    /// Blocks gone too far; it wears off.
    pub debt: f64,
    /// Moves that are not looked at.
    pub ease: u8,
    /// Put somewhere: a Java client says up to so many times that it is there before it moves.
    pub fresh: u8,
    /// Moves since it last sneaked.
    pub upright: u8,
    /// Moves for which it lay still where it fell (`Wrong::Landing`).
    pub rested: u32,
    /// Blocks came to be around it by no fault of its own.
    pub stuck: bool,
    /// The client's tick of its last sprinting jump, and how high that began.
    pub leapt: (u32, f64),
    /// The last move went nowhere and was taken for no tick (`Sim::guard_step`).
    pub twice: bool,
    /// The last move went up by nothing the game has: that ends no fall. (Or it was put back: it
    /// has no speed to go up by.)
    pub risen: bool,
    /// The last move went off some ground the client never said it came down on.
    pub sprang: bool,
}

impl Default for Moves {
    fn default() -> Self {
        Moves { vel: Moves::STILL, held: 0.0, fell: [0.0; 2], ground: [true; 2], debt: 0.0, ease: 0, fresh: 0, upright: 100, rested: 0, stuck: false, leapt: (0, f64::MIN), twice: false, risen: false, sprang: false }
    }
}

impl Moves {
    /// The speed after a teleport: nothing, not even the pull of the next tick.
    pub const STILL: [f64; 3] = [0.0, 0.09, 0.0];

    /// Put somewhere by the server: its legs still go as fast as `speed` for a tick.
    pub fn placed(speed: f64) -> Moves {
        Moves { fresh: 3, held: speed, upright: 0, ..Moves::default() }
    }

    /// The same by somebody else than the anti-cheat (`/tp ~ ~ ~5`, a plugin): the client may
    /// go on as it went before.
    pub fn moved(speed: f64, was: &Moves) -> Moves {
        let vel = [0.0, was.vel[1].max(Moves::STILL[1]), 0.0];
        Moves { vel, held: speed.max(was.vel[0].hypot(was.vel[2])), debt: was.debt, ..Moves::placed(speed) }
    }
}

/// A dig under way, and what the client has left of the time that digging takes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Digs {
    pub at: Option<[i32; 3]>,
    pub began: u32,
    /// Ticks saved so far; they wear off.
    pub saved: f32,
    pub looked: u32,
    /// Blocks broken without any time for it, in the client's tick `burst_at`.
    pub burst: f32,
    pub burst_at: u32,
}

#[derive(Debug, Default)]
pub struct Guard {
    /// The checks run (what the client is told is noted for them).
    pub on: bool,
    pub clock: u32,
    /// The client's connection counts its ticks.
    pub counts: bool,
    /// The furthest it was, for its pace, and ticks there was no time for.
    pub high: u32,
    pub over: f32,
    pub pace: Pace,
    /// The moves up to this tick have been looked at.
    pub judged: u32,
    pub moves: Moves,
    pub good: Option<Good>,
    /// Until this tick a firework may pull it along.
    pub rocket: u64,
    /// It said that it landed, from before it was put somewhere else: nobody heard, and it does
    /// not say so again.
    pub unheard: bool,
    /// And until this one a hot spring may push it up.
    pub geyser: u64,
    pub placed: u32,
    /// The client may lack the land around it.
    pub blind: bool,
    pub limits: Option<Limits>,
    /// What it was, and the tick until which.
    pub limits_before: Vec<(Limits, u64)>,
    /// Told since the last tick.
    pub told: Mutex<Vec<Push>>,
    /// Told before, with the tick.
    pub pushes: Vec<(Push, u64)>,
    /// The client has seen everything up to this tick,
    pub seen: u64,
    /// and up to this one once its clock is there.
    pub seeing: Option<(u64, u32)>,
    /// The question that is on its way (`Event::Fence`) and since which tick.
    pub fence: Option<(u32, u64)>,
    pub wants_fence: bool,
    /// Where the player was at the end of the last ticks, the newest in front.
    pub trail: VecDeque<[f64; 3]>,
    /// The last blow: the client's tick, and whom it was for.
    pub blow: Option<(u32, i32)>,
    pub digs: Digs,
    pub tallies: [Tally; Wrong::COUNT],
}

impl Guard {
    /// So many ticks back the way of a player is known.
    pub const TRAIL: usize = 40;

    /// Notes what a client is told of how it moves.
    pub fn hears(&self, ev: &super::Event) {
        use super::Event;
        if !self.on {
            return;
        }
        let push = match ev {
            Event::Velocity(v) => Push::Set(*v),
            Event::Impulse(v) => Push::Add(*v),
            Event::TeleportBy { rel, .. } if *rel != 0 => Push::Loose,
            Event::Together(all) => return all.iter().for_each(|e| self.hears(e)),
            _ => return,
        };
        self.pushed(push);
    }

    pub fn pushed(&self, push: Push) {
        if self.on && let Ok(mut told) = self.told.lock() {
            told.push(push);
        }
    }

    /// Notes what it was told as of `tick`, before it answers: a question (`fence`) of that tick
    /// is asked after that.
    pub fn takes_note(&mut self, tick: u64) {
        let told = self.told.get_mut().map(std::mem::take).unwrap_or_default();
        if !told.is_empty() {
            self.pushes.extend(told.into_iter().map(|t| (t, tick)));
            let many = self.pushes.len().saturating_sub(32);
            self.pushes.drain(..many);
        }
    }

    /// What the client may move by: what is so now, and what was as long as it may not know.
    pub fn may(&self, now: Limits) -> Limits {
        self.limits_before.iter().fold(self.limits.map_or(now, |l| l.or(&now)), |l, (o, _)| l.or(o))
    }

    /// The client's clock is at `clock`.
    pub fn clock_at(&mut self, clock: u32, now: Instant) {
        self.clock = clock;
        let gone = clock.wrapping_sub(self.high) as i32;
        // (Far off: the count began anew.)
        if gone > 0 || gone < -40 {
            self.over += self.pace.spend(gone.clamp(0, 400) as u32, now);
            self.high = clock;
        }
        if !(-40..=400).contains(&(clock.wrapping_sub(self.judged) as i32)) {
            self.judged = clock.wrapping_sub(1);
        }
        if let Some((tick, _)) = self.seeing.filter(|s| clock.wrapping_sub(s.1) as i32 >= 0) {
            self.seeing = None;
            self.has_seen(tick);
        }
    }

    /// The last move counted was no tick of the client's: it took no time.
    pub fn took_no_time(&mut self) {
        let over = self.over.min(1.0);
        self.over -= over;
        self.pace.owed += 1.0 - over;
    }

    pub fn has_seen(&mut self, tick: u64) {
        self.seen = self.seen.max(tick);
        self.limits_before.retain(|l| l.1 > tick);
        self.pushes.retain(|p| p.1 > tick);
    }
}

/// Which blocks of a level changed lately and in which tick: a client may not know yet, or have
/// known sooner.
#[derive(Debug, Default)]
pub struct Recent {
    list: Arc<VecDeque<Change>>,
    /// Changes up to this tick are not all listed any more.
    lost: u32,
    /// Others look at the list too (`goes_beside`): what is new waits here.
    lent: bool,
    fresh: VecDeque<Change>,
}

/// Blocks that changed in one tick.
#[derive(Clone, Debug)]
struct Change {
    tick: u32,
    /// The block, or the section (its place by sixteen) if it is about many of one.
    at: [i32; 3],
    /// A bit for each block of the section: `y << 8 | z << 4 | x`.
    many: Option<Box<[u64; 64]>>,
}

impl Change {
    /// So many of a section in one tick are noted together: it takes less room, and who looks for
    /// a place need not go through all of them.
    const TOGETHER: usize = 48;

    /// Whether one of them is in the box.
    fn is_in(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        let Some(bits) = &self.many else { return (0..3).all(|a| (lo[a]..=hi[a]).contains(&self.at[a])) };
        if (0..3).any(|a| self.at[a] < lo[a] >> 4 || self.at[a] > hi[a] >> 4) {
            return false;
        }
        let [(x0, x1), (y0, y1), (z0, z1)] = [0, 1, 2].map(|a| (lo[a].max(self.at[a] * 16) & 15, hi[a].min(self.at[a] * 16 + 15) & 15));
        let row = (2u64 << x1) - (1 << x0);
        (y0..=y1).any(|y| (z0..=z1).any(|z| bits[(y << 2 | z >> 2) as usize] >> ((z & 3) * 16) & row != 0))
    }
}

impl Recent {
    /// The areas of a level all look at what the level knew when it was split up (whoever asks
    /// about a place asks about one of their own land), and note what is new for themselves.
    pub fn goes_beside(&mut self, all: &Recent) {
        self.list = all.list.clone();
        self.lost = all.lost;
        self.lent = true;
        self.fresh.clear();
    }

    pub fn lend(&mut self) {
        self.lent = true;
    }

    /// Other areas trade, and what the level knows is about to get longer. An area that has no part in
    /// it lets go of it until `looks_on`: the more there are who hold an older one, the more copies of it
    /// there would be.
    pub fn lets_go(&mut self) {
        self.list = Arc::default();
    }

    /// What it has noted itself stays as it is. (That is newer than all the level knows of its land.)
    pub fn looks_on(&mut self, all: &Recent) {
        self.list = all.list.clone();
        self.lost = self.lost.max(all.lost);
    }

    /// What an area noted comes back.
    pub fn after(&mut self, of: &mut Recent) {
        of.list = Arc::default();
        self.lost = self.lost.max(of.lost);
        self.fresh.append(&mut of.fresh);
    }

    /// All areas are back.
    pub fn whole_again(&mut self) {
        self.lent = false;
        // (The areas may have ticked for long.)
        let mut fresh = Vec::from(std::mem::take(&mut self.fresh));
        fresh.sort_by_key(|f| f.tick);
        for c in fresh {
            self.push(c);
        }
        if let Some(list) = Arc::get_mut(&mut self.list) {
            slim(list);
        }
    }

    fn push(&mut self, c: Change) {
        let list = Arc::make_mut(&mut self.list);
        while list.front().is_some_and(|e| e.tick + Self::KEPT < c.tick) {
            list.pop_front();
        }
        if list.len() >= Self::MOST && let Some(e) = list.pop_front() {
            self.lost = e.tick;
        }
        list.push_back(c);
    }

    const MOST: usize = 1 << 16;
    const KEPT: u32 = 700;

    pub fn note(&mut self, tick: u64, at: &[[i32; 3]]) {
        let tick = tick as u32;
        if self.lent {
            changes(tick, at, |c| self.fresh.push_back(c));
            while self.fresh.front().is_some_and(|e| e.tick + Self::KEPT < tick) {
                self.fresh.pop_front();
            }
            while self.fresh.len() > Self::MOST {
                self.lost = self.fresh.pop_front().map_or(self.lost, |e| e.tick);
            }
            return;
        }
        if let Some(list) = Arc::get_mut(&mut self.list) {
            slim(list);
        }
        changes(tick, at, |c| self.push(c));
    }

    /// Whether anything in the box changed in or after `tick`.
    pub fn any(&self, tick: u64, lo: [i32; 3], hi: [i32; 3]) -> bool {
        let tick = tick as u32;
        if tick <= self.lost && self.lost > 0 {
            return true;
        }
        self.fresh.iter().rev().chain(self.list.iter().rev()).take_while(|e| e.tick >= tick).any(|c| c.is_in(lo, hi))
    }
}

/// The changes of a tick, those of a section together where they are many.
fn changes(tick: u32, at: &[[i32; 3]], mut add: impl FnMut(Change)) {
    let one = |at: &[i32; 3]| Change { tick, at: *at, many: None };
    if at.len() < Change::TOGETHER {
        return at.iter().map(one).for_each(add);
    }
    let mut sections: Vec<([i32; 3], Vec<[i32; 3]>)> = Vec::new();
    let mut index: rustc_hash::FxHashMap<[i32; 3], usize> = Default::default();
    for p in at {
        let of = p.map(|v| v >> 4);
        // (Mostly the section of the block before.)
        let i = match sections.last() {
            Some(s) if s.0 == of => sections.len() - 1,
            _ => *index.entry(of).or_insert_with(|| {
                sections.push((of, Vec::new()));
                sections.len() - 1
            }),
        };
        sections[i].1.push(*p);
    }
    for (of, blocks) in sections {
        if blocks.len() < Change::TOGETHER {
            blocks.iter().map(one).for_each(&mut add);
            continue;
        }
        let mut bits = Box::new([0; 64]);
        for [x, y, z] in blocks {
            bits[((y & 15) << 2 | (z & 15) >> 2) as usize] |= 1u64 << ((z & 3) << 4 | x & 15);
        }
        add(Change { tick, at: of, many: Some(bits) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn many_changes_are_known_as_one_by_one() {
        let mut rng = fastrand::Rng::with_seed(7);
        for round in 0..40 {
            let wide = [4, 20, 40][round % 3];
            let p = |rng: &mut fastrand::Rng| [0; 3].map(|_| rng.i32(-wide..wide));
            let all: Vec<(u64, Vec<[i32; 3]>)> = (0..4).map(|t| (10 + t, (0..rng.usize(0..3000)).map(|_| p(&mut rng)).collect())).collect();
            let mut r = Recent::default();
            all.iter().for_each(|(tick, at)| r.note(*tick, at));
            for _ in 0..300 {
                let (a, size, since) = (p(&mut rng), rng.i32(0..20), rng.u64(9..15));
                let hi = a.map(|v| v + rng.i32(0..=size));
                let want = all.iter().any(|(tick, at)| *tick >= since && at.iter().any(|p| (0..3).all(|i| (a[i]..=hi[i]).contains(&p[i]))));
                assert_eq!(r.any(since, a, hi), want, "{a:?} {hi:?} since {since}");
            }
        }
    }

    /// Two of three areas trade: the third goes on with what it knew, and there is still one list.
    #[test]
    fn who_has_no_part_in_a_trade_keeps_no_list_of_its_own() {
        let knows = |r: &Recent, since, x| r.any(since, [x, 0, 0], [x, 0, 0]);
        let mut all = Recent::default();
        all.note(10, &[[1, 0, 0]]);
        let mut areas = [Recent::default(), Recent::default()];
        areas.iter_mut().for_each(|a| a.goes_beside(&all));
        all.lend();
        areas[0].note(11, &[[100, 0, 0]]);
        areas[1].note(12, &[[200, 0, 0]]);
        for t in 13..40 {
            areas[1].lets_go();
            all.after(&mut areas[0]);
            all.whole_again();
            assert_eq!(Arc::strong_count(&all.list), 1);
            areas[0].goes_beside(&all);
            areas[1].looks_on(&all);
            all.lend();
            assert!(areas.iter().all(|a| Arc::ptr_eq(&a.list, &all.list)));
            areas[0].note(t, &[[100, 0, t as i32]]);
        }
        assert!(areas.iter().all(|a| knows(a, 10, 1) && !knows(a, 11, 1)));
        assert!(knows(&areas[0], 11, 100) && !knows(&areas[0], 12, 100));
        assert!(knows(&areas[1], 12, 200) && !knows(&areas[1], 13, 200));
    }

    #[test]
    fn a_client_that_moves_every_tick_needs_no_clock() {
        let mut c = ClientClock::default();
        // Java: the move, then the end of the tick.
        let mut told = Vec::new();
        for _ in 0..5 {
            told.extend(c.moves());
            told.extend(c.tick());
        }
        assert!(told.is_empty(), "{told:?}");
        // It stands for a while and goes on: the game hears of the time between.
        for _ in 0..4 {
            assert_eq!(c.tick(), None);
        }
        assert_eq!(c.moves(), Some(c.now.wrapping_sub(1)));
        assert_eq!(c.acts(), None);
        c.tick();
        assert_eq!(c.acts(), Some(c.now), "a blow before the move of its tick");
        // For long: every now and then.
        let n = (0..100).filter_map(|_| c.tick()).count();
        assert!((8..=10).contains(&n), "{n}");
        // One that never says when a tick is over: a tick a move.
        let mut old = ClientClock::default();
        assert!((0..50).all(|_| old.moves().is_none() && old.acts().is_none()));
    }

    #[test]
    fn time_is_owed_but_not_given() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // A minute of play, then ten seconds without a word and all of it at once.
        let mut p = Pace::default();
        for i in 0..1200 {
            assert_eq!(p.spend(1, at(i * 50)), 0.0);
        }
        assert_eq!(p.behind(), 0.0);
        assert_eq!((0..200).map(|_| p.spend(1, at(70_000))).sum::<f32>(), 0.0);
        // It stood still for that time and then answers at once: there is nothing to make up for.
        p.spend(1, at(80_000));
        p.answered(3.0);
        assert!(p.behind() == 3.0 && (0..30).map(|_| p.spend(1, at(80_000))).sum::<f32>() > 5.0);
        // Twenty in a hundred faster: not for long.
        let mut p = Pace::default();
        let over: Vec<f32> = (0..1200u64).map(|i| p.spend(1, at(i * 1000 / 24))).collect();
        assert_eq!(over[..200].iter().sum::<f32>(), 0.0);
        assert!(over[600..].iter().sum::<f32>() > 50.0);
    }

    #[test]
    fn answers_to_teleports_take_no_time() {
        // Java before 1.21.2: a tick is a move, and so is the answer to a teleport. Here is one
        // that is put back in every tick (its land has not come yet).
        let t0 = Instant::now();
        let (mut g, mut n) = (Guard::default(), 0);
        for i in 0..1200u64 {
            let now = t0 + Duration::from_millis(i * 50);
            for answer in [true, false] {
                n += 1;
                g.clock_at(n, now);
                if answer {
                    g.took_no_time();
                }
            }
            assert!(g.over < 1.0e-3, "tick {i}: {}", g.over);
        }
    }

    #[test]
    fn old_changes_are_forgotten() {
        let mut r = Recent::default();
        r.note(100, &[[1, 2, 3]]);
        assert!(r.any(100, [0; 3], [5; 3]) && !r.any(101, [0; 3], [5; 3]) && !r.any(100, [2; 3], [5; 3]));
        r.note(900, &[[9, 9, 9]]);
        assert!(!r.any(50, [0; 3], [5; 3]));
        r.note(901, &(0..70_000).map(|i| [i * 16, 0, 0]).collect::<Vec<_>>());
        assert!(r.any(900, [0, 5, 0], [1, 5, 0]), "too many to know");
    }
}
