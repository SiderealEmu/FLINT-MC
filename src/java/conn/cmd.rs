//! Java packets for what commands do: chat feedback, the command tree, tab completion,
//! titles, sounds, transfers, scoreboards, teams and boss bars.

use super::*;
use crate::game::ItemStack;
use crate::game::advancement::{Frame, Tree};
use crate::game::command_out::{BorderOp, BossOp, CmdEvent, TitleKind};
use crate::game::{JigsawRequest, SbRequest, TibRequest};
use crate::nbt::Tag;
use crate::plugin::{content, pictures};
use crate::text::Text;
use crate::textfilter::Mask;

/// Number formats are sent by their registry id (blank 0, styled 1, fixed 2).
fn put_number_format(b: &mut Vec<u8>, f: &Option<Tag>) {
    let Some(Tag::Compound(c)) = f else {
        b.bool(false);
        return;
    };
    b.bool(true);
    match c.str("type").map(|t| t.strip_prefix("minecraft:").unwrap_or(t)) {
        Some("fixed") => {
            b.var(2);
            let v = c.get("value").cloned().unwrap_or(Tag::String(String::new()));
            crate::nbt::write_network(&v, b);
        }
        Some("styled") => {
            b.var(1);
            let mut style = c.clone();
            style.remove("type");
            crate::nbt::write_network(&Tag::Compound(style), b);
        }
        _ => b.var(0),
    }
}

pub(super) fn put_text(b: &mut Vec<u8>, t: &Text) {
    t.write_java(b);
}

/// `FilterMask`: what of a message the client is not to show.
fn put_mask(b: &mut Vec<u8>, mask: &Mask) {
    match mask {
        Mask::Pass => b.var(0),
        Mask::Full => b.var(1),
        Mask::Partial(bits) => {
            b.var(2);
            b.var(bits.len() as i32);
            b.bytes(bits);
        }
    }
}

/// A `ChatType` written out: the content alone, for a line that has everything in it. (What the
/// narrator reads is as usual.)
fn put_bare_kind(b: &mut Vec<u8>) {
    let (sender, content) = (0, 2);
    for (says, takes) in [("%s", &[content][..]), ("chat.type.text.narrate", &[sender, content])] {
        b.str(says);
        b.var(takes.len() as i32);
        takes.iter().for_each(|&t| b.var(t));
        // (Its style, a compound: none.)
        b.bytes(&[10, 0]);
    }
}

/// `ClientboundUpdateAdvancementsPacket.PositionedAdvancement`: the advancement (id,
/// parent, display, requirements, telemetry) and its place in the tab.
fn put_advancement(b: &mut Vec<u8>, tree: &crate::game::advancement::Tree, i: usize) {
    let a = &tree.list[i];
    b.str(&a.id);
    b.bool(a.parent.is_some());
    if let Some(p) = a.parent {
        b.str(&tree.list[p].id);
    }
    b.bool(a.display.is_some());
    if let Some(d) = &a.display {
        put_text(b, &d.title);
        put_text(b, &d.description);
        // `ItemStackTemplate`: item, count, then the component patch (the stack's network
        // form has the count first).
        d.icon.write_java_template(b);
        b.var(d.frame as i32);
        let flags = d.background.is_some() as i32 | (d.show_toast as i32) << 1 | (d.hidden as i32) << 2;
        b.i32_be(flags);
        if let Some(bg) = &d.background {
            b.str(bg);
        }
    }
    b.var(a.requirements.len() as i32);
    for r in &a.requirements {
        b.var(r.len() as i32);
        for &n in r {
            b.str(&a.criteria[n as usize]);
        }
    }
    b.bool(a.telemetry);
    b.f32_be(a.x);
    b.f32_be(a.y);
}

/// Whether a player's progress is that of a goal they have reached, whose toast shows.
fn goal_reached(tree: &Tree, (i, times): &(usize, Vec<Option<i64>>)) -> bool {
    let a = &tree.list[*i];
    let done = a.requirements.iter().all(|any| any.iter().any(|&n| times.get(n as usize).is_some_and(Option::is_some)));
    *a.id != *super::plugin_screen::TOAST && done && a.display.as_ref().is_some_and(|d| d.frame == Frame::Goal && d.show_toast)
}

impl Play {
    /// Where compasses point, and the angle that goes with it.
    /// Where the client's compass points: to the world spawn, or where a plugin wants it to.
    pub(super) fn compass_points(&mut self, world_spawn: crate::world::SpawnPoint) {
        let at = self.own_compass.unwrap_or(world_spawn);
        let name = self.told_name(at.dim);
        self.c.send(cb::SET_DEFAULT_SPAWN_POSITION, |b| {
            b.str(name);
            b.block_pos(at.pos[0], at.pos[1], at.pos[2]);
            b.f32_be(at.yaw);
            b.f32_be(at.pitch);
        });
    }

