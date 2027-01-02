//! `/scoreboard`, `/team` and `/trigger`, the packets clients get when scores and teams
//! change (vanilla `ServerScoreboard`), and the scores players' stats keep up to date.

use super::board_told::What;
use super::command_out::{CmdEvent, TeamInfo};
use super::scoreboard::{Objective, SLOTS, Score, Team};
use super::holder::Holder;
use super::*;
use crate::command::args::{Operation, ScoreHolder, TEAM_COLORS};
use crate::nbt::{Compound, Tag};
use smallvec::SmallVec;

/// Criteria whose scores only the game sets.
pub(in crate::game::sim) const READ_ONLY: [&str; 6] = ["health", "food", "air", "armor", "xp", "level"];
/// What vanilla's console says when a command sets such a score, which no player is told.
pub(super) const READ_ONLY_SCORE: &str = "Cannot modify read-only score";

/// Vanilla `ObjectiveCriteria` names a scoreboard accepts.
pub(in crate::game::sim) fn valid_criteria(c: &str) -> bool {
    crate::game::stats::criteria_name(c).is_ok()
}

fn visibility_id(s: &str) -> u8 {
    match s {
        "never" => 1,
        "hideForOtherTeams" | "pushOtherTeams" => 2,
        "hideForOwnTeam" | "pushOwnTeam" => 3,
        _ => 0,
    }
}

impl Sim {
    // ---------------------------------------------------------------- display names

    /// A score holder's name in feedback (`ScoreHolder.getFeedbackDisplayName`): an online
    /// player's or entity's display name with its scoreboard name on hover, else plain text.
    pub(in crate::game::sim) fn holder_display(&mut self, holder: &Holder) -> Text {
        let id = match holder {
            Holder::Entity(u) => self.ent_by_uuid_anywhere(*u),
            Holder::Name(name) => match self.player_by_name(name) {
                Some(id) => Some(id),
                None => uuid::Uuid::parse_str(name).ok().and_then(|u| self.ent_by_uuid_anywhere(u)),
            },
        };
        let name = Text::plain(holder.to_string());
        match id {
            Some(id) => self.display_name(id).hover(name),
            None => name,
        }
    }

    /// `[Display name]` with the objective's name on hover.
    pub(in crate::game::sim) fn objective_text(o: &Objective) -> Text {
        Text::tr("chat.square_brackets", vec![o.display.clone().hover(Text::plain(o.name.clone()))])
    }

    fn objective_named(&self, name: &str) -> Text {
        self.cmd.scores.objective(name).map(Self::objective_text).unwrap_or_else(|| Text::plain(name))
    }

    /// `[Display name]` in the team colour, inserting and showing the team's name.
    pub(super) fn team_text(t: &Team) -> Text {
        let inner = t.display.clone().insertion(&t.name).hover(Text::plain(t.name.clone()));
        let out = Text::tr("chat.square_brackets", vec![inner]);
        if t.color < 16 {
            out.color(TEAM_COLORS[t.color as usize])
        } else {
            out
        }
    }

    // ---------------------------------------------------------------- scores and packets

    pub(in crate::game::sim) fn add_objective(&mut self, o: Objective) {
        self.cmd.scores.add(o);
    }

    /// `removeObjective`: the one that was there.
    pub(in crate::game::sim) fn drop_objective(&mut self, name: &str) -> Option<Objective> {
        let gone = Self::objective_event(self.cmd.scores.objective(name)?, 1);
        if self.tracked(name) {
            self.sb_send(gone);
        }
        for i in 0..SLOTS.len() {
            if self.cmd.scores.slots()[i].as_deref() == Some(name) {
                self.cmd.scores.show(i, None);
            }
        }
        self.cmd.scores.take(name)
    }

    pub(in crate::game::sim) fn add_team(&mut self, tm: Team) {
        let ev = CmdEvent::Team { name: tm.name.clone(), method: 0, info: Some(Self::team_info(&tm)), members: Vec::new() };
        self.cmd.scores.team_order.insert(&tm.name);
        self.cmd.scores.note(|| What::Team(tm.name.clone()));
        self.cmd.scores.sides().teams.push(tm);
        self.cmd.scores.dirty = true;
        self.sb_send(ev);
    }

    /// `removePlayerTeam`: the one that was there.
    pub(in crate::game::sim) fn drop_team(&mut self, name: &str) -> Option<Team> {
        let tm = self.cmd.scores.drop_team(name)?;
        self.sb_send(CmdEvent::Team { name: name.to_string(), method: 1, info: None, members: Vec::new() });
        for m in &tm.members {
            self.sync_team(m);
            self.waypoint_team_changed(m);
        }
        Some(tm)
    }

    /// Shown in a display slot, so clients hear about its scores.
    fn tracked(&self, obj: &str) -> bool {
        self.cmd.scores.slots().iter().any(|s| s.as_deref() == Some(obj))
    }

    fn sb_send(&self, ev: CmdEvent) {
        self.broadcast(Event::Cmd(Arc::new(ev)));
    }

    fn objective_event(o: &Objective, method: u8) -> CmdEvent {
        CmdEvent::Objective { name: o.name.clone(), method, display: o.display.clone(), hearts: o.hearts, format: o.format.clone() }
    }

    fn score_event(holder: &Holder, obj: &str, s: &Score) -> CmdEvent {
        CmdEvent::Score { holder: holder.to_string(), objective: obj.to_string(), value: s.value, display: s.display().cloned(), format: s.format().cloned() }
    }

    /// The display name `display_auto_update` copies into a score, if the holder has one.
    fn auto_display(&mut self, holder: &Holder) -> Option<Text> {
        let id = match holder {
            Holder::Entity(u) => self.ent_by_uuid_anywhere(*u),
            Holder::Name(name) => self.player_by_name(name),
        }?;
        Some(self.display_name(id))
    }

    /// Change a score (vanilla `getOrCreatePlayerScore` and `ScoreAccess.set`) in the objective
    /// at a place in the list: made as 0 if there is none; the display name is copied for
    /// auto-updating objectives, and clients hear of any change.
    pub(super) fn change_score(&mut self, at: usize, holder: &Holder, f: impl FnOnce(i32) -> i32) -> i32 {
        let auto = if self.cmd.scores.objectives[at].display_auto_update { self.auto_display(holder) } else { None };
        let (value, changed) = self.cmd.scores.score_in(at, holder, |s, new| {
            let value = f(s.value);
            (value, s.write(value, auto) | new)
        });
        if changed {
            self.score_changed(at, holder);
        }
        value
    }

    /// `ScoreAccess.set`; `new`: the score was only just made, so clients do not know it.
    fn write_score(&mut self, at: usize, holder: &Holder, value: i32, new: bool) {
        let auto = if self.cmd.scores.objectives[at].display_auto_update { self.auto_display(holder) } else { None };
        if self.cmd.scores.score_in(at, holder, |s, _| s.write(value, auto)) | new {
            self.score_changed(at, holder);
        }
    }

    /// `onScoreChanged`.
    pub(super) fn score_changed(&mut self, at: usize, holder: &Holder) {
        self.cmd.scores.dirty = true;
        let o = &self.cmd.scores.objectives[at];
        if o.shown
            && let Some(s) = o.scores.get(holder)
        {
            self.sb_send(Self::score_event(holder, &o.name, s));
        }
    }

    /// Set a score in an objective, if there is that one.
    pub(in crate::game::sim) fn set_score(&mut self, holder: &Holder, obj: &str, value: i32) {
        if let Some(at) = self.cmd.scores.place(obj) {
            self.change_score(at, holder, |_| value);
        }
    }

