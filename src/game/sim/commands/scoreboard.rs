//! Scoreboard objectives, scores and teams, saved in `data/minecraft/scoreboard.dat` the way
//! vanilla 26.x saves them.

use super::*;
use crate::nbt::{Compound, Tag};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Objective {
    pub name: String,
    pub criteria: String,
    pub display: Text,
    /// `integer` or `hearts`.
    pub hearts: bool,
    pub display_auto_update: bool,
    /// Number format (`styled`/`fixed`/`blank`), kept as saved.
    pub format: Option<Tag>,
}

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Score {
    pub value: i32,
    /// Triggers start locked; `/scoreboard players enable` unlocks them.
    pub locked: bool,
    pub display: Option<Text>,
    pub format: Option<Tag>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::game::sim) struct Team {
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
        Score { value: 0, locked: true, display: None, format: None }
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

#[derive(Default)]
pub(in crate::game::sim) struct Scoreboard {
    /// In creation order.
    pub objectives: Vec<Objective>,
    /// Holder -> objective -> score.
    pub scores: BTreeMap<String, BTreeMap<String, Score>>,
    /// (Members come and go through `join` and `leave`.)
    pub teams: Vec<Team>,
    /// The team each holder is on (`teamsByPlayer`).
    on: rustc_hash::FxHashMap<String, String>,
    /// The orders vanilla's hash maps keep objectives, holders and teams in.
    pub objective_order: super::hashorder::OpenHashOrder<50>,
    pub holder_order: super::hashorder::OpenHashOrder<50>,
    pub team_order: super::hashorder::OpenHashOrder<75>,
    /// Display slot index -> objective name.
    pub slots: [Option<String>; 19],
    /// Scores made but not yet sent (vanilla `requiresSync`): the first change sends them.
    pub unsynced: std::collections::HashSet<(String, String)>,
    path: PathBuf,
    pub dirty: bool,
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
                let name = o.str("Name").unwrap_or("").to_string();
                if name.is_empty() {
                    continue;
                }
                sb.objective_order.insert(&name);
                sb.objectives.push(Objective {
                    criteria: o.str("CriteriaName").unwrap_or("dummy").to_string(),
                    display: o.get("DisplayName").map(|t| Text(t.clone())).unwrap_or_else(|| Text::plain(name.clone())),
                    hearts: o.str("RenderType") == Some("hearts"),
                    display_auto_update: o.int("display_auto_update").unwrap_or(0) != 0,
                    format: o.get("format").cloned(),
                    name,
                });
            }
        }
        if let Some(Tag::List(_, list)) = data.get("PlayerScores") {
            for s in list.iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None }) {
                let (Some(holder), Some(obj)) = (s.str("Name"), s.str("Objective")) else { continue };
                let score = Score { value: s.int("Score").unwrap_or(0) as i32, locked: s.int("Locked").unwrap_or(0) != 0, display: s.get("display").map(|t| Text(t.clone())), format: s.get("format").cloned() };
                sb.holder_order.insert(holder);
                sb.scores.entry(holder.to_string()).or_default().insert(obj.to_string(), score);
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
                team.friendly_fire = c.int("AllowFriendlyFire").unwrap_or(1) != 0;
                team.see_friendly_invisibles = c.int("SeeFriendlyInvisibles").unwrap_or(1) != 0;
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
                sb.on.extend(team.members.iter().map(|m| (m.clone(), team.name.clone())));
                sb.teams.push(team);
            }
        }
        if let Some(slots) = data.compound("DisplaySlots") {
            for (i, slot) in SLOTS.iter().enumerate() {
                if let Some(o) = slots.str(slot) {
                    sb.slots[i] = Some(o.to_string());
                }
            }
        }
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
                c.insert("CriteriaName", Tag::String(o.criteria.clone()));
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
        for (holder, m) in self.holder_order.stream().filter_map(|h| self.scores.get_key_value(h)) {
            for (obj, s) in m {
                let mut c = Compound::new();
                c.insert("Objective", Tag::String(obj.clone()));
                if s.locked {
                    c.insert("Locked", Tag::Byte(1));
                }
                c.insert("Score", Tag::Int(s.value));
                c.insert("Name", Tag::String(holder.clone()));
                if let Some(d) = &s.display {
                    c.insert("display", text_tag(d));
                }
                if let Some(f) = &s.format {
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

    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.iter().find(|o| o.name == name)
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
    pub fn holders_listed(&self) -> Vec<String> {
        self.holder_order.stream().filter(|h| self.scores.contains_key(*h)).map(str::to_string).collect()
    }
    pub fn team(&self, name: &str) -> Option<&Team> {
        self.teams.iter().find(|t| t.name == name)
    }
    /// The team a scoreboard holder is on.
    pub fn team_of(&self, holder: &str) -> Option<&Team> {
        self.team(self.on.get(holder)?)
    }
    /// Put a holder that is on no team on one; false if there is no such team.
    pub fn join(&mut self, holder: &str, team: &str) -> bool {
        let Some(t) = self.teams.iter_mut().find(|t| t.name == team) else { return false };
        t.members.push(holder.to_string());
        self.on.insert(holder.to_string(), team.to_string());
        self.dirty = true;
        true
    }
    /// Take a holder off its team: that team's name.
    pub fn leave(&mut self, holder: &str) -> Option<String> {
        let name = self.on.remove(holder)?;
        if let Some(t) = self.teams.iter_mut().find(|t| t.name == name)
            && let Some(i) = t.members.iter().position(|m| m == holder)
        {
            t.members.remove(i);
        }
        self.dirty = true;
        Some(name)
    }
    /// Take a team away.
    pub fn drop_team(&mut self, name: &str) -> Option<Team> {
        let i = self.teams.iter().position(|t| t.name == name)?;
        let t = self.teams.remove(i);
        t.members.iter().for_each(|m| drop(self.on.remove(m)));
        self.team_order.remove(name);
        self.dirty = true;
        Some(t)
    }
    pub fn score(&self, holder: &str, obj: &str) -> Option<i32> {
        self.scores.get(holder)?.get(obj).map(|s| s.value)
    }

    /// A score as a text shows it, in its own number format or the objective's
    /// (`ScoreContents.getScore`); nothing where there is none.
    pub fn shown(&self, holder: &str, obj: &str) -> Text {
        let Some(score) = self.scores.get(holder).and_then(|s| s.get(obj)) else { return Text::empty() };
        let number = Text::plain(score.value.to_string());
        let default = || self.objectives.iter().find(|o| o.name == obj).and_then(|o| o.format.as_ref());
        let Some(Tag::Compound(format)) = score.format.as_ref().or_else(default) else { return number };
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
        let scores = &self.cmd.scores;
        if scores.on.is_empty() {
            return None;
        }
        if let Some(p) = self.players.get(&id) {
            return scores.team_of(&p.snap.name);
        }
        let uuid = self.mobs.list.get(&id).map(|m| m.uuid).or_else(|| Some(self.entities.get(&id)?.uuid))?;
        scores.team_of(uuid.hyphenated().encode_lower(&mut uuid::Uuid::encode_buffer())).or_else(|| {
            let m = self.mobs.list.get(&id).filter(|m| m.t.is_a(crate::game::mob::types_gen::base::TAMABLEANIMAL))?;
            let owner = self.players.all().find(|p| Some(p.snap.uuid) == m.owner)?;
            scores.team_of(&owner.snap.name)
        })
    }

    /// A name with its team's prefix, suffix and colour (vanilla `PlayerTeam.formatNameForTeam`).
    pub(in crate::game::sim) fn team_decorate(&self, id: i32, name: Text) -> Text {
        Self::decorate(self.entity_team(id), name)
    }

    /// `team_decorate` for a score holder (a player's name).
    pub(in crate::game::sim) fn team_decorate_holder(&self, holder: &str, name: Text) -> Text {
        Self::decorate(self.cmd.scores.team_of(holder), name)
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
    pub(in crate::game::sim) fn score_of(&self, holder: &str, obj: &str) -> Option<i32> {
        self.cmd.scores.score(holder, obj)
    }
}