    /// A system message: not for a client that hides chat in its settings, unless it goes
    /// above the hotbar (vanilla `acceptsSystemMessages`).
    pub(super) fn system_chat(&mut self, text: &Text, overlay: bool) {
        if overlay {
            self.above_hotbar(text);
        }
        let with = if overlay { self.with_low(text) } else { None };
        let text = with.as_ref().unwrap_or(text);
        if self.chat_mode != 2 || overlay {
            self.raw_system_chat(text, overlay);
        }
    }

    pub(super) fn raw_system_chat(&mut self, text: &Text, overlay: bool) {
        self.c.send(cb::SYSTEM_CHAT, |b| {
            put_text(b, text);
            b.bool(overlay);
        });
    }

    /// The last seen messages that follow a message or signed command
    /// (`unpackAndApplyLastSeen`). None when they can't be right: the player is out.
    pub(super) fn last_seen(&mut self, r: &mut Reader) -> io::Result<Option<Arc<[signed::Signature]>>> {
        let seen = self.chat.seen.apply(&signed::SeenUpdate::read(r)?);
        if seen.is_none() {
            log::info!("{}: what the client says about the chat it saw can't be right", self.name);
            self.kick_now(&Text::key("multiplayer.disconnect.chat_validation_failed"));
        }
        Ok(seen)
    }

    /// The rest of `ServerboundChatCommandSignedPacket`, after the command.
    pub(super) fn command_signatures(&mut self, r: &mut Reader) -> io::Result<Option<CommandSignatures>> {
        let (timestamp, salt) = (r.i64_be()?, r.i64_be()?);
        let n = r.var()?;
        if !(0..=8).contains(&n) {
            return Err(err("too many signed arguments"));
        }
        let signatures = (0..n).map(|_| Ok((r.str(16)?.to_string(), signature(r)?))).collect::<io::Result<Vec<_>>>()?;
        Ok(self.last_seen(r)?.map(|last_seen| CommandSignatures { signatures, sent: signed::Body { content: String::new(), timestamp, salt, last_seen } }))
    }

    /// Check a command's signatures against the message arguments it has. `sent`: None for
    /// the packet for commands that need none.
    pub(super) fn signed_args(&mut self, line: &str, sent: Option<CommandSignatures>) -> Result<crate::game::chat::SignedArgs, signed::Refused> {
        if sent.is_none() && !self.chat.secure {
            return Ok(None);
        }
        let tree = self.commands.1.as_deref().unwrap_or_else(|| crate::command::tree::tree());
        let signables = crate::command::dispatch::signables(tree, line, &crate::command::args::ParseCtx::new(self.commands.0));
        match sent {
            None if signables.is_empty() => Ok(None),
            None => {
                log::warn!("Received unsigned command packet from {}, but the command requires signable arguments: {line}", self.name);
                Err(signed::INVALID_COMMAND)
            }
            Some(s) => {
                let checked = self.chat.decoder.unpack_command(self.uuid, self.chat.secure, signables, s.signatures, &s.sent, signed::now_ms());
                checked.map(Some).inspect_err(|why| self.log_refused(why))
            }
        }
    }

    pub(super) fn log_refused(&self, why: signed::Refused) {
        log::warn!("Failed to update secure chat state for {}: '{}'", self.name, Text::key(why).to_plain());
    }

    /// `handleMessageDecodeFailure`: nobody gets the message, and the player is told why.
    pub(super) fn chat_refused(&mut self, why: signed::Refused) {
        self.raw_system_chat(&Text::key(why).color("red"), false);
    }

    /// A player's messages are signed with this key from now on. (One hidden from this
    /// player comes with it when they are shown.)
    pub(super) fn chat_key(&mut self, uuid: &uuid::Uuid, key: &signed::ChatKey) {
        if !self.tab.contains(uuid) {
            return;
        }
        self.c.send(cb::PLAYER_INFO_UPDATE, |b| {
            b.u8(0x02); // initialize_chat
            b.var(1);
            b.uuid(uuid);
            put_chat_key(b, Some(key), signed::now_ms());
        });
    }

    /// The player turned text filtering on or off (a setting of their Microsoft account).
    pub(super) fn set_text_filter(&mut self, on: bool) {
        if self.text_filter != on {
            self.text_filter = on;
            self.game.send(ToGame::TextFiltering { id: self.id, on });
        }
    }

