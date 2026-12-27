//! Player statistics in the game (vanilla `ServerPlayer.awardStat`, `resetStat`,
//! `checkMovementStatistics`, `ServerStatsCounter`): awarding, the time and movement
//! counters, loading and saving, and the answer to the Java statistics screen.
//!
//! Everything that changes a counter goes through `award_stat` / `reset_stat`, which also
//! update scoreboard objectives whose criterion is that stat. Code that only holds a
//! `&mut Player` (item wear, for one) queues with `Player::stat_later`; the queue is
//! applied here once a tick.

use super::*;
use crate::game::stats::{self, custom, Stat, Stats};

impl Sim {
    /// `ServerPlayer.awardStat`: add to a player's counter and to the scores that follow it.
    pub(in crate::game::sim) fn award_stat(&mut self, id: i32, stat: Stat, n: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.stats.add(stat, n);
        self.plugin_counts(id, stat, n);
        if self.has_stat_objectives() {
            self.stat_scores(id, stat, Some(n));
        }
    }

    /// A custom statistic (`stats::custom::*`).
    pub(in crate::game::sim) fn award_custom(&mut self, id: i32, which: u32, n: i32) {
        self.award_stat(id, Stat::custom(which), n);
    }

    /// The item in a player's slot was used (`Stats.ITEM_USED`); call it before the item
    /// is used up.
    pub(in crate::game::sim) fn used_stat(&mut self, id: i32, slot: usize) {
        if let Some(item) = self.players.get(&id).map(|p| &p.inv.slots[slot]).filter(|s| !s.is_empty()).map(|s| s.id) {
            self.award_stat(id, Stat::item(stats::USED, item), 1);
        }
    }

    /// An item statistic (`stats::USED`, `CRAFTED`, `BROKEN`, `PICKED_UP`, `DROPPED`).
    pub(in crate::game::sim) fn award_item_stat(&mut self, id: i32, ty: u8, item: u16, n: i32) {
        self.award_stat(id, Stat::item(ty, item), n);
    }

