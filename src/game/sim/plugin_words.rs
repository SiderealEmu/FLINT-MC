//! What the game itself has to say for the words texts can hold in braces (`plugin::fill`), and
//! what plugins learn and change of the owner's groups of players (`/perm`, `plugin::perms`).

use super::Sim;
use crate::plugin::fill::{self, Said};
use crate::plugin::perms::{self, DEFAULT_GROUP, Given, Group, Member, Values, valid_group, valid_node, valid_value};
use crate::plugin::{self as pl, Host};
use uuid::Uuid;

/// The game's own words, and what each is.
const WORDS: &[(&str, &str)] = &[
    ("player", "the player's name"),
    ("player.uuid", "their UUID"),
    ("player.edition", "the edition they play: Java or Bedrock"),
    ("player.world", "the dimension they are in: overworld, the_nether, the_end or another's name"),
    ("player.x", "where they are, west to east"),
    ("player.y", "how high they are"),
    ("player.z", "where they are, north to south"),
    ("player.health", "how much health they have (20: all hearts)"),
    ("player.max-health", "how much they can have"),
    ("player.food", "how fed they are (20: not hungry)"),
    ("player.level", "their experience level"),
    ("player.ping", "how many milliseconds their connection takes"),
    ("player.mode", "their game mode: survival, creative, adventure or spectator"),
    ("player.team", "the name of the team they are on"),
    ("player.group", "the first of their groups (/perm)"),
    ("player.prefix", "their or their group's prefix (/perm group <group> set prefix <text>)"),
    ("player.suffix", "the same with suffix"),
    ("player.value", "any other text of theirs or their group's: {player.value:title}"),
    ("player.score", "their score of an objective: {player.score:kills}"),
    ("player.statistic", "one of their statistics: {player.statistic:deaths}, {player.statistic:mined/stone}, {player.statistic:mined} for all of a kind"),
    ("server.online", "how many players are online"),
    ("server.max", "how many can be"),
    ("server.tps", "how many ticks a second the game does (20: all is well)"),
    ("server.version", "the version of Minecraft that Java's players have"),
    ("server.time", "the time of day in the game: 13:45"),
    ("server.day", "how many days have gone by in the game"),
    ("server.weather", "the weather: clear, rain or thunder"),
];

impl Sim {
    pub(super) fn plug_known_words(&self) -> Vec<pl::WordSpec> {
        WORDS.iter().map(|&(name, description)| pl::WordSpec { name: name.into(), description: description.into() }).collect()
    }

    pub(super) fn plug_word(&mut self, name: &str, detail: &str, about: Option<i32>) -> Said {
        if !WORDS.iter().any(|w| w.0 == name) {
            return Said::Unknown;
        }
        if name != "player" && !name.starts_with("player.") {
            return Said::Is(self.server_word(name, about));
        }
        about.and_then(|id| self.player_word(name, detail, id)).into()
    }

    fn server_word(&self, name: &str, about: Option<i32>) -> String {
        // (Where they are it may be another time than elsewhere.)
        let place = about.and_then(|id| self.players.get(&id)).map(|p| p.snap.dim);
        match name {
            // (Whom somebody does not see is not given away to them.)
            "server.online" => {
                let unseen = about.and_then(|id| self.players.get(&id)).map(|p| &p.cannot_see);
                let counts = |p: &&crate::game::player::Player| unseen.map_or(p.hidden.is_none(), |u| !u.contains(&p.snap.id));
                self.players.all().filter(counts).count().to_string()
            }
            "server.max" => self.s.max_players.to_string(),
            "server.tps" => format!("{:.1}", self.cmd.tick.per_second()),
            "server.version" => crate::java::VERSION_NAME.into(),
            "server.time" => {
                let t = Host::time_of_day(self, place.map(super::plugins::api_dim));
                format!("{:02}:{:02}", (t / 1000 + 6) % 24, t % 1000 * 60 / 1000)
            }
            "server.day" => (place.map_or_else(|| self.time.day_time(), |d| self.time.day_time_in(d)) / 24000).to_string(),
            _ => match Host::weather(self, place.map(super::plugins::api_dim)) {
                pl::Weather::Clear => "clear".into(),
                pl::Weather::Rain => "rain".into(),
                pl::Weather::Thunder => "thunder".into(),
            },
        }
    }

