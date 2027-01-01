//! Scoreboard objectives, scores and teams, saved in `data/minecraft/scoreboard.dat` the way
//! vanilla 26.x saves them.

use super::board_told::{Changes, What};
use super::score_map::Scores;
use super::*;
use crate::game::stats::Stat;
use crate::nbt::{Compound, Tag};
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Objective {
    pub name: String,
    pub criteria: String,
    /// Only the game sets its scores.
    pub read_only: bool,
    pub display: Text,
    /// `integer` or `hearts`.
    pub hearts: bool,
    pub display_auto_update: bool,
    /// It stands in a display slot, so clients hear about its scores (`Scoreboard::show`).
    pub shown: bool,
    /// No other has this number, not even one of the same name later on.
    pub born: u32,
    /// Number format (`styled`/`fixed`/`blank`), kept as saved.
    pub format: Option<Tag>,
    /// Who has a score in it.
    pub scores: Scores,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::game::sim) struct Score {
    pub value: i32,
    /// Triggers start locked; `/scoreboard players enable` unlocks them.
    pub locked: bool,
    /// (Few have one.)
    pub look: Option<Box<Look>>,
}

/// How a score is shown when it is not just its number.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::game::sim) struct Look {
    pub display: Option<Text>,
    pub format: Option<Tag>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Team {
    pub name: String,
    pub display: Text,
    pub prefix: Text,
    pub suffix: Text,
    /// Team colour index (0..15), 16 = reset.
    pub color: u8,
    pub friendly_fire: bool,
    pub see_friendly_invisibles: bool,
    /// `always`, `never`, `hideForOtherTeams`, `hideForOwnTeam`.
    pub nametag: String,
    pub death_messages: String,
    /// `always`, `never`, `pushOtherTeams`, `pushOwnTeam`.
    pub collision: String,
    pub members: Vec<String>,
}

impl Default for Score {
    /// New scores start locked, like vanilla's (only triggers care).
    fn default() -> Self {
        Score { value: 0, locked: true, look: None }
    }
}

impl Score {
    pub fn display(&self) -> Option<&Text> {
        self.look.as_ref()?.display.as_ref()
    }
    pub fn format(&self) -> Option<&Tag> {
        self.look.as_ref()?.format.as_ref()
    }
    /// A new value, and a new name if there is one. Whether anything changed.
    pub fn write(&mut self, value: i32, name: Option<Text>) -> bool {
        let new = std::mem::replace(&mut self.value, value) != value;
        name.is_some_and(|n| self.set_display(Some(n))) | new
    }
    /// Whether it changed.
    pub fn set_display(&mut self, d: Option<Text>) -> bool {
        self.set_look(Look { display: d, format: self.format().cloned() })
    }
    pub fn set_format(&mut self, f: Option<Tag>) -> bool {
        self.set_look(Look { display: self.display().cloned(), format: f })
    }
    fn set_look(&mut self, l: Look) -> bool {
        let new = (l != Look::default()).then(|| Box::new(l));
        let changed = new != self.look;
        self.look = new;
        changed
    }
}

impl Objective {
    pub fn new(name: String, criteria: String, display: Text) -> Objective {
        let read_only = super::READ_ONLY.contains(&criteria.as_str());
        Objective { name, criteria, read_only, shown: false, born: 0, display, hearts: false, display_auto_update: false, format: None, scores: Scores::default() }
    }
}

impl Team {
    pub fn new(name: &str, display: Option<Text>) -> Team {
        Team {
            name: name.to_string(),
            display: display.unwrap_or_else(|| Text::plain(name)),
            prefix: Text::empty(),
            suffix: Text::empty(),
            color: 16,
            friendly_fire: true,
            see_friendly_invisibles: true,
            nametag: "always".into(),
            death_messages: "always".into(),
            collision: "always".into(),
            members: Vec::new(),
        }
    }
}

