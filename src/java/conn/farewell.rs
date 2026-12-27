//! What a client is told when its connection ends: the texts of vanilla's
//! `Connection.exceptionCaught` and of the packet listeners of each state.

use super::{Conn, cb};
use crate::nbt::Tag;
use crate::text::Text;
use std::io;

/// Which packets the client understands now (vanilla's `disconnectPacketType`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Login,
    /// Between two states: the server has said its last word in one, and the client has not
    /// answered yet. Nothing can be said.
    Between(Listens),
    Configuration,
    Play,
}

/// Whose packets still come in between two states.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Listens {
    Login,
    Configuration,
    /// (It is to go back to the configuration.)
    Play,
}

/// The packets a client sends, in the order of their ids.
const LOGIN: &str = "hello key custom_query_answer login_acknowledged cookie_response options_applied";
const CONFIGURATION: &str = "client_information cookie_response custom_payload finish_configuration keep_alive pong resource_pack select_known_packs custom_click_action accept_code_of_conduct";
const PLAY: &str = "accept_teleportation attack block_entity_tag_query bundle_item_selected change_difficulty change_game_mode chat_ack chat_command chat_command_signed chat chat_session_update chunk_batch_received client_command client_tick_end client_information command_suggestion configuration_acknowledged container_button_click container_click container_close container_slot_state_changed cookie_response custom_payload debug_subscription_request edit_book entity_tag_query interact jigsaw_generate keep_alive lock_difficulty move_player_pos move_player_pos_rot move_player_rot move_player_status_only move_vehicle paddle_boat pick_item_from_block pick_item_from_entity ping_request place_recipe player_abilities player_action player_command player_input player_loaded pong punch recipe_book_change_settings recipe_book_seen_recipe rename_item resource_pack seen_advancements select_trade set_beacon set_carried_item set_command_block set_command_minecart set_creative_mode_slot set_game_rule set_jigsaw_block set_structure_block set_test_block sign_update spectator_action teleport_to_entity test_instance_block_action use_item_on use_item custom_click_action";

impl Stage {
    /// The name of a packet the client sent.
    pub(super) fn packet(self, id: i32) -> Option<&'static str> {
        let names = match self {
            Stage::Login | Stage::Between(Listens::Login) => LOGIN,
            Stage::Configuration | Stage::Between(Listens::Configuration) => CONFIGURATION,
            Stage::Play | Stage::Between(Listens::Play) => PLAY,
        };
        names.split(' ').nth(usize::try_from(id).ok()?)
    }
}

/// An error that has words for the client.
#[derive(Debug)]
struct Farewell(Text);

impl std::fmt::Display for Farewell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.to_plain())
    }
}
impl std::error::Error for Farewell {}

/// End the connection with these words.
pub(super) fn with(words: Text) -> io::Error {
    io::Error::other(Farewell(words))
}

/// End the connection with a line of the game's own.
pub(super) fn key(key: &str) -> io::Error {
    with(Text::key(key))
}

/// Vanilla's words for a fault while a packet was read or handled.
fn internal(what: &str) -> Text {
    Text::tr("disconnect.genericReason", vec![Text::plain(format!("Internal Exception: {what}"))])
}

/// A packet that makes no sense now (`Validate.validState`).
pub(super) fn illegal(what: &str) -> io::Error {
    with(internal(&format!("java.lang.IllegalStateException: {what}")))
}

/// Told about an answer to a question the server never asked.
pub(super) fn unasked() -> io::Error {
    key("multiplayer.disconnect.unexpected_query_response")
}

/// A packet id nobody knows.
pub(super) fn unknown_packet(id: i32) -> io::Error {
    with(internal(&format!("io.netty.handler.codec.DecoderException: Received unknown packet id {id}")))
}

/// What to tell the client about an error, if there is something. `last` is the packet that
/// was being handled.
pub(super) fn words(e: &io::Error, stage: Stage, last: Option<i32>) -> Option<Text> {
    if let Some(f) = e.get_ref().and_then(|e| e.downcast_ref::<Farewell>()) {
        return Some(f.0.clone());
    }
    if e.kind() != io::ErrorKind::InvalidData {
        return None;
    }
    let name = stage.packet(last?)?;
    Some(internal(&format!("io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:{name}'")))
}

