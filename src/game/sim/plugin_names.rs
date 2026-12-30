//! Words in the chat that can be clicked on, the names above heads and the server list entry,
//! as plugins have them (plugin API 0.45).
//!
//! Java draws the name above a player's head (and in its player list) from the team they are
//! on. So for Java's clients a player with a name tag is on a made-up team of their own, which
//! no command or save file knows of; who sees the name and who is pushed is as on the team
//! they really are on. Bedrock knows no teams: its clients are told the finished name
//! (`PlayerSnapshot::shown_name`), which tells them of real teams' prefixes and colours too.

use super::command_out::{CmdEvent, TeamInfo};
use super::*;
use crate::plugin::{MessagePart, NameTag, words};
use crate::text::Text;

/// The made-up teams' names begin with this; a real team's cannot hold a colon.
const TAG: &str = "flint:";

/// `always` and `never`, the rules every client knows for itself (`TeamInfo`).
const ALWAYS: u8 = 0;
const NEVER: u8 = 1;

/// What a rule about one's own and other teams comes to for somebody who is on the same team
/// or is not. `spares` is the rule that says no to the own team, `only` the one that says no
/// to others.
fn comes_to(rule: u8, same: bool, spares: u8, only: u8) -> u8 {
    match rule {
        ALWAYS | NEVER => rule,
        r if (r == spares && same) || (r == only && !same) => NEVER,
        _ => ALWAYS,
    }
}

impl Sim {
    // ---------- the chat ----------

    fn parts_for(p: &Player, java: &Arc<Text>, plain: &Arc<Text>) -> Event {
        let text = if p.snap.edition == Edition::Java { java } else { plain };
        Event::Message { text: text.clone(), overlay: false }
    }

    pub(super) fn plug_send_parts(&mut self, id: i32, parts: &[MessagePart]) -> Result<(), String> {
        let p = self.players.get(&id).ok_or(crate::plugin::fails::NO_PLAYER)?;
        let java = Arc::new(words::java(parts));
        p.send(Self::parts_for(p, &java, &Arc::new(Text::plain(words::plain(parts)))));
        self.chat_line(id, &java, true);
        Ok(())
    }

    pub(super) fn plug_broadcast_parts(&mut self, parts: &[MessagePart]) {
        let plain = words::plain(parts);
        log::info!("{}", super::plugins::strip_codes(&plain));
        let (java, plain) = (Arc::new(words::java(parts)), Arc::new(Text::plain(plain)));
        for p in self.players.all() {
            p.send(Self::parts_for(p, &java, &plain));
        }
        for id in self.players.all_ids().copied().collect::<Vec<_>>() {
            self.chat_line(id, &java, true);
        }
    }

    // ---------- names above heads ----------

    pub(super) fn plug_name_tag(&mut self, id: i32, tag: Option<NameTag>) -> Result<(), String> {
        let p = self.players.get_mut(&id).ok_or(crate::plugin::fails::NO_PLAYER)?;
        if p.name_tag == tag {
            return Ok(());
        }
        let was = std::mem::replace(&mut p.name_tag, tag).is_some();
        let (name, on) = (p.snap.name.clone(), p.name_tag.is_some());
        match (was, on) {
            (true, false) => self.tag_gone(&name),
            _ => {
                for v in self.java_players() {
                    self.send_tag(v, id, if was { 2 } else { 0 });
                }
            }
        }
        self.refresh_shown_name(id);
        Ok(())
    }

    fn java_players(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.players.all().filter(|p| p.snap.edition == Edition::Java).map(|p| p.snap.id).collect();
        ids.sort_unstable();
        ids
    }

    /// The made-up team of player `id` as `viewer` has to have it (0: new, 2: changed).
    fn send_tag(&self, viewer: i32, id: i32, method: u8) {
        let (Some(v), Some(p)) = (self.players.get(&viewer), self.players.get(&id)) else { return };
        let Some(tag) = &p.name_tag else { return };
        let real = self.teams().team_of(&p.snap.name);
        let same = p.team.is_some() && p.team == v.team;
        let mut info = real.map(Self::team_info).unwrap_or(TeamInfo {
            display: Text::empty(),
            // What a new team has: friendly fire, and its players see each other.
            flags: 3,
            nametag: ALWAYS,
            collision: ALWAYS,
            color: 16,
            prefix: Text::empty(),
            suffix: Text::empty(),
        });
        // Whoever is on no team sees every name but those nobody sees.
        info.nametag = if tag.hidden {
            NEVER
        } else if v.team.is_none() && info.nametag != NEVER {
            ALWAYS
        } else {
            comes_to(info.nametag, same, 3, 2)
        };
        info.collision = comes_to(info.collision, same, 3, 2);
        if let Some(c) = tag.colour {
            info.color = c.number();
        }
        (info.prefix, info.suffix) = (Text::plain(tag.prefix.as_str()), Text::plain(tag.suffix.as_str()));
        let members = if method == 0 { vec![p.snap.name.to_string()] } else { Vec::new() };
        v.send(Event::Cmd(Arc::new(CmdEvent::Team { name: format!("{TAG}{}", p.snap.name), method, info: Some(info), members })));
    }

