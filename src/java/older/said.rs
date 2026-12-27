//! What clients say, as today's would say it.

use super::*;
use crate::game::hashed::Hashed;
use crate::java::packets::{JavaPut, cb, sb};
use crate::net::buf::{DResult, DecodeError, Put, Reader};

/// A slot of the inventory to take in the hand: clients looked for the item themselves before
/// 1.21.4. (No packet of today's.)
pub const PICK_SLOT: i32 = -2;

const SHIFT: u8 = 0x20;

impl Older {
    /// A packet of theirs: what of ours it stands for goes to `waiting`.
    pub fn incoming(&mut self, id: i32, data: &[u8]) -> DResult<()> {
        let phase = self.inn;
        if self.v < V1_20_2 && phase == Phase::Configuration {
            // It plays already (`configure_playing`), and is asked as if it did not.
            match self.t.incoming(Phase::Play, id) {
                Some(sb::KEEP_ALIVE) => self.say(sb::CFG_KEEP_ALIVE, data),
                Some(sb::PLAY_RESOURCE_PACK) => self.pack_answer(sb::CFG_RESOURCE_PACK, data),
                Some(sb::CLIENT_INFORMATION) => self.say(sb::CFG_CLIENT_INFORMATION, data),
                Some(sb::CUSTOM_PAYLOAD) => self.say(sb::CFG_CUSTOM_PAYLOAD, data),
                _ => {}
            }
            return Ok(());
        }
        let Some(ours) = self.t.incoming(phase, id) else {
            let name = self.t.asked(phase, id).ok_or(DecodeError("no such packet"))?;
            return self.gone(name, &mut Reader::new(data));
        };
        match phase {
            Phase::Login => {
                if ours == sb::LOGIN_ACKNOWLEDGED {
                    self.inn = Phase::Configuration;
                }
                self.say(ours, data);
            }
            Phase::Configuration => self.set_up(ours, data)?,
            Phase::Play => self.said(ours, &mut Reader::new(data))?,
        }
        Ok(())
    }

    fn say(&mut self, id: i32, data: &[u8]) {
        self.waiting.push_back((id, data.to_vec()));
    }

    fn set_up(&mut self, id: i32, data: &[u8]) -> DResult<()> {
        match id {
            sb::CFG_SELECT_KNOWN_PACKS => {
                let mut r = Reader::new(data);
                let mut b = Vec::new();
                let mut core = false;
                for _ in 0..r.var()?.min(64) {
                    let (space, name, _) = (r.str(32767)?, r.str(32767)?, r.str(32767)?);
                    core |= space == "minecraft" && name == "core";
                }
                b.var(core as i32);
                if core {
                    b.str("minecraft");
                    b.str("core");
                    b.str(crate::java::VERSION_NAME);
                }
                self.say(id, &b);
            }
            sb::CFG_RESOURCE_PACK => self.pack_answer(id, data),
            sb::CFG_FINISH => {
                self.inn = Phase::Play;
                self.say(id, data);
            }
            _ => self.say(id, data),
        }
        Ok(())
    }

    fn pack_answer(&mut self, id: i32, data: &[u8]) {
        if self.v >= V1_20_3 {
            return self.say(id, data);
        }
        let mut b = self.pack.to_vec();
        b.bytes(data);
        self.say(id, &b);
    }

    /// Packets that today's clients no longer send.
    fn gone(&mut self, name: &str, r: &mut Reader) -> DResult<()> {
        match name {
            "pick_item" => {
                let slot = r.rest();
                self.say(PICK_SLOT, slot);
            }
            _ => log::debug!("a client of {} sent {name}, which nothing stands for", self.v),
        }
        Ok(())
    }