    /// `ServerPlayer.resetStat`: the counter goes to zero and its scores with it.
    pub(in crate::game::sim) fn reset_stat(&mut self, id: i32, stat: Stat) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.stats.set(stat, 0);
        if self.has_stat_objectives() {
            self.stat_scores(id, stat, None);
        }
    }

    /// A player's counter (0 for players who are not online).
    pub(in crate::game::sim) fn stat_value(&self, id: i32, stat: Stat) -> i32 {
        self.players.get(&id).map_or(0, |p| p.stats.get(stat))
    }

    /// A player joined: read their file. Everything in it is sent on their first request
    /// (`PlayerList.placeNewPlayer`: `markAllDirty`).
    pub(super) fn stats_join(&mut self, id: i32) {
        let dir = self.world.dir.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        let mut s = Stats::load(&dir, &p.snap.uuid);
        s.mark_all_dirty();
        *p.stats = s;
    }

    /// A player is leaving (`PlayerList.remove`): count it and save their file. (A live update that
    /// carries them over is not counted.)
    pub(super) fn stats_leave(&mut self, id: i32) {
        if !self.parking {
            self.award_custom(id, custom::LEAVE_GAME, 1);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        p.stats.unsaved = false;
        self.aways.tops.left(p.snap.uuid, &p.stats);
        stats::write_file(&stats::path(&self.world.dir, &p.snap.uuid), (*p.stats).clone());
    }

    /// Save the counters of every player whose file is out of date.
    pub(super) fn stats_save_all(&mut self) {
        let dir = self.world.dir.clone();
        for p in self.players.all_mut() {
            if std::mem::take(&mut p.stats.unsaved) {
                stats::write_file(&stats::path(&dir, &p.snap.uuid), (*p.stats).clone());
            }
        }
    }

    /// The Java client opened its statistics screen (`REQUEST_STATS`): what changed since
    /// its last request (`ServerStatsCounter.sendStats`).
    pub(super) fn stats_request(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        // The wire names a mined block by its place in vanilla's block registry.
        let wire = |s: Stat| if s.ty == stats::MINED { registry().network_id(s.id as u16) } else { s.id };
        let list: Vec<(u8, u32, i32)> = p.stats.take_dirty().into_iter().map(|(s, v)| (s.ty, wire(s), v)).collect();
        p.send(Event::Stats(list));
    }

    /// Once a tick for each player (`ServerPlayer.doTick`): the time counters, then what
    /// code without the game at hand queued.
    pub(super) fn player_stats_tick(&mut self, id: i32) {
        let follow = self.has_stat_objectives();
        let Some(p) = self.players.get_mut(&id) else { return };
        let (alive, sneaking, asleep) = (p.alive(), p.env.sneaking, p.sleep.bed.is_some());
        let later = std::mem::take(&mut p.stats_later);
        if !follow {
            // The common case: no score follows a stat, so the counters are all there is.
            let s = &mut p.stats;
            s.add(Stat::custom(custom::PLAY_TIME), 1);
            s.add(Stat::custom(custom::TOTAL_WORLD_TIME), 1);
            if alive {
                s.add(Stat::custom(custom::TIME_SINCE_DEATH), 1);
            }
            if sneaking {
                s.add(Stat::custom(custom::CROUCH_TIME), 1);
            }
            if !asleep {
                s.add(Stat::custom(custom::TIME_SINCE_REST), 1);
            }
            for (stat, n) in later {
                s.add(stat, n);
            }
            return;
        }
        self.award_custom(id, custom::PLAY_TIME, 1);
        self.award_custom(id, custom::TOTAL_WORLD_TIME, 1);
        if alive {
            self.award_custom(id, custom::TIME_SINCE_DEATH, 1);
        }
        if sneaking {
            self.award_custom(id, custom::CROUCH_TIME, 1);
        }
        if !asleep {
            self.award_custom(id, custom::TIME_SINCE_REST, 1);
        }
        for (stat, n) in later {
            self.award_stat(id, stat, n);
        }
    }

    /// `ServerPlayer.jumpFromGround`: a jump is counted and makes hungry.
    pub(super) fn jumped(&mut self, id: i32, sprinting: bool) {
        self.award_custom(id, custom::JUMP, 1);
        self.exhaust(id, if sprinting { 0.2 } else { 0.05 });
        self.plugin_jump(id);
    }

    /// A player moved on foot from `old` to `pos` (`ServerGamePacketListenerImpl.
    /// handleMovePlayer`): a jump, and the distance by the way of moving
    /// (`checkMovementStatistics`).
    pub(super) fn movement_stats(&mut self, id: i32, old: Pos, pos: Pos, jumps: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let (sprinting, sneaking, gliding) = (p.sprinting, p.env.sneaking, p.fall_flying);
        let (swimming, eyes_under, in_water) = (p.stance.swimming, p.env.under, p.env.in_water);
        let (dx, dy, dz) = (pos.x - old.x, pos.y - old.y, pos.z - old.z);
        if jumps {
            self.jumped(id, sprinting);
        }
        // `didNotMove`: steps under a hundredth of a block do not count.
        if dx * dx + dy * dy + dz * dz < 1.0e-8 {
            return;
        }
        let cm = |d: f64| (d as f32 * 100.0).round() as i32;
        let all = cm((dx * dx + dy * dy + dz * dz).sqrt());
        let flat = cm((dx * dx + dz * dz).sqrt());
        let feet = self.world.get_block(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        let (which, n) = if swimming {
            (custom::SWIM_ONE_CM, all)
        } else if eyes_under {
            (custom::WALK_UNDER_WATER_ONE_CM, all)
        } else if in_water {
            (custom::WALK_ON_WATER_ONE_CM, flat)
        } else if tags().block("climbable").is_some_and(|t| t.contains(registry().block_index(feet))) {
            (custom::CLIMB_ONE_CM, if dy > 0.0 { (dy * 100.0).round() as i32 } else { 0 })
        } else if pos.on_ground {
            (
                if sprinting {
                    custom::SPRINT_ONE_CM
                } else if sneaking {
                    custom::CROUCH_ONE_CM
                } else {
                    custom::WALK_ONE_CM
                },
                flat,
            )
        } else if gliding {
            (custom::AVIATE_ONE_CM, all)
        } else {
            (custom::FLY_ONE_CM, if flat > 25 { flat } else { 0 })
        };
        if n > 0 {
            self.award_custom(id, which, n);
            // What moving costs of the food: by the block swum, and ten times that sprinting.
            let cost = match which {
                custom::SWIM_ONE_CM | custom::WALK_UNDER_WATER_ONE_CM | custom::WALK_ON_WATER_ONE_CM => 0.01,
                custom::SPRINT_ONE_CM => 0.1,
                _ => 0.0,
            };
            self.exhaust(id, cost * n as f32 * 0.01);
        }
    }

    fn exhaust(&mut self, id: i32, by: f32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.add_exhaustion(by);
        }
    }

    /// A player's damage was worked out (`Player.actuallyHurt`,
    /// `getDamageAfterMagicAbsorb`): what Resistance took off, what absorption hearts
    /// took, and what reached their health, in tenths of a point.
    pub(super) fn damage_stats(&mut self, id: i32, resisted: f32, absorbed: f32, taken: f32) {
        let tenths = |v: f32| (v * 10.0).round() as i32;
        if resisted > 0.0 && resisted < 3.4028235e37 {
            self.award_custom(id, custom::DAMAGE_RESISTED, tenths(resisted));
        }
        if absorbed > 0.0 && absorbed < 3.4028235e37 {
            self.award_custom(id, custom::DAMAGE_ABSORBED, tenths(absorbed));
        }
        if taken != 0.0 && taken < 3.4028235e37 {
            self.award_custom(id, custom::DAMAGE_TAKEN, tenths(taken));
        }
    }

    /// A player hit something living (`Player.damageStatsAndHearts`): the health it cost, in tenths
    /// of a point (a blow that cost none counts as one of nothing), and for a good hit the dark
    /// hearts that fly off.
    pub(in crate::game::sim) fn dealt_stats(&mut self, id: i32, target: i32, dealt: f32) {
        self.award_custom(id, custom::DAMAGE_DEALT, (dealt * 10.0).round() as i32);
        // (Bedrock has no such hearts.)
        if dealt > 2.0 && !crate::looks::is(crate::looks::Style::Bedrock) {
            let at = match (self.players.get(&target), self.mobs.list.get(&target)) {
                (Some(p), _) => [p.snap.pos.x, p.snap.pos.y + p.height() * 0.5, p.snap.pos.z],
                (_, Some(m)) => [m.pos[0], m.pos[1] + m.height() * 0.5, m.pos[2]],
                _ => return,
            };
            self.send_particles("minecraft:damage_indicator", at, (dealt * 0.5) as i32, [0.1, 0.0, 0.1], 0.2);
        }
    }

    /// A player threw a stack out of their hand or inventory (`ServerPlayer.drop`).
    pub(super) fn drop_stats(&mut self, id: i32, stack: &ItemStack) {
        self.award_item_stat(id, stats::DROPPED, stack.id, stack.count as i32);
        self.award_custom(id, custom::DROP, 1);
    }

    /// A survival player broke a block (`ItemStack.mineBlock`, `Block.playerDestroy`): the
    /// tool in hand counts as used, the block as mined when the tool could harvest it.
    pub(super) fn mined_stats(&mut self, id: i32, block: u16, harvested: bool, tool: Option<u16>) {
        if let Some(tool) = tool {
            self.award_item_stat(id, stats::USED, tool, 1);
        }
        if harvested {
            self.award_stat(id, Stat::mined(block), 1);
        }
    }

    /// A player opened a block's screen: the custom stat vanilla's block awards with it
    /// (`ChestBlock.getOpenChestStat`, `AbstractFurnaceBlock.openContainer` and the rest).
    /// Enchanting tables and crafters have none.
    pub(super) fn open_stats(&mut self, id: i32, kind: MenuKind, state: u16) {
        let which = match kind {
            MenuKind::Crafting => custom::INTERACT_WITH_CRAFTING_TABLE,
            MenuKind::Chest(_) if registry().block_of(state).name == "trapped_chest" => custom::TRIGGER_TRAPPED_CHEST,
            MenuKind::Chest(_) if registry().is_custom(state) => return,
            MenuKind::Chest(_) => custom::OPEN_CHEST,
            MenuKind::Barrel => custom::OPEN_BARREL,
            MenuKind::EnderChest => custom::OPEN_ENDERCHEST,
            MenuKind::ShulkerBox => custom::OPEN_SHULKER_BOX,
            MenuKind::Dispenser => custom::INSPECT_DISPENSER,
            MenuKind::Dropper => custom::INSPECT_DROPPER,
            MenuKind::Hopper => custom::INSPECT_HOPPER,
            MenuKind::Furnace => custom::INTERACT_WITH_FURNACE,
            MenuKind::BlastFurnace => custom::INTERACT_WITH_BLAST_FURNACE,
            MenuKind::Smoker => custom::INTERACT_WITH_SMOKER,
            MenuKind::BrewingStand => custom::INTERACT_WITH_BREWINGSTAND,
            MenuKind::Stonecutter => custom::INTERACT_WITH_STONECUTTER,
            MenuKind::Smithing => custom::INTERACT_WITH_SMITHING_TABLE,
            MenuKind::Grindstone => custom::INTERACT_WITH_GRINDSTONE,
            MenuKind::Anvil => custom::INTERACT_WITH_ANVIL,
            MenuKind::Loom => custom::INTERACT_WITH_LOOM,
            MenuKind::Cartography => custom::INTERACT_WITH_CARTOGRAPHY_TABLE,
            MenuKind::Beacon => custom::INTERACT_WITH_BEACON,
            MenuKind::Inventory | MenuKind::Enchanting | MenuKind::Crafter | MenuKind::Playlist | MenuKind::Merchant | MenuKind::Mount { .. } => return,
        };
        self.award_custom(id, which, 1);
    }

    /// A player died (`ServerPlayer.die`): the killer's type, the death, and the two
    /// timers that start again. `killer` is the entity type that gets the kill credit.
    pub(super) fn death_stats(&mut self, id: i32, killer: Option<i32>) {
        if let Some(ty) = killer {
            self.award_stat(id, Stat::entity(stats::KILLED_BY, ty), 1);
        }
        self.award_custom(id, custom::DEATHS, 1);
        self.reset_stat(id, Stat::custom(custom::TIME_SINCE_DEATH));
        self.reset_stat(id, Stat::custom(custom::TIME_SINCE_REST));
    }

    /// The death of a player or a mob is put down to a player (`ServerPlayer.awardKillScore`), who may
    /// only have hurt it before it fell, or whose wolf it was.
    pub(in crate::game::sim) fn kill_stats(&mut self, id: i32, of_player: bool) {
        if self.players.contains_key(&id) {
            self.award_custom(id, if of_player { custom::PLAYER_KILLS } else { custom::MOB_KILLS }, 1);
        }
    }

    /// The last blow to a mob was a player's own, or their shot's or blast's (`Player.killedEntity`):
    /// counted by its type. (Vanilla does not ask this when a player dies: nobody ever killed
    /// any of `minecraft:player`.)
    pub(in crate::game::sim) fn killed_stat(&mut self, id: i32, victim_type: i32) {
        if self.players.contains_key(&id) {
            self.award_stat(id, Stat::entity(stats::KILLED, victim_type), 1);
        }
    }
}