    /// Whether `holder` is an online player with a name tag: Java's clients have them on their
    /// made-up team then, and leave the game when told to take them off another.
    pub(super) fn is_tagged(&self, holder: &str) -> bool {
        self.players.all().any(|p| p.name_tag.is_some() && &*p.snap.name == holder)
    }

    /// A player's name tag ends (or the player leaves): clients forget the made-up team and
    /// have them on their real one again.
    pub(super) fn tag_gone(&self, name: &str) {
        let real = self.teams().team_of(name).map(|t| t.name.clone());
        self.broadcast_all(Event::Cmd(Arc::new(CmdEvent::Team { name: format!("{TAG}{name}"), method: 1, info: None, members: Vec::new() })));
        if let Some(team) = real {
            self.broadcast_all(Event::Cmd(Arc::new(CmdEvent::Team { name: team, method: 3, info: None, members: vec![name.to_string()] })));
        }
    }

    /// The name tags there are, for a player who just came (after the real teams).
    pub(super) fn tags_join(&mut self, id: i32) {
        let java = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java);
        for other in self.tagged() {
            if java {
                self.send_tag(id, other, 0);
            }
        }
        self.refresh_shown_name(id);
    }

    fn tagged(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.players.all().filter(|p| p.name_tag.is_some()).map(|p| p.snap.id).collect();
        ids.sort_unstable();
        ids
    }

    /// Real teams changed, or who is on them: what follows from their rules for name tags is
    /// told anew, and `members`' names are put together again for Bedrock.
    pub(super) fn tags_follow_teams(&mut self, members: &[String]) {
        let tagged = self.tagged();
        if !tagged.is_empty() {
            for v in self.java_players() {
                for &id in &tagged {
                    self.send_tag(v, id, 2);
                }
            }
        }
        let ids: Vec<i32> = members.iter().filter_map(|m| self.players.all().find(|p| *p.snap.name == **m).map(|p| p.snap.id)).collect();
        for id in ids {
            self.refresh_shown_name(id);
        }
    }

    /// Put together the name above a player's head for clients that know no teams.
    fn refresh_shown_name(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let team = self.teams().team_of(&p.snap.name);
        let team_colour = team.map(|t| t.color).filter(|c| *c < 16);
        let name = match (&p.name_tag, team) {
            (Some(t), _) if t.hidden => String::new(),
            (_, Some(t)) if t.nametag == "never" => String::new(),
            (Some(t), _) => words::dressed(&p.snap.name, &t.prefix, &t.suffix, t.colour.map(|c| c.number()).or(team_colour)),
            (None, Some(t)) => words::dressed(&p.snap.name, &t.prefix.to_legacy(), &t.suffix.to_legacy(), team_colour),
            (None, None) => p.snap.name.to_string(),
        };
        let name: Option<Arc<str>> = (*name != *p.snap.name).then(|| crate::text::for_bedrock(&name).into());
        if name == p.snap.shown_name {
            return;
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.snap.shown_name = name.clone();
        }
        self.broadcast_all(Event::ShownName { id, name });
    }

    // ---------- the player list ----------

    pub(super) fn plug_list_order(&mut self, id: i32, order: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if std::mem::replace(&mut p.snap.list_order, order) != order {
            let uuid = p.snap.uuid;
            self.broadcast_all(Event::ListOrder { uuid, order });
        }
    }

    // ---------- the server list ----------

    pub(super) fn plug_server_list(&mut self, listing: Option<crate::game::Listing>) {
        *self.cmd.control.listing.write() = listing.map(Arc::new);
    }

    /// The plugins stop: names and the list are as they were.
    pub(super) fn plugin_names_clear(&mut self) {
        for id in self.tagged() {
            let _ = self.plug_name_tag(id, None);
        }
        let ids: Vec<i32> = self.players.all_ids().copied().collect();
        for id in ids {
            self.plug_list_order(id, 0);
        }
        self.plug_server_list(None);
    }
}
