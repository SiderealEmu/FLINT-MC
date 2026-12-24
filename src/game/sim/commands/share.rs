//! Commands in a row that begin the same way work that beginning out once.
//!
//! In data packs line after line starts with the same `execute as @a at @s if score ...`. What a
//! beginning comes to (its sources: who runs the rest, and where) is kept for the lines below it
//! as long as nothing it depends on was changed by the commands in between. Where nobody is left
//! after a beginning, all lines that share it are passed over in one go. The commands still count
//! for `max_command_sequence_length` as if each had been run from its start.
//!
//! What lines have in common is found when a function is loaded (`shares`), and so is what each
//! command may change (`changes`). Beginnings that depend on more than what is listed here (dice,
//! the time) are never kept.

use super::functions::Line;
use super::Source;
use crate::command::args::{Arg, ScoreHolder};
use crate::command::dispatch::{Stage, Step};
use crate::command::selector::{Filter, Order, Selector};
use smallvec::SmallVec;

/// Kinds of things that commands change and beginnings depend on, as bits.
pub(super) type Kinds = u8;
const SCORES: Kinds = 1;
const STORAGE: Kinds = 2;
/// The tags `/tag` gives.
const TAGS: Kinds = 4;
/// All else: blocks, entities, players, teams, boss bars...
const WORLD: Kinds = 8;
pub(super) const ALL: Kinds = 15;

/// When each kind last changed: how often it did in this chain.
pub(super) type Stamps = [u32; 4];

pub(super) fn stamp(stamps: &mut Stamps, changed: Kinds) {
    if changed != 0 {
        for (i, s) in stamps.iter_mut().enumerate() {
            *s = s.wrapping_add((changed >> i & 1) as u32);
        }
    }
}

/// What a line has in common with those around it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Share {
    /// It begins with as many stages of the line before it.
    pub same: u8,
    /// What it takes off the quota when nobody is left to run it; `NEVER`: it cannot be passed over.
    pub idle: u8,
    /// Bit n: a line further down begins with the same n stages, and so do all in between.
    pub keep: u32,
}

/// (`if function` runs commands of its own, in an order that has to be kept.)
pub(super) const NEVER: u8 = u8::MAX;

/// Beginnings of more stages are cut here.
const MOST: usize = 31;

/// What the lines of a function have in common; empty when it is nothing.
pub(super) fn shares(lines: &[Line]) -> Box<[Share]> {
    if !lines.windows(2).any(|w| common(&w[0], &w[1]) > 0) {
        return Box::default();
    }
    let mut out = vec![Share::default(); lines.len()];
    let mut below = Share::default();
    for i in (0..lines.len()).rev() {
        // What the lines below take up again: what the next one does, and of what those after
        // it do only what is within that.
        let keep = if below.same == 0 { 0 } else { below.keep & ((1 << below.same) - 1) | 1 << below.same };
        let same = if i == 0 { 0 } else { common(&lines[i - 1], &lines[i]) };
        below = Share { same, idle: idle(&lines[i].stages), keep };
        out[i] = below;
    }
    out.into()
}

/// With how many of the same stages two lines begin. (The last one is the command itself.)
fn common(a: &Line, b: &Line) -> u8 {
    let most = a.stages.len().min(b.stages.len()).saturating_sub(1).min(MOST);
    if most == 0 {
        return 0;
    }
    let same_text = a.text.chars().zip(b.text.chars()).take_while(|(a, b)| a == b).count();
    let alike = |(a, b): &(&Stage, &Stage)| a.end == b.end && a.end <= same_text && a.root == b.root && a.nodes == b.nodes && needs(a).is_some();
    let n = a.stages.iter().zip(&b.stages[..]).take(most).take_while(alike).count();
    // (`run` at the end adds nothing.)
    a.stages[..n].iter().rposition(|s| s.step == Step::Modifier).map_or(0, |i| i as u8 + 1)
}

fn idle(stages: &[Stage]) -> u8 {
    let mut n = 0;
    for s in &stages[..stages.len() - 1] {
        match s.step {
            Step::Pass => {}
            Step::Modifier => n += 1,
            // `return run` for nobody ends there, and the function goes on.
            Step::Return => break,
            Step::Functions => return NEVER,
        }
    }
    n.min(NEVER as usize - 1) as u8
}