/// The distance statistic of a ride on `vehicle` (`ServerPlayer.checkRidingStatistics`).
pub(in crate::game::sim) fn riding_stat(vehicle: &crate::game::mob::Mob) -> Option<Stat> {
    use crate::game::mob::types_gen::{base, id};
    let t = vehicle.t;
    let which = if t.is_a(base::ABSTRACTMINECART) {
        custom::MINECART_ONE_CM
    } else if t.is_a(base::ABSTRACTBOAT) {
        custom::BOAT_ONE_CM
    } else if vehicle.ty == id::PIG {
        custom::PIG_ONE_CM
    } else if t.is_a(base::ABSTRACTHORSE) {
        custom::HORSE_ONE_CM
    } else if vehicle.ty == id::STRIDER {
        custom::STRIDER_ONE_CM
    } else if vehicle.ty == id::HAPPY_GHAST {
        custom::HAPPY_GHAST_ONE_CM
    } else if t.is_a(base::ABSTRACTNAUTILUS) {
        custom::NAUTILUS_ONE_CM
    } else {
        return None;
    };
    Some(Stat::custom(which))
}

#[cfg(test)]
mod tests {
    use super::super::environment_tests::join;
    use super::super::redstone_tests::sim;
    use super::*;

    fn value(s: &Sim, id: i32, which: u32) -> i32 {
        s.stat_value(id, Stat::custom(which))
    }