/// Display slots in vanilla order: list, sidebar, below_name, then sidebar.team.<color>.
pub(in crate::game::sim) const SLOTS: [&str; 19] = [
    "list",
    "sidebar",
    "below_name",
    "sidebar.team.black",
    "sidebar.team.dark_blue",
    "sidebar.team.dark_green",
    "sidebar.team.dark_aqua",
    "sidebar.team.dark_red",
    "sidebar.team.dark_purple",
    "sidebar.team.gold",
    "sidebar.team.gray",
    "sidebar.team.dark_gray",
    "sidebar.team.blue",
    "sidebar.team.green",
    "sidebar.team.aqua",
    "sidebar.team.red",
    "sidebar.team.light_purple",
    "sidebar.team.yellow",
    "sidebar.team.white",
];

/// The teams, and who is on them. Levels that tick side by side each look at the same ones.
#[derive(Default, Clone)]
pub(in crate::game::sim) struct Sides {
    /// (Members come and go through `join` and `leave`.)
    pub teams: Vec<Team>,
    /// The team each holder is on (`teamsByPlayer`), as its place in `teams`: selectors ask it of
    /// every entity there is, so an entity's is found by its UUID, without writing that out.
    on: FxHashMap<Holder, usize>,
}

impl Sides {
    pub fn team(&self, name: &str) -> Option<&Team> {
        self.teams.iter().find(|t| t.name == name)
    }
    /// The team a scoreboard holder is on.
    pub fn team_of(&self, holder: &str) -> Option<&Team> {
        if self.on.is_empty() { None } else { self.team_with(&Holder::of(holder)) }
    }
    pub fn team_with(&self, holder: &Holder) -> Option<&Team> {
        self.teams.get(*self.on.get(holder)?)
    }
    /// Whether anybody is on any team.
    pub fn any(&self) -> bool {
        !self.on.is_empty()
    }
}

/// The objectives that count something by themselves, by what they count: their places in
/// `Scoreboard::objectives`, in that order.
#[derive(Default)]
struct Followers {
    names: FxHashMap<String, Vec<usize>>,
    stats: FxHashMap<Stat, Vec<usize>>,
}

#[derive(Default)]
pub(in crate::game::sim) struct Scoreboard {
    /// In creation order.
    pub objectives: Vec<Objective>,
    /// Where each is in that list.
    places: FxHashMap<String, usize>,
    /// Which of them count what, as soon as someone asks.
    followers: std::sync::OnceLock<Followers>,
    /// How many scores each holder has. (Who lost the last with its objective is still in here,
    /// as in vanilla's `playerScores`.)
    holders: FxHashMap<Holder, u32>,
    pub sides: Arc<Sides>,
    /// The orders vanilla's hash maps keep objectives, holders and teams in.
    pub objective_order: super::hashorder::OpenHashOrder<50>,
    pub holder_order: super::hashorder::OpenHashOrder<50>,
    pub team_order: super::hashorder::OpenHashOrder<75>,
    /// Display slot index -> objective name (`show`).
    slots: [Option<String>; 19],
    path: PathBuf,
    pub dirty: bool,
    /// How many objectives there have been.
    born: u32,
    /// What the other machines of this world are still to hear (None: nobody is).
    pub(super) changes: Option<Changes>,
}

fn text_tag(t: &Text) -> Tag {
    t.0.clone()
}