    /// `resetAllPlayerScores`.
    pub(super) fn reset_all_scores(&mut self, holder: &Holder) {
        if self.cmd.scores.forget(holder) && self.cmd.scores.slots().iter().any(Option::is_some) {
            self.sb_send(CmdEvent::ResetScore { holder: holder.to_string(), objective: None });
        }
    }

    /// `resetSinglePlayerScore`.
    pub(in crate::game::sim) fn reset_score(&mut self, holder: &Holder, obj: &str) {
        let Some((had, left)) = self.cmd.scores.place(obj).and_then(|at| self.cmd.scores.drop_score(at, holder)) else { return };
        if left == 0 {
            self.reset_all_scores(holder);
        } else if had && self.tracked(obj) {
            self.sb_send(CmdEvent::ResetScore { holder: holder.to_string(), objective: Some(obj.to_string()) });
        }
    }

    /// Everything clients need to start showing an objective.
    fn start_tracking(&self, obj: &str) -> Vec<CmdEvent> {
        let Some(o) = self.cmd.scores.objective(obj) else { return Vec::new() };
        let mut out = vec![Self::objective_event(o, 0)];
        for (i, s) in self.cmd.scores.slots().iter().enumerate() {
            if s.as_deref() == Some(obj) {
                out.push(CmdEvent::DisplayObjective { slot: i as u8, name: obj.to_string() });
            }
        }
        if !o.scores.is_empty() {
            let all = self.cmd.scores.holder_order.iter().map(Holder::of);
            out.extend(all.filter_map(|h| o.scores.get(&h).map(|s| Self::score_event(&h, obj, s))));
        }
        out
    }

    /// `ServerScoreboard.setDisplayObjective`.
    pub(in crate::game::sim) fn set_display_slot(&mut self, slot: usize, obj: Option<String>) {
        let was_tracked = obj.as_deref().is_some_and(|o| self.tracked(o));
        let old = self.cmd.scores.show(slot, obj.clone());
        if let Some(old) = old.filter(|o| Some(o) != obj.as_ref()) {
            if self.tracked(&old) {
                self.sb_send(CmdEvent::DisplayObjective { slot: slot as u8, name: obj.clone().unwrap_or_default() });
            } else if let Some(o) = self.cmd.scores.objective(&old) {
                self.sb_send(Self::objective_event(o, 1));
            }
        }
        if let Some(obj) = obj {
            if was_tracked {
                self.sb_send(CmdEvent::DisplayObjective { slot: slot as u8, name: obj });
            } else {
                for ev in self.start_tracking(&obj) {
                    self.sb_send(ev);
                }
            }
        }
    }

    pub(in crate::game::sim) fn team_info(t: &Team) -> TeamInfo {
        TeamInfo {
            display: t.display.clone(),
            flags: t.friendly_fire as u8 | (t.see_friendly_invisibles as u8) << 1,
            nametag: visibility_id(&t.nametag),
            collision: visibility_id(&t.collision),
            color: t.color,
            prefix: t.prefix.clone(),
            suffix: t.suffix.clone(),
        }
    }

    pub(in crate::game::sim) fn team_changed(&mut self, name: &str) {
        let Some(t) = self.cmd.scores.team(name) else { return };
        let ev = CmdEvent::Team { name: t.name.clone(), method: 2, info: Some(Self::team_info(t)), members: Vec::new() };
        let members = t.members.clone();
        self.cmd.scores.dirty = true;
        self.cmd.scores.note(|| What::Team(name.to_string()));
        self.sb_send(ev);
        self.tags_follow_teams(&members);
        for m in &members {
            self.waypoint_team_changed(m);
        }
    }

    pub(in crate::game::sim) fn team_mut(&mut self, name: &str) -> Option<&mut Team> {
        self.cmd.scores.sides().teams.iter_mut().find(|t| t.name == name)
    }

    /// `addPlayerToTeam`: false if already on it.
    pub(crate) fn join_team(&mut self, holder: &str, team: &str) -> bool {
        // (Who is on the team already leaves it and joins again in vanilla, and all players are
        // told both. It counts, but there is nothing to say: packs do this every tick with every mob.)
        if self.cmd.scores.team_of(holder).is_some_and(|t| t.name == team) {
            return true;
        }
        let left = self.tell_leaving(holder);
        if !self.cmd.scores.join(holder, team) {
            if left {
                self.sync_team(holder);
            }
            return false;
        }
        if !self.is_tagged(holder) {
            self.sb_send(CmdEvent::Team { name: team.to_string(), method: 3, info: None, members: vec![holder.to_string()] });
        }
        self.sync_team(holder);
        self.waypoint_team_changed(holder);
        true
    }

    /// `removePlayerFromTeam`: false if on no team.
    pub(in crate::game::sim) fn leave_team(&mut self, holder: &str) -> bool {
        let left = self.tell_leaving(holder);
        if left {
            self.sync_team(holder);
        }
        left
    }

    /// `leave_team`, but for `sync_team`.
    fn tell_leaving(&mut self, holder: &str) -> bool {
        let Some(name) = self.cmd.scores.leave(holder) else { return false };
        if !self.is_tagged(holder) {
            self.sb_send(CmdEvent::Team { name, method: 4, info: None, members: vec![holder.to_string()] });
        }
        self.waypoint_team_changed(holder);
        true
    }

    /// The scoreboard a joining player needs (vanilla `updateEntireScoreboard`).
    pub(in crate::game::sim) fn scoreboard_sync(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        for t in self.cmd.scores.teams_listed() {
            p.send(Event::Cmd(Arc::new(CmdEvent::Team { name: t.name.clone(), method: 0, info: Some(Self::team_info(t)), members: t.members.clone() })));
        }
        let mut done: Vec<&str> = Vec::new();
        for o in self.cmd.scores.slots().iter().flatten() {
            if done.contains(&o.as_str()) {
                continue;
            }
            done.push(o);
            for ev in self.start_tracking(o) {
                p.send(Event::Cmd(Arc::new(ev)));
            }
        }
    }

    /// The criteria that follow a player (health, food, air, armor, xp, level): vanilla
    /// `ServerPlayer.doTick` writes one when its value differs from what that player last
    /// saw, so a new objective fills in at the next change, and a respawned player (a new
    /// player in vanilla) writes them all again.
    pub(in crate::game::sim) fn update_stat_scores(&mut self) {
        let mut ids: Vec<i32> = self.players.all_ids().copied().filter(|&id| !self.has_ended(id)).collect();
        ids.retain(|id| self.players.get(id).is_some_and(|p| p.turn_ended != self.tick));
        ids.sort_unstable();
        ids.into_iter().for_each(|id| self.follow_player(id));
    }

    /// The same for one player.
    pub(in crate::game::sim) fn follow_player(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let gone = p.dead || p.portal.won_game;
        if std::mem::replace(&mut p.scores_of_dead, gone) && !gone {
            p.scores_seen = [i32::MIN; 6];
        }
        let v = p.scores_now();
        let last = std::mem::replace(&mut p.scores_seen, v);
        if last == v || !self.knows().map_or_else(|| self.cmd.scores.follows_players(), |s| s.player_objectives) {
            return;
        }
        let holder = self.score_name(id);
        for i in (0..6).filter(|&i| v[i] != last[i]) {
            let value = if i == 0 { f32::from_bits(v[0] as u32).ceil() as i32 } else { v[i] };
            for at in self.cmd.scores.with_criterion(READ_ONLY[i]).to_vec() {
                self.change_score(at, &holder, |_| value);
            }
        }
    }

