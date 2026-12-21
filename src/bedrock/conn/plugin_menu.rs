//! A plugin's item menu on a Bedrock client.
//!
//! A Bedrock game opens a chest screen only on a chest it can see, and a plugin's menu
//! has no block behind it. So this client alone is told that the block above the
//! player's head is a chest carrying the menu's title (two chests side by side for a
//! menu of more than three rows), the screen opens on it, and the block the world
//! really has there is shown again when the screen closes. Other players never see the
//! chest. This is the way Geyser shows Java's chest menus to Bedrock players.
//!
//! The game needs a moment between hearing of the chest and opening it (two chests
//! have to find each other first), so the screen opens once the client has answered a
//! latency probe sent after the chest, or after `PATIENCE` when it does not answer.

use super::*;
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::menu::MenuKind;
use crate::nbt::{Compound, Tag};

/// How long the screen waits for the client's answer before it opens anyway.
const PATIENCE: Duration = Duration::from_millis(1000);

/// The chest this client was shown for a plugin's menu.
pub(super) struct FakeChest {
    /// Where the client sees a chest (two for a menu of six rows).
    blocks: Vec<[i32; 3]>,
    window: u8,
    /// Not open yet: what the screen is waiting for.
    waiting: Option<Waiting>,
}

struct Waiting {
    since: Instant,
    /// Answers to earlier latency probes that come before the one sent with the chest.
    skip: u8,
    /// The screen's contents, kept until it is open.
    content: Option<Vec<ItemStack>>,
}

impl Conn {
    /// Open a chest screen that has no block behind it.
    pub(super) fn fake_chest_open(&mut self, window: u8, kind: MenuKind, title: Option<&Tag>) {
        self.fake_chest_restore();
        let MenuKind::Chest(rows) = kind else { return };
        // Above the head, or under the feet at the top of the world.
        let (x, feet, z) = (self.pos.x.floor() as i32, self.pos.y.floor() as i32, self.pos.z.floor() as i32);
        let top = self.dim.min_y() + self.dim.height() - 1;
        let y = if feet + 2 <= top { feet + 2 } else { (feet - 2).clamp(self.dim.min_y(), top) };
        let blocks: Vec<[i32; 3]> = if rows > 3 { vec![[x, y, z], [x + 1, y, z]] } else { vec![[x, y, z]] };
        let Some(chest) = registry().state("chest", |p| (p == "facing").then_some("north")) else { return };
        let name = match title {
            Some(Tag::String(s)) => s.clone(),
            _ => String::new(),
        };
        for (i, &[bx, by, bz]) in blocks.iter().enumerate() {
            // Both layers: a chest put where water was would look flooded.
            self.update_block(bx, by, bz, chest, true);
            let mut c = Compound::new();
            c.insert("id", Tag::String("Chest".into()));
            c.insert("x", Tag::Int(bx));
            c.insert("y", Tag::Int(by));
            c.insert("z", Tag::Int(bz));
            if let Some(other) = blocks.get(1 - i).filter(|_| blocks.len() == 2) {
                c.insert("pairx", Tag::Int(other[0]));
                c.insert("pairz", Tag::Int(other[2]));
            }
            c.insert("CustomName", Tag::String(name.clone()));
            self.send(BLOCK_ACTOR_DATA, |b| {
                b.block_pos(bx, by, bz);
                crate::nbt::write_bedrock_network(&c, b);
            });
        }
        self.screen_block = blocks[0];
        let skip = self.tune.probe_out() as u8;
        self.send(NETWORK_STACK_LATENCY, |b| {
            b.i64_le(0);
            b.bool(true); // needs a response
        });
        self.fake_chest = Some(FakeChest { blocks, window, waiting: Some(Waiting { since: Instant::now(), skip, content: None }) });
    }

    /// The client answered a latency probe. True when it was the one sent with a chest:
    /// the screen opens now.
    pub(super) fn fake_chest_answer(&mut self) -> bool {
        let Some(w) = self.fake_chest.as_mut().and_then(|f| f.waiting.as_mut()) else { return false };
        if w.skip > 0 {
            w.skip -= 1;
            return false;
        }
        self.fake_chest_show();
        true
    }

    /// Runs after every turn of the connection's loop: a client that does not answer
    /// gets its screen all the same.
    pub(super) fn fake_chest_turn(&mut self) {
        if self.fake_chest.as_ref().and_then(|f| f.waiting.as_ref()).is_some_and(|w| w.since.elapsed() >= PATIENCE) {
            self.fake_chest_show();
        }
    }

    fn fake_chest_show(&mut self) {
        let Some(f) = self.fake_chest.as_mut() else { return };
        let Some(w) = f.waiting.take() else { return };
        let (window, [x, y, z]) = (f.window, f.blocks[0]);
        self.send(CONTAINER_OPEN, |b| {
            b.u8(window);
            b.u8(0); // a container
            b.block_pos(x, y, z);
            b.zz64(-1);
        });
        if let Some(content) = w.content {
            self.screen_content_event(window, &content);
        }
    }

    /// Screen contents for a chest that is not open yet are kept for when it is. True
    /// when they were kept.
    pub(super) fn fake_chest_keeps(&mut self, window: u8, content: &[ItemStack]) -> bool {
        match self.fake_chest.as_mut() {
            Some(FakeChest { window: w, waiting: Some(wait), .. }) if *w == window => {
                wait.content = Some(content.to_vec());
                true
            }
            _ => false,
        }
    }

    /// The same for single slots.
    pub(super) fn fake_chest_keeps_slots(&mut self, window: u8, slots: &[(i16, ItemStack)]) -> bool {
        match self.fake_chest.as_mut() {
            Some(FakeChest { window: w, waiting: Some(wait), .. }) if *w == window => {
                if let Some(content) = wait.content.as_mut() {
                    for (i, s) in slots {
                        if let Some(slot) = content.get_mut(*i as usize) {
                            *slot = s.clone();
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The screen is gone: the client sees the world's own blocks again.
    pub(super) fn fake_chest_restore(&mut self) {
        let Some(f) = self.fake_chest.take() else { return };
        for [x, y, z] in f.blocks {
            if !self.loaded.contains(&ChunkPos::of_block(x, z)) {
                continue;
            }
            let state = self.world.get_block(x, y, z);
            self.update_block(x, y, z, state, true);
            if let Some(a) = crate::world::encode::bedrock_block_actor(x, y, z, state, self.world.block_entity(x, y, z).as_ref()) {
                self.send(BLOCK_ACTOR_DATA, |b| {
                    b.block_pos(x, y, z);
                    crate::nbt::write_bedrock_network(&a, b);
                });
            }
        }
    }
}