impl Scoreboard {
    pub fn load(dir: &Path) -> Scoreboard {
        let mut sb = Scoreboard { path: dir.join("data/minecraft/scoreboard.dat"), ..Default::default() };
        let Ok(root) = crate::world::read_gzip_nbt(&sb.path) else { return sb };
        let Some(data) = root.compound("data") else { return sb };
        if let Some(Tag::List(_, list)) = data.get("Objectives") {
            for o in list.iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }) {
                // (A name of nothing is one: `/scoreboard objectives add  dummy`.)
                let Some(name) = o.str("Name").map(str::to_string) else { continue };
                if sb.place(&name).is_some() {
                    continue;
                }
                let display = o.get("DisplayName").map(|t| Text(t.clone())).unwrap_or_else(|| Text::plain(name.clone()));
                sb.add(Objective {
                    hearts: o.str("RenderType") == Some("hearts"),
                    display_auto_update: o.flag("display_auto_update"),
                    format: o.get("format").cloned(),
                    ..Objective::new(name, o.str("CriteriaName").unwrap_or("dummy").to_string(), display)
                });
            }
        }
        if let Some(Tag::List(_, list)) = data.get("PlayerScores") {
            for s in list.iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }) {
                let (Some(holder), Some(obj)) = (s.str("Name"), s.str("Objective")) else { continue };
                let Some(i) = sb.place(obj) else {
                    log::error!("Unknown objective {obj} for name {holder}, ignoring");
                    continue;
                };
                sb.score_in(i, &Holder::of(holder), |score, _| {
                    (score.value, score.locked) = (s.int("Score").unwrap_or(0) as i32, s.flag("Locked"));
                    score.set_look(Look { display: s.get("display").map(|t| Text(t.clone())), format: s.get("format").cloned() });
                });
            }
        }
        if let Some(Tag::List(_, list)) = data.get("Teams") {
            for c in list.iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }) {
                let Some(name) = c.str("Name") else { continue };
                let mut team = Team::new(name, c.get("DisplayName").map(|t| Text(t.clone())));
                if let Some(p) = c.get("MemberNamePrefix") {
                    team.prefix = Text(p.clone());
                }
                if let Some(p) = c.get("MemberNameSuffix") {
                    team.suffix = Text(p.clone());
                }
                if let Some(col) = c.str("TeamColor") {
                    team.color = crate::command::args::TEAM_COLORS.iter().position(|n| *n == col).unwrap_or(16) as u8;
                }
                team.friendly_fire = c.bool("AllowFriendlyFire").unwrap_or(true);
                team.see_friendly_invisibles = c.bool("SeeFriendlyInvisibles").unwrap_or(true);
                if let Some(v) = c.str("NameTagVisibility") {
                    team.nametag = v.to_string();
                }
                if let Some(v) = c.str("DeathMessageVisibility") {
                    team.death_messages = v.to_string();
                }
                if let Some(v) = c.str("CollisionRule") {
                    team.collision = v.to_string();
                }
                if let Some(Tag::List(_, players)) = c.get("Players") {
                    team.members = players.iter().filter_map(|p| if let Tag::String(s) = p { Some(s.clone()) } else { None }).collect();
                }
                sb.team_order.insert(&team.name);
                let sides = sb.sides();
                let at = sides.teams.len();
                sides.on.extend(team.members.iter().map(|m| (Holder::of(m), at)));
                sides.teams.push(team);
            }
        }
        if let Some(slots) = data.compound("DisplaySlots") {
            for (i, slot) in SLOTS.iter().enumerate() {
                if let Some(o) = slots.str(slot) {
                    sb.show(i, Some(o.to_string()));
                }
            }
        }
        sb.dirty = false;
        sb
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut data = Compound::new();
        // Saved in the order vanilla streams its maps in.
        let objs: Vec<Tag> = self
            .objective_order
            .stream()
            .filter_map(|n| self.objective(n))
            .map(|o| {
                let mut c = Compound::new();
                if o.criteria != "dummy" {
                    c.insert("CriteriaName", Tag::String(o.criteria.clone()));
                }
                c.insert("DisplayName", text_tag(&o.display));
                c.insert("Name", Tag::String(o.name.clone()));
                if o.hearts {
                    c.insert("RenderType", Tag::String("hearts".into()));
                }
                if o.display_auto_update {
                    c.insert("display_auto_update", Tag::Byte(1));
                }
                if let Some(f) = &o.format {
                    c.insert("format", f.clone());
                }
                Tag::Compound(c)
            })
            .collect();
        if !objs.is_empty() {
            data.insert("Objectives", Tag::List(10, objs));
        }
        let mut scores = Vec::new();
        let mut by_name: Vec<&Objective> = self.objectives.iter().collect();
        by_name.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        for holder in self.holder_order.stream() {
            let who = Holder::of(holder);
            for (o, s) in by_name.iter().filter_map(|o| Some((o, o.scores.get(&who)?))) {
                let mut c = Compound::new();
                c.insert("Objective", Tag::String(o.name.clone()));
                if s.locked {
                    c.insert("Locked", Tag::Byte(1));
                }
                if s.value != 0 {
                    c.insert("Score", Tag::Int(s.value));
                }
                c.insert("Name", Tag::String(holder.to_string()));
                if let Some(d) = s.display() {
                    c.insert("display", text_tag(d));
                }
                if let Some(f) = s.format() {
                    c.insert("format", f.clone());
                }
                scores.push(Tag::Compound(c));
            }
        }
        if !scores.is_empty() {
            data.insert("PlayerScores", Tag::List(10, scores));
        }
        let mut slots = Compound::new();
        for (i, s) in self.slots.iter().enumerate() {
            if let Some(o) = s {
                slots.insert(SLOTS[i], Tag::String(o.clone()));
            }
        }
        if !slots.0.is_empty() {
            data.insert("DisplaySlots", Tag::Compound(slots));
        }
        let teams: Vec<Tag> = self
            .team_order
            .stream()
            .filter_map(|n| self.team(n))
            .map(|t| {
                let mut c = Compound::new();
                c.insert("Name", Tag::String(t.name.clone()));
                c.insert("DisplayName", text_tag(&t.display));
                if t.color < 16 {
                    c.insert("TeamColor", Tag::String(crate::command::args::TEAM_COLORS[t.color as usize].into()));
                }
                if !t.prefix.is_empty() {
                    c.insert("MemberNamePrefix", text_tag(&t.prefix));
                }
                if !t.suffix.is_empty() {
                    c.insert("MemberNameSuffix", text_tag(&t.suffix));
                }
                if !t.friendly_fire {
                    c.insert("AllowFriendlyFire", Tag::Byte(0));
                }
                if !t.see_friendly_invisibles {
                    c.insert("SeeFriendlyInvisibles", Tag::Byte(0));
                }
                if t.nametag != "always" {
                    c.insert("NameTagVisibility", Tag::String(t.nametag.clone()));
                }
                if t.death_messages != "always" {
                    c.insert("DeathMessageVisibility", Tag::String(t.death_messages.clone()));
                }
                if t.collision != "always" {
                    c.insert("CollisionRule", Tag::String(t.collision.clone()));
                }
                c.insert("Players", Tag::List(8, t.members.iter().map(|m| Tag::String(m.clone())).collect()));
                Tag::Compound(c)
            })
            .collect();
        if !teams.is_empty() {
            data.insert("Teams", Tag::List(10, teams));
        }
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(data));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&self.path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", self.path.display()),
        }
    }

    /// Display slot index -> objective name.
    pub fn slots(&self) -> &[Option<String>; 19] {
        &self.slots
    }
    /// Shows an objective in a display slot, or none: the one that was there.
    pub fn show(&mut self, slot: usize, name: Option<String>) -> Option<String> {
        let old = std::mem::replace(&mut self.slots[slot], name.clone());
        for name in [&old, &name].into_iter().flatten() {
            if let Some(i) = self.place(name) {
                self.objectives[i].shown = self.slots.iter().flatten().any(|s| s == name);
            }
        }
        self.dirty = true;
        self.note(|| What::Slot(slot as u8));
        old
    }

    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.get(self.place(name)?)
    }
    /// The objectives with this criterion, by their places (vanilla `objectivesByCriteria`).
    pub fn with_criterion(&self, criterion: &str) -> &[usize] {
        self.followers().names.get(criterion).map_or(&[], Vec::as_slice)
    }
    /// The same of those that follow a statistic.
    pub fn with_stat(&self, stat: Stat) -> &[usize] {
        self.followers().stats.get(&stat).map_or(&[], Vec::as_slice)
    }
    /// Whether some objective follows what `READ_ONLY` names.
    pub fn follows_players(&self) -> bool {
        super::READ_ONLY.iter().any(|c| !self.with_criterion(c).is_empty())
    }
    pub fn follows_stats(&self) -> bool {
        !self.followers().stats.is_empty()
    }
    fn followers(&self) -> &Followers {
        self.followers.get_or_init(|| {
            let mut f = Followers::default();
            for (i, o) in self.objectives.iter().enumerate().filter(|(_, o)| o.criteria != "dummy") {
                match Stat::from_criterion(&o.criteria) {
                    Some(stat) => f.stats.entry(stat).or_default().push(i),
                    None => f.names.entry(o.criteria.clone()).or_default().push(i),
                }
            }
            f
        })
    }
    /// Where one that was at `at` is now, if it is still there.
    pub fn still_at(&self, at: usize, born: u32) -> Option<usize> {
        let is = |o: &Objective| o.born == born;
        if self.objectives.get(at).is_some_and(is) { Some(at) } else { self.objectives.iter().position(is) }
    }
    /// Where an objective is in `objectives`.
    pub fn place(&self, name: &str) -> Option<usize> {
        self.places.get(name).copied()
    }
    /// Add an objective whose name is free.
    pub fn add(&mut self, mut o: Objective) {
        self.born += 1;
        o.born = self.born;
        self.places.insert(o.name.clone(), self.objectives.len());
        self.followers.take();
        self.objective_order.insert(&o.name);
        self.note(|| What::Objective(o.name.clone()));
        self.objectives.push(o);
        self.dirty = true;
    }
    /// Take an objective away, and its scores with it. Holders left with none stay
    /// (`removeObjective`).
    pub fn take(&mut self, name: &str) -> Option<Objective> {
        let i = self.places.remove(name)?;
        self.followers.take();
        let o = self.objectives.remove(i);
        self.places.values_mut().filter(|p| **p > i).for_each(|p| *p -= 1);
        self.objective_order.remove(name);
        for h in o.scores.keys() {
            if let Some(n) = self.holders.get_mut(h) {
                *n -= 1;
            }
        }
        self.dirty = true;
        self.note(|| What::Gone(name.to_string()));
        self.note(|| What::Objective(name.to_string()));
        Some(o)
    }
    /// A holder's score in the objective at a place, made if there is none: whether it was.
    pub fn score_in<R>(&mut self, i: usize, holder: &Holder, f: impl FnOnce(&mut Score, bool) -> R) -> R {
        if self.changes.is_none() {
            return self.score_of(i, holder, f);
        }
        let was = self.objectives[i].scores.get(holder).cloned();
        let r = self.score_of(i, holder, f);
        if self.objectives[i].scores.get(holder) != was.as_ref() {
            self.score_noted(i, holder);
        }
        r
    }
    /// This score is another one now.
    pub fn score_noted(&mut self, i: usize, holder: &Holder) {
        if self.changes.is_some() {
            let name = self.objectives[i].name.clone();
            self.note(|| What::Score(name, holder.to_string()));
        }
    }
    fn score_of<R>(&mut self, i: usize, holder: &Holder, f: impl FnOnce(&mut Score, bool) -> R) -> R {
        let scores = &mut self.objectives[i].scores;
        let mut f = Some(f);
        if let Some(r) = scores.change(holder, |s| f.take().unwrap()(s, false)) {
            return r;
        }
        match self.holders.get_mut(holder) {
            Some(n) => *n += 1,
            None => {
                self.holders.insert(holder.clone(), 1);
                holder.with(|h| self.holder_order.insert(h));
            }
        }
        self.dirty = true;
        scores.change_or_make(holder, |s| f.take().unwrap()(s, true))
    }
    /// Take all scores of a holder away (`resetAllPlayerScores`): false if it has never had one.
    pub fn forget(&mut self, holder: &Holder) -> bool {
        let Some(n) = self.holders.remove(holder) else { return false };
        if n > 0 {
            self.objectives.iter_mut().for_each(|o| _ = o.scores.remove(holder));
        }
        holder.with(|h| self.holder_order.remove(h));
        self.dirty = true;
        self.note(|| What::Holder(holder.to_string()));
        true
    }
    /// Take one score of a holder away: whether there was one, and how many are left.
    pub fn drop_score(&mut self, i: usize, holder: &Holder) -> Option<(bool, u32)> {
        let left = self.holders.get_mut(holder)?;
        let had = self.objectives[i].scores.remove(holder);
        *left -= had as u32;
        let left = *left;
        self.dirty |= had;
        if had {
            self.score_noted(i, holder);
        }
        Some((had, left))
    }
    pub fn no_holders(&self) -> bool {
        self.holders.is_empty()
    }
    /// The objectives as vanilla's `getObjectives()` lists them.
    pub fn objectives_listed(&self) -> Vec<&Objective> {
        self.objective_order.iter().filter_map(|n| self.objective(n)).collect()
    }
    /// The teams as vanilla's `getPlayerTeams()` lists them.
    pub fn teams_listed(&self) -> Vec<&Team> {
        self.team_order.iter().filter_map(|n| self.team(n)).collect()
    }
    /// The score holders as vanilla's `getTrackedPlayers()` lists them.
    pub fn holders_listed(&self) -> Vec<Holder> {
        self.holder_order.stream().map(Holder::of).collect()
    }
    pub fn team(&self, name: &str) -> Option<&Team> {
        self.sides.team(name)
    }
    /// The team a scoreboard holder is on.
    pub fn team_of(&self, holder: &str) -> Option<&Team> {
        self.sides.team_of(holder)
    }
    /// The teams, to change them.
    pub fn sides(&mut self) -> &mut Sides {
        Arc::make_mut(&mut self.sides)
    }
    /// Put a holder that is on no team on one; false if there is no such team.
    pub fn join(&mut self, holder: &str, team: &str) -> bool {
        let sides = self.sides();
        let Some(at) = sides.teams.iter().position(|t| t.name == team) else { return false };
        sides.teams[at].members.push(holder.to_string());
        sides.on.insert(Holder::of(holder), at);
        self.dirty = true;
        self.note(|| What::Member(holder.to_string()));
        true
    }
    /// Take a holder off its team: that team's name.
    pub fn leave(&mut self, holder: &str) -> Option<String> {
        let who = Holder::of(holder);
        let at = *self.sides.on.get(&who)?;
        let sides = self.sides();
        sides.on.remove(&who);
        let t = &mut sides.teams[at];
        if let Some(i) = t.members.iter().position(|m| m == holder) {
            t.members.remove(i);
        }
        let name = t.name.clone();
        self.dirty = true;
        self.note(|| What::Member(holder.to_string()));
        Some(name)
    }
    /// Take a team away.
    pub fn drop_team(&mut self, name: &str) -> Option<Team> {
        let i = self.sides.teams.iter().position(|t| t.name == name)?;
        let sides = self.sides();
        let t = sides.teams.remove(i);
        t.members.iter().for_each(|m| _ = sides.on.remove(&Holder::of(m)));
        sides.on.values_mut().filter(|at| **at > i).for_each(|at| *at -= 1);
        self.team_order.remove(name);
        self.dirty = true;
        self.note(|| What::Team(name.to_string()));
        Some(t)
    }
    pub fn score(&self, holder: &Holder, obj: &str) -> Option<i32> {
        self.entry(holder, obj).map(|s| s.value)
    }
    pub fn entry(&self, holder: &Holder, obj: &str) -> Option<&Score> {
        self.objective(obj)?.scores.get(holder)
    }

    /// A score as a text shows it, in its own number format or the objective's
    /// (`ScoreContents.getScore`); nothing where there is none.
    pub fn shown(&self, holder: &Holder, obj: &str) -> Text {
        let Some((o, score)) = self.objective(obj).and_then(|o| Some((o, o.scores.get(holder)?))) else { return Text::empty() };
        let number = Text::plain(score.value.to_string());
        let Some(Tag::Compound(format)) = score.format().or(o.format.as_ref()) else { return number };
        match format.str("type").map(|t| t.strip_prefix("minecraft:").unwrap_or(t)) {
            Some("blank") => Text::empty(),
            Some("fixed") => format.get("value").map_or(Text::empty(), |v| Text(v.clone())),
            _ => {
                let mut c = number.into_compound();
                for (k, v) in format.0.iter().filter(|(k, _)| k != "type") {
                    c.insert(k.clone(), v.clone());
                }
                Text(Tag::Compound(c))
            }
        }
    }
}