    #[test]
    fn time_counters_run_and_death_resets_two_of_them() {
        let mut s = sim("stats-time");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        for _ in 0..40 {
            s.player_stats_tick(id);
        }
        assert_eq!((value(&s, id, custom::PLAY_TIME), value(&s, id, custom::TOTAL_WORLD_TIME)), (40, 40));
        assert_eq!((value(&s, id, custom::TIME_SINCE_DEATH), value(&s, id, custom::TIME_SINCE_REST)), (40, 40));
        assert_eq!(value(&s, id, custom::CROUCH_TIME), 0);
        s.players.get_mut(&id).unwrap().env.sneaking = true;
        s.player_stats_tick(id);
        assert_eq!(value(&s, id, custom::CROUCH_TIME), 1);
        s.death_stats(id, Some(crate::data::items::entity_type("zombie")));
        assert_eq!((value(&s, id, custom::DEATHS), value(&s, id, custom::TIME_SINCE_DEATH), value(&s, id, custom::TIME_SINCE_REST)), (1, 0, 0));
        assert_eq!(s.stat_value(id, Stat::from_criterion("killed_by:zombie").unwrap()), 1);
        assert_eq!(value(&s, id, custom::PLAY_TIME), 41, "play time keeps counting");
    }

    #[test]
    fn movement_is_counted_by_the_way_of_moving() {
        let mut s = sim("stats-move");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let at = |x: f64, y: f64, ground: bool| Pos { x, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: ground };
        s.movement_stats(id, at(0.5, -60.0, true), at(1.5, -60.0, true), false);
        assert_eq!(value(&s, id, custom::WALK_ONE_CM), 100);
        s.players.get_mut(&id).unwrap().sprinting = true;
        s.movement_stats(id, at(1.5, -60.0, true), at(2.0, -60.0, true), false);
        assert_eq!(value(&s, id, custom::SPRINT_ONE_CM), 50);
        s.players.get_mut(&id).unwrap().sprinting = false;
        s.players.get_mut(&id).unwrap().env.sneaking = true;
        s.movement_stats(id, at(2.0, -60.0, true), at(2.25, -60.0, true), false);
        assert_eq!(value(&s, id, custom::CROUCH_ONE_CM), 25);
        s.players.get_mut(&id).unwrap().env.sneaking = false;
        // Leaving the ground upwards is a jump; small hops in the air are not flying.
        s.movement_stats(id, at(2.25, -60.0, true), at(2.35, -59.6, false), true);
        assert_eq!((value(&s, id, custom::JUMP), value(&s, id, custom::FLY_ONE_CM)), (1, 0));
        s.movement_stats(id, at(2.35, -59.6, false), at(3.35, -59.6, false), false);
        assert_eq!(value(&s, id, custom::FLY_ONE_CM), 100);
        s.players.get_mut(&id).unwrap().fall_flying = true;
        s.movement_stats(id, at(3.35, -50.0, false), at(3.35, -53.0, false), false);
        assert_eq!(value(&s, id, custom::AVIATE_ONE_CM), 300);
        assert_eq!(value(&s, id, custom::WALK_ONE_CM), 100, "nothing else was counted as walking");
    }