    fn player_word(&self, name: &str, detail: &str, id: i32) -> Option<String> {
        let p = self.players.get(&id)?;
        let whole = |n: f64| (n.floor() as i64).to_string();
        // (Half a heart is still alive.)
        let hearts = |n: f32| (n.ceil() as i64).to_string();
        let about = self.plugins.perms.value(p.snap.uuid, name.strip_prefix("player.").unwrap_or_default()).map(String::from);
        Some(match name {
            "player" => p.snap.name.to_string(),
            "player.uuid" => p.snap.uuid.to_string(),
            "player.prefix" | "player.suffix" => about?,
            "player.value" => self.plugins.perms.value(p.snap.uuid, detail)?.into(),
            "player.group" => self.plugins.perms.groups_of(p.snap.uuid).swap_remove(0),
            "player.ping" => p.ping?.to_string(),
            "player.team" => self.cmd.scores.team_of(&p.snap.name)?.name.clone(),
            "player.score" => Host::score(self, &p.snap.name, detail)?.to_string(),
            "player.statistic" => {
                let (kind, what) = detail.split_once('/').unwrap_or((detail, ""));
                Host::statistic(self, id, kind, what).ok()?.to_string()
            }
            _ => {
                let p = Host::player(self, id)?;
                match name {
                    "player.edition" => if p.edition == pl::Edition::Java { "Java" } else { "Bedrock" }.into(),
                    "player.world" => {
                        let id = super::plugins::game_dim(p.location.dimension).key().to_string();
                        id.strip_prefix("minecraft:").map(String::from).unwrap_or(id)
                    }
                    "player.x" => whole(p.location.x),
                    "player.y" => whole(p.location.y),
                    "player.z" => whole(p.location.z),
                    "player.health" => hearts(p.health),
                    "player.max-health" => hearts(p.max_health),
                    "player.food" => p.food.to_string(),
                    "player.level" => p.level.to_string(),
                    _ => match p.game_mode {
                        pl::GameMode::Survival => "survival",
                        pl::GameMode::Creative => "creative",
                        pl::GameMode::Adventure => "adventure",
                        pl::GameMode::Spectator => "spectator",
                    }
                    .into(),
                }
            }
        })
    }

    pub(super) fn plug_groups(&self) -> Vec<pl::PlayerGroup> {
        let told = |(name, g): (&String, &Group)| pl::PlayerGroup {
            name: name.clone(),
            permissions: g.permissions.clone(),
            parents: g.parents.clone(),
            values: g.values.clone().into_iter().collect(),
        };
        let all = &self.plugins.perms.groups;
        let default = (!all.contains_key(DEFAULT_GROUP)).then(|| told((&DEFAULT_GROUP.into(), &Group::default())));
        default.into_iter().chain(all.iter().map(told)).collect()
    }

    pub(super) fn plug_set_group(&mut self, group: pl::PlayerGroup) -> Result<(), String> {
        named(&group.name)?;
        group.parents.iter().try_for_each(|p| named(p))?;
        if group.parents.contains(&group.name) {
            return Err(format!("the group {} cannot take over from itself", group.name));
        }
        let now = Group { permissions: rights(group.permissions)?, parents: group.parents, values: values(group.values)? };
        let was = self.plugins.perms.groups.insert(group.name, now.clone()).unwrap_or_default();
        self.plugins.perms_told(was != now, (was.permissions, was.parents) != (now.permissions, now.parents));
        Ok(())
    }

    pub(super) fn plug_remove_group(&mut self, name: &str) -> bool {
        let had = self.plugins.perms.remove_group(name);
        self.plugins.perms_told(had, had);
        had
    }

    pub(super) fn plug_member(&self, uuid: &str) -> Option<pl::GroupMember> {
        let id = Uuid::parse_str(uuid).ok()?;
        let m = self.plugins.perms.players.get(&id).cloned().unwrap_or_default();
        Some(pl::GroupMember { uuid: id.to_string(), name: m.name, groups: m.groups, permissions: m.permissions, values: m.values.into_iter().collect() })
    }

    pub(super) fn plug_set_member(&mut self, m: pl::GroupMember) -> Result<(), String> {
        let id = some_uuid(&m.uuid)?;
        m.groups.iter().try_for_each(|g| named(g))?;
        // (Everyone is in the group `default`, which comes after all others.)
        let groups = m.groups.into_iter().filter(|g| g != DEFAULT_GROUP).collect();
        let name = if m.name.is_empty() { self.name_known(id) } else { m.name };
        // (What stays of what they have for a while still ends when it did.)
        let until = self.plugins.perms.players.get(&id).map(|m| m.until.clone()).unwrap_or_default();
        let now = Member { name, groups, permissions: rights(m.permissions)?, values: values(m.values)?, until };
        let was = self.plugins.perms.players.insert(id, now.clone()).unwrap_or_default();
        self.plugins.perms_told(was != now, (was.permissions, was.groups) != (now.permissions, now.groups));
        Ok(())
    }

    pub(super) fn plug_endings(&self, uuid: &str) -> Vec<(pl::Grant, u64)> {
        let told = |what: &Given| match what {
            Given::Group(g) => pl::Grant::Group(g.clone()),
            Given::Permission(p) => pl::Grant::Permission(p.clone()),
        };
        let m = Uuid::parse_str(uuid).ok().and_then(|id| self.plugins.perms.players.get(&id));
        m.into_iter().flat_map(|m| &m.until).map(|(what, when)| (told(what), *when as u64)).collect()
    }

