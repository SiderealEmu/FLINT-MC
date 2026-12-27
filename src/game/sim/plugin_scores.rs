//! The game's own scores and teams, for plugins (plugin API 0.47): what `/scoreboard` and
//! `/team` show and change. Names and texts were checked before (`words::check_board`).

use super::commands::{Holder, Objective, Team, valid_criteria};
use super::*;
use crate::plugin as pl;
use crate::text::Text;
use pl::{TeamSide, TextColour};

/// The rules about whom a team's names, deaths and pushes are for, by what they are called:
/// the first two are for both, then those for the own team and for the others.
const SEEN: [&str; 4] = ["always", "never", "hideForOtherTeams", "hideForOwnTeam"];
/// (`pushOtherTeams` shoves nobody but its own, whatever it is called.)
const PUSHED: [&str; 4] = ["always", "never", "pushOtherTeams", "pushOwnTeam"];
const SIDES: [TeamSide; 4] = [TeamSide::Everyone, TeamSide::Nobody, TeamSide::OwnTeam, TeamSide::OtherTeams];

fn side(rule: &str, rules: [&str; 4]) -> TeamSide {
    SIDES[rules.iter().position(|r| *r == rule).unwrap_or(0)]
}

fn rule(side: TeamSide, rules: [&str; 4]) -> String {
    rules[SIDES.iter().position(|s| *s == side).unwrap_or(0)].to_string()
}

fn api_team(t: &Team) -> pl::Team {
    pl::Team {
        name: t.name.clone(),
        display: t.display.to_legacy(),
        colour: TextColour::of(t.color),
        prefix: t.prefix.to_legacy(),
        suffix: t.suffix.to_legacy(),
        friendly_fire: t.friendly_fire,
        see_invisible: t.see_friendly_invisibles,
        name_tags: side(&t.nametag, SEEN),
        death_messages: side(&t.death_messages, SEEN),
        pushes: side(&t.collision, PUSHED),
    }
}

/// A text a plugin gave, unless it says what is there already: an owner's words with more in
/// them than codes can say (translated ones, words to click on) stay as they are then.
fn text(new: &str, now: &mut Text) {
    if now.to_legacy() != new {
        *now = if new.is_empty() { Text::empty() } else { Text::plain(new) };
    }
}

impl Sim {
    pub(super) fn plug_objectives(&self) -> Vec<pl::Objective> {
        let one = |o: &Objective| pl::Objective { name: o.name.clone(), display: o.display.to_legacy(), criteria: o.criteria.clone(), hearts: o.hearts };
        self.cmd.scores.objectives.iter().map(one).collect()
    }

    pub(super) fn plug_set_objective(&mut self, new: &pl::Objective) -> Result<(), String> {
        if let Some(i) = self.cmd.scores.objectives.iter().position(|o| o.name == new.name) {
            let o = &mut self.cmd.scores.objectives[i];
            if o.criteria != new.criteria {
                return Err(format!("{} counts {} already: remove it first to have it count {}", o.name, o.criteria, new.criteria));
            }
            let before = (o.display.clone(), o.hearts);
            text(&new.display, &mut o.display);
            o.hearts = new.hearts;
            if before != (o.display.clone(), o.hearts) {
                self.objective_changed(i);
            }
            return Ok(());
        }
        if !valid_criteria(&new.criteria) {
            return Err(format!("nothing is called \"{}\" that could be counted", new.criteria));
        }
        self.add_objective(Objective { hearts: new.hearts, ..Objective::new(new.name.clone(), new.criteria.clone(), Text::plain(new.display.as_str())) });
        Ok(())
    }

    fn has_objective(&self, name: &str) -> Result<&Objective, String> {
        self.cmd.scores.objective(name).ok_or_else(|| format!("there is no objective {name}: it has to be made first"))
    }

    pub(super) fn plug_show_objective(&mut self, place: pl::ScorePlace, name: Option<&str>) -> Result<(), String> {
        if let Some(n) = name {
            self.has_objective(n)?;
        }
        let slot = match place {
            pl::ScorePlace::PlayerList => 0,
            pl::ScorePlace::Sidebar => 1,
            pl::ScorePlace::BelowName => 2,
        };
        if self.cmd.scores.slots()[slot].as_deref() != name {
            self.set_display_slot(slot, name.map(str::to_string));
        }
        Ok(())
    }

    /// Set somebody's score, or add to it: what it is now.
    pub(super) fn plug_set_score(&mut self, holder: &str, name: &str, value: i32, add: bool) -> Result<i32, String> {
        let o = self.has_objective(name)?;
        if o.read_only {
            return Err(format!("only the game counts {name} ({})", o.criteria));
        }
        let holder = Holder::of(holder);
        let value = if add { self.cmd.scores.score(&holder, name).unwrap_or(0).wrapping_add(value) } else { value };
        self.set_score(&holder, name, value);
        Ok(value)
    }

    pub(super) fn plug_reset_score(&mut self, holder: &str, name: &str) -> bool {
        let holder = Holder::of(holder);
        let had = self.cmd.scores.score(&holder, name).is_some();
        self.reset_score(&holder, name);
        had
    }

    pub(super) fn plug_scores(&self, name: &str) -> Vec<(String, i32)> {
        let Some(o) = self.cmd.scores.objective(name) else { return Vec::new() };
        let mut all: Vec<(String, i32)> = o.scores.iter().map(|(who, s)| (who.to_string(), s.value)).collect();
        all.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all
    }

    pub(super) fn plug_teams(&self) -> Vec<pl::Team> {
        self.cmd.scores.sides.teams.iter().map(api_team).collect()
    }

    pub(super) fn plug_set_team(&mut self, new: &pl::Team) {
        let there = self.cmd.scores.team(&new.name).cloned();
        let mut t = there.clone().unwrap_or_else(|| Team::new(&new.name, None));
        text(&new.display, &mut t.display);
        text(&new.prefix, &mut t.prefix);
        text(&new.suffix, &mut t.suffix);
        t.color = new.colour.map_or(16, TextColour::number);
        t.friendly_fire = new.friendly_fire;
        t.see_friendly_invisibles = new.see_invisible;
        t.nametag = rule(new.name_tags, SEEN);
        t.death_messages = rule(new.death_messages, SEEN);
        t.collision = rule(new.pushes, PUSHED);
        match there {
            None => self.add_team(t),
            Some(old) if old == t => {}
            Some(_) => {
                if let Some(old) = self.team_mut(&new.name) {
                    *old = t;
                }
                self.team_changed(&new.name);
            }
        }
    }

    pub(super) fn plug_join_team(&mut self, holder: &str, team: &str) -> Result<(), String> {
        if self.cmd.scores.team(team).is_none() {
            return Err(format!("there is no team {team}: it has to be made first"));
        }
        self.join_team(holder, team);
        Ok(())
    }
}