impl Sim {
    /// The team an entity is on (`getTeam`): a tamed animal without one is on its owner's.
    pub(in crate::game::sim) fn team_of(&self, id: i32) -> Option<String> {
        self.entity_team(id).map(|t| t.name.clone())
    }

    pub(in crate::game::sim) fn entity_team(&self, id: i32) -> Option<&Team> {
        if self.no_teams() {
            return None;
        }
        if !self.teams().any() {
            return None;
        }
        if let Some(p) = self.players.get(&id) {
            return self.teams().team_with(&Holder::Name(p.snap.name.clone()));
        }
        match self.mob_anywhere(id) {
            Some(m) => self.mobs_team(m),
            None => self.teams().team_with(&Holder::Entity(self.light_anywhere(id)?.uuid)),
        }
    }

    /// The same of a mob at hand.
    pub(super) fn mobs_team(&self, m: &crate::game::mob::Mob) -> Option<&Team> {
        let sides = self.teams();
        sides.team_with(&Holder::Entity(m.uuid)).or_else(|| {
            let owner = m.owner.filter(|_| m.t.is_a(crate::game::mob::types_gen::base::TAMABLEANIMAL))?;
            sides.team_of(self.name_and_team(owner)?.0)
        })
    }

    /// A name with its team's prefix, suffix and colour (vanilla `PlayerTeam.formatNameForTeam`).
    pub(in crate::game::sim) fn team_decorate(&self, id: i32, name: Text) -> Text {
        Self::decorate(self.entity_team(id), name)
    }

