//! Vaults at work: vanilla `VaultBlockEntity.Server`, `VaultState`, `VaultSharedData` and
//! `VaultBlock.useItemOn`. A ticking vault keeps a parsed working copy like the spawners
//! (`spawners.rs`); the chunk's block entity is written whenever clients are told
//! something (the item shown, the players it reaches for, a new state) and at save points.

use super::spawners::blocks;
use super::update::*;
use super::*;
use crate::game::trial::{self, Vault, VaultState};
use crate::nbt::{Compound, Tag};

/// `UNLOCKING_DELAY_TICKS`.
const UNLOCKING_DELAY: i64 = 14;
/// The pause after connecting players, before the first item, between items and after the
/// last one.
const STEP_DELAY: i64 = 20;
/// `INSERT_FAIL_SOUND_BUFFER_TICKS`.
const FAIL_SOUND_BUFFER: i64 = 15;

/// A ticking vault: its working copy and what vanilla keeps only in memory.
pub(in crate::game::sim) struct VaultLive {
    pub now: Vault,
    /// What the chunk's block entity holds, parsed and as it is (to notice rewrites).
    written: Vault,
    raw: Option<Compound>,
    /// `lastInsertFailTimestamp`.
    last_fail: i64,
}

impl VaultLive {
    fn load(raw: Option<Compound>) -> VaultLive {
        let now = Vault::load(raw.as_ref());
        VaultLive { written: now.clone(), now, raw, last_fail: 0 }
    }

    /// The chunk's block entity is `raw` now: start over from it if something else wrote it.
    pub(in crate::game::sim) fn sync(&mut self, raw: Option<Compound>) {
        if raw != self.raw {
            *self = VaultLive::load(raw);
        }
    }

    /// `sharedData.isDirty`: clients have not been told what it shows now.
    fn shared_dirty(&self) -> bool {
        self.now.display_item != self.written.display_item
            || self.now.connected != self.written.connected
            || self.now.particles_range != self.written.particles_range
    }
}