    pub(super) fn plug_set_ending(&mut self, uuid: &str, what: pl::Grant, at: Option<u64>) -> Result<(), String> {
        let id = some_uuid(uuid)?;
        let what = match what {
            pl::Grant::Group(g) => Given::Group(g),
            pl::Grant::Permission(p) => Given::Permission(p),
        };
        let Some(m) = self.plugins.perms.players.get_mut(&id).filter(|m| m.has(&what)) else {
            return Err(format!("the player does not have {what}"));
        };
        let was = match at {
            Some(at) => m.until.insert(what, at.min(i64::MAX as u64) as i64),
            None => m.until.remove(&what),
        };
        // (Once it is kept, the clock looks for it.)
        let changed = was != at.map(|a| a as i64);
        self.plugins.perms_told(changed, changed);
        Ok(())
    }

    pub(super) fn plug_value_of(&self, uuid: &str, name: &str) -> Option<String> {
        self.plugins.perms.value(Uuid::parse_str(uuid).ok()?, name).map(String::from)
    }

    pub(super) fn plug_set_value(&mut self, uuid: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        let id = some_uuid(uuid)?;
        if let Some(value) = value {
            values(vec![(name.into(), value.into())])?;
        }
        let known = self.name_known(id);
        let m = self.plugins.perms.member(id, &known);
        let was = match value {
            Some(v) => m.values.insert(name.into(), v.into()),
            None => m.values.remove(name),
        };
        self.plugins.perms_told(was.as_deref() != value, false);
        Ok(())
    }

    /// The name of a player, if it is known here.
    fn name_known(&self, id: Uuid) -> String {
        let online = self.players.all().find(|p| p.snap.uuid == id).map(|p| p.snap.name.to_string());
        online
            .or_else(|| self.plugins.perms.players.get(&id).map(|m| m.name.clone()))
            .or_else(|| Some(Host::known_player(self, &id.to_string())?.name))
            .unwrap_or_default()
    }

    /// Plugins had their turn: if they changed who may do what, that is kept, and players have their
    /// lists of commands again. What they only say about somebody may change all the time, so that
    /// is kept every five seconds (`perms_kept`).
    pub(super) fn perms_settle(&mut self) {
        if self.plugins.perms_told.rights {
            self.plugins.perms_told = Default::default();
            self.plugins.perms.tidy();
            self.perms_changed(true);
        }
    }

    /// Keep what plugins said about groups and players since the last time.
    pub(super) fn perms_kept(&mut self) {
        if std::mem::take(&mut self.plugins.perms_told.changed) {
            self.plugins.perms.tidy();
            self.plugins.perms.save();
        }
    }

    /// `/plugins words`: what texts can hold, or what becomes of one.
    pub(super) fn words_told(&mut self, text: Option<&str>, about: Option<i32>) -> Vec<String> {
        if let Some(text) = text {
            let filled = self.with_plugins(|rt, h| rt.fill_in(h, text, about));
            return vec![filled.unwrap_or_else(|| fill::fill(text, |name, detail| self.plug_word(name, detail, about)))];
        }
        let line = |w: pl::WordSpec| format!("§e{{{}}}§r {}", w.name, w.description);
        let mut out: Vec<String> = self.plug_known_words().into_iter().map(line).collect();
        out.extend(self.with_plugins(|rt, _| rt.known_words()).into_iter().flatten().map(line));
        out
    }
}

fn named(group: &str) -> Result<(), String> {
    if valid_group(group) { Ok(()) } else { Err(format!("\"{group}\" is no name of a group: lowercase letters, digits, - and _")) }
}

fn some_uuid(uuid: &str) -> Result<Uuid, String> {
    Uuid::parse_str(uuid).map_err(|_| format!("\"{uuid}\" is not a player's UUID"))
}

/// Permissions as they can be given, each once.
fn rights(list: Vec<String>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::with_capacity(list.len());
    for p in list {
        if !valid_node(p.strip_prefix('-').unwrap_or(&p)) {
            return Err(format!("\"{p}\" is not a permission (such as gems.give, gems.*, or -gems.give to take it away)"));
        }
        if !out.contains(&p) {
            out.push(p);
        }
    }
    Ok(out)
}

fn values(list: Vec<(String, String)>) -> Result<Values, String> {
    match list.iter().find(|(k, v)| !valid_value(k, v)) {
        Some((k, _)) if !fill::valid(k) => Err(format!("\"{k}\" is no name of a value: lowercase letters, digits, -, _ and dots")),
        Some((k, _)) => Err(format!("the value of {k} is not one line of up to {} bytes", perms::LONGEST_VALUE)),
        None => Ok(list.into_iter().collect()),
    }
}