    fn said(&mut self, id: i32, r: &mut Reader) -> DResult<()> {
        let v = self.v;
        let mut b = Vec::with_capacity(r.remaining() + 8);
        // 1.21.2 alone sent that move before the answer: a move waits for the packet after it.
        if let Some(moved) = self.moved.take() {
            if id == sb::ACCEPT_TELEPORTATION {
                b.bytes(r.rest());
                b.bytes(&moved[..32]);
                self.say(sb::ACCEPT_TELEPORTATION, &b);
                self.load();
                return Ok(());
            }
            self.say(sb::MOVE_PLAYER_POS_ROT, &moved);
        }
        // Where the client is after a teleport: a move that followed the answer at once until
        // 26.3, a part of the answer since.
        if let Some(mut answer) = self.answer.take() {
            let there = id == sb::MOVE_PLAYER_POS_ROT;
            if there {
                answer.extend_from_slice(r.peek_rest().get(..32).ok_or(DecodeError("short move"))?);
            }
            self.say(sb::ACCEPT_TELEPORTATION, &answer);
            self.load();
            if there {
                r.skip(24)?;
                self.turned = [r.f32_be()?, r.f32_be()?];
                return Ok(());
            }
        }
        match id {
            sb::PLAY_RESOURCE_PACK => {
                self.pack_answer(id, r.rest());
                return Ok(());
            }
            sb::INTERACT if v < V26_1 => return self.interact(r),
            // Arms were swung by the client for whatever it did; the other hand only ever moved
            // for a use, which the server shows by itself.
            sb::PUNCH if v < V26_3 => {
                if r.var()? != 0 {
                    return Ok(());
                }
            }
            sb::PLAYER_ACTION if v < V26_4 => {
                // `CHANGE_DESTROY_DIRECTION` came second in 26.3, `CANCEL_USE_ITEM` seventh in 26.4.
                let mut what = r.var()?;
                if v < V26_3 && what >= 1 {
                    what += 1;
                }
                if what >= 7 {
                    what += 1;
                }
                b.var(what);
            }
            // (`Older::start_over`.)
            sb::CONFIGURATION_ACKNOWLEDGED => self.inn = Phase::Configuration,
            sb::PONG if v < V1_20_2 && r.peek_rest() == config::BATCH_DONE.to_be_bytes() => {
                b.f32_be(20.0);
                self.say(sb::CHUNK_BATCH_RECEIVED, &b);
                return Ok(());
            }
            sb::PLAYER_COMMAND => {
                b.var(r.var()?);
                let mut what = r.var()?;
                if v < V1_21_6 {
                    // The shift key down and up.
                    if what < 2 {
                        if v < V1_21_2 {
                            self.keys(if what == 0 { SHIFT } else { 0 });
                        }
                        return Ok(());
                    }
                    what -= 2;
                }
                b.var(what);
            }
            sb::PLAYER_INPUT if v < V1_21_2 => {
                let (left, ahead, more) = (r.f32_be()?, r.f32_be()?, r.u8()?);
                let mut keys = (more & 1) << 4 | (more & 2) << 4;
                for (on, bit) in [(ahead > 0.0, 1), (ahead < 0.0, 2), (left > 0.0, 4), (left < 0.0, 8)] {
                    keys |= if on { bit } else { 0 };
                }
                self.keys(keys);
                return Ok(());
            }
            sb::MOVE_PLAYER_POS | sb::MOVE_PLAYER_POS_ROT | sb::MOVE_PLAYER_ROT | sb::MOVE_PLAYER_STATUS_ONLY => {
                let all = r.peek_rest();
                if id == sb::MOVE_PLAYER_POS || id == sb::MOVE_PLAYER_POS_ROT {
                    r.skip(24)?;
                }
                if id == sb::MOVE_PLAYER_ROT || id == sb::MOVE_PLAYER_POS_ROT {
                    self.turned = [r.f32_be()?, r.f32_be()?];
                }
                if v == V1_21_2 && id == sb::MOVE_PLAYER_POS_ROT && all.len() >= 32 {
                    self.moved = Some(all.to_vec());
                    return Ok(());
                }
                if v >= V1_21_2 {
                    self.say(id, all);
                    return Ok(());
                }
                if id != sb::MOVE_PLAYER_ROT && self.keys & !SHIFT != 0 {
                    // Off its mount: the keys are told only on one.
                    self.keys(self.keys & SHIFT);
                }
                self.say(id, all);
                self.say(sb::CLIENT_TICK_END, &[]);
                return Ok(());
            }
            sb::MOVE_VEHICLE if v < V1_21_4 => {
                let all = r.take(32)?;
                let y = f64::from_be_bytes(all[8..16].try_into().unwrap());
                b.bytes(all);
                b.bool(std::mem::replace(&mut self.mount_y, y) == y);
            }
            sb::ACCEPT_TELEPORTATION if v < V26_3 => {
                self.answer = Some(r.rest().to_vec());
                return Ok(());
            }
            sb::USE_ITEM if v < V1_21 => {
                b.bytes(r.rest());
                self.turned.iter().for_each(|a| b.f32_be(*a));
            }
            sb::USE_ITEM_ON if v < V1_21_2 => {
                b.var(r.var()?);
                b.bytes(r.take(8)?);
                b.var(r.var()?);
                b.bytes(r.take(13)?);
                b.bool(false); // the world border
            }
            sb::CONTAINER_CLICK if v < V1_21_5 => {
                self.window(r, &mut b)?;
                b.var(r.var()?);
                b.bytes(r.take(3)?);
                b.var(r.var()?);
                // What the client thinks came of it, in full.
                let n = r.var()?;
                if !(0..=128).contains(&n) {
                    return Err(DecodeError("too many changed slots"));
                }
                b.var(n);
                for _ in 0..n {
                    b.bytes(r.take(2)?);
                    Hashed::of(&items::read(self.t, r, false)?).write(&mut b);
                }
                Hashed::of(&items::read(self.t, r, false)?).write(&mut b);
            }
            sb::CONTAINER_CLICK => {
                self.window(r, &mut b)?;
                b.var(r.var()?);
                b.bytes(r.take(3)?);
                b.var(r.var()?);
                let n = r.var()?;
                if !(0..=128).contains(&n) {
                    return Err(DecodeError("too many changed slots"));
                }
                b.var(n);
                let t = self.t;
                let ours = |h: Hashed| h.renumbered(|n| t.our_number("item", n), |n| t.our_number("data_component_type", n));
                for _ in 0..n {
                    b.bytes(r.take(2)?);
                    ours(Hashed::read(r)?).write(&mut b);
                }
                ours(Hashed::read(r)?).write(&mut b);
            }
            sb::CONTAINER_BUTTON_CLICK => {
                let window = self.window(r, &mut b)?;
                let button = if v < V1_20_5 { r.u8()? as i8 as i32 } else { r.var()? };
                let cut = self.cuts(window).and_then(|l| l.get(button as usize).copied());
                b.var(cut.unwrap_or(button));
            }
            sb::CONTAINER_CLOSE => {
                self.window(r, &mut b)?;
            }
            sb::PLACE_RECIPE | sb::RECIPE_BOOK_SEEN_RECIPE if v < V1_21_2 => return self.old_recipe_said(id, r),
            sb::SIGN_UPDATE if v < V26_3 => {
                b.bytes(r.take(8)?);
                let front = r.bool()?;
                b.bytes(r.rest());
                b.var(front as i32);
            }
            sb::SPECTATOR_ACTION if v < V26_2 => b.var(r.var()?.wrapping_add(1)),
            sb::SET_GAME_RULE if v <= V26_4 => {
                let n = r.var()?;
                let mut l = Vec::new();
                for _ in 0..n {
                    let (name, value) = (r.str(32767)?, r.str(32767)?);
                    let name = name.strip_prefix("minecraft:").unwrap_or(name);
                    if let Some(n) = crate::game::rules::RULES.iter().position(|r| r.0 == name) {
                        l.push((n, value));
                    }
                }
                b.var(l.len() as i32);
                for (n, value) in l {
                    b.var(n as i32);
                    b.str(value);
                }
            }
            sb::SET_CREATIVE_MODE_SLOT => {
                b.bytes(r.take(2)?);
                let s = items::read(self.t, r, v >= V1_21_5)?;
                s.write_java_untrusted(&mut b);
            }
            sb::SET_BEACON => {
                for _ in 0..2 {
                    let effect = if r.bool()? { self.t.our_number("mob_effect", r.var()?) } else { None };
                    b.bool(effect.is_some());
                    effect.iter().for_each(|&n| b.var(n));
                }
            }
            sb::CHAT if v < V1_21_5 => {
                b.bytes(r.rest());
                b.u8(0); // no sum over the messages seen
            }
            sb::CHAT_COMMAND if v < V1_20_5 => {
                b.bytes(r.rest());
                b.u8(0);
                self.say(sb::CHAT_COMMAND_SIGNED, &b);
                return Ok(());
            }
            sb::CHAT_COMMAND_SIGNED if v < V1_21_5 => {
                b.bytes(r.rest());
                b.u8(0);
            }
            sb::DEBUG_SUBSCRIPTION_REQUEST => {
                let mut l = Vec::new();
                for _ in 0..r.var()?.min(64) {
                    l.extend(self.t.our_number("debug_subscription", r.var()?));
                }
                b.var(l.len() as i32);
                l.into_iter().for_each(|n| b.var(n));
            }
            sb::SET_JIGSAW_BLOCK if v < V1_20_3 => {
                b.bytes(r.rest());
                b.var(0);
                b.var(0);
            }
            _ => {}
        }
        b.bytes(r.rest());
        self.waiting.push_back((id, b));
        Ok(())
    }