    /// A chat message (`ServerPlayer.sendChatMessage`), only for a client that shows chat:
    /// a player's own words as a player chat packet, what other commands say as a disguised
    /// one. The client decorates both from the chat type.
    pub(super) fn chat_line(&mut self, line: &crate::game::chat::Line) {
        if self.chat_mode != 0 {
            return;
        }
        let Some(ty) = line.kind.java_id() else {
            return self.raw_system_chat(&line.text(), false);
        };
        // (A registry entry; 0 is a chat type written out, which no game before 1.21 reads. What is
        // filtered out whole nobody sees either way.)
        let ty = if line.format.is_none() || line.mask == Mask::Full { ty + 1 } else { 0 };
        if ty == 0 && (!line.mask.is_pass() || self.c.protocol() < crate::java::older::V1_21) {
            return self.raw_system_chat(&line.text(), false);
        }
        match &line.player {
            // A client that was told chat is secure takes no unsigned player chat: what
            // Bedrock players say comes disguised, like the console's messages. So does what a
            // player says who is hidden from this one: a client shows an error in place of
            // player chat from someone who is not in its player list.
            Some(p) if (p.signature.is_some() || !self.chat.secure) && self.tab.contains(&p.sender) => {
                let index = self.chat_index;
                self.chat_index += 1;
                let cache = &self.chat.cache;
                self.c.send(cb::PLAYER_CHAT, |b| {
                    b.var(index);
                    b.uuid(&p.sender);
                    b.var(p.index);
                    b.bool(p.signature.is_some());
                    if let Some(s) = &p.signature {
                        b.bytes(&s[..]);
                    }
                    b.str(&p.body);
                    b.i64_be(p.timestamp);
                    b.i64_be(p.salt);
                    b.var(p.last_seen.len() as i32);
                    for s in p.last_seen.iter() {
                        match cache.find(s) {
                            Some(i) => b.var(i as i32 + 1),
                            None => {
                                b.var(0);
                                b.bytes(&s[..]);
                            }
                        }
                    }
                    let whole = line.format.is_some().then(|| line.text());
                    let shown = whole.as_ref().or_else(|| line.unsigned_content());
                    b.bool(shown.is_some());
                    if let Some(t) = shown {
                        put_text(b, t);
                    }
                    put_mask(b, &line.mask);
                    b.var(ty);
                    if ty == 0 {
                        put_bare_kind(b);
                    }
                    put_text(b, &line.name);
                    b.bool(line.target.is_some());
                    if let Some(t) = &line.target {
                        put_text(b, t);
                    }
                });
                if let Some(s) = &p.signature {
                    if !self.chat.sent(&p.last_seen, s) {
                        self.kick_now(&Text::key("multiplayer.disconnect.too_many_pending_chats"));
                    }
                }
            }
            _ if ty == 0 => self.raw_system_chat(&line.text(), false),
            _ => self.c.send(cb::DISGUISED_CHAT, |b| {
                put_text(b, &line.shown());
                b.var(ty);
                put_text(b, &line.name);
                b.bool(line.target.is_some());
                if let Some(t) = &line.target {
                    put_text(b, t);
                }
            }),
        }
    }

    /// Disconnect at once with `reason` (the connection closes once it is written).
    pub(super) fn kick_now(&mut self, reason: &Text) {
        self.c.send(cb::DISCONNECT, |b| reason.write_java(b));
        self.kicked = true;
    }

    /// The command tree this player may use, and their permission level (entity event
    /// 24 + level, which the client uses for F3 shortcuts and the game mode switcher).
    pub(super) fn send_commands(&mut self, level: u8, tree: Option<&crate::command::tree::Tree>) {
        let packet = tree.unwrap_or_else(|| crate::command::tree::tree()).java_packet(level);
        self.c.send(cb::COMMANDS, |b| b.bytes(&packet));
        self.entity_event(self.id, 24 + level.min(4));
    }

    pub(super) fn send_suggestions(&mut self, transaction: i32, start: u32, len: u32, list: &[(String, Option<Text>)]) {
        // (`Suggestions.EMPTY`.)
        let (start, len) = if list.is_empty() { (0, 0) } else { (start, len) };
        self.c.send(cb::COMMAND_SUGGESTIONS, |b| {
            b.var(transaction);
            b.var(start as i32);
            b.var(len as i32);
            b.var(list.len() as i32);
            for (s, tip) in list {
                b.str(s);
                match tip {
                    Some(t) => {
                        b.bool(true);
                        put_text(b, t);
                    }
                    None => b.bool(false),
                }
            }
        });
    }