    /// Add to every objective of a criteria for a holder (deaths, kills).
    pub(in crate::game::sim) fn add_criteria_score(&mut self, criteria: &str, holder: &Holder, n: i32) {
        for at in self.cmd.scores.with_criterion(criteria).to_vec() {
            self.change_score(at, holder, |v| v.wrapping_add(n));
        }
    }

    /// A removed mob left the list. Killed or discarded (vanilla `Scoreboard.entityRemoved`
    /// from `onDestroyed`), its scores and its place on a team go with it; a mob that was
    /// only saved away keeps both.
    pub(in crate::game::sim) fn scores_mob_gone(&mut self, id: i32, uuid: uuid::Uuid, on_team: bool) {
        if self.mobs.saved_away.remove(&id) || self.mobs.scoreless.remove(&id) || (!on_team && self.knows().map_or_else(|| self.cmd.scores.no_holders(), |s| s.no_holders)) {
            return;
        }
        self.reset_all_scores(&Holder::Entity(uuid));
        if !on_team {
            return;
        }
        let holder = uuid.to_string();
        if let Some(name) = self.cmd.scores.leave(&holder) {
            self.sb_send(CmdEvent::Team { name, method: 4, info: None, members: vec![holder] });
        }
    }

    /// `/kill` of something that is gone at once (a marker, a minecart): its scores go now.
    /// Those it is given after that, by a command that still runs as it, stay.
    pub(super) fn scores_killed(&mut self, id: i32) {
        let Some((uuid, on_team)) = self.mobs.list.get(&id).filter(|m| m.removed).map(|m| (m.uuid, m.team.is_some())) else { return };
        if !self.mobs.scoreless.contains(&id) {
            self.scores_mob_gone(id, uuid, on_team);
            self.mobs.scoreless.insert(id);
        }
    }

    /// A player died (`ServerPlayer.die`): every `deathCount` objective counts it.
    pub(in crate::game::sim) fn death_scores(&mut self, id: i32) {
        if self.cmd.scores.objectives.is_empty() {
            return;
        }
        let holder = self.score_name(id);
        self.add_criteria_score("deathCount", &holder, 1);
    }

    /// A player gets the credit for a kill (`ServerPlayer.awardKillScore`): the kill
    /// counts, a killed player counts again, and the team criteria follow the colours of
    /// the victim's team (for the killer) and of the killer's team (for the victim).
    pub(in crate::game::sim) fn kill_scores(&mut self, killer: i32, victim: i32) {
        if killer == victim || self.cmd.scores.objectives.is_empty() || !self.players.contains_key(&killer) {
            return;
        }
        let (k, v) = (self.score_name(killer), self.score_name(victim));
        self.add_criteria_score("totalKillCount", &k, 1);
        if self.players.contains_key(&victim) {
            self.add_criteria_score("playerKillCount", &k, 1);
        }
        // `handleTeamKill`: a team without a colour counts for nobody.
        for (source, target, prefix) in [(&k, &v, "teamkill."), (&v, &k, "killedByTeam.")] {
            if let Some(color) = self.cmd.scores.team_of(&target.to_string()).map(|t| t.color as usize).filter(|c| *c < 16) {
                let criteria = format!("{prefix}{}", crate::command::args::TEAM_COLORS[color]);
                self.add_criteria_score(&criteria, source, 1);
            }
        }
    }

    /// Whether any objective follows a statistic (a criterion with a `:`), so awarding
    /// stats can skip the scoreboard when none does.
    pub(in crate::game::sim) fn has_stat_objectives(&self) -> bool {
        self.knows().map_or_else(|| self.cmd.scores.follows_stats(), |s| s.stat_objectives)
    }

    /// A player's statistic changed (`ServerPlayer.awardStat` / `resetStat`): objectives
    /// whose criterion is that stat add `n`, or go back to 0 for None.
    pub(in crate::game::sim) fn stat_scores(&mut self, id: i32, stat: crate::game::stats::Stat, n: Option<i32>) {
        let at = self.cmd.scores.with_stat(stat).to_vec();
        if at.is_empty() {
            return;
        }
        let Some(holder) = self.players.get(&id).map(|p| Holder::Name(p.snap.name.clone())) else { return };
        for at in at {
            // (`ScoreAccess.reset` writes 0, it does not take the score away.)
            self.change_score(at, &holder, |v| n.map_or(0, |n| v.wrapping_add(n)));
        }
    }

    /// An objective argument whose scores commands may change (vanilla
    /// `getWritableObjective`): its place in the list.
    fn writable_objective(&self, a: &Args, name: &str) -> CResult<usize> {
        let at = self.objective_at(a, name)?;
        let o = &self.cmd.scores.objectives[at];
        if o.read_only {
            return Err(CmdError::tr("arguments.objective.readonly", vec![t(&o.name)]));
        }
        Ok(at)
    }

    /// An objective argument: its place in the list.
    pub(super) fn objective_at(&self, a: &Args, name: &str) -> CResult<usize> {
        let obj = a.str(name).unwrap_or("");
        self.cmd.scores.place(obj).ok_or_else(|| CmdError::tr("arguments.objective.notFound", vec![t(obj)]))
    }

    fn objective_arg(&self, a: &Args, name: &str) -> CResult<String> {
        self.objective_at(a, name).map(|at| self.cmd.scores.objectives[at].name.clone())
    }

    /// `objective_text` of the one at a place, for feedback: nothing if nobody hears it.
    fn objective_for(&self, src: &Source, at: usize) -> Text {
        if src.silent { Text::empty() } else { Self::objective_text(&self.cmd.scores.objectives[at]) }
    }

    fn team_arg(&self, a: &Args) -> CResult<String> {
        let name = a.str("team").unwrap_or("").to_string();
        if self.cmd.scores.team(&name).is_none() {
            return Err(CmdError::tr("team.notFound", vec![t(&name)]));
        }
        Ok(name)
    }

    /// Feedback from a holder tracker (vanilla `CommandResponseTracker` over score holders).
    fn holders_feedback(&mut self, a: &Args, src: &Source, items: &[(Holder, i32)], nonzero: bool, zero: Option<&'static str>, single: impl Fn(Text, i32) -> Text, multiple: impl Fn(usize, i32) -> Text) -> CResult<i32> {
        let total: i32 = items.iter().map(|i| i.1).sum();
        let counts = |i: &&(Holder, i32)| !nonzero || i.1 != 0;
        if let Some(e) = zero
            && !items.iter().any(|i| counts(&i))
        {
            return Err(CmdError::key(e));
        }
        if src.silent {
            return Ok(total);
        }
        let counted: Vec<&Holder> = items.iter().filter(counts).map(|i| &i.0).collect();
        // (Of everybody with a score, only the names are known.)
        let all = ["targets", "members"].iter().any(|k| matches!(a.get(k), Some(Arg::ScoreHolder(ScoreHolder::All))));
        let msg = match counted[..] {
            [one] if all => single(Text::plain(one.to_string()), total),
            [one] => single(self.holder_display(one), total),
            _ => multiple(counted.len(), total),
        };
        ok!(self, src, msg, true);
        Ok(total)
    }

    // ---------------------------------------------------------------- /scoreboard

