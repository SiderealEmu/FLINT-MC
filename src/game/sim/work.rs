//! Work blocks in the world: what opening one needs (bookshelves around an enchanting table,
//! the player's enchantment seed), and what their screens do outside themselves (levels
//! spent, experience orbs, sounds, a worn anvil).

use super::*;
use crate::game::menu::Fx;

/// Vanilla `EnchantingTableBlock.BOOKSHELF_OFFSETS`: the ring two blocks out, at table height
/// and one above.
fn bookshelf_offsets() -> impl Iterator<Item = [i32; 3]> {
    (0..=1i32).flat_map(|y| (-2..=2i32).flat_map(move |x| (-2..=2i32).map(move |z| [x, y, z]))).filter(|&[x, _, z]| x.abs() == 2 || z.abs() == 2)
}

impl Sim {
    /// Bookshelves that power an enchanting table (`isValidBookShelf`: a power provider with
    /// a transmitter, such as air, between it and the table).
    pub(super) fn bookcases(&self, pos: [i32; 3]) -> i32 {
        let t = tags();
        let (Some(provider), Some(transmitter)) = (t.block("enchantment_power_provider"), t.block("enchantment_power_transmitter")) else { return 0 };
        let r = registry();
        let is = |bits: &crate::data::items::Bits, x: i32, y: i32, z: i32| bits.contains(r.block_index(self.world.get_block(x, y, z)));
        let [x, y, z] = pos;
        bookshelf_offsets().filter(|&[dx, dy, dz]| is(provider, x + dx, y + dy, z + dz) && is(transmitter, x + dx / 2, y + dy, z + dz / 2)).count() as i32
    }

    /// A player's enchantment seed (saved as `XpSeed`): 0 for somebody new (vanilla), drawn
    /// when they come back or enchant.
    pub(super) fn xp_seed(&self, id: i32) -> i32 {
        self.players.get(&id).and_then(|p| p.extra.int("XpSeed")).unwrap_or(0) as i32
    }

    /// Carry out what a screen action did outside the screen.
    pub(super) fn screen_fx(&mut self, id: i32, fx: Vec<Fx>) {
        let block = self.players.get(&id).and_then(|p| p.menu.block);
        // A workstation a plugin opened has no block: it is where the player is.
        let here = self.players.get(&id).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        let at = block.map(pos_f).or(here);
        let spot = block.or(here.map(|p| p.map(|v| v.floor() as i32)));
        // The levels an enchantment cost (enchanted_item sees them).
        let mut spent = 0;
        for f in fx {
            match f {
                Fx::FurnaceOutput => self.furnace_output_taken(id),
                Fx::Trade(_) | Fx::TradeUpdated(_) => self.trade_fx(id, f),
                Fx::Changed => self.tell_inventory(id),
                Fx::Levels(n) => {
                    spent = n;
                    if let Some(p) = self.players.get_mut(&id) {
                        p.xp_level = p.xp_level.saturating_sub(n);
                        if p.xp_level < 0 {
                            p.xp_level = 0;
                            p.xp_progress = 0.0;
                            p.xp_total = 0;
                        }
                        p.xp_dirty = true;
                    }
                }
                Fx::Orbs(n) => {
                    if let Some(a) = at {
                        self.award_xp(a, n);
                    }
                }
                Fx::Sound(java, bedrock) => {
                    if let Some(a) = at {
                        let pitch = if java.starts_with("block.enchantment") { 0.9 + fastrand::f32() * 0.1 } else { 1.0 };
                        // A Bedrock client makes the sound of its own work.
                        let own = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock).map(|_| id);
                        self.broadcast_near_except(own, a, 16.0, Event::Sound { java, bedrock, pos: a, volume: 1.0, pitch });
                    }
                }
                Fx::LevelEvent(java, bedrock) => {
                    if let Some([x, y, z]) = spot {
                        self.broadcast(Event::LevelEvent { x, y, z, java, bedrock, data: 0 });
                    }
                }
                Fx::AnvilUsed => {
                    match (block, spot) {
                        (Some(b), _) => self.anvil_used(b),
                        // Nothing to wear down: only the sound of it.
                        (None, Some([x, y, z])) => self.broadcast(Event::LevelEvent { x, y, z, java: 1030, bedrock: 1021, data: 0 }),
                        _ => {}
                    }
                }
                Fx::Beacon(primary, secondary) => {
                    if let Some(b) = block {
                        self.beacon_chosen(b, primary, secondary);
                    }
                }
                Fx::Emptied => {
                    if let Some(c) = block.and_then(|b| self.containers.get_mut(&b))
                        && let Some(m) = &mut c.machine
                    {
                        m.slot_set(0, &ItemStack::EMPTY, &c.items[0]);
                        c.machine_dirty = true;
                    }
                }
                Fx::Spill(stack, own) => self.lets_go(id, stack, own),
                Fx::Stat(stat, n) => self.award_stat(id, stat, n),
                Fx::Bundle(kind) => self.bundle_sound(id, kind),
                Fx::Brewed(contents) => self.adv_brewed(id, &contents),
                Fx::Crafted(r, used, made, times) => {
                    let key = &crate::game::recipe::recipes().get(r).key;
                    for _ in 0..times {
                        self.adv_recipe_crafted(id, crate::game::sim::commands::triggers::kind::RECIPE_CRAFTED, key, &used);
                    }
                    self.plugin_craft(id, &made, key);
                }
                Fx::Enchanted => {
                    self.award_custom(id, crate::game::stats::custom::ENCHANT_ITEM, 1);
                    // `onEnchantmentPerformed`, then the trigger with the enchanted item.
                    if let Some(item) = self.players.get(&id).map(|p| p.menu.own[0].clone()) {
                        self.adv_enchanted(id, &item, spent);
                        self.plugin_enchant(id, &item, spent);
                    }
                    let seed = fastrand::i32(..);
                    if let Some(p) = self.players.get_mut(&id) {
                        p.extra.insert("XpSeed", crate::nbt::Tag::Int(seed));
                    }
                    self.with_view(id, |v| v.reseed(seed));
                }
            }
        }
    }

    /// Vanilla `AnvilMenu.onTake`: 12% of the time the anvil wears down a stage (and breaks
    /// after the last).
    fn anvil_used(&mut self, pos: [i32; 3]) {
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let r = registry();
        let next = match r.block_of(state).name {
            "anvil" => Some("chipped_anvil"),
            "chipped_anvil" => Some("damaged_anvil"),
            "damaged_anvil" => None,
            _ => return,
        };
        if fastrand::f32() >= 0.12 {
            self.broadcast(Event::LevelEvent { x, y, z, java: 1030, bedrock: 1021, data: 0 });
            return;
        }
        match next.and_then(|n| r.block(n)) {
            Some(b) => {
                let mut s = b.default;
                if let Some(f) = r.prop(state, "facing") {
                    s = r.with_prop(s, "facing", f);
                }
                self.set_block(x, y, z, s, true);
                self.broadcast(Event::LevelEvent { x, y, z, java: 1030, bedrock: 1021, data: 0 });
            }
            None => {
                self.set_block(x, y, z, ids::AIR, true);
                self.broadcast(Event::LevelEvent { x, y, z, java: 1029, bedrock: 1020, data: 0 });
            }
        }
    }
}