/// A text as JSON, which the login state still speaks.
fn json(t: &Tag) -> serde_json::Value {
    fn unwrapped(v: serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::Object(mut m) if m.len() == 1 && m.contains_key("") => unwrapped(m.remove("").unwrap()),
            Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, unwrapped(v))).collect()),
            Value::Array(l) => Value::Array(l.into_iter().map(unwrapped).collect()),
            v => v,
        }
    }
    unwrapped(crate::game::predicate::tag_json(t))
}

impl Conn {
    /// Say goodbye in the state the client is in.
    pub(super) async fn goodbye(&mut self, words: &Text) -> io::Result<()> {
        match self.stage {
            Stage::Login => self.send(cb::LOGIN_DISCONNECT, |b| super::Put::str(b, &json(&words.0).to_string())),
            Stage::Between(_) => return Ok(()),
            Stage::Configuration => self.send(cb::CFG_DISCONNECT, |b| words.write_java(b)),
            Stage::Play => self.send(cb::DISCONNECT, |b| words.write_java(b)),
        }
        self.flush().await
    }

    /// The connection ends with this error: the client hears why, if there are words for it.
    pub(super) async fn ended(&mut self, e: &io::Error) {
        if let Some(words) = words(e, self.heard(), self.last) {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), self.goodbye(&words)).await;
        }
    }
}

/// `StringUtil.isValidPlayerName`, but for the empty name, which vanilla lets in.
pub(super) fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| ('!'..='~').contains(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_have_vanillas_names() {
        use crate::java::packets::sb;
        assert_eq!(Stage::Login.packet(sb::HELLO), Some("hello"));
        assert_eq!(Stage::Login.packet(sb::OPTIONS_APPLIED), Some("options_applied"));
        assert_eq!(Stage::Login.packet(6), None);
        assert_eq!(Stage::Configuration.packet(sb::CFG_KEEP_ALIVE), Some("keep_alive"));
        assert_eq!(Stage::Play.packet(sb::MOVE_PLAYER_POS), Some("move_player_pos"));
        assert_eq!(Stage::Play.packet(sb::PLAYER_LOADED), Some("player_loaded"));
        assert_eq!((Stage::Play.packet(68), Stage::Play.packet(69), Stage::Play.packet(-1)), (Some("custom_click_action"), None, None));
        let Ok(dir) = std::env::var("VANILLA_REPORTS") else { return };
        let all: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{dir}/packets.json")).unwrap()).unwrap();
        for (stage, name) in [(Stage::Login, "login"), (Stage::Configuration, "configuration"), (Stage::Play, "play")] {
            let list = all[name]["serverbound"].as_object().unwrap();
            for (k, v) in list {
                assert_eq!(stage.packet(v["protocol_id"].as_i64().unwrap() as i32).map(|n| format!("minecraft:{n}")).as_ref(), Some(k));
            }
            assert_eq!(stage.packet(list.len() as i32), None);
        }
    }

    #[test]
    fn errors_have_vanillas_words() {
        let said = |e: io::Error, stage, last| words(&e, stage, last).map(|t| json(&t.0).to_string());
        let broken = || io::Error::new(io::ErrorKind::InvalidData, "unexpected end of packet");
        assert_eq!(
            said(broken(), Stage::Play, Some(crate::java::packets::sb::MOVE_PLAYER_POS)).unwrap(),
            r#"{"translate":"disconnect.genericReason","with":["Internal Exception: io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:move_player_pos'"]}"#
        );
        // Not in a packet, or the line is gone: nothing to say.
        assert_eq!(said(broken(), Stage::Play, None), None);
        assert_eq!(said(io::ErrorKind::UnexpectedEof.into(), Stage::Play, Some(1)), None);
        assert_eq!(said(unasked(), Stage::Login, None).unwrap(), r#"{"translate":"multiplayer.disconnect.unexpected_query_response"}"#);
        assert!(said(unknown_packet(77), Stage::Login, Some(77)).unwrap().contains("Received unknown packet id 77"));
    }

    #[test]
    fn names_may_hold_any_visible_letter() {
        assert!(valid_name("Steve") && valid_name("a-b.c") && valid_name("!~"));
        assert!(!valid_name("") && !valid_name("a b") && !valid_name("Zoë") && !valid_name("a\u{7f}"));
    }
}