    /// The world is there for the player. (Clients say so themselves since 1.21.4.)
    fn load(&mut self) {
        if self.v < V1_21_4 && !std::mem::replace(&mut self.loaded, true) {
            self.say(sb::PLAYER_LOADED, &[]);
        }
    }

    fn window(&self, r: &mut Reader, b: &mut Vec<u8>) -> DResult<i32> {
        let n = if self.v < V1_21_2 { r.u8()? as i32 } else { r.var()? };
        b.var(n);
        Ok(n)
    }

    /// The keys that are down now.
    fn keys(&mut self, keys: u8) {
        if std::mem::replace(&mut self.keys, keys) != keys {
            self.say(sb::PLAYER_INPUT, &[keys]);
        }
    }

    /// A click on a mob: hits and uses were one packet, and a use came twice, once with the spot
    /// that was clicked.
    fn interact(&mut self, r: &mut Reader) -> DResult<()> {
        let target = r.var()?;
        let what = r.var()?;
        let mut b = Vec::new();
        if what == 1 {
            if self.spectates {
                b.var(target.wrapping_add(1));
                self.say(sb::SPECTATOR_ACTION, &b);
            } else {
                b.var(target);
                self.say(sb::ATTACK, &b);
            }
            return Ok(());
        }
        if what == 2 {
            for c in &mut self.clicked {
                *c = r.f32_be()? as f64;
            }
        }
        let hand = r.var()?;
        let shift = r.bool()?;
        // The second one asks for the use of anything but an armor stand, which took the first.
        let stand = self.kinds.get(&target).is_some_and(|&k| crate::data::items::ENTITY_TYPES.get(k as usize) == Some(&"armor_stand"));
        if stand != (what == 2) {
            return Ok(());
        }
        b.var(target);
        b.var(hand);
        b.lp_vec3(self.clicked);
        b.bool(shift);
        self.say(sb::INTERACT, &b);
        Ok(())
    }

    /// What of the packets to the client matters for what it says.
    pub(super) fn heard(&mut self, id: i32, p: &Turn) {
        if id == cb::GAME_EVENT {
            let mut r = p.r.clone();
            if let (Ok(3), Ok(mode)) = (r.u8(), r.f32_be()) {
                self.spectates = mode == 3.0;
            }
        }
    }
}
