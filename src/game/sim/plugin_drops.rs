//! What blocks, mobs and dying players leave behind, and trees that are about to grow: what
//! plugins make of it (plugin API 0.71).

use super::plugins::{api_pos, api_stack, game_stack, state_string};
use super::*;
use crate::game::enchant_fx::prevents_drop;
use crate::nbt::Tag;
use crate::plugin::{self as pl, DroppedItem, DyingMob, Ev};

/// The most experience one death or block gives, whatever a plugin says: orbs are entities.
const MOST_XP: u32 = 1_000_000;

/// Things as the game has them, with what a plugin was told they are.
pub(super) struct Told(Vec<(pl::ItemStack, ItemStack)>);

fn same_thing(a: &pl::ItemStack, b: &pl::ItemStack) -> bool {
    let enchants = |s: &pl::ItemStack| s.enchantments.iter().map(|e| (e.id.clone(), e.level)).collect::<Vec<_>>();
    (&a.id, &a.name, &a.lore, a.damage, &a.components) == (&b.id, &b.name, &b.lore, b.damage, &b.components) && enchants(a) == enchants(b)
}

impl Told {
    pub(super) fn new(items: impl IntoIterator<Item = ItemStack>) -> Told {
        Told(items.into_iter().filter_map(|s| Some((api_stack(&s)?, s))).collect())
    }

    pub(super) fn list(&self) -> Vec<pl::ItemStack> {
        self.0.iter().map(|(told, _)| told.clone()).collect()
    }

    /// Where the one is that a plugin handed back; it goes only once.
    fn find(&self, taken: &[bool], s: &pl::ItemStack) -> Option<usize> {
        let free = |i: &usize| !taken[*i] && same_thing(&self.0[*i].0, s);
        (0..self.0.len()).filter(free).min_by_key(|&i| self.0[i].0.count != s.count)
    }

    /// What a plugin handed back, as the game has it: what it was, where it was that already.
    pub(super) fn back(&self, taken: &mut [bool], s: &pl::ItemStack) -> Option<(Option<usize>, ItemStack)> {
        if s.count == 0 {
            return None;
        }
        if let Some(i) = self.find(taken, s) {
            taken[i] = true;
            return Some((Some(i), self.0[i].1.with_count(s.count)));
        }
        match game_stack(s) {
            Ok(stack) => Some((None, stack)),
            Err(e) => {
                log::warn!("a plugin puts something in place of an item that is none: {e}");
                None
            }
        }
    }
}

/// In a dead player's save: a plugin had them keep what they have (1: and their levels).
const KEEPS: &str = "flint_keeps";

/// How a dying player and what they had part.
pub(super) enum Parting {
    /// As the game has it.
    Usual,
    /// They keep everything.
    KeepAll,
    Changed(Parted),
}

pub(super) struct Parted {
    pub drops: Vec<ItemStack>,
    /// What they keep; what they had before with the place it was in (`Sim::belongings`).
    pub keep: Vec<(Option<usize>, ItemStack)>,
    pub xp: i32,
    pub levels: bool,
}

impl Sim {
    /// The player who broke or did something, for an event (None: no player did).
    fn api_doer(&self, by: Option<i32>) -> Option<pl::Player> {
        self.api_player(by.filter(|id| self.players.contains_key(id))?)
    }

    /// What a block drops, after plugins had their say. `always`: they are asked even when that
    /// is nothing.
    pub(super) fn plugin_block_drops(
        &mut self,
        by: Option<i32>,
        p: [i32; 3],
        state: u16,
        items: Vec<ItemStack>,
        xp: i32,
        always: bool,
    ) -> (Vec<ItemStack>, i32) {
        if !self.plugins.wants(Ev::BlockDrops) || !always && items.is_empty() && xp <= 0 {
            return (items, xp);
        }
        let (player, block, pos) = (self.api_doer(by), state_string(state), api_pos(p, self.dim()));
        let told = Told::new(items.iter().cloned());
        let drops = pl::Drops { items: told.list(), experience: xp.max(0) as u32 };
        let Some(now) = self.with_plugins(|rt, h| rt.on_block_drops(h, player.as_ref(), pos, &block, drops)).flatten() else { return (items, xp) };
        let mut taken = vec![false; told.0.len()];
        (now.items.iter().filter_map(|s| told.back(&mut taken, s)).map(|(_, s)| s).collect(), now.experience.min(MOST_XP) as i32)
    }