    #[test]
    fn scores_follow_their_statistic() {
        let mut s = sim("stats-scores");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let name = s.score_name(id);
        s.console_command("scoreboard objectives add jumps minecraft.custom:minecraft.jump", false);
        s.console_command("scoreboard objectives add hops custom:jump", false);
        s.console_command("scoreboard objectives add rest custom:time_since_rest", false);
        assert!(s.has_stat_objectives());
        s.award_custom(id, custom::JUMP, 3);
        assert_eq!((s.score_of(&name, "jumps"), s.score_of(&name, "hops")), (Some(3), Some(3)), "both spellings of the criterion");
        s.player_stats_tick(id);
        assert_eq!(s.score_of(&name, "rest"), Some(1));
        s.death_stats(id, None);
        assert_eq!(s.score_of(&name, "rest"), Some(0), "a reset stat has a score of 0");
        assert_eq!(s.score_of(&name, "jumps"), Some(3));
        // The first goes, and the others have other places in the list.
        s.console_command("scoreboard objectives remove jumps", false);
        s.console_command("scoreboard objectives add deaths deathCount", false);
        s.award_custom(id, custom::JUMP, 1);
        s.death_scores(id);
        assert_eq!((s.score_of(&name, "hops"), s.score_of(&name, "rest"), s.score_of(&name, "deaths")), (Some(4), Some(0), Some(1)));
        s.console_command("scoreboard objectives remove hops", false);
        s.console_command("scoreboard objectives remove rest", false);
        assert!(!s.has_stat_objectives());
        s.death_scores(id);
        assert_eq!(s.score_of(&name, "deaths"), Some(2));
    }

