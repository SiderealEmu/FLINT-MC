//! What data packs do most, sums with scores, without a detour: nobody is told of it in a function,
//! so there is nothing to put into words, and whoever a line names is looked up as it stands there.
//! Whatever is not as simple as that goes the long way, which knows every case and every mistake.

use super::scores::{floor_div, floor_mod};
use super::*;
use crate::command::args::{Operation, ScoreHolder};
use crate::command::dispatch::Step;
use crate::command::selector::in_range;

/// What the parts of a line before its command do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::game::sim) enum Gates {
    /// Other things too, or there are none.
    #[default]
    Not,
    /// They only decide whether it runs: `if` and `unless`.
    Any,
    /// The same, and they look at nothing but scores: asked again as fast as an answer is found
    /// that was kept.
    Scores,
}

impl Gates {
    pub fn of(stages: &[Arc<Stage>]) -> Gates {
        let Some((_, first)) = stages.split_last() else { return Gates::Not };
        let mut gates = first.iter().filter(|s| s.step != Step::Pass).peekable();
        if gates.peek().is_none() || first.iter().any(|s| s.own.is_some()) {
            return Gates::Not;
        }
        gates.fold(Gates::Scores, |so_far, s| match so_far {
            Gates::Not => Gates::Not,
            _ if !s.is_condition() => Gates::Not,
            Gates::Scores if s.words.get(2) == Some(&"score") => Gates::Scores,
            _ => Gates::Any,
        })
    }
}

/// What runs a command that is done here.
pub(super) fn runner(st: &Stage) -> Option<Runner> {
    if st.own.is_some() {
        return None;
    }
    let ["scoreboard", "players", op, ..] = st.words[..] else { return None };
    Some(match op {
        "set" => |s, a, src| s.quick_sum(a, src, |_, n| n),
        "add" => |s, a, src| s.quick_sum(a, src, i32::wrapping_add),
        "remove" => |s, a, src| s.quick_sum(a, src, i32::wrapping_sub),
        "operation" => Sim::quick_operation,
        "get" => Sim::quick_get,
        _ => return None,
    })
}

/// What an operation makes of two scores; nothing where it would divide by 0. (`><` is for those
/// who have both scores at hand.)
pub(super) fn reckon(op: Operation, a: i32, b: i32) -> Option<i32> {
    Some(match op {
        Operation::Set | Operation::Swap => b,
        Operation::Add => a.wrapping_add(b),
        Operation::Sub => a.wrapping_sub(b),
        Operation::Mul => a.wrapping_mul(b),
        Operation::Div | Operation::Mod if b == 0 => return None,
        Operation::Div => floor_div(a, b),
        Operation::Mod => floor_mod(a, b),
        Operation::Min => a.min(b),
        Operation::Max => a.max(b),
    })
}

impl Sim {
    /// An objective whose scores a command may change without a look at who has them.
    fn plain_objective(&self, name: &str) -> Option<usize> {
        let at = self.cmd.scores.place(name)?;
        let o = &self.cmd.scores.objectives[at];
        (!o.read_only && !o.display_auto_update).then_some(at)
    }

    /// `/scoreboard players set|add|remove`.
    fn quick_sum(&mut self, a: &Args, src: &Source, sum: fn(i32, i32) -> i32) -> CResult<i32> {
        if src.silent
            && let [(_, Arg::ScoreHolder(who)), (_, Arg::Str(objective)), (_, Arg::Int(n))] = &a.st.args[..]
            && let Some(at) = self.plain_objective(objective)
            && let Some(who) = self.sure(who, src)
        {
            let (value, changed) = self.cmd.scores.score_in(at, &who, |s, new| {
                let value = sum(s.value, *n);
                (value, (std::mem::replace(&mut s.value, value) != value) | new)
            });
            if changed {
                self.score_changed(at, &who);
            }
            return Ok(value);
        }
        self.cmd_scoreboard(a, src)
    }

    /// `/scoreboard players operation`, where both have a score already.
    fn quick_operation(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        if src.silent
            && let [(_, Arg::ScoreHolder(who)), (_, Arg::Str(objective)), (_, Arg::Op(op)), (_, Arg::ScoreHolder(by)), (_, Arg::Str(from))] = &a.st.args[..]
            && *op != Operation::Swap
            && let Some(at) = self.plain_objective(objective)
            && let Some(Some(by)) = self.score_named(by, from, src)
            && let Some(who) = self.sure(who, src)
            && let Some(Some((value, changed))) = self.cmd.scores.objectives[at].scores.change(&who, |s| {
                let value = reckon(*op, s.value, by)?;
                Some((value, std::mem::replace(&mut s.value, value) != value))
            })
        {
            if changed {
                self.cmd.scores.score_noted(at, &who);
                self.score_changed(at, &who);
            }
            return Ok(value);
        }
        self.cmd_scoreboard(a, src)
    }

    /// `/scoreboard players get`.
    fn quick_get(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        if src.silent
            && let [(_, Arg::ScoreHolder(who)), (_, Arg::Str(objective))] = &a.st.args[..]
            && let Some(Some(value)) = self.score_named(who, objective, src)
        {
            return Ok(value);
        }
        self.cmd_scoreboard(a, src)
    }

    /// The score of someone a line names, if there is one; None: not to be said so simply.
    #[inline]
    fn score_named(&self, who: &ScoreHolder, objective: &str, src: &Source) -> Option<Option<i32>> {
        let o = self.cmd.scores.objective(objective)?;
        let who = self.sure(who, src)?;
        Some(o.scores.get(&*who).map(|s| s.value))
    }

    /// Whether a source goes on after `if score` or `unless score`, where both are named.
    pub(super) fn score_holds(&self, st: &Stage, src: &Source) -> Option<bool> {
        let ["execute", word, "score", _, _, how, ..] = st.words[..] else { return None };
        let holds = match &st.args[..] {
            [(_, Arg::ScoreHolder(who)), (_, Arg::Str(objective)), (_, Arg::IntRange(range))] => {
                self.score_named(who, objective, src)?.is_some_and(|v| in_range(range, v as i64))
            }
            [(_, Arg::ScoreHolder(who)), (_, Arg::Str(objective)), (_, Arg::ScoreHolder(other)), (_, Arg::Str(theirs))] => {
                // (Nobody to compare with is a mistake, also when the first has no score.)
                let (first, second) = (self.score_named(who, objective, src)?, self.score_named(other, theirs, src)?);
                first.zip(second).is_some_and(|(v, other)| match how {
                    "<" => v < other,
                    "<=" => v <= other,
                    ">" => v > other,
                    ">=" => v >= other,
                    _ => v == other,
                })
            }
            _ => return None,
        };
        Some(holds == (word == "if"))
    }
}