    /// What a loot table put into a container just now, or what a plugin puts there instead.
    pub(super) fn plugin_loot(&mut self, table: &str, at: [f64; 3], by: Option<i32>, items: Vec<ItemStack>) -> Vec<ItemStack> {
        if !self.plugins.wants(Ev::Loot) {
            return items;
        }
        let (player, told) = (by.and_then(|id| self.api_player(id)), Told::new(items.iter().cloned()));
        let (at, list) = (super::plugins::api_loc(Pos { x: at[0], y: at[1], z: at[2], ..Default::default() }, self.dim()), told.list());
        let table = if table.contains(':') { table.to_string() } else { format!("minecraft:{table}") };
        let Some(now) = self.with_plugins(|rt, h| rt.on_loot(h, &table, at, player.as_ref(), list)).flatten() else { return items };
        let mut taken = vec![false; told.0.len()];
        now.iter().filter_map(|s| told.back(&mut taken, s)).map(|(_, s)| s).collect()
    }

    /// A block that broke without a tool drops what it drops, and the experience in it (`Block.dropResources`).
    pub(super) fn drop_loot_of(&mut self, state: u16, p: [i32; 3], by: Option<i32>) {
        let items = self.block_loot(state, p, by, ItemStack::EMPTY, None, None);
        let xp = super::ore_xp(registry().block_of(state).name);
        let (items, xp) = self.plugin_block_drops(by, p, state, items, xp, false);
        for s in items {
            self.pop_resource(p[0], p[1], p[2], s);
        }
        self.pop_experience(p, xp);
    }

    /// `Block.popExperience`: follows the same rule as the drops.
    pub(super) fn pop_experience(&mut self, p: [i32; 3], xp: i32) {
        if xp > 0 && self.rules.bool("block_drops") {
            self.award_xp(p.map(|v| v as f64 + 0.5), xp);
        }
    }

    /// A mob dies: what it drops from now on is held back until all is known, if a plugin wants
    /// to hear of it.
    pub(super) fn mob_dying(&mut self, id: i32) {
        self.plugins.dying = self.plugins.wants(Ev::EntityDrops).then(|| Box::new(DyingMob { id, items: Vec::new() }));
    }

    /// Whether this is a drop of the mob that is dying, which waits then.
    pub(super) fn mob_drop_waits(&mut self, pos: [f64; 3], stack: &ItemStack, lasting: bool) -> bool {
        let Some(d) = &mut self.plugins.dying else { return false };
        if !stack.is_empty() {
            d.items.push(DroppedItem { pos, stack: stack.clone(), lasting });
        }
        true
    }

