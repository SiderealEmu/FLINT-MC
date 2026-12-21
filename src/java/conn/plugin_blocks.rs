//! Blocks plugins add, as a plain Java client meets them.
//!
//! The client is shown a plugin block as a spare note block state (`data::java_blocks`)
//! with the plugin's model from the resource pack, so to the client it *is* a note
//! block: it would dig it at a note block's speed. While a survival player digs a plugin
//! block the server therefore does the digging: the client's own digging is stopped (its
//! block breaking speed is set to nothing for the time), the server counts the progress
//! with the block's real hardness and the player's real tool, shows the cracks, and
//! breaks the block when it is through.

use super::*;
use crate::data::blocks::registry;

/// The id the client is given for cracks the server draws for this player's own digging
/// (its own id is taken: the client clears that one itself every tick).
fn crack_id(player: i32) -> i32 {
    -1 - player
}

fn break_speed_attribute() -> u8 {
    crate::game::attribute::by_name("block_break_speed").unwrap_or(7)
}

impl Play {
    /// The client started to dig at `pos`. True when the block is a plugin's and the
    /// server digs it for this player (the caller then asks the game to finish the dig
    /// as soon as it is through, since the client never will).
    pub(super) fn begin_slow_dig(&mut self, pos: [i32; 3]) -> bool {
        self.end_slow_dig();
        self.slow_broke = None;
        if self.gamemode != 0 || !registry().is_custom(self.world.get_block(pos[0], pos[1], pos[2])) {
            return false;
        }
        self.slow_dig = Some(pos);
        self.send_break_speed(true);
        true
    }

    /// The dig the server was doing is over (broken, given up, or the player is
    /// elsewhere): the client digs by itself again.
    pub(super) fn end_slow_dig(&mut self) {
        let Some(pos) = self.slow_dig.take() else { return };
        self.send_break_speed(false);
        let id = crack_id(self.id);
        self.c.send(cb::BLOCK_DESTRUCTION, |b| {
            b.var(id);
            b.block_pos(pos[0], pos[1], pos[2]);
            b.u8(255); // no cracks
        });
    }

    /// A block changed: if it is the one being dug, the dig is over. The break's
    /// particles and sound follow in `Event::BlockBroken`, which this player needs too.
    pub(super) fn slow_dig_block_changed(&mut self, pos: [i32; 3]) {
        if self.slow_dig == Some(pos) {
            self.end_slow_dig();
            self.slow_broke = Some(pos);
        }
    }

    /// Whether this player is to see and hear its own break of the block at `pos`: only
    /// when the server did the digging (otherwise the client has shown it already).
    pub(super) fn shows_own_break(&mut self, pos: [i32; 3]) -> bool {
        self.slow_dig == Some(pos) || self.slow_broke.take_if(|p| *p == pos).is_some()
    }

    /// The cracks of this player's own digging, drawn by the server during a slow dig.
    pub(super) fn own_break_progress(&mut self, pos: [i32; 3], stage: i8) {
        if self.slow_dig == Some(pos) {
            let id = crack_id(self.id);
            self.c.send(cb::BLOCK_DESTRUCTION, |b| {
                b.var(id);
                b.block_pos(pos[0], pos[1], pos[2]);
                b.u8(stage as u8);
            });
        }
    }

    /// The sight and sound of a plugin block breaking. The game's own effect for a
    /// breaking block (level event 2001) takes its sound from the block the client was
    /// shown, a note block, so for a plugin block the server sends the two halves
    /// itself: the block's particles, which the client draws from the state's model
    /// (the plugin's, from the pack), and the block's own break sound. False for any
    /// other block: the caller sends the game's effect.
    pub(super) fn plugin_break_effect(&mut self, pos: [i32; 3], state: u16) -> bool {
        if !registry().is_custom(state) {
            return false;
        }
        let centre = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        if let Some(ty) = crate::game::particle::by_name("minecraft:block") {
            let mut java = Vec::with_capacity(8);
            java.var(ty as i32);
            java.var(shown(state) as i32);
            let particle = crate::game::particle::Particle { ty, java, bedrock: "" };
            self.cmd_event(&crate::game::command_out::CmdEvent::Particle { particle, force: false, pos: centre, delta: [0.25; 3], speed: 0.0, count: 48 });
        }
        if let Some(snd) = crate::data::sounds::block_sounds(state).filter(|s| !s.break_sound.is_empty()) {
            self.c.send(cb::SOUND, |b| {
                b.var(0); // direct sound event: identifier, no fixed range
                b.str(&format!("minecraft:{}", snd.break_sound));
                b.bool(false);
                b.var(4); // SoundSource.BLOCKS
                for v in centre {
                    b.i32_be((v * 8.0) as i32);
                }
                b.f32_be((snd.volume + 1.0) / 2.0);
                b.f32_be(snd.pitch * 0.8);
                b.i64_be(fastrand::i64(..));
            });
        }
        true
    }

    /// A block changed to `state`. If it is a plugin block that gives light, the client
    /// is sent the light of the chunks it lights, as the server worked it out: the client
    /// lights its world itself, and to it the block is a note block, which gives none.
    /// (Taking such a block away needs nothing: the client then finds light without a
    /// source and removes it by itself.)
    pub(super) fn plugin_block_lit(&mut self, pos: [i32; 3], state: u16) {
        let reg = registry();
        if !reg.is_custom(state) {
            return;
        }
        let light = reg.info(state).emission as i32;
        if light <= reg.info(shown(state)).emission as i32 {
            return;
        }
        // Light of level n reaches n - 1 blocks from its source.
        let reach = light - 1;
        for cx in (pos[0] - reach) >> 4..=(pos[0] + reach) >> 4 {
            for cz in (pos[2] - reach) >> 4..=(pos[2] + reach) >> 4 {
                if !self.loaded.contains(&ChunkPos { x: cx, z: cz }) {
                    continue;
                }
                let Some(data) = self.world.java_light(ChunkPos { x: cx, z: cz }) else { continue };
                self.c.send(cb::LIGHT_UPDATE, |b| {
                    b.var(cx);
                    b.var(cz);
                    b.bytes(&data);
                });
            }
        }
    }

    /// Remember the player's real block breaking speed from an attribute update, and
    /// keep the client's at nothing while the server digs.
    pub(super) fn after_attributes(&mut self, list: &[crate::game::attribute::Attr]) {
        let id = break_speed_attribute();
        if let Some(a) = list.iter().find(|a| a.id == id) {
            self.break_speed = Some((a.base, a.mods.iter().map(|m| (m.id.clone(), m.amount, m.op)).collect()));
            if self.slow_dig.is_some() {
                self.send_break_speed(true);
            }
        }
    }

    /// Tell the client its block breaking speed: nothing (`stopped`), or what it really is.
    fn send_break_speed(&mut self, stopped: bool) {
        let (id, attribute) = (self.id, break_speed_attribute());
        let real = if stopped { None } else { self.break_speed.clone() };
        self.c.send(cb::UPDATE_ATTRIBUTES, |b| {
            b.var(id);
            b.var(1);
            b.var(attribute as i32);
            match real {
                Some((base, mods)) => {
                    b.f64_be(base);
                    b.var(mods.len() as i32);
                    for (name, amount, op) in &mods {
                        b.str(name);
                        b.f64_be(*amount);
                        b.var(*op as i32);
                    }
                }
                None => {
                    b.f64_be(if stopped { 0.0 } else { 1.0 });
                    b.var(0);
                }
            }
        });
    }
}