    /// A serverbound packet of the command features.
    pub(super) fn cmd_packet(&mut self, id: i32, r: &mut Reader) -> io::Result<()> {
        if id == sb::SET_COMMAND_BLOCK {
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            let command = r.str(32767)?.to_string();
            let mode = r.var()?.clamp(0, 2) as u8;
            let flags = r.u8()?;
            self.game.send(ToGame::SetCommandBlock { id: self.id, pos: [x, y, z], command, mode, track_output: flags & 1 != 0, conditional: flags & 2 != 0, automatic: flags & 4 != 0 });
        } else if id == sb::SET_STRUCTURE_BLOCK {
            // `ServerboundSetStructureBlockPacket`.
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            let update = r.var()?.clamp(0, 3) as u8;
            let mode = r.var()?.clamp(0, 3) as u8;
            let name = r.str(32767)?.to_string();
            let mut triple = |lo: i32, hi: i32| -> io::Result<[i32; 3]> { Ok([(r.u8()? as i8 as i32).clamp(lo, hi), (r.u8()? as i8 as i32).clamp(lo, hi), (r.u8()? as i8 as i32).clamp(lo, hi)]) };
            let offset = triple(-48, 48)?;
            let size = triple(0, 48)?;
            let mirror = r.var()?.clamp(0, 2) as u8;
            let rotation = r.var()?.clamp(0, 3) as u8;
            let data = r.str(128)?.to_string();
            let integrity = r.f32_be()?;
            let seed = r.uvar64()? as i64;
            let flags = r.u8()?;
            let request = SbRequest { update, mode, name, offset, size, mirror, rotation, data, ignore_entities: flags & 1 != 0, show_air: flags & 2 != 0, show_bb: flags & 4 != 0, strict: flags & 8 != 0, integrity, seed };
            self.game.send(ToGame::SetStructureBlock { id: self.id, pos: [x, y, z], request: Box::new(request) });
        } else if id == sb::SET_JIGSAW_BLOCK {
            // `ServerboundSetJigsawBlockPacket`.
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            let name = r.str(32767)?.to_string();
            let target = r.str(32767)?.to_string();
            let pool = r.str(32767)?.to_string();
            let final_state = r.str(32767)?.to_string();
            let joint = r.str(32767)?.to_string();
            let selection_priority = r.var()?;
            let placement_priority = r.var()?;
            let request = JigsawRequest { name, target, pool, final_state, joint, selection_priority, placement_priority };
            self.game.send(ToGame::SetJigsawBlock { id: self.id, pos: [x, y, z], request: Box::new(request) });
        } else if id == sb::JIGSAW_GENERATE {
            // `ServerboundJigsawGeneratePacket`.
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            let levels = r.var()?;
            let keep_jigsaws = r.bool()?;
            self.game.send(ToGame::JigsawGenerate { id: self.id, pos: [x, y, z], levels, keep_jigsaws });
        } else if id == sb::SET_TEST_BLOCK {
            // `ServerboundSetTestBlockPacket`: mode (start, log, fail, accept) and message.
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            let mode = r.var()?;
            let message = r.str(32767)?.to_string();
            self.game.send(ToGame::SetTestBlock { id: self.id, pos: [x, y, z], mode: if (0..4).contains(&mode) { mode as u8 } else { 0 }, message });
        } else if id == sb::TEST_INSTANCE_BLOCK_ACTION {
            // `ServerboundTestInstanceBlockActionPacket`: the action and the screen's data.
            let (x, y, z) = unpack_block_pos(r.i64_be()?);
            let action = r.var()?;
            let test = if r.bool()? { Some(r.str(32767)?.to_string()) } else { None };
            let size = [r.var()?, r.var()?, r.var()?];
            let rotation = r.var()?;
            let ignore_entities = r.bool()?;
            let status = r.var()?;
            let error = if r.bool()? {
                let (tag, used) = crate::nbt::read_network(r.buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                r.skip(used)?;
                Some(tag)
            } else {
                None
            };
            let enum_id = |v: i32, n: i32| if (0..n).contains(&v) { v as u8 } else { 0 };
            let request = TibRequest { test, size, rotation: enum_id(rotation, 4), ignore_entities, status: enum_id(status, 3), error };
            self.game.send(ToGame::TestInstanceAction { id: self.id, pos: [x, y, z], action: enum_id(action, 7), request: Box::new(request) });
        }
        Ok(())
    }

    pub(super) fn cmd_event(&mut self, ev: &CmdEvent) {
        match ev {
            CmdEvent::Title { kind, text } => {
                let id = match kind {
                    TitleKind::Title => cb::SET_TITLE_TEXT,
                    TitleKind::Subtitle => cb::SET_SUBTITLE_TEXT,
                    TitleKind::ActionBar => cb::SET_ACTION_BAR_TEXT,
                };
                if let TitleKind::ActionBar = kind {
                    self.above_hotbar(text);
                    if let Some(with) = self.with_low(text) {
                        return self.c.send(id, |b| put_text(b, &with));
                    }
                }
                self.c.send(id, |b| put_text(b, text));
            }
            CmdEvent::TitleTimes { fade_in, stay, fade_out } => {
                self.c.send(cb::SET_TITLES_ANIMATION, |b| {
                    b.i32_be(*fade_in);
                    b.i32_be(*stay);
                    b.i32_be(*fade_out);
                });
            }
            CmdEvent::ClearTitle { reset } => self.c.send(cb::CLEAR_TITLES, |b| b.bool(*reset)),
            CmdEvent::SoundFrom { entity, id, range, category, volume, pitch, seed, .. } if *entity == self.id || self.entities.contains(entity) || self.mobs.contains(entity) => {
                self.c.send(cb::SOUND_ENTITY, |b| {
                    b.var(0); // inline sound event
                    b.str(id);
                    b.bool(range.is_some());
                    if let Some(r) = range {
                        b.f32_be(*r);
                    }
                    b.var(*category as i32);
                    b.var(self.bodies.of(*entity));
                    b.f32_be(*volume);
                    b.f32_be(*pitch);
                    b.i64_be(*seed);
                });
            }
            CmdEvent::Sound { id, range, category, pos, volume, pitch, seed } | CmdEvent::SoundFrom { id, range, category, pos, volume, pitch, seed, .. } => {
                self.c.send(cb::SOUND, |b| {
                    b.var(0); // inline sound event
                    b.str(id);
                    b.bool(range.is_some());
                    if let Some(r) = range {
                        b.f32_be(*r);
                    }
                    b.var(*category as i32);
                    b.i32_be((pos[0] * 8.0) as i32);
                    b.i32_be((pos[1] * 8.0) as i32);
                    b.i32_be((pos[2] * 8.0) as i32);
                    b.f32_be(*volume);
                    b.f32_be(*pitch);
                    b.i64_be(*seed);
                });
            }
            CmdEvent::StopSound { category, id } => {
                self.c.send(cb::STOP_SOUND, |b| {
                    let flags = category.is_some() as u8 | (id.is_some() as u8) << 1;
                    b.u8(flags);
                    if let Some(c) = category {
                        b.var(*c as i32);
                    }
                    if let Some(s) = id {
                        b.str(s);
                    }
                });
            }
            CmdEvent::PlayerGameMode { uuid, gamemode, .. } => {
                self.c.send(cb::PLAYER_INFO_UPDATE, |b| {
                    b.u8(0x04); // update_game_mode
                    b.var(1);
                    b.uuid(uuid);
                    b.var(*gamemode as i32);
                });
            }
            // A server of the same network, by the name that Velocity has for it.
            CmdEvent::Transfer { host, .. } if self.through_velocity() && crate::net::proxy::names_a_server(host) => {
                self.c.send(cb::CUSTOM_PAYLOAD, |b| crate::net::proxy::connect(b, host));
            }
            CmdEvent::Transfer { host, port } => {
                self.c.send(cb::TRANSFER, |b| {
                    b.str(host);
                    b.var(*port);
                });
            }
            CmdEvent::GameRule { rule, value } => match rule.as_str() {
                // Game event 11: 0 shows the respawn screen, 1 respawns at once.
                "immediate_respawn" => self.c.send(cb::GAME_EVENT, |b| {
                    b.u8(11);
                    b.f32_be(*value as f32);
                }),
                "limited_crafting" => self.c.send(cb::GAME_EVENT, |b| {
                    b.u8(12);
                    b.f32_be(*value as f32);
                }),
                "reduced_debug_info" => self.entity_event(self.id, if *value != 0 { 22 } else { 23 }),
                _ => {}
            },
            CmdEvent::Difficulty { difficulty, locked } => {
                (self.difficulty, self.difficulty_locked) = (*difficulty, *locked);
                self.c.send(cb::CHANGE_DIFFICULTY, |b| {
                    b.u8(*difficulty);
                    b.bool(*locked);
                });
            }
            CmdEvent::RuleValues(list) => self.c.send(cb::GAME_RULE_VALUES, |b| {
                b.var(list.len() as i32);
                for (rule, value) in list {
                    b.str(&format!("minecraft:{rule}"));
                    b.str(value);
                }
            }),
            CmdEvent::QueriedData { query, data } => self.c.send(cb::TAG_QUERY, |b| {
                b.var(*query);
                match data {
                    Some(c) => crate::nbt::write_network(&Tag::Compound(c.clone()), b),
                    None => b.u8(0),
                }
            }),
            // (Only Bedrock shows these: its settings screen, its list of players, its own commands.)
            CmdEvent::DefaultGameMode(_) | CmdEvent::Rank { .. } | CmdEvent::ForBedrock(_) => {}
            CmdEvent::NoRespawnBlock => self.c.send(cb::GAME_EVENT, |b| {
                b.u8(0);
                b.f32_be(0.0);
            }),
            CmdEvent::TickingState { rate, frozen } => self.c.send(cb::TICKING_STATE, |b| {
                b.f32_be(*rate);
                b.bool(*frozen);
            }),
            CmdEvent::TickingStep(n) => self.c.send(cb::TICKING_STEP, |b| b.var(*n)),
            CmdEvent::Camera(id) => self.c.send(cb::SET_CAMERA, |b| b.var(self.bodies.of(*id))),
            CmdEvent::TestInstanceStatus { status, size } => self.c.send(cb::TEST_INSTANCE_BLOCK_STATUS, |b| {
                put_text(b, status);
                b.bool(size.is_some());
                if let Some(s) = size {
                    for v in s {
                        b.var(*v);
                    }
                }
            }),
            CmdEvent::TestHighlight { abs, rel } => self.c.send(cb::GAME_TEST_HIGHLIGHT_POS, |b| {
                b.block_pos(abs[0], abs[1], abs[2]);
                b.block_pos(rel[0], rel[1], rel[2]);
            }),
            // `Dialog.STREAM_CODEC`: registry id + 1, or 0 and the definition as NBT.
            CmdEvent::ShowDialog(d) => self.c.send(cb::SHOW_DIALOG, |b| match d {
                crate::game::command_out::Dialog::Registered(i) => b.var(i + 1),
                crate::game::command_out::Dialog::Inline(tag) => {
                    b.var(0);
                    crate::nbt::write_network(tag, b);
                }
            }),
            CmdEvent::LowDiskSpace => self.c.send(cb::LOW_DISK_SPACE_WARNING, |_| {}),
            CmdEvent::ClearDialog => self.c.send(cb::CLEAR_DIALOG, |_| {}),
            CmdEvent::PostEffects(list) => self.c.send(cb::POST_EFFECTS, |b| {
                b.var(list.len() as i32);
                for id in list {
                    b.str(id);
                }
            }),
            CmdEvent::Waypoints { batch, picks } => {
                let threshold = self.c.wr.threshold();
                let wire = batch.wire.get_or_init(|| {
                    let mut w = crate::game::Wire::new(threshold, batch.msgs.len(), 58);
                    for m in &batch.msgs {
                        w.add(|b| write_waypoint(b, m));
                    }
                    w
                });
                let mut run = 0..0;
                for &i in picks {
                    self.c.wr.shared(wire, i as usize, &mut run);
                }
                self.c.wr.end_shared(wire, &mut run);
            }
            CmdEvent::SwingArm { id, hand, kind, duration } => {
                if *id == self.id || self.entities.contains(id) || self.mobs.contains(id) {
                    self.c.send(cb::SWING_ANIMATION, |b| {
                        b.var(*id);
                        b.var(*hand as i32);
                        b.var(*kind as i32);
                        b.var(*duration);
                    });
                }
            }
            // A goal that is reached now: a toast of its own says so (`plugin::toasts`).
            CmdEvent::Advancements { reset: false, tree, added, removed, progress, show: true } if self.has_toast_heading() && progress.iter().any(|p| goal_reached(tree, p)) => {
                let (goals, others): (Vec<_>, Vec<_>) = progress.iter().cloned().partition(|p| goal_reached(tree, p));
                let reached: Vec<(Text, ItemStack)> = goals.iter().filter_map(|(i, _)| tree.list[*i].display.as_ref()).map(|d| (d.title.clone(), d.icon.clone())).collect();
                self.cmd_event(&CmdEvent::Advancements { reset: false, tree: tree.clone(), added: added.clone(), removed: removed.clone(), progress: goals, show: false });
                self.cmd_event(&CmdEvent::Advancements { reset: false, tree: tree.clone(), added: Vec::new(), removed: Vec::new(), progress: others, show: true });
                for (title, icon) in reached {
                    self.show_toast(title, icon, Frame::Task);
                }
            }
            CmdEvent::Advancements { reset, tree, added, removed, progress, show } => {
                self.c.send(cb::UPDATE_ADVANCEMENTS, |b| {
                    b.bool(*reset);
                    b.var(added.len() as i32);
                    for &i in added {
                        put_advancement(b, tree, i);
                    }
                    b.var(removed.len() as i32);
                    for id in removed {
                        b.str(id);
                    }
                    b.var(progress.len() as i32);
                    for (i, times) in progress {
                        let a = &tree.list[*i];
                        b.str(&a.id);
                        b.var(times.len() as i32);
                        for (name, when) in a.criteria.iter().zip(times) {
                            b.str(name);
                            b.bool(when.is_some());
                            if let Some(ms) = when {
                                b.i64_be(*ms);
                            }
                        }
                    }
                    b.bool(*show);
                });
            }
            CmdEvent::AdvancementTab(tab) => self.c.send(cb::SELECT_ADVANCEMENTS_TAB, |b| {
                b.bool(tab.is_some());
                if let Some(t) = tab {
                    b.str(t);
                }
            }),
            CmdEvent::ChunkBiomes(list) => {
                // Vanilla `resendBiomesForChunks`: the chunks this player has.
                let mine: Vec<_> = list.iter().filter(|(p, _)| self.loaded.contains(p)).collect();
                mine.iter().for_each(|(p, _)| self.high_air.gone(*p));
                self.send_biomes(mine.into_iter());
            }
            CmdEvent::ViewPos(pos) => {
                self.pos = *pos;
                self.update_chunks(false);
            }
            CmdEvent::Particle { particle, force, pos, delta, speed, count } => {
                // Fitted to the player: none for a client set to minimal particles (it
                // would not draw them), fewer when its detail is tuned down.
                let Some(count) = self.particle_count(*count, *force) else { return };
                self.c.send(cb::LEVEL_PARTICLES, |b| {
                    b.bytes(&particle.java);
                    b.bool(*force);
                    b.bool(particle.always);
                    for v in pos {
                        b.f64_be(*v);
                    }
                    for v in delta {
                        b.f32_be(*v);
                    }
                    for _ in 0..3 {
                        b.f32_be(*speed);
                    }
                    b.var(count);
                    b.var(0);
                })
            }
            CmdEvent::Burst(burst) => self.burst(burst),
            CmdEvent::Drifting { particle, pos, spread, speed, random, count } => {
                let Some(count) = self.particle_count(*count, false) else { return };
                self.c.send(cb::LEVEL_PARTICLES, |b| {
                    b.bytes(&particle.java);
                    b.bool(false);
                    b.bool(particle.always);
                    for v in pos {
                        b.f64_be(*v);
                    }
                    for v in spread.iter().chain(speed) {
                        b.f32_be(*v);
                    }
                    b.var(count);
                    b.var(*random as i32);
                })
            }
            CmdEvent::WorldSpawn(at) => self.compass_points(*at),
            CmdEvent::Compass(to) => {
                self.own_compass = *to;
                self.compass_points(self.game.world.spawn_point());
            }
            CmdEvent::Objective { name, method, display, hearts, format } => {
                match method {
                    1 => self.objectives.remove(name),
                    _ => self.objectives.insert(name.clone()),
                };
                self.c.send(cb::SET_OBJECTIVE, |b| {
                    b.str(name);
                    b.u8(*method);
                    if *method != 1 {
                        put_text(b, display);
                        b.var(*hearts as i32);
                        put_number_format(b, format);
                    }
                });
            }
            CmdEvent::DisplayObjective { slot, name } => {
                self.c.send(cb::SET_DISPLAY_OBJECTIVE, |b| {
                    b.var(*slot as i32);
                    b.str(name);
                });
            }
            CmdEvent::Score { holder, objective, value, display, format } => {
                self.c.send(cb::SET_SCORE, |b| {
                    b.str(holder);
                    b.str(objective);
                    b.var(*value);
                    match display {
                        Some(d) => {
                            b.bool(true);
                            put_text(b, d);
                        }
                        None => b.bool(false),
                    }
                    put_number_format(b, format);
                });
            }
            CmdEvent::ResetScore { holder, objective } => {
                self.c.send(cb::RESET_SCORE, |b| {
                    b.str(holder);
                    match objective {
                        Some(o) => {
                            b.bool(true);
                            b.str(o);
                        }
                        None => b.bool(false),
                    }
                });
            }
            CmdEvent::Team { name, method, info, members } => {
                match method {
                    1 => self.teams.remove(name),
                    _ => self.teams.insert(name.clone()),
                };
                self.c.send(cb::SET_PLAYER_TEAM, |b| {
                    b.str(name);
                    b.u8(*method);
                    if let (0 | 2, Some(i)) = (*method, info) {
                        put_text(b, &i.display);
                        put_text(b, &i.prefix);
                        put_text(b, &i.suffix);
                        b.var(i.nametag as i32);
                        b.var(i.collision as i32);
                        if i.color < 16 {
                            b.bool(true);
                            b.var(i.color as i32);
                        } else {
                            b.bool(false);
                        }
                        b.u8(i.flags);
                    }
                    if matches!(*method, 0 | 3 | 4) {
                        b.var(members.len() as i32);
                        for m in members {
                            b.str(m);
                        }
                    }
                });
            }
            CmdEvent::Border(op) => match op {
                BorderOp::Init { center, old, new, lerp, max, warning_blocks, warning_time, .. } => self.c.send(cb::INITIALIZE_BORDER, |b| {
                    b.f64_be(center[0]);
                    b.f64_be(center[1]);
                    b.f64_be(*old);
                    b.f64_be(*new);
                    b.uvar64(*lerp as u64);
                    b.var(*max);
                    b.var(*warning_blocks);
                    b.var(*warning_time);
                }),
                BorderOp::Own(_) => {}
                BorderOp::Center(c) => self.c.send(cb::SET_BORDER_CENTER, |b| {
                    b.f64_be(c[0]);
                    b.f64_be(c[1]);
                }),
                BorderOp::Size(s) => self.c.send(cb::SET_BORDER_SIZE, |b| b.f64_be(*s)),
                BorderOp::Lerp { old, new, ticks } => self.c.send(cb::SET_BORDER_LERP_SIZE, |b| {
                    b.f64_be(*old);
                    b.f64_be(*new);
                    b.uvar64(*ticks as u64);
                }),
                BorderOp::WarningTime(v) => self.c.send(cb::SET_BORDER_WARNING_DELAY, |b| b.var(*v)),
                BorderOp::WarningBlocks(v) => self.c.send(cb::SET_BORDER_WARNING_DISTANCE, |b| b.var(*v)),
            },
            // The Java client opens these editors itself, from its own copy of the data.
            CmdEvent::StructureEditor { .. } | CmdEvent::StructureExport { .. } => {}
            CmdEvent::CommandBlock { pos, data, .. } => {
                // `ClientboundBlockEntityDataPacket` with everything the block saves: the
                // editor the client opened on its own click fills itself from it.
                if self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
                    let id = ids::BLOCK_ENTITY_TYPES.iter().position(|t| *t == "command_block").unwrap_or(0);
                    self.c.send(cb::BLOCK_ENTITY_DATA, |b| {
                        b.block_pos(pos[0], pos[1], pos[2]);
                        b.var(id as i32);
                        crate::nbt::write_network(&Tag::Compound((**data).clone()), b);
                    });
                }
            }
            CmdEvent::Pictures(list) => {
                let top: Vec<_> = list.iter().filter(|p| !pictures::on_a_bar(p)).cloned().collect();
                if let Some(op) = pictures::change(&top, self.bossbars.has(&pictures::BAR)) {
                    self.change_bar(&pictures::BAR, &op);
                }
                self.show_low(list);
            }
            CmdEvent::Fade(_) => {} // Bedrock's
            CmdEvent::FullPicture(p) => self.full_picture(p.as_ref()),
            CmdEvent::Scene(told) => self.scene(told),
            CmdEvent::BossBar { uuid, op } => self.change_bar(uuid, op),
        }
    }