    pub(super) fn cmd_scoreboard(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        match (p.get(1).copied().unwrap_or(""), p.get(2).copied().unwrap_or("")) {
            ("objectives", "list") => {
                let list: Vec<Text> = self.cmd.scores.objectives_listed().into_iter().map(Self::objective_text).collect();
                let n = list.len() as i32;
                if n == 0 {
                    ok!(self, src, Text::key("commands.scoreboard.objectives.list.empty"), false);
                } else {
                    ok!(self, src, Text::tr("commands.scoreboard.objectives.list.success", vec![t(n), Text::list(list)]), false);
                }
                Ok(n)
            }
            ("objectives", "add") => {
                let name = a.str("objective").unwrap_or("").to_string();
                let criteria = a.str("criteria").unwrap_or("dummy").to_string();
                if self.cmd.scores.objective(&name).is_some() {
                    return Err(CmdError::key("commands.scoreboard.objectives.add.duplicate"));
                }
                let display = a.text("displayName").cloned().unwrap_or_else(|| Text::plain(name.clone()));
                let display = self.resolve_text(&display, src, src.entity, 0)?;
                let o = Objective { hearts: criteria == "health", ..Objective::new(name, criteria, display) };
                let msg = Text::tr("commands.scoreboard.objectives.add.success", vec![Self::objective_text(&o)]);
                self.add_objective(o);
                ok!(self, src, msg, true);
                Ok(self.cmd.scores.objectives.len() as i32)
            }
            ("objectives", "remove") => {
                let name = self.objective_arg(a, "objective")?;
                let o = self.drop_objective(&name).expect("checked");
                ok!(self, src, Text::tr("commands.scoreboard.objectives.remove.success", vec![Self::objective_text(&o)]), true);
                Ok(self.cmd.scores.objectives.len() as i32)
            }
            ("objectives", "setdisplay") => {
                let slot_name = a.str("slot").unwrap_or("sidebar");
                let slot = SLOTS.iter().position(|s| *s == slot_name).unwrap_or(1);
                if a.has("objective") {
                    let name = self.objective_arg(a, "objective")?;
                    if self.cmd.scores.slots()[slot].as_deref() == Some(name.as_str()) {
                        return Err(CmdError::key("commands.scoreboard.objectives.display.alreadySet"));
                    }
                    let display = self.cmd.scores.objective(&name).map(|o| o.display.clone()).unwrap_or_default();
                    self.set_display_slot(slot, Some(name));
                    ok!(self, src, Text::tr("commands.scoreboard.objectives.display.set", vec![t(slot_name), display]), true);
                } else {
                    if self.cmd.scores.slots()[slot].is_none() {
                        return Err(CmdError::key("commands.scoreboard.objectives.display.alreadyEmpty"));
                    }
                    self.set_display_slot(slot, None);
                    ok!(self, src, Text::tr("commands.scoreboard.objectives.display.cleared", vec![t(slot_name)]), true);
                }
                Ok(0)
            }
            ("objectives", "modify") => self.scoreboard_modify(a, &p, src),
            ("players", "list") => {
                if a.has("target") {
                    let holder = self.score_holder_one(a, "target", src)?;
                    let scores: Vec<(String, i32)> = self.cmd.scores.objectives.iter().filter_map(|o| Some((o.name.clone(), o.scores.get(&holder)?.value))).collect();
                    let who = self.holder_display(&holder);
                    if scores.is_empty() {
                        ok!(self, src, Text::tr("commands.scoreboard.players.list.entity.empty", vec![who]), false);
                    } else {
                        ok!(self, src, Text::tr("commands.scoreboard.players.list.entity.success", vec![who, t(scores.len())]), false);
                        for (obj, v) in &scores {
                            let name = self.objective_named(obj);
                            ok!(self, src, Text::tr("commands.scoreboard.players.list.entity.entry", vec![name, t(v)]), false);
                        }
                    }
                    Ok(scores.len() as i32)
                } else {
                    let holders = self.cmd.scores.holders_listed();
                    if holders.is_empty() {
                        ok!(self, src, Text::key("commands.scoreboard.players.list.empty"), false);
                    } else {
                        // (Only their names are kept: an entity is its id here.)
                        let names = holders.iter().map(|h| Text::plain(h.to_string())).collect();
                        ok!(self, src, Text::tr("commands.scoreboard.players.list.success", vec![t(holders.len()), Text::list(names)]), false);
                    }
                    Ok(holders.len() as i32)
                }
            }
            ("players", "get") => {
                let holder = self.score_holder_one(a, "target", src)?;
                let at = self.objective_at(a, "objective")?;
                let o = &self.cmd.scores.objectives[at];
                let Some(v) = o.scores.get(&holder).map(|s| s.value) else {
                    let name = t(&o.name);
                    return Err(CmdError::tr("commands.scoreboard.players.get.null", vec![name, self.holder_display(&holder)]));
                };
                ok!(self, src, Text::tr("commands.scoreboard.players.get.success", vec![self.holder_display(&holder), t(v), self.objective_for(src, at)]), false);
                Ok(v)
            }
            ("players", op @ ("set" | "add" | "remove")) => {
                let holders = self.score_holders(a, "targets", src)?;
                let at = self.writable_objective(a, "objective")?;
                let n = a.int("score").unwrap_or(0);
                let mut items: SmallVec<[(Holder, i32); 1]> = SmallVec::with_capacity(holders.len());
                for h in holders {
                    let v = self.change_score(at, &h, |v| match op {
                        "set" => n,
                        "add" => v.wrapping_add(n),
                        _ => v.wrapping_sub(n),
                    });
                    items.push((h, v));
                }
                let on = self.objective_for(src, at);
                let on2 = on.clone();
                match op {
                    "set" => self.holders_feedback(
                        a,
                        src,
                        &items,
                        true,
                        None,
                        |h, _| Text::tr("commands.scoreboard.players.set.success.single", vec![on.clone(), h, t(n)]),
                        |c, _| Text::tr("commands.scoreboard.players.set.success.multiple", vec![on2.clone(), t(c), t(n)]),
                    ),
                    _ => {
                        let key = if op == "add" { "add" } else { "remove" };
                        self.holders_feedback(
                            a,
                            src,
                            &items,
                            false,
                            None,
                            |h, total| Text::tr(&format!("commands.scoreboard.players.{key}.success.single"), vec![t(n), on.clone(), h, t(total)]),
                            |c, _| Text::tr(&format!("commands.scoreboard.players.{key}.success.multiple"), vec![t(n), on2.clone(), t(c)]),
                        )
                    }
                }
            }
            ("players", "reset") => {
                let holders = self.score_holders(a, "targets", src)?;
                let items: Vec<(Holder, i32)> = holders.iter().map(|h| (h.clone(), 1)).collect();
                if a.has("objective") {
                    let at = self.objective_at(a, "objective")?;
                    let obj = self.cmd.scores.objectives[at].name.clone();
                    for h in &holders {
                        self.reset_score(h, &obj);
                    }
                    let on = self.objective_for(src, at);
                    let on2 = on.clone();
                    self.holders_feedback(
                        a,
                        src,
                        &items,
                        true,
                        None,
                        |h, _| Text::tr("commands.scoreboard.players.reset.specific.single", vec![on.clone(), h]),
                        |c, _| Text::tr("commands.scoreboard.players.reset.specific.multiple", vec![on2.clone(), t(c)]),
                    )
                } else {
                    for h in &holders {
                        self.reset_all_scores(h);
                    }
                    self.holders_feedback(
                        a,
                        src,
                        &items,
                        true,
                        None,
                        |h, _| Text::tr("commands.scoreboard.players.reset.all.single", vec![h]),
                        |c, _| Text::tr("commands.scoreboard.players.reset.all.multiple", vec![t(c)]),
                    )
                }
            }
            ("players", "enable") => {
                let holders = self.score_holders(a, "targets", src)?;
                let at = self.objective_at(a, "objective")?;
                if self.cmd.scores.objectives[at].criteria != "trigger" {
                    return Err(CmdError::key("commands.scoreboard.players.enable.invalid"));
                }
                let mut items = Vec::with_capacity(holders.len());
                for h in holders {
                    let (locked, new) = self.cmd.scores.score_in(at, &h, |s, new| (std::mem::take(&mut s.locked), new));
                    if new {
                        self.score_changed(at, &h);
                    }
                    self.cmd.scores.dirty |= locked;
                    items.push((h, locked as i32));
                }
                let on = self.objective_for(src, at);
                let on2 = on.clone();
                self.holders_feedback(
                    a,
                    src,
                    &items,
                    true,
                    Some("commands.scoreboard.players.enable.failed"),
                    |h, _| Text::tr("commands.scoreboard.players.enable.success.single", vec![on.clone(), h]),
                    |c, _| Text::tr("commands.scoreboard.players.enable.success.multiple", vec![on2.clone(), t(c)]),
                )
            }
            ("players", "display") => self.scoreboard_display(a, &p, src),
            ("players", "operation") => {
                let targets = self.score_holders(a, "targets", src)?;
                let to = self.writable_objective(a, "targetObjective")?;
                let Some(Arg::Op(op)) = a.get("operation") else { return Err(CmdError::key("arguments.operation.invalid")) };
                let sources = self.score_holders(a, "source", src)?;
                let from = self.objective_at(a, "sourceObjective")?;
                let mut items: SmallVec<[(Holder, i32); 1]> = SmallVec::with_capacity(targets.len());
                for tgt in targets {
                    let (mut v, mut new) = self.cmd.scores.score_in(to, &tgt, |s, new| (s.value, new));
                    for s in &sources {
                        let (sv, new_source) = self.cmd.scores.score_in(from, s, |s, new| (s.value, new));
                        let old = v;
                        v = super::quick::reckon(*op, old, sv).ok_or_else(|| CmdError::key("arguments.operation.div0"))?;
                        self.write_score(to, &tgt, v, std::mem::take(&mut new));
                        if *op == Operation::Swap {
                            // (The first of the two has the other's score by then.)
                            if self.cmd.scores.objectives[from].read_only {
                                self.break_chain(READ_ONLY_SCORE);
                                return Ok(0);
                            }
                            self.write_score(from, s, old, new_source);
                        }
                    }
                    items.push((tgt, v));
                }
                let on = self.objective_for(src, to);
                let on2 = on.clone();
                self.holders_feedback(
                    a,
                    src,
                    &items,
                    false,
                    None,
                    |h, total| Text::tr("commands.scoreboard.players.operation.success.single", vec![on.clone(), h, t(total)]),
                    |c, _| Text::tr("commands.scoreboard.players.operation.success.multiple", vec![on2.clone(), t(c)]),
                )
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    /// A number format argument in its saved form: `blank`, `fixed <text>`, `styled <style>`.
    fn number_format(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<Option<Tag>> {
        let mut c = Compound::new();
        if p.contains(&"blank") {
            c.insert("type", Tag::String("minecraft:blank".into()));
        } else if p.contains(&"fixed") {
            let text = self.resolve_text(&a.text("contents").cloned().unwrap_or_default(), src, src.entity, 0)?;
            c.insert("type", Tag::String("minecraft:fixed".into()));
            c.insert("value", text.0);
        } else if p.contains(&"styled") {
            let Some(Arg::Compound(style)) = a.get("style") else { return Ok(None) };
            for (k, v) in &style.0 {
                c.insert(k.clone(), v.clone());
            }
            c.insert("type", Tag::String("minecraft:styled".into()));
        } else {
            return Ok(None);
        }
        Ok(Some(Tag::Compound(c)))
    }

    fn scoreboard_modify(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        let name = self.objective_arg(a, "objective")?;
        let what = p.get(4).copied().unwrap_or("");
        let idx = self.cmd.scores.objectives.iter().position(|o| o.name == name).expect("checked");
        match what {
            "displayname" => {
                let display = self.resolve_text(&a.text("displayName").cloned().unwrap_or_default(), src, src.entity, 0)?;
                if self.cmd.scores.objectives[idx].display != display {
                    self.cmd.scores.objectives[idx].display = display;
                    self.objective_changed(idx);
                    let o = &self.cmd.scores.objectives[idx];
                    let msg = Text::tr("commands.scoreboard.objectives.modify.displayname", vec![t(&o.name), Self::objective_text(o)]);
                    ok!(self, src, msg, true);
                }
            }
            "rendertype" => {
                let hearts = p.contains(&"hearts");
                if self.cmd.scores.objectives[idx].hearts != hearts {
                    self.cmd.scores.objectives[idx].hearts = hearts;
                    self.objective_changed(idx);
                    let msg = Text::tr("commands.scoreboard.objectives.modify.rendertype", vec![Self::objective_text(&self.cmd.scores.objectives[idx])]);
                    ok!(self, src, msg, true);
                }
            }
            "displayautoupdate" => {
                let v = a.bool("value").unwrap_or(false);
                if self.cmd.scores.objectives[idx].display_auto_update != v {
                    self.cmd.scores.objectives[idx].display_auto_update = v;
                    self.objective_changed(idx);
                    let o = &self.cmd.scores.objectives[idx];
                    let key = if v { "commands.scoreboard.objectives.modify.displayAutoUpdate.enable" } else { "commands.scoreboard.objectives.modify.displayAutoUpdate.disable" };
                    let msg = Text::tr(key, vec![t(&o.name), Self::objective_text(o)]);
                    ok!(self, src, msg, true);
                }
            }
            "numberformat" => {
                let f = self.number_format(a, p, src)?;
                let set = f.is_some();
                self.cmd.scores.objectives[idx].format = f;
                self.objective_changed(idx);
                let key = if set { "commands.scoreboard.objectives.modify.objectiveFormat.set" } else { "commands.scoreboard.objectives.modify.objectiveFormat.clear" };
                ok!(self, src, Text::tr(key, vec![t(&name)]), true);
            }
            _ => return Err(CmdError::key("command.unknown.argument")),
        }
        Ok(0)
    }

    pub(in crate::game::sim) fn objective_changed(&mut self, idx: usize) {
        self.cmd.scores.dirty = true;
        let name = self.cmd.scores.objectives[idx].name.clone();
        self.cmd.scores.note(|| What::Objective(name));
        let o = &self.cmd.scores.objectives[idx];
        if self.tracked(&o.name) {
            self.sb_send(Self::objective_event(o, 2));
        }
    }

    fn scoreboard_display(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        let holders = self.score_holders(a, "targets", src)?;
        let at = self.objective_at(a, "objective")?;
        let on = self.objective_for(src, at);
        let on2 = on.clone();
        let items: Vec<(Holder, i32)> = holders.iter().map(|h| (h.clone(), 1)).collect();
        if p.get(3) == Some(&"name") {
            let display = match a.text("name") {
                Some(t) => Some(self.resolve_text(&t.clone(), src, src.entity, 0)?),
                None => None,
            };
            for h in &holders {
                if self.cmd.scores.score_in(at, h, |s, new| s.set_display(display.clone()) | new) {
                    self.score_changed(at, h);
                }
            }
            match display {
                Some(d) => {
                    let d2 = d.clone();
                    self.holders_feedback(
                        a,
                        src,
                        &items,
                        true,
                        None,
                        |h, _| Text::tr("commands.scoreboard.players.display.name.set.success.single", vec![d.clone(), h, on.clone()]),
                        |c, _| Text::tr("commands.scoreboard.players.display.name.set.success.multiple", vec![d2.clone(), t(c), on2.clone()]),
                    )
                }
                None => self.holders_feedback(
                    a,
                    src,
                    &items,
                    true,
                    None,
                    |h, _| Text::tr("commands.scoreboard.players.display.name.clear.success.single", vec![h, on.clone()]),
                    |c, _| Text::tr("commands.scoreboard.players.display.name.clear.success.multiple", vec![t(c), on2.clone()]),
                ),
            }
        } else {
            let f = self.number_format(a, p, src)?;
            let set = f.is_some();
            for h in &holders {
                self.cmd.scores.score_in(at, h, |s, _| s.set_format(f.clone()));
                self.score_changed(at, h);
            }
            let k = if set { "set" } else { "clear" };
            self.holders_feedback(
                a,
                src,
                &items,
                true,
                None,
                |h, _| Text::tr(&format!("commands.scoreboard.players.display.numberFormat.{k}.success.single"), vec![h, on.clone()]),
                |c, _| Text::tr(&format!("commands.scoreboard.players.display.numberFormat.{k}.success.multiple"), vec![t(c), on2.clone()]),
            )
        }
    }

    // ---------------------------------------------------------------- /team

    pub(super) fn cmd_team(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        match p.get(1).copied().unwrap_or("") {
            "list" => {
                // `get`, not `has`: the command's own "team" literal has that name too.
                if a.get("team").is_some() {
                    let name = self.team_arg(a)?;
                    let tm = self.cmd.scores.team(&name).cloned().expect("checked");
                    let n = tm.members.len() as i32;
                    if n == 0 {
                        ok!(self, src, Text::tr("commands.team.list.members.empty", vec![Self::team_text(&tm)]), false);
                    } else {
                        let names = Text::name_list(tm.members.iter().cloned().collect());
                        ok!(self, src, Text::tr("commands.team.list.members.success", vec![Self::team_text(&tm), t(n), names]), false);
                    }
                    Ok(n)
                } else {
                    let teams: Vec<Text> = self.cmd.scores.teams_listed().into_iter().map(Self::team_text).collect();
                    let n = teams.len() as i32;
                    if n == 0 {
                        ok!(self, src, Text::key("commands.team.list.teams.empty"), false);
                    } else {
                        ok!(self, src, Text::tr("commands.team.list.teams.success", vec![t(n), Text::list(teams)]), false);
                    }
                    Ok(n)
                }
            }
            "add" => {
                let name = a.str("team").unwrap_or("").to_string();
                if self.cmd.scores.team(&name).is_some() {
                    return Err(CmdError::key("commands.team.add.duplicate"));
                }
                let display = match a.text("displayName") {
                    Some(d) => Some(self.resolve_text(&d.clone(), src, src.entity, 0)?),
                    None => None,
                };
                let tm = Team::new(&name, display);
                let msg = Text::tr("commands.team.add.success", vec![Self::team_text(&tm)]);
                self.add_team(tm);
                ok!(self, src, msg, true);
                Ok(self.cmd.scores.sides.teams.len() as i32)
            }
            "remove" => {
                let name = self.team_arg(a)?;
                let tm = self.drop_team(&name).expect("checked");
                ok!(self, src, Text::tr("commands.team.remove.success", vec![Self::team_text(&tm)]), true);
                Ok(self.cmd.scores.sides.teams.len() as i32)
            }
            "empty" => {
                let name = self.team_arg(a)?;
                let tm = self.cmd.scores.team(&name).cloned().expect("checked");
                if tm.members.is_empty() {
                    return Err(CmdError::key("commands.team.empty.unchanged"));
                }
                for m in &tm.members {
                    self.leave_team(m);
                }
                ok!(self, src, Text::tr("commands.team.empty.success", vec![t(tm.members.len()), Self::team_text(&tm)]), true);
                Ok(tm.members.len() as i32)
            }
            "join" => {
                let name = self.team_arg(a)?;
                let members = if a.has("members") {
                    self.score_holders(a, "members", src)?
                } else {
                    smallvec::smallvec![self.score_name(self.source_entity(src)?)]
                };
                let mut items = Vec::with_capacity(members.len());
                for m in members {
                    let joined = m.with(|m| self.join_team(m, &name));
                    items.push((m, joined as i32));
                }
                let tt = Self::team_text(self.cmd.scores.team(&name).expect("checked"));
                let tt2 = tt.clone();
                self.holders_feedback(
                    a,
                    src,
                    &items,
                    true,
                    None,
                    |h, _| Text::tr("commands.team.join.success.single", vec![h, tt.clone()]),
                    |c, _| Text::tr("commands.team.join.success.multiple", vec![t(c), tt2.clone()]),
                )
            }
            "leave" => {
                let members = self.score_holders(a, "members", src)?;
                let mut items = Vec::with_capacity(members.len());
                for m in members {
                    let left = m.with(|m| self.leave_team(m));
                    items.push((m, left as i32));
                }
                self.holders_feedback(
                    a,
                    src,
                    &items,
                    true,
                    None,
                    |h, _| Text::tr("commands.team.leave.success.single", vec![h]),
                    |c, _| Text::tr("commands.team.leave.success.multiple", vec![t(c)]),
                )
            }
            "modify" => self.team_modify(a, &p, src),
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    fn team_modify(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        let name = self.team_arg(a)?;
        let option = p.get(3).copied().unwrap_or("");
        let cur = self.cmd.scores.team(&name).cloned().expect("checked");
        match option {
            "displayName" => {
                let d = self.resolve_text(&a.text("displayName").cloned().unwrap_or_default(), src, src.entity, 0)?;
                if cur.display == d {
                    return Err(CmdError::key("commands.team.option.name.unchanged"));
                }
                self.team_mut(&name).unwrap().display = d;
                self.team_changed(&name);
                let tt = Self::team_text(self.cmd.scores.team(&name).unwrap());
                ok!(self, src, Text::tr("commands.team.option.name.success", vec![tt]), true);
                Ok(0)
            }
            "color" => {
                let color = match a.get("value") {
                    Some(Arg::Color(c)) => *c,
                    _ => 16,
                };
                if cur.color == color {
                    return Err(CmdError::key("commands.team.option.color.unchanged"));
                }
                self.team_mut(&name).unwrap().color = color;
                self.team_changed(&name);
                let tt = Self::team_text(self.cmd.scores.team(&name).unwrap());
                if color < 16 {
                    ok!(self, src, Text::tr("commands.team.option.color.success", vec![tt, t(TEAM_COLORS[color as usize])]), true);
                } else {
                    ok!(self, src, Text::tr("commands.team.option.color.clear.success", vec![tt]), true);
                }
                Ok(0)
            }
            "friendlyFire" | "seeFriendlyInvisibles" => {
                let allowed = a.bool("allowed").unwrap_or(true);
                let ff = option == "friendlyFire";
                let now = if ff { cur.friendly_fire } else { cur.see_friendly_invisibles };
                let base = if ff { "commands.team.option.friendlyfire" } else { "commands.team.option.seeFriendlyInvisibles" };
                if now == allowed {
                    return Err(CmdError::key(format!("{base}.{}", if allowed { "alreadyEnabled" } else { "alreadyDisabled" })));
                }
                {
                    let tm = self.team_mut(&name).unwrap();
                    if ff {
                        tm.friendly_fire = allowed;
                    } else {
                        tm.see_friendly_invisibles = allowed;
                    }
                }
                self.team_changed(&name);
                let tt = Self::team_text(self.cmd.scores.team(&name).unwrap());
                ok!(self, src, Text::tr(&format!("{base}.{}", if allowed { "enabled" } else { "disabled" }), vec![tt]), true);
                Ok(0)
            }
            "nametagVisibility" | "deathMessageVisibility" | "collisionRule" => {
                let value = p.get(4).copied().unwrap_or("always").to_string();
                let now = match option {
                    "nametagVisibility" => &cur.nametag,
                    "deathMessageVisibility" => &cur.death_messages,
                    _ => &cur.collision,
                };
                if *now == value {
                    return Err(CmdError::key(format!("commands.team.option.{option}.unchanged")));
                }
                {
                    let tm = self.team_mut(&name).unwrap();
                    match option {
                        "nametagVisibility" => tm.nametag = value.clone(),
                        "deathMessageVisibility" => tm.death_messages = value.clone(),
                        _ => tm.collision = value.clone(),
                    }
                }
                self.team_changed(&name);
                let tt = Self::team_text(self.cmd.scores.team(&name).unwrap());
                let shown = if option == "collisionRule" { Text::key(&format!("team.collision.{value}")) } else { Text::key(&format!("team.visibility.{value}")) };
                ok!(self, src, Text::tr(&format!("commands.team.option.{option}.success"), vec![tt, shown]), true);
                Ok(0)
            }
            "prefix" | "suffix" => {
                let text = self.resolve_text(&a.text(option).cloned().unwrap_or_default(), src, src.entity, 0)?;
                {
                    let tm = self.team_mut(&name).unwrap();
                    if option == "prefix" {
                        tm.prefix = text.clone();
                    } else {
                        tm.suffix = text.clone();
                    }
                }
                self.team_changed(&name);
                ok!(self, src, Text::tr(&format!("commands.team.option.{option}.success"), vec![text]), false);
                Ok(1)
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    // ---------------------------------------------------------------- /trigger

    pub(super) fn cmd_trigger(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = src.entity.filter(|id| self.is_player(*id)).ok_or_else(|| CmdError::key("permissions.requires.player"))?;
        let holder = self.score_name(id);
        let at = self.objective_at(a, "objective")?;
        let o = &self.cmd.scores.objectives[at];
        if o.criteria != "trigger" {
            return Err(CmdError::key("commands.trigger.failed.invalid"));
        }
        let Some(cur) = o.scores.get(&holder).filter(|s| !s.locked).map(|s| s.value) else {
            return Err(CmdError::key("commands.trigger.failed.unprimed"));
        };
        let p = a.path();
        let on = self.objective_for(src, at);
        let (v, msg) = match p.get(2).copied() {
            Some("add") => {
                let n = a.int("value").unwrap_or(0);
                (cur.wrapping_add(n), Text::tr("commands.trigger.add.success", vec![on, t(n)]))
            }
            Some("set") => {
                let n = a.int("value").unwrap_or(0);
                (n, Text::tr("commands.trigger.set.success", vec![on, t(n)]))
            }
            _ => (cur.wrapping_add(1), Text::tr("commands.trigger.simple.success", vec![on])),
        };
        self.write_score(at, &holder, v, false);
        self.cmd.scores.score_in(at, &holder, |s, _| s.locked = true);
        self.cmd.scores.dirty = true;
        ok!(self, src, msg, true);
        Ok(v)
    }
}

/// Java `Math.floorDiv`.
pub(super) fn floor_div(a: i32, b: i32) -> i32 {
    let q = a.wrapping_div(b);
    // (`i32::MIN % -1` would end the server.)
    if (a.wrapping_rem(b) != 0) && ((a < 0) != (b < 0)) { q - 1 } else { q }
}

/// Java `Math.floorMod`.
pub(super) fn floor_mod(a: i32, b: i32) -> i32 {
    a.wrapping_sub(floor_div(a, b).wrapping_mul(b))
}

impl Player {
    /// What the criteria that follow a player go by.
    pub(in crate::game::sim) fn scores_now(&self) -> [i32; 6] {
        let armor = self.attr_values[crate::game::attribute::ARMOR as usize].floor() as i32;
        // (The health as it is: from 20 to 19.5 is a change that writes 20.)
        [(self.health + self.absorption).to_bits() as i32, self.food as i32, self.env.air, armor, self.xp_total, self.xp_level]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_division() {
        assert_eq!(floor_div(-7, 2), -4);
        assert_eq!(floor_div(7, -2), -4);
        assert_eq!(floor_div(7, 2), 3);
        assert_eq!(floor_mod(-7, 2), 1);
        assert_eq!(floor_mod(7, -2), -1);
        // (The one quotient that does not fit: vanilla's wraps round.)
        assert_eq!((floor_div(i32::MIN, -1), floor_mod(i32::MIN, -1)), (i32::MIN, 0));
        assert_eq!((floor_div(i32::MIN, 1), floor_mod(i32::MIN, i32::MAX)), (i32::MIN, i32::MAX - 1));
    }

    #[test]
    fn criteria_names() {
        assert!(valid_criteria("dummy"));
        assert!(valid_criteria("teamkill.red"));
        assert!(valid_criteria("minecraft.mined:minecraft.stone"));
        assert!(valid_criteria("minecraft.used:minecraft.diamond_sword"));
        assert!(!valid_criteria("bogus"));
        assert!(!valid_criteria("teamkill.reset"));
    }

    /// Vanilla `ServerPlayer.die` and `awardKillScore`: the death counts for the victim,
    /// the kill for the killer, and the team criteria follow the other one's team colour.
    #[test]
    fn deaths_and_kills_count_on_their_criteria() {
        use crate::game::damage::DamageKind;
        use crate::game::sim::environment_tests::join;
        use crate::game::sim::redstone_tests::sim;
        let mut s = sim("scores-kills");
        let (killer, _rx1) = join(&mut s, [0.5, -60.0, 0.5]);
        let (victim, _rx2) = join(&mut s, [2.5, -60.0, 0.5]);
        for c in [
            "scoreboard objectives add deaths deathCount",
            "scoreboard objectives add pk playerKillCount",
            "scoreboard objectives add all totalKillCount",
            "scoreboard objectives add redkills teamkill.red",
            "scoreboard objectives add byblue killedByTeam.blue",
            "scoreboard objectives add bygreen killedByTeam.green",
            "team add red",
            "team modify red color red",
            "team add blue",
            "team modify blue color blue",
            "team add plain",
            "team join red p1001",
            "team join blue p1000",
        ] {
            s.console_command(c, false);
        }
        let score = |s: &Sim, holder: &str, obj: &str| s.cmd.scores.score(&Holder::of(holder), obj);
        // The spawn protection of a new player is over.
        s.players.get_mut(&victim).unwrap().spawn_protection = 0;
        assert!(s.hurt(victim, 1000.0, DamageKind::PlayerAttack, Some(killer), 0.0));
        assert!(s.players[&victim].dead);
        assert_eq!(score(&s, "p1001", "deaths"), Some(1));
        assert_eq!((score(&s, "p1000", "pk"), score(&s, "p1000", "all"), score(&s, "p1000", "redkills")), (Some(1), Some(1), Some(1)));
        assert_eq!((score(&s, "p1001", "byblue"), score(&s, "p1001", "bygreen")), (Some(1), None));
        assert_eq!((score(&s, "p1000", "deaths"), score(&s, "p1001", "pk")), (None, None));
        // A mob the player killed counts on totalKillCount only; a team without a colour
        // counts for nobody.
        s.console_command("team join plain p1000", false);
        let pig = s.spawn_mob(crate::game::mob::types_gen::id::PIG, [0.5, -60.0, 2.5], crate::game::mob::SpawnReason::Command, None);
        s.mobs.list.get_mut(&pig).unwrap().last_hurt_by_player = Some((killer, s.players[&killer].snap.uuid));
        s.entity_died(pig, [0.5, -60.0, 2.5], 0, false);
        assert_eq!((score(&s, "p1000", "pk"), score(&s, "p1000", "all"), score(&s, "p1000", "redkills")), (Some(1), Some(2), Some(1)));
        let uuid = s.score_name(pig).to_string();
        assert_eq!((score(&s, &uuid, "byblue"), score(&s, &uuid, "deaths")), (None, None));
        // A destroyed mob takes its scores and its team place along (`entityRemoved`); one
        // that is only saved away keeps them.
        let cow = s.spawn_mob(crate::game::mob::types_gen::id::COW, [4.5, -60.0, 2.5], crate::game::mob::SpawnReason::Command, None);
        let cow_name = s.score_name(cow).to_string();
        for holder in [&uuid, &cow_name] {
            s.console_command(&format!("scoreboard players set {holder} all 7"), false);
            s.console_command(&format!("team join red {holder}"), false);
        }
        s.mobs.list.get_mut(&pig).unwrap().removed = true;
        s.remove_with_passengers(cow);
        s.track_mobs();
        assert!(s.mobs.list.is_empty());
        assert_eq!((score(&s, &uuid, "all"), s.cmd.scores.team_of(&uuid).is_some()), (None, false));
        assert_eq!((score(&s, &cow_name, "all"), s.cmd.scores.team_of(&cow_name).is_some()), (Some(7), true));
        // The UUID of nothing is a plain name.
        let out = s.console_command(&format!("scoreboard players list {uuid}"), false);
        assert_eq!(out, vec![format!("{uuid} has no scores to show")]);
    }

    /// Whose data is written stays on its team, and leaves it when it is gone.
    #[test]
    fn data_takes_nobody_off_a_team() {
        let mut s = crate::game::sim::redstone_tests::sim("scores-data-team");
        let (_, _rx) = crate::game::sim::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
        s.console_command("team add t", false);
        for kind in ["text_display", "item_display", "block_display", "interaction", "marker", "mannequin", "armor_stand", "item_frame", "pig", "chest_minecart"] {
            let mut cmd = |c: &str| s.console_command(c, false).concat();
            cmd(&format!("summon {kind} 2 -60 2 {{Tags:[m]}}"));
            cmd("team join t @e[tag=m]");
            cmd("data merge entity @e[tag=m,limit=1] {CustomName:\"n\"}");
            assert!(cmd("execute if entity @e[tag=m,team=t]").contains("passed"), "{kind}");
            assert!(cmd("kill @e[tag=m]").contains("Killed n"), "{kind}");
            // (The dying are on it until they are gone.)
            (0..22).for_each(|_| s.run_tick());
            assert!(s.console_command("team list t", false).concat().contains("no members"), "{kind}");
        }
    }

    /// Whoever is on a team stays on it when others go, and `execute store` knows its objective
    /// again when others went, but not one that only has its name.
    #[test]
    fn teams_and_objectives_outlast_others() {
        use crate::game::sim::environment_tests::join;
        use crate::game::sim::redstone_tests::sim;
        let mut s = sim("scores-outlast");
        let (_, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let mut cmd = |c: &str| s.console_command(c, false).concat();
        for i in 1..=3 {
            cmd(&format!("team add t{i}"));
            cmd(&format!("scoreboard objectives add o{i} dummy"));
            cmd(&format!("summon marker {i} 1 0 {{Tags:[m{i}]}}"));
            cmd(&format!("team join t{i} @e[tag=m{i}]"));
        }
        cmd("team join t3 p1000");
        cmd("team join t3 #name");
        cmd("team remove t1");
        for (who, on) in [("tag=m1", ""), ("tag=m2", "t2"), ("tag=m3", "t3"), ("type=player", "t3")] {
            for team in ["", "t1", "t2", "t3"] {
                let there = team == on;
                assert_eq!(cmd(&format!("execute if entity @e[{who},team={team}]")).contains("passed"), there, "{who} {team}");
                assert_eq!(cmd(&format!("execute if entity @e[{who},team=!{team}]")).contains("passed"), !there, "{who} not {team}");
            }
        }
        assert!(cmd("team list t3").contains("has 3 member(s)"), "{}", cmd("team list t3"));
        cmd("team leave p1000");
        assert!(!cmd("execute if entity @a[team=t3]").contains("passed"));
        // The first objective goes while the result of its removal is on its way to the last.
        cmd("execute store result score #n o3 run scoreboard objectives remove o1");
        assert!(cmd("scoreboard players get #n o3").contains("has 2 "));
        cmd("execute store result score #n o2 run scoreboard objectives remove o2");
        assert!(cmd("scoreboard players list #n").contains("1 score"), "{}", cmd("scoreboard players list #n"));
    }

    /// Vanilla throws in the middle of a swap with a score that only the game writes.
    #[test]
    fn half_a_swap_ends_it_all() {
        use crate::game::sim::redstone_tests::sim;
        let mut s = sim("scores-half-swap");
        let mut cmd = |c: &str| s.console_command(c, false).concat();
        cmd("scoreboard objectives add a dummy");
        cmd("scoreboard objectives add h health");
        cmd("scoreboard players set #x a 5");
        assert_eq!(cmd("scoreboard players operation #x a >< #y h"), "An unexpected error occurred while trying to execute that command");
        assert!(cmd("scoreboard players get #x a").contains("has 0 "));
        assert!(cmd("scoreboard players get #y h").contains("has 0 "));
        cmd("scoreboard players set #z a 7");
        assert!(cmd("scoreboard players operation #x a >< #z a").contains("to 7"));
        assert!(cmd("scoreboard players get #z a").contains("has 0 "));
    }

    /// Vanilla `ServerPlayer.doTick`: a criterion is written when its value changes, so a
    /// new objective fills in at the next change, and a respawn writes them all.
    #[test]
    fn player_criteria_follow_changes_and_respawns() {
        use crate::game::sim::environment_tests::join;
        use crate::game::sim::redstone_tests::sim;
        let mut s = sim("scores-criteria");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let score = |s: &Sim, obj: &str| s.cmd.scores.score(&Holder::of("p1000"), obj);
        s.update_stat_scores();
        s.console_command("scoreboard objectives add hp health", false);
        s.console_command("scoreboard objectives add air air", false);
        s.console_command("scoreboard objectives add lvl level", false);
        s.update_stat_scores();
        assert_eq!((score(&s, "hp"), score(&s, "air")), (None, None), "nothing changed since the join");
        s.players.get_mut(&id).unwrap().health = 13.5;
        s.players.get_mut(&id).unwrap().env.air = 280;
        s.update_stat_scores();
        assert_eq!((score(&s, "hp"), score(&s, "air"), score(&s, "lvl")), (Some(14), Some(280), None));
        // A change too small to be seen is one.
        s.console_command("scoreboard players reset *", false);
        s.players.get_mut(&id).unwrap().health = 13.4;
        s.update_stat_scores();
        assert_eq!((score(&s, "hp"), score(&s, "air")), (Some(14), None));
        // Dead, then back: the new player writes every criterion.
        s.players.get_mut(&id).unwrap().dead = true;
        s.update_stat_scores();
        let p = s.players.get_mut(&id).unwrap();
        (p.dead, p.health, p.env.air) = (false, 20.0, 300);
        s.update_stat_scores();
        assert_eq!((score(&s, "hp"), score(&s, "air"), score(&s, "lvl")), (Some(20), Some(300), Some(0)));
    }
}