fn mid(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

fn state_of(state: u16) -> VaultState {
    VaultState::by_name(kind::value(state, "vault_state").unwrap_or(""))
}

impl Sim {
    fn take_vault(&mut self, p: P) -> VaultLive {
        match self.eng.spawners.vault.remove(&p) {
            Some(l) => l,
            None => VaultLive::load(self.world.block_entity(p[0], p[1], p[2])),
        }
    }

    /// `VaultBlockEntity.Server.tick`.
    pub(super) fn tick_vault(&mut self, p: P, state: u16) {
        let mut l = self.take_vault(p);
        let now = self.world.game_time() as i64;
        let cur = state_of(state);
        // `shouldCycleDisplayItem`: an active vault shows another of its prizes each second.
        if now % 20 == 0 && cur == VaultState::Active {
            self.vault_cycle_display(p, cur, &mut l);
        }
        let mut changed = false;
        let step = now >= l.now.resumes_at;
        if step {
            let next = self.vault_step(p, cur, now, &mut l);
            if next != cur {
                self.vault_set_state(p, cur, next, &mut l);
                changed = true;
            }
        }
        let shown = changed || l.shared_dirty();
        if shown {
            self.vault_show(p, &mut l);
        }
        self.eng.spawners.vault.insert(p, l);
        if step || shown {
            self.contents_changed(p);
        }
    }

    /// `VaultState.tickAndGetNext`.
    fn vault_step(&mut self, p: P, cur: VaultState, now: i64, l: &mut VaultLive) -> VaultState {
        let (activation, deactivation) = (l.now.activation_range, l.now.deactivation_range);
        match cur {
            VaultState::Inactive => self.vault_connect(p, now, l, activation),
            VaultState::Active => self.vault_connect(p, now, l, deactivation),
            VaultState::Unlocking => {
                l.now.resumes_at = now + STEP_DELAY;
                VaultState::Ejecting
            }
            VaultState::Ejecting => {
                if l.now.items_to_eject.is_empty() {
                    // `markEjectionFinished`.
                    l.now.total_ejections_needed = 0;
                    return self.vault_connect(p, now, l, deactivation);
                }
                // `ejectResultItem`: the last of the list pops out, each a little higher
                // in pitch.
                let progress = l.now.ejection_progress();
                let item = l.now.items_to_eject.pop().unwrap_or(ItemStack::EMPTY);
                self.eject_up(p, item);
                self.trial_event(p, 3017, 0);
                self.sound_at(mid(p), "block.vault.eject_item", "", 1.0, 0.8 + 0.4 * progress);
                // A Bedrock client works the pitch out from how far the vault is, in thousandths.
                let extra = (progress * 1000.0) as i32;
                self.broadcast_near(mid(p), 16.0, Event::LevelSound { pos: mid(p), name: "vault.eject_item", extra, state: 0, entity: "" });
                l.now.display_item = l.now.next_item();
                l.now.resumes_at = now + STEP_DELAY;
                VaultState::Ejecting
            }
        }
    }

    /// `updateStateForConnectedPlayers`.
    fn vault_connect(&mut self, p: P, now: i64, l: &mut VaultLive, range: f64) -> VaultState {
        self.vault_update_connected(p, l, range);
        l.now.resumes_at = now + STEP_DELAY;
        if l.now.connected.is_empty() {
            VaultState::Inactive
        } else {
            VaultState::Active
        }
    }

    /// `updateConnectedPlayersWithinRange` with `PlayerDetector.INCLUDING_CREATIVE_PLAYERS`:
    /// the players whose block is within `range` who are no spectators and have not had
    /// their reward, in the order they joined.
    fn vault_update_connected(&mut self, p: P, l: &mut VaultLive, range: f64) {
        let r2 = range * range;
        let mut near: Vec<(i32, Uuid)> = self
            .players
            .values()
            .filter(|q| q.stirs_blocks())
            .filter(|q| {
                let d = [q.snap.pos.x.floor() - p[0] as f64, q.snap.pos.y.floor() - p[1] as f64, q.snap.pos.z.floor() - p[2] as f64];
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < r2
            })
            .filter(|q| !l.now.rewarded.contains(&q.snap.uuid))
            .map(|q| (q.snap.id, q.snap.uuid))
            .collect();
        near.sort_unstable_by_key(|e| e.0);
        let found: Vec<Uuid> = near.into_iter().map(|e| e.1).collect();
        // Sets in vanilla: the same players in another order are no change.
        let same = found.len() == l.now.connected.len() && found.iter().all(|u| l.now.connected.contains(u));
        if !same {
            l.now.connected = found;
        }
    }

    /// `setVaultState`: the block's `vault_state`, then `onExit` of the old state and
    /// `onEnter` of the new one.
    fn vault_set_state(&mut self, p: P, cur: VaultState, next: VaultState, l: &mut VaultLive) {
        let s = self.bs(p);
        if kind::block(s) != blocks().vault {
            return;
        }
        self.set_block(p[0], p[1], p[2], kind::set_str(s, "vault_state", next.name()), true);
        let ominous = kind::get_bool(s, "ominous") as i32;
        if cur == VaultState::Ejecting {
            self.sound_at(mid(p), "block.vault.close_shutter", "vault.close_shutter", 1.0, 1.0);
        }
        match next {
            VaultState::Inactive => {
                l.now.display_item = ItemStack::EMPTY;
                self.trial_event(p, 3016, ominous);
            }
            VaultState::Active => {
                if l.now.display_item.is_empty() {
                    self.vault_cycle_display(p, next, l);
                }
                self.trial_event(p, 3015, ominous);
            }
            VaultState::Unlocking => self.sound_at(mid(p), "block.vault.insert_item", "vault.insert_item", 1.0, 1.0),
            VaultState::Ejecting => self.sound_at(mid(p), "block.vault.open_shutter", "vault.open_shutter", 1.0, 1.0),
        }
    }

    /// `cycleDisplayItemFromLootTable`: one item of a fresh roll of the vault's table (or
    /// of the table it shows instead), nothing if it cannot give a reward.
    fn vault_cycle_display(&mut self, p: P, state: VaultState, l: &mut VaultLive) {
        if !l.now.can_eject(state) {
            l.now.display_item = ItemStack::EMPTY;
            return;
        }
        let table = l.now.display_loot_table.as_deref().unwrap_or(&l.now.loot_table);
        let mut results = self.roll_loot(table, LootCtx { origin: Some(mid(p)), ..Default::default() });
        l.now.display_item = if results.is_empty() { ItemStack::EMPTY } else { results.swap_remove(fastrand::usize(0..results.len())) };
    }

    /// The chunk gets the data and the clients watching it the block entity
    /// (`VaultBlockEntity.getUpdateTag`: the shared data). Bedrock names the connected
    /// players by entity id, so the copy for clients carries those too.
    fn vault_show(&mut self, p: P, l: &mut VaultLive) {
        let [x, y, z] = p;
        let state = self.bs(p);
        if kind::block(state) != blocks().vault {
            return;
        }
        let mut data = l.now.save();
        if l.now != l.written || l.raw.is_none() {
            self.world.set_block_entity(x, y, z, "vault", data.clone());
            l.written = l.now.clone();
            l.raw = self.world.block_entity(x, y, z);
        }
        self.send_block_changes();
        let ids: Vec<i64> = l.now.connected.iter().filter_map(|u| self.players.values().find(|q| q.snap.uuid == *u)).map(|q| q.snap.id as i64).collect();
        data.insert(trial::BEDROCK_CONNECTED, Tag::LongArray(ids));
        self.broadcast(Event::BlockEntityData { x, y, z, state, ty: "vault", data: Arc::new(data) });
    }

    /// Whatever changed back into the chunk; clients are not told.
    pub(super) fn store_vault(&mut self, p: P) {
        let Some(l) = self.eng.spawners.vault.get_mut(&p) else { return };
        if l.now == l.written {
            return;
        }
        // Between ticks clients have been shown everything they see of it, so this is
        // only what the server keeps (when it goes on, who has had a reward).
        l.written = l.now.clone();
        let data = l.now.save();
        if kind::block(self.world.get_block(p[0], p[1], p[2])) == blocks().vault {
            self.world.set_block_entity_quiet(p[0], p[1], p[2], "vault", data);
            let raw = self.world.block_entity(p[0], p[1], p[2]);
            if let Some(l) = self.eng.spawners.vault.get_mut(&p) {
                l.raw = raw;
            }
        }
    }

    /// `VaultBlock.useItemOn`: something in hand on an active vault tries the lock. False
    /// if the click is not the vault's to answer.
    pub(super) fn vault_use(&mut self, id: i32, slot: usize, p: P, state: u16) -> bool {
        if kind::block(state) != blocks().vault || state_of(state) != VaultState::Active {
            return false;
        }
        let Some(pl) = self.players.get(&id) else { return false };
        let stack = pl.inv.slots[slot].clone();
        if stack.is_empty() {
            return false;
        }
        let (uuid, luck, creative) = (pl.snap.uuid, pl.attr(crate::game::attribute::LUCK) as f32, pl.gamemode == 1);
        self.sync_spawners();
        let mut l = self.take_vault(p);
        if self.vault_insert_key(p, &stack, uuid, luck, &mut l) {
            self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
            // `consume`: the key's count, unless the player has everything anyway.
            let count = l.now.key_item.count;
            if let Some(pl) = self.players.get_mut(&id).filter(|_| !creative) {
                let mut s = pl.inv.slots[slot].clone();
                s.shrink(count);
                pl.inv.set(slot, s);
            }
            self.vault_show(p, &mut l);
        }
        self.eng.spawners.vault.insert(p, l);
        true
    }

    /// `tryInsertKey`. True if the key turned.
    fn vault_insert_key(&mut self, p: P, stack: &ItemStack, player: Uuid, luck: f32, l: &mut VaultLive) -> bool {
        let now = self.world.game_time() as i64;
        if !l.now.can_eject(VaultState::Active) {
            return false;
        }
        if !l.now.accepts(stack) {
            self.vault_fail_sound(p, now, l, "block.vault.insert_item_fail", "vault.insert_item_fail");
            return false;
        }
        if l.now.rewarded.contains(&player) {
            self.vault_fail_sound(p, now, l, "block.vault.reject_rewarded_player", "vault.reject_rewarded_player");
            return false;
        }
        // `resolveItemsToEject`.
        let this = self.players.values().find(|q| q.snap.uuid == player).map(|q| q.snap.id);
        let at = LootCtx { this, origin: Some(mid(p)), luck, tool: Some(stack.clone()), random: self.sequences.dice(), ..Default::default() };
        let items = self.roll_loot(&l.now.loot_table, at);
        if items.is_empty() {
            return false;
        }
        // `unlock`.
        l.now.set_items_to_eject(items);
        l.now.display_item = l.now.next_item();
        l.now.resumes_at = now + UNLOCKING_DELAY;
        self.vault_set_state(p, VaultState::Active, VaultState::Unlocking, l);
        l.now.reward(player);
        let range = l.now.deactivation_range;
        self.vault_update_connected(p, l, range);
        true
    }

    /// `playInsertFailSound`: at most one every 15 ticks.
    fn vault_fail_sound(&mut self, p: P, now: i64, l: &mut VaultLive, java: &'static str, bedrock: &'static str) {
        if now >= l.last_fail + FAIL_SOUND_BUFFER {
            self.sound_at(mid(p), java, bedrock, 1.0, 1.0);
            l.last_fail = now;
        }
    }
}
