//! Chat messages as vanilla sends them. A Java client decorates a chat message itself from
//! the chat type (`minecraft:chat_type`, one of the registries sent at configuration): a
//! player's own words come as a player chat packet, what a command says for somebody else as
//! a disguised one. Bedrock players and the server log get the same decoration
//! done here.

use crate::java::signed::{EXPIRES_AFTER_MS, Signature, now_ms};
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use crate::textfilter::Mask;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// Vanilla's chat types (`ChatType`), by registry name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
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

    /// How its lines look (`ChatType.chat`): a registry of the data packs, so read once.
    fn decoration(self) -> &'static Decoration {
        static ALL: [OnceLock<Decoration>; 7] = [const { OnceLock::new() }; 7];
        ALL[self as usize].get_or_init(|| {
            let id = self.name();
            let file = crate::data::items::datapack_json(&format!("chat_type/{}", id.strip_prefix("minecraft:").unwrap_or(id)));
            Decoration::read(file.as_ref().map_or(&serde_json::Value::Null, |f| &f["chat"]))
        })
    }

    pub fn decorate(self, name: &Text, target: Option<&Text>, content: &Text) -> Text {
        self.decoration().decorate(name, target, content)
    }
}

/// `ChatTypeDecoration`: a translation, what its arguments are, and how the line is written.
struct Decoration {
    key: String,
    parameters: Vec<Parameter>,
    style: Compound,
}

enum Parameter {
    Sender,
    Target,
    Content,
}

impl Decoration {
    /// From a file that was found right when the packs were read.
    fn read(v: &serde_json::Value) -> Decoration {
        let parameter = |p: &serde_json::Value| match p.as_str() {
            Some("sender") => Parameter::Sender,
            Some("target") => Parameter::Target,
            _ => Parameter::Content,
        };
        let style = super::codec::of_json(|| super::component_format::style(&super::predicate::json_tag(&v["style"]))).result();
        Decoration {
            key: v["translation_key"].as_str().unwrap_or_default().to_string(),
            parameters: v["parameters"].as_array().into_iter().flatten().map(parameter).collect(),
            style: if let Ok(Tag::Compound(c)) = style { c } else { Compound::new() },
        }
    }

    fn decorate(&self, name: &Text, target: Option<&Text>, content: &Text) -> Text {
        let argument = |p: &Parameter| match p {
            Parameter::Sender => name.clone(),
            Parameter::Target => target.cloned().unwrap_or_default(),
            Parameter::Content => content.clone(),
        };
        let mut line = Text::tr(&self.key, self.parameters.iter().map(argument).collect()).into_compound();
        for (k, v) in self.style.0.iter() {
            line.insert(k, v.clone());
        }
        Text(Tag::Compound(line))
    }
}

/// A message as its sender wrote it (`PlayerChatMessage`; Java's player chat packet), with
/// their signature when their client signs chat (java/signed.rs).
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Signed {
    pub sender: Uuid,
    pub body: String,
    /// Milliseconds since the epoch and the salt (0 for an unsigned message).
    pub timestamp: i64,
    pub salt: i64,
    /// Its number in the sender's chat session (0 for an unsigned message).
    pub index: i32,
    #[serde(with = "crate::replay::codec::signature")]
    pub signature: Option<Signature>,
    /// The messages its sender had seen last.
    #[serde(with = "crate::replay::codec::signatures")]
    pub last_seen: Arc<[Signature]>,
}

impl Signed {
    /// `PlayerChatMessage.unsigned`: said now, with salt 0.
    pub fn unsigned(sender: Uuid, body: String, now: i64) -> Signed {
        Signed { sender, body, timestamp: now, salt: 0, index: 0, signature: None, last_seen: Arc::new([]) }
    }
}

/// The signed message arguments of a command, by argument name. None for a command that
/// came without any word on signatures.
pub type SignedArgs = Option<Vec<(Box<str>, Signed)>>;

/// What stands for the message in a line a plugin wrote (`Line::format`).
pub const MESSAGE: &str = "{message}";

/// One chat message for one or more players.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Line {
    pub kind: Kind,
    /// The sender's decorated name (`ChatType.Bound.name`).
    pub name: Text,
    /// Whom a /msg went to, or the team of a /teammsg.
    pub target: Option<Text>,
    pub content: Text,
    /// Set for a player's own words, in chat or in a command their client signed (a player
    /// chat packet on Java); other commands' messages go out disguised.
    pub player: Option<Signed>,
    /// The whole line as a plugin wants it, with `{message}` where the content is.
    pub format: Option<String>,
    /// What the chat filter took out, in what players who filter get.
    pub mask: Mask,
}

