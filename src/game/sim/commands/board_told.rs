//! The scoreboard of a world that runs on several machines (`crate::cluster`).
//!
//! Each machine has all of it, and changes it at once when something happens there: a player dies, a command
//! block counts. What has changed is told after the tick, always as it is by then. The lead hears it in some order
//! and passes it on in that order, which is what holds in the end: a machine that is still to hear back about a
//! score of its own does not look at what others say of it before that.

use super::scoreboard::{Objective, Score, Scoreboard, Team};
use super::*;
use crate::cluster::owners::{LEAD, Machine};
use crate::nbt::Tag;
use std::collections::{BTreeMap, BTreeSet};

/// Something that has changed. In this order it is done elsewhere.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub enum What {
    /// All scores of a holder were taken away.
    Holder(String),
    /// An objective was taken away. (There may be a new one of that name.)
    Gone(String),
    Objective(String),
    Slot(u8),
    /// By objective and holder.
    Score(String, String),
    Team(String),
    /// Which team somebody is on.
    Member(String),
}

/// How it is now.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Is {
    /// There is none.
    Nothing,
    Objective { criteria: String, display: Text, hearts: bool, auto: bool, format: Option<Tag> },
    Shows(String),
    Score { value: i32, locked: bool, display: Option<Text>, format: Option<Tag> },
    Team(Box<Team>),
    On(String),
}

/// What one machine tells of its scoreboard.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Told {
    pub from: Machine,
    /// There is nothing but this.
    pub whole: bool,
    pub all: Vec<(What, Is)>,
}

/// What a machine keeps for that.
#[derive(Default)]
pub(in crate::game::sim) struct Changes {
    new: BTreeSet<What>,
    /// What the lead has been told and has not said back yet, and how often.
    under_way: BTreeMap<What, u32>,
}

impl Scoreboard {
    /// This has changed, if anybody else wants to know.
    pub fn note(&mut self, what: impl FnOnce() -> What) {
        if let Some(c) = &mut self.changes {
            c.new.insert(what());
        }
    }

    fn now(&self, what: &What) -> Is {
        match what {
            What::Holder(_) | What::Gone(_) => None,
            What::Objective(n) => self.objective(n).map(|o| Is::Objective { criteria: o.criteria.clone(), display: o.display.clone(), hearts: o.hearts, auto: o.display_auto_update, format: o.format.clone() }),
            What::Slot(i) => self.slots()[*i as usize].clone().map(Is::Shows),
            What::Score(o, h) => self.entry(&Holder::of(h), o).map(|s| Is::Score { value: s.value, locked: s.locked, display: s.display().cloned(), format: s.format().cloned() }),
            What::Team(n) => self.team(n).map(|t| Is::Team(Team { members: Vec::new(), ..t.clone() }.into())),
            What::Member(h) => self.team_of(h).map(|t| Is::On(t.name.clone())),
        }
        .unwrap_or(Is::Nothing)
    }

    /// All there is.
    fn everything(&self) -> BTreeSet<What> {
        let mut all: BTreeSet<What> = (0..self.slots().len() as u8).map(What::Slot).collect();
        for o in &self.objectives {
            all.insert(What::Objective(o.name.clone()));
            all.extend(o.scores.keys().map(|h| What::Score(o.name.clone(), h.to_string())));
        }
        for t in &self.sides.teams {
            all.insert(What::Team(t.name.clone()));
            all.extend(t.members.iter().map(|m| What::Member(m.clone())));
        }
        all
    }
}

impl Sim {
    /// From now on the other machines hear of what changes, or (again) nobody does.
    pub(in crate::game::sim) fn tells_scores(&mut self, does: bool) {
        let c = &mut self.cmd.scores.changes;
        if does != c.is_some() {
            *c = does.then(Changes::default);
        }
    }

    /// The whole scoreboard, for a machine that has just come.
    pub(in crate::game::sim) fn all_scores(&self) -> Told {
        let b = &self.cmd.scores;
        Told { from: LEAD, whole: true, all: b.everything().into_iter().map(|w| (b.now(&w), w)).map(|(is, w)| (w, is)).collect() }
    }