    /// Which uses of an item on a block count as uses of it (`Stats.ITEM_USED`), once each.
    #[test]
    fn items_used_on_blocks_are_counted() {
        use super::super::interact_tests::{give, survival};
        use super::super::redstone_tests::st;
        let mut s = sim("stats-used-on");
        s.run_tick();
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        survival(&mut s, id);
        for (block, props, item, face, n) in [
            ("composter", &[][..], "wheat_seeds", 1, 1),
            ("decorated_pot", &[], "stick", 1, 1),
            ("chiseled_bookshelf", &[("facing", "north")], "book", 2, 1),
            ("oak_sign", &[], "honeycomb", 1, 1),
            ("oak_log", &[], "iron_axe", 1, 1),
            ("pumpkin", &[], "shears", 1, 1),
            ("beehive", &[("honey_level", "5")], "shears", 1, 1),
            ("tnt", &[], "flint_and_steel", 1, 1),
            ("campfire", &[("lit", "false")], "flint_and_steel", 1, 1),
            ("campfire", &[("lit", "true")], "iron_shovel", 1, 0),
        ] {
            let used = Stat::parse("used", item).unwrap();
            s.set_block(0, -60, 2, 0, false);
            s.set_block(0, -60, 2, st(block, props), false);
            give(&mut s, id, item, 1);
            let before = (s.bs([0, -60, 2]), s.players[&id].stats.get(used));
            s.use_item_on(id, 0, 0, -60, 2, face, [0.5, 0.9, 0.0], false);
            let held = s.players[&id].inv.held();
            assert!(s.bs([0, -60, 2]) != before.0 || held.count == 0 || held.damage() > 0, "{item} on {block} does something");
            assert_eq!(s.players[&id].stats.get(used) - before.1, n, "{item} on {block}");
        }
    }

    #[test]
    fn a_request_sends_what_changed_and_the_file_is_read_back() {
        let mut s = sim("stats-request");
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        while rx.try_recv().is_ok() {}
        s.award_custom(id, custom::JUMP, 2);
        s.award_item_stat(id, stats::USED, crate::data::items::item_id("trial_key").unwrap(), 1);
        s.award_stat(id, Stat::parse("mined", "stone").unwrap(), 4);
        s.stats_request(id);
        let sent = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
            let mut out = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::Stats(list) = &*e {
                    out.push(list.clone());
                }
            }
            out
        };
        let key = crate::data::items::item_id("trial_key").unwrap() as u32;
        // Stone is block 1 in vanilla's registry, whatever its place in Flint's own table.
        assert_eq!(sent(&mut rx), vec![vec![(stats::MINED, 1, 4), (stats::USED, key, 1), (stats::CUSTOM, custom::JUMP, 2)]]);
        s.stats_request(id);
        assert_eq!(sent(&mut rx), vec![vec![]], "nothing changed since");
        // Saved, then read by the same player joining again: everything is sent once more.
        s.stats_save_all();
        let uuid = s.players[&id].snap.uuid;
        let file = std::fs::read_to_string(stats::path(&s.world.dir, &uuid)).unwrap();
        assert!(file.contains("\"minecraft:jump\": 2") && file.contains("\"minecraft:trial_key\": 1"), "{file}");
        s.players.get_mut(&id).unwrap().stats = Default::default();
        s.stats_join(id);
        s.stats_request(id);
        assert_eq!(sent(&mut rx), vec![vec![(stats::MINED, 1, 4), (stats::USED, key, 1), (stats::CUSTOM, custom::JUMP, 2)]]);
    }
}