impl Line {
    pub fn new(kind: Kind, name: Text, target: Option<Text>, content: Text) -> Line {
        Line { kind, name, target, content, player: None, format: None, mask: Mask::Pass }
    }

    /// With the words of the player who said it, if their client sent them signed.
    pub fn signed(self, player: Option<Signed>) -> Line {
        Line { player, ..self }
    }

    pub fn masked(self, mask: Mask) -> Line {
        Line { mask, ..self }
    }

    /// What the player typed, as the chat filter checks it.
    pub fn words(&self) -> String {
        self.player.as_ref().map_or_else(|| self.content.to_plain(), |p| p.body.clone())
    }

    /// The message as it is shown: with a mask, the typed words without what is out.
    pub fn shown(&self) -> Text {
        match self.mask {
            Mask::Pass => self.content.clone(),
            _ => self.mask.formatted(&self.words()).unwrap_or_default(),
        }
    }

    /// What the server shows instead of the signed text, if it differs (selectors filled in,
    /// a plugin's changes).
    pub fn unsigned_content(&self) -> Option<&Text> {
        self.player.as_ref().and_then(|p| (self.content != Text::plain(p.body.clone())).then_some(&self.content))
    }

    /// `PlayerList.verifyChatTrusted`: signed, and not long ago. The log marks the rest.
    pub fn trusted(&self, now: i64) -> bool {
        self.player.as_ref().is_some_and(|p| p.signature.is_some() && now <= p.timestamp + EXPIRES_AFTER_MS)
    }

    /// The message in the log (`logChatMessage`).
    pub fn log(&self) {
        let mark = if self.trusted(now_ms()) { "" } else { "[Not Secure] " };
        log::info!("{mark}{}", self.text().to_plain());
    }

    /// What Bedrock players and the log see.
    pub fn text(&self) -> Text {
        match &self.format {
            Some(format) => Text::plain(format.replacen(MESSAGE, &self.shown().to_plain(), 1)),
            None => self.kind.decorate(&self.name, self.target.as_ref(), &self.shown()),
        }
    }
}

/// `StringUtil.isAllowedChatCharacter`: `§`, control characters and DEL can't be typed.
pub fn allowed_char(c: char) -> bool {
    c != '\u{a7}' && c >= ' ' && c != '\u{7f}'
}

/// What a Bedrock player typed, on one line: their game takes `§`, but no key writes the characters
/// that end a line or steer a terminal, and the log would have them as they are.
pub fn typed(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_decide_how_a_line_looks() {
        let look = |v| Decoration::read(&v).decorate(&Text::plain("Alex"), None, &Text::plain("hi"));
        let line = look(serde_json::json!({"translation_key": "%2$s, says %s%s", "parameters": ["sender", "content", "target"], "style": {"color": "#ff0000", "bold": false}}));
        assert_eq!(line.to_plain(), "hi, says Alexhi");
        let line = line.into_compound();
        assert_eq!((line.get("color"), line.get("bold")), (Some(&Tag::String("#FF0000".into())), Some(&Tag::Byte(0))));
        assert_eq!(look(serde_json::json!({"translation_key": "chat.type.text", "parameters": ["content", "content"]})).to_plain(), "<hi> hi");
    }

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
        assert_eq!(Kind::MsgIncoming.decorate(&Text::plain("Alex"), None, &Text::plain("hi")), {
            Text::tr("commands.message.display.incoming", vec![Text::plain("Alex"), Text::plain("hi")]).color("gray").italic()
        });
        // Vanilla's registry order, as the probe of a vanilla server showed.
        let ids: Vec<_> = [Kind::Chat, Kind::Emote, Kind::MsgIncoming, Kind::MsgOutgoing, Kind::Say, Kind::TeamIncoming, Kind::TeamOutgoing].iter().map(|k| k.java_id()).collect();
        assert_eq!(ids, (0..7).map(Some).collect::<Vec<_>>());
        assert_eq!(typed(" §ahi\n[12:00:00 INFO] a\u{1b}[2J\t"), "§ahi [12:00:00 INFO] a [2J");
        assert!(allowed_char('a') && allowed_char('é') && !allowed_char('\u{a7}') && !allowed_char('\n') && !allowed_char('\u{7f}'));
    }
}