    /// All that a dying mob drops is known: plugins have their say, then it falls. Returns the
    /// experience, and whether it drops as orbs.
    pub(super) fn mob_died_dropping(&mut self, id: i32, pos: [f64; 3], xp: i32, orbs: bool) -> (i32, bool) {
        let Some(d) = self.plugins.dying.take() else { return (xp, orbs) };
        let told_xp = if orbs { xp.max(0) as u32 } else { 0 };
        let mut left = (xp, orbs);
        let mut items = d.items;
        let entity = if d.id == id && !(items.is_empty() && told_xp == 0) { self.api_entity(id) } else { None };
        if let Some(e) = entity {
            let killer = self.mobs.list.get(&id).and_then(|m| m.last_damage.as_ref().and_then(|d| d.attacker).or(m.last_hurt_by_mob));
            let told = Told::new(items.iter().map(|i| i.stack.clone()));
            let drops = pl::Drops { items: told.list(), experience: told_xp };
            if let Some(now) = self.with_plugins(|rt, h| rt.on_entity_drops(h, &e, killer, drops)).flatten() {
                let mut taken = vec![false; told.0.len()];
                let back = now.items.iter().filter_map(|s| told.back(&mut taken, s));
                // (Where its own things fall, theirs do too.)
                items = back
                    .map(|(was, stack)| DroppedItem { pos: was.map_or(pos, |i| items[i].pos), lasting: was.is_some_and(|i| items[i].lasting), stack })
                    .collect();
                if now.experience != told_xp {
                    left = (now.experience.min(MOST_XP) as i32, true);
                }
            }
        }
        for DroppedItem { pos, stack, lasting } in items {
            self.drop_from_mob(pos, stack, lasting);
        }
        left
    }

    /// `spawnAtLocation`: what a mob drops.
    pub(super) fn drop_from_mob(&mut self, pos: [f64; 3], stack: ItemStack, lasting: bool) {
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        let id = self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
        if let Some(e) = self.entities.get_mut(&id).filter(|_| lasting) {
            e.age = -DESPAWN_AGE;
        }
    }

    /// What plugins make of a player's death. `had` is all they have with them, by place;
    /// `keep`: the game rule lets them keep it. `xp`: the points they would drop.
    pub(super) fn plugin_player_drops(&mut self, id: i32, had: &[(usize, ItemStack)], keep: bool, xp: i32) -> Parting {
        if !self.plugins.wants(Ev::PlayerDrops) {
            return Parting::Usual;
        }
        let Some(p) = self.api_player(id) else { return Parting::Usual };
        // (What the Curse of Vanishing takes is nobody's business.)
        let there: Vec<&(usize, ItemStack)> = had.iter().filter(|(_, s)| keep || !prevents_drop(s)).collect();
        let told = Told::new(there.iter().map(|(_, s)| s.clone()));
        let (items, kept) = if keep { (Vec::new(), told.list()) } else { (told.list(), Vec::new()) };
        let drops = pl::PlayerDrops { items, keep: kept, experience: xp.max(0) as u32, keep_levels: keep };
        match self.with_plugins(|rt, h| rt.on_player_drops(h, &p, drops)) {
            None | Some(pl::Parting::Usual) => Parting::Usual,
            Some(pl::Parting::KeepAll) => Parting::KeepAll,
            Some(pl::Parting::Changed(now)) => {
                let mut taken = vec![false; told.0.len()];
                // (What they keep first: it goes back where it was.)
                let keep = now.keep.iter().filter_map(|s| told.back(&mut taken, s)).map(|(was, s)| (was.map(|i| there[i].0), s)).collect();
                let drops = now.items.iter().filter_map(|s| told.back(&mut taken, s)).map(|(_, s)| s).collect();
                Parting::Changed(Parted { drops, keep, xp: now.experience.min(MOST_XP) as i32, levels: now.keep_levels })
            }
        }
    }