    /// `team_decorate` for a score holder (a player's name).
    pub(in crate::game::sim) fn team_decorate_holder(&self, holder: &str, name: Text) -> Text {
        if self.no_teams() {
            return name;
        }
        Self::decorate(self.teams().team_of(holder), name)
    }

    fn decorate(team: Option<&Team>, name: Text) -> Text {
        let Some(team) = team else { return name };
        // Plain parts are written as plain strings, like vanilla's codec writes them.
        let mut out = match (&team.prefix.0, &name.0, &team.suffix.0) {
            (Tag::String(a), Tag::String(b), Tag::String(c)) => {
                let mut o = crate::nbt::Compound::new();
                o.insert("text", Tag::String(String::new()));
                o.insert("extra", Tag::List(8, vec![Tag::String(a.clone()), Tag::String(b.clone()), Tag::String(c.clone())]));
                Text(Tag::Compound(o))
            }
            _ => Text::empty().append(team.prefix.clone()).append(name).append(team.suffix.clone()),
        };
        if team.color < 16 {
            out = out.color(crate::command::args::TEAM_COLORS[team.color as usize]);
        }
        out
    }

    /// A holder's score in an objective.
    pub(in crate::game::sim) fn score_of(&self, holder: &Holder, obj: &str) -> Option<i32> {
        self.cmd.scores.score(holder, obj)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An objective may have no name (`/scoreboard objectives add  dummy`), and is kept as well.
    #[test]
    fn an_objective_without_a_name_is_kept() {
        let dir = std::env::temp_dir().join(format!("flint-nameless-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data/minecraft")).unwrap();
        let mut sb = Scoreboard::load(&dir);
        for name in ["", "a"] {
            sb.add(Objective::new(name.into(), "dummy".into(), Text::plain("shown".to_string())));
        }
        sb.dirty = true;
        sb.save();
        let sb = Scoreboard::load(&dir);
        assert!(sb.place("").is_some() && sb.place("a").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
