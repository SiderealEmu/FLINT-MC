//! Chat messages as vanilla sends them. A Java client decorates a chat message itself from
//! the chat type (`minecraft:chat_type`, one of the registries sent at configuration): a
//! player's own message comes as a player chat packet, what commands say (/say, /me, /msg,
//! /teammsg) as a disguised one. Bedrock players and the server log get the same decoration
//! done here.

use crate::text::Text;
use uuid::Uuid;

/// Vanilla's chat types (`ChatType`), by registry name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chat,
    Say,
    Emote,
    MsgIncoming,
    MsgOutgoing,
    TeamIncoming,
    TeamOutgoing,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Chat => "minecraft:chat",
            Kind::Say => "minecraft:say_command",
            Kind::Emote => "minecraft:emote_command",
            Kind::MsgIncoming => "minecraft:msg_command_incoming",
            Kind::MsgOutgoing => "minecraft:msg_command_outgoing",
            Kind::TeamIncoming => "minecraft:team_msg_command_incoming",
            Kind::TeamOutgoing => "minecraft:team_msg_command_outgoing",
        }
    }

    /// Its id in the `minecraft:chat_type` registry Java clients got at configuration.
    pub fn java_id(self) -> Option<i32> {
        let name = self.name().strip_prefix("minecraft:").unwrap_or(self.name());
        crate::data::java_registry("minecraft:chat_type").iter().position(|n| *n == name).map(|i| i as i32)
    }

    /// `ChatType.chat` decoration: the translation and its arguments (`sender`, `target`,
    /// `content`), and the style.
    pub fn decorate(self, name: &Text, target: Option<&Text>, content: &Text) -> Text {
        let target = || target.cloned().unwrap_or_default();
        match self {
            Kind::Chat => Text::tr("chat.type.text", vec![name.clone(), content.clone()]),
            Kind::Say => Text::tr("chat.type.announcement", vec![name.clone(), content.clone()]),
            Kind::Emote => Text::tr("chat.type.emote", vec![name.clone(), content.clone()]),
            Kind::MsgIncoming => Text::tr("commands.message.display.incoming", vec![name.clone(), content.clone()]).color("gray").italic(),
            Kind::MsgOutgoing => Text::tr("commands.message.display.outgoing", vec![target(), content.clone()]).color("gray").italic(),
            Kind::TeamIncoming => Text::tr("chat.type.team.text", vec![target(), name.clone(), content.clone()]),
            Kind::TeamOutgoing => Text::tr("chat.type.team.sent", vec![target(), name.clone(), content.clone()]),
        }
    }
}

/// A player's own chat message (Java's player chat packet). Flint does not sign chat, so
/// it goes out unsigned, as from an offline-mode vanilla server.
#[derive(Clone, Debug)]
pub struct Signed {
    pub sender: Uuid,
    pub body: String,
    /// Milliseconds since the epoch and the salt (0 for an unsigned message).
    pub timestamp: i64,
    pub salt: i64,
}

/// One chat message for one or more players.
#[derive(Clone, Debug)]
pub struct Line {
    pub kind: Kind,
    /// The sender's decorated name (`ChatType.Bound.name`).
    pub name: Text,
    /// Whom a /msg went to, or the team of a /teammsg.
    pub target: Option<Text>,
    pub content: Text,
    /// Set for a player's chat message (a player chat packet on Java); commands' messages
    /// go out disguised.
    pub player: Option<Signed>,
}

impl Line {
    pub fn new(kind: Kind, name: Text, target: Option<Text>, content: Text) -> Line {
        Line { kind, name, target, content, player: None }
    }

    /// What Bedrock players and the log see.
    pub fn text(&self) -> Text {
        self.kind.decorate(&self.name, self.target.as_ref(), &self.content)
    }
}

/// `StringUtil.isAllowedChatCharacter`: `§`, control characters and DEL can't be typed.
pub fn allowed_char(c: char) -> bool {
    c != '\u{a7}' && c >= ' ' && c != '\u{7f}'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorations_follow_the_chat_types() {
        let (name, msg) = (Text::plain("Alex"), Text::plain("hi"));
        assert_eq!(Line::new(Kind::Chat, name.clone(), None, msg.clone()).text().to_plain(), "<Alex> hi");
        assert_eq!(Line::new(Kind::Say, name.clone(), None, msg.clone()).text().to_plain(), "[Alex] hi");
        assert_eq!(Line::new(Kind::Emote, name.clone(), None, msg.clone()).text().to_plain(), "* Alex hi");
        let to = Some(Text::plain("Steve"));
        assert_eq!(Line::new(Kind::MsgOutgoing, name.clone(), to.clone(), msg.clone()).text().to_plain(), "You whisper to Steve: hi");
        assert_eq!(Line::new(Kind::MsgIncoming, name.clone(), to, msg.clone()).text().to_plain(), "Alex whispers to you: hi");
        let team = Some(Text::plain("[Red]"));
        assert_eq!(Line::new(Kind::TeamOutgoing, name.clone(), team.clone(), msg.clone()).text().to_plain(), "-> [Red] <Alex> hi");
        assert_eq!(Line::new(Kind::TeamIncoming, name, team, msg).text().to_plain(), "[Red] <Alex> hi");
        // Vanilla's registry order, as the probe of a vanilla server showed.
        let ids: Vec<_> = [Kind::Chat, Kind::Emote, Kind::MsgIncoming, Kind::MsgOutgoing, Kind::Say, Kind::TeamIncoming, Kind::TeamOutgoing].iter().map(|k| k.java_id()).collect();
        assert_eq!(ids, (0..7).map(Some).collect::<Vec<_>>());
        assert!(allowed_char('a') && allowed_char('é') && !allowed_char('\u{a7}') && !allowed_char('\n') && !allowed_char('\u{7f}'));
    }
}