    /// A player dies: what they had falls, vanishes or stays with them, as the game rule (`keep`)
    /// and the plugins say. Returns where that is, what falls and the experience that drops.
    pub(super) fn part_with_belongings(&mut self, id: i32, keep: bool, killer: Option<i32>) -> ([f64; 3], Vec<ItemStack>, i32) {
        let Some(p) = self.players.get(&id) else { return ([0.0; 3], Vec::new(), 0) };
        let (pos, spectator) = (p.feet(), p.gamemode == 3);
        let xp = if keep { 0 } else { p.death_xp() };
        let xp = killer.filter(|_| !keep).map_or(xp, |a| self.fx_mob_xp(a, id, xp));
        // The inventory, then what they would wear as a mount does.
        const PLACES: usize = inventory::SIZE;
        let had: Vec<(usize, ItemStack)> = match self.players.get(&id) {
            Some(p) => p.inv.slots[..PLACES].iter().chain(&p.inv.tack).cloned().enumerate().filter(|(i, s)| !(inventory::CRAFT..PLACES).contains(i) && !s.is_empty()).collect(),
            None => Vec::new(),
        };
        let parting = if spectator { Parting::Usual } else { self.plugin_player_drops(id, &had, keep, xp) };
        let mut c = match parting {
            Parting::KeepAll => {
                self.keeps_belongings(id, true);
                return (pos, Vec::new(), 0);
            }
            Parting::Usual if keep => return (pos, Vec::new(), 0),
            Parting::Usual => {
                let drops = had.into_iter().map(|(_, s)| s).filter(|s| !prevents_drop(s)).collect();
                Parted { drops, keep: Vec::new(), xp, levels: false }
            }
            Parting::Changed(c) => {
                self.keeps_belongings(id, c.levels);
                c
            }
        };
        let Some(p) = self.players.get_mut(&id) else { return (pos, c.drops, c.xp) };
        let mut stays: Vec<Option<ItemStack>> = vec![None; PLACES + p.inv.tack.len()];
        let mut more = Vec::new();
        for (place, s) in c.keep {
            match place {
                Some(i) => stays[i] = Some(s),
                None => more.push(s),
            }
        }
        for (i, s) in stays.into_iter().enumerate() {
            if i >= PLACES {
                p.inv.tack[i - PLACES] = s.unwrap_or(ItemStack::EMPTY);
            } else if let Some(s) = s {
                p.inv.set(i, s);
            } else if i < inventory::CRAFT && !p.inv.slots[i].is_empty() {
                p.inv.set(i, ItemStack::EMPTY);
                p.forget_worn(i);
            }
        }
        for s in more {
            let left = p.inv.add(s);
            if !left.is_empty() {
                c.drops.push(left);
            }
        }
        // (The levels stay with the body until it is gone.)
        (pos, c.drops, c.xp)
    }

    /// A plugin decided what a player who died keeps: they come back with it, whatever the rule
    /// says then. `levels`: with those too.
    fn keeps_belongings(&mut self, id: i32, levels: bool) {
        if let Some(p) = self.players.get_mut(&id) {
            p.extra.insert(KEEPS, Tag::Byte(levels as i8));
        }
    }

    /// A new body takes over from the old one (`ServerPlayer.restoreFrom`): what somebody dead was
    /// still given is gone with it, and so are the levels.
    pub(super) fn takes_over_belongings(&mut self, id: i32) {
        let rule = self.s.keep_inventory;
        let Some(p) = self.players.get_mut(&id) else { return };
        let (items, levels) = match p.extra.remove(KEEPS) {
            Some(levels) => (true, matches!(levels, Tag::Byte(1))),
            None => (rule || p.gamemode == 3, rule || p.gamemode == 3),
        };
        if !items {
            p.inv.slots.fill(ItemStack::EMPTY);
            p.inv.tack.fill(ItemStack::EMPTY);
        }
        if !levels {
            (p.xp_level, p.xp_progress, p.xp_total) = (0, 0.0, 0);
        }
    }

    /// A sapling, a mushroom or a fungus is about to become `blocks`: false when a plugin keeps
    /// it from that.
    pub(super) fn plugin_tree_grow(&mut self, p: [i32; 3], blocks: impl Iterator<Item = [i32; 3]>) -> bool {
        if !self.plugins.wants(Ev::TreeGrow) {
            return true;
        }
        let dim = self.dim();
        let (player, block) = (self.api_doer(self.plugins.gardener), state_string(self.world.get_block(p[0], p[1], p[2])));
        let blocks: Vec<pl::BlockPos> = blocks.map(|q| api_pos(q, dim)).collect();
        self.with_plugins(|rt, h| rt.on_tree_grow(h, player.as_ref(), api_pos(p, dim), &block, &blocks)).unwrap_or(true)
    }
}