    /// What has changed since the last time.
    pub(in crate::game::sim) fn new_scores(&mut self, me: Machine) -> Option<Told> {
        let c = self.cmd.scores.changes.as_mut().filter(|c| !c.new.is_empty())?;
        let new = std::mem::take(&mut c.new);
        if me != LEAD {
            new.iter().for_each(|w| *c.under_way.entry(w.clone()).or_default() += 1);
        }
        let b = &self.cmd.scores;
        Some(Told { from: me, whole: false, all: new.into_iter().map(|w| (b.now(&w), w)).map(|(is, w)| (w, is)).collect() })
    }

    /// Another machine's scores have changed, or the lead says what is so now.
    pub(in crate::game::sim) fn scores_told(&mut self, me: Machine, told: &Told) {
        let Some(mut c) = self.cmd.scores.changes.take() else { return };
        if told.from == me {
            for (w, _) in &told.all {
                if let Some(n) = c.under_way.get_mut(w) {
                    *n -= 1;
                    if *n == 0 {
                        c.under_way.remove(w);
                    }
                }
            }
            self.cmd.scores.changes = Some(c);
            return;
        }
        // (What is told from here comes later, and holds.)
        let ours = |w: &What| me != LEAD && (c.under_way.contains_key(w) || c.new.contains(w));
        if told.whole {
            let named: BTreeSet<&What> = told.all.iter().map(|(w, _)| w).collect();
            let gone: Vec<What> = self.cmd.scores.everything().into_iter().filter(|w| !named.contains(w) && !ours(w)).collect();
            gone.iter().for_each(|w| self.score_is(w, &Is::Nothing));
        }
        for (w, is) in told.all.iter().filter(|(w, _)| !ours(w)) {
            self.score_is(w, is);
        }
        self.cmd.scores.changes = Some(c);
    }

    /// One thing is like this now. The players here hear of it if that is new.
    fn score_is(&mut self, what: &What, is: &Is) {
        if !matches!(what, What::Holder(_) | What::Gone(_)) && self.cmd.scores.now(what) == *is {
            return;
        }
        match (what, is) {
            (What::Holder(h), _) => self.reset_all_scores(&Holder::of(h)),
            (What::Gone(n), _) | (What::Objective(n), Is::Nothing) => _ = self.drop_objective(n),
            (What::Objective(n), Is::Objective { criteria, display, hearts, auto, format }) => {
                let at = match self.cmd.scores.place(n) {
                    Some(at) if self.cmd.scores.objectives[at].criteria == *criteria => Some(at),
                    Some(_) => {
                        self.drop_objective(n);
                        None
                    }
                    None => None,
                };
                let like = |o: &mut Objective| {
                    (o.display, o.hearts, o.display_auto_update, o.format) = (display.clone(), *hearts, *auto, format.clone());
                };
                match at {
                    Some(at) => {
                        like(&mut self.cmd.scores.objectives[at]);
                        self.objective_changed(at);
                    }
                    None => {
                        let mut o = Objective::new(n.clone(), criteria.clone(), display.clone());
                        like(&mut o);
                        self.add_objective(o);
                    }
                }
            }
            (What::Slot(i), Is::Shows(n)) => self.set_display_slot(*i as usize, Some(n.clone())),
            (What::Slot(i), _) => self.set_display_slot(*i as usize, None),
            (What::Score(o, h), Is::Score { value, locked, display, format }) => {
                let Some(at) = self.cmd.scores.place(o) else { return };
                let h = Holder::of(h);
                self.cmd.scores.score_in(at, &h, |s, _| {
                    *s = Score { value: *value, locked: *locked, look: None };
                    s.set_display(display.clone());
                    s.set_format(format.clone());
                });
                self.score_changed(at, &h);
            }
            (What::Score(o, h), _) => self.reset_score(&Holder::of(h), o),
            (What::Team(n), Is::Team(new)) => match self.team_mut(n) {
                Some(t) => {
                    *t = Team { members: std::mem::take(&mut t.members), ..(**new).clone() };
                    self.team_changed(n);
                }
                None => self.add_team((**new).clone()),
            },
            (What::Team(n), _) => _ = self.drop_team(n),
            (What::Member(h), Is::On(team)) => _ = self.join_team(h, team),
            (What::Member(h), _) => _ = self.leave_team(h),
            _ => {}
        }
    }
}