/// What a part of `execute` depends on besides the sources it is given, if that is all that it
/// depends on and it changes nothing itself.
fn needs(st: &Stage) -> Option<Kinds> {
    match st.step {
        Step::Pass => return st.own.is_none().then_some(0),
        Step::Modifier => {}
        Step::Return | Step::Functions => return None,
    }
    let word = |i: usize| st.words.get(i).copied().unwrap_or("");
    let own = match (word(1), word(2)) {
        // (Where somebody is, and the eyes that local coordinates and `facing` start from.)
        ("as" | "at" | "on" | "positioned" | "rotated" | "facing" | "anchored", _) => WORLD,
        ("align" | "in", _) => 0,
        ("store", _) => match word(3) {
            "score" => SCORES,
            "storage" => 0,
            _ => WORLD,
        },
        ("if" | "unless", "score") => SCORES,
        ("if" | "unless", "dimension") => 0,
        ("if" | "unless", "data") => match word(3) {
            "storage" => STORAGE,
            _ => WORLD | TAGS,
        },
        ("if" | "unless", "block" | "blocks" | "biome" | "entity" | "loaded" | "items" | "slots") => WORLD,
        // `summon`; `if predicate` may throw dice, `if stopwatch` looks at the clock.
        _ => return None,
    };
    let mut all = own;
    for (_, arg) in &st.args {
        all |= match arg {
            Arg::Entity(s) | Arg::Profiles(s) | Arg::ScoreHolder(ScoreHolder::Selector(s)) => of_selector(s)?,
            Arg::ScoreHolder(ScoreHolder::Uuid(..)) => WORLD,
            Arg::ScoreHolder(ScoreHolder::All) => SCORES,
            _ => 0,
        };
    }
    Some(all)
}

pub(super) fn all_needs(stages: &[Stage]) -> Kinds {
    stages.iter().fold(0, |all, s| all | needs(s).unwrap_or(ALL))
}

fn of_selector(s: &Selector) -> Option<Kinds> {
    if s.order == Order::Random {
        return None;
    }
    let mut all = WORLD;
    for f in &s.filters {
        all |= match f {
            Filter::Tag(..) | Filter::Nbt(..) => TAGS,
            Filter::Scores(_) => SCORES,
            Filter::Predicate(..) => return None,
            Filter::Name(..) | Filter::Gamemode(..) | Filter::Team(..) | Filter::Type(..) | Filter::TypeTag(..) | Filter::Advancements(_) => 0,
        };
    }
    Some(all)
}

/// What the last stage of a command may change. (What `execute store` changes: `Store::changes`.)
pub(super) fn changes(st: &Stage) -> Kinds {
    if st.own.is_some() {
        return ALL;
    }
    let word = |i: usize| st.words.get(i).copied().unwrap_or("");
    match (word(0), word(1), word(2)) {
        ("execute" | "particle" | "playsound" | "stopsound" | "tellraw" | "title" | "schedule", ..) => 0,
        // (What is in a function stamps for itself.)
        ("function" | "return", ..) => 0,
        ("data", "get", _) | ("bossbar", "get" | "set", _) | ("random", "value" | "roll", _) => 0,
        ("scoreboard", "players", "get" | "list") | ("scoreboard", "objectives", "list") => 0,
        ("scoreboard", ..) => SCORES,
        ("data", "merge" | "modify" | "remove", "storage") => STORAGE,
        ("tag", ..) => TAGS,
        _ => ALL,
    }
}

impl super::execute::StoreTarget {
    pub(super) fn changes(&self) -> Kinds {
        use super::data::DataTarget;
        match self {
            Self::Score { .. } => SCORES,
            Self::Bossbar { .. } => 0,
            Self::Nbt { target: DataTarget::Storage(_), .. } => STORAGE,
            Self::Nbt { .. } | Self::CommandBlock => ALL,
        }
    }
}

/// What a beginning came to.
pub(super) struct Kept {
    /// Of how many stages it is.
    pub stages: u8,
    pub forked: bool,
    /// What it takes off the quota.
    pub cost: u8,
    needs: Kinds,
    made: Stamps,
    pub sources: Vec<Source>,
}

/// The beginnings that lines further down in a function share, each longer than the one before.
#[derive(Default)]
pub(super) struct Keeper(SmallVec<[Kept; 2]>);

impl Keeper {
    /// The longest one that a line with this share begins with and that still holds. What is of
    /// no more use is handed to `done`.
    pub fn find(&mut self, share: Share, now: &Stamps, mut done: impl FnMut(Vec<Source>)) -> Option<&Kept> {
        while let Some(k) = self.0.last() {
            if k.stages <= share.same && (0..4).all(|i| k.needs >> i & 1 == 0 || k.made[i] == now[i]) {
                break;
            }
            done(self.0.pop().expect("there is one").sources);
        }
        self.0.last()
    }

    pub fn take(&mut self) -> Option<Kept> {
        self.0.pop()
    }

    /// After how many stages nobody was left.
    pub fn nobody(&self) -> Option<u8> {
        self.0.last().filter(|k| k.sources.is_empty()).map(|k| k.stages)
    }

    /// Whether a line further down wants what the first `n` stages come to.
    #[inline]
    pub fn wants(&self, share: Share, n: u32) -> bool {
        n <= MOST as u32 && share.keep >> n & 1 != 0 && self.0.last().is_none_or(|k| (k.stages as u32) < n)
    }

    pub fn put(&mut self, stages: &[Stage], needs: Kinds, forked: bool, now: Stamps, sources: Vec<Source>) {
        let cost = stages.iter().filter(|s| s.step == Step::Modifier).count() as u8;
        self.0.push(Kept { stages: stages.len() as u8, forked, cost, needs, made: now, sources });
    }

    pub fn empty(&mut self, mut done: impl FnMut(Vec<Source>)) {
        while let Some(k) = self.0.pop() {
            done(k.sources);
        }
    }
}