    /// A bar changes, and those around it have to follow.
    pub(super) fn change_bar(&mut self, uuid: &Uuid, op: &BossOp) {
        let around = self.bossbars.apply(uuid, op);
        for bar in &around.before {
            self.boss_bar(bar, &BossOp::Remove);
        }
        if around.send {
            self.boss_bar(uuid, op);
        }
        for (bar, op) in &around.after {
            self.boss_bar(bar, op);
        }
    }

    fn boss_bar(&mut self, uuid: &Uuid, op: &BossOp) {
        // A pack with pictures blanks one colour of bar (`plugin::pictures`).
        let blanked = self.has_pack && !pictures::is_picture(uuid) && ![pictures::FADE, pictures::FULL_BAR].contains(uuid) && content::get().is_some_and(|c| c.pictures);
        let shown = |color: u8| if blanked && color == pictures::BLANK_BAR { pictures::BLANK_BAR_SHOWN } else { color };
        self.c.send(cb::BOSS_EVENT, |b| {
            b.uuid(uuid);
            match op {
                BossOp::Add { name, progress, color, style, flags } => {
                    b.var(0);
                    put_text(b, name);
                    b.f32_be(*progress);
                    b.var(shown(*color) as i32);
                    b.var(*style as i32);
                    b.u8(*flags);
                }
                BossOp::Remove => b.var(1),
                BossOp::Progress(p) => {
                    b.var(2);
                    b.f32_be(*p);
                }
                BossOp::Name(n) => {
                    b.var(3);
                    put_text(b, n);
                }
                BossOp::Style { color, style } => {
                    b.var(4);
                    b.var(shown(*color) as i32);
                    b.var(*style as i32);
                }
                BossOp::Flags(f) => {
                    b.var(5);
                    b.u8(*f);
                }
            }
        });
    }
}

/// `ClientboundTrackedWaypointPacket`: operation, then `TrackedWaypoint` (the UUID side of an
/// either, the icon, the type and its contents).
fn write_waypoint(b: &mut Vec<u8>, m: &crate::game::command_out::WaypointMsg) {
    use crate::game::command_out::WaypointKind;
    b.var(cb::WAYPOINT);
    b.var(m.op as i32);
    b.bool(true);
    b.extend_from_slice(m.uuid.as_bytes());
    // Only a new waypoint's icon is read: an update takes the place alone from the packet
    // (`TrackedWaypoint.update`), and what goes is found by its id. These go out for every
    // player who moves to every other one, so the rest have the shortest icon there is.
    let icon = m.body.as_ref().map(|(i, _)| i).filter(|_| m.op == 0);
    // Clients read an id without a namespace as `minecraft:`: a fifth of the packet.
    b.str(icon.map_or("a", |i| i.style.strip_prefix("minecraft:").unwrap_or(&i.style)));
    let color = icon.and_then(|i| i.color);
    b.bool(color.is_some());
    if let Some(c) = color {
        b.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]);
    }
    match m.body.as_ref().map(|(_, k)| *k) {
        None => b.var(0),
        Some(WaypointKind::Block(p)) => {
            b.var(1);
            b.var(p[0]);
            b.var(p[1]);
            b.var(p[2]);
        }
        Some(WaypointKind::Chunk(x, z)) => {
            b.var(2);
            b.var(x);
            b.var(z);
        }
        Some(WaypointKind::Azimuth(a)) => {
            b.var(3);
            b.f32_be(a);
        }
    }
}
