//! What some `server.properties` keys do outside commands: spawn protection
//! (`spawn-protection`, vanilla `DedicatedServer.isUnderSpawnProtection`) and the idle kick
//! (`player-idle-timeout`, vanilla `ServerGamePacketListenerImpl.tick`).

use super::*;
use crate::game::ToGame;
use std::time::Instant;

impl Sim {
    /// Vanilla `isUnderSpawnProtection`: a block within `spawn-protection` blocks (square,
    /// any height) of the world spawn, for a player who is not an op, while ops.json lists
    /// anyone.
    pub(in crate::game::sim) fn under_spawn_protection(&self, id: i32, pos: [i32; 3]) -> bool {
        let radius = self.cmd.admin.settings.spawn_protection;
        if radius <= 0 || self.world.dim() != Dim::Overworld || self.cmd.admin.ops.is_empty() {
            return false;
        }
        let Some(p) = self.players.get(&id) else { return false };
        if self.cmd.admin.is_op(p.snap.uuid, &p.snap.name) {
            return false;
        }
        let (sx, _, sz) = self.worlds.overworld.spawn();
        let (sx, sz) = (sx.floor() as i32, sz.floor() as i32);
        (pos[0] - sx).abs().max((pos[2] - sz).abs()) <= radius
    }

    /// Vanilla `ServerLevel.mayInteract` for a player: not under spawn protection and inside
    /// the world border.
    pub(in crate::game::sim) fn may_interact(&self, id: i32, pos: [i32; 3]) -> bool {
        !self.under_spawn_protection(id, pos) && self.border_contains(self.world.dim(), pos)
    }

    /// Vanilla `sendSpawnProtectionMessage`: "x, y, z is under spawn protection" above the hotbar.
    pub(in crate::game::sim) fn spawn_protection_message(&self, id: i32, pos: [i32; 3]) {
        if let Some(p) = self.players.get(&id) {
            let at = Text::plain(format!("{}, {}, {}", pos[0], pos[1], pos[2]));
            let text = Text::tr("build.spawn_protection", vec![at]).color("red");
            p.send(Event::Message { text: Arc::new(text), overlay: true });
        }
    }

    /// Vanilla `sendBuildLimitMessage`: the build height limit above the hotbar.
    pub(in crate::game::sim) fn build_limit_message(&self, id: i32, too_high: bool) {
        if let Some(p) = self.players.get(&id) {
            let d = self.world.dim();
            let (key, limit) = if too_high { ("build.tooHigh", d.max_y() - 1) } else { ("build.tooLow", d.min_y()) };
            let text = Text::tr(key, vec![Text::plain(limit.to_string())]).color("red");
            p.send(Event::Message { text: Arc::new(text), overlay: true });
        }
    }

    /// Resend a block the client may have changed on its own (vanilla `ClientboundBlockUpdatePacket`
    /// after a refused action).
    pub(in crate::game::sim) fn resend_block(&self, id: i32, pos: [i32; 3]) {
        if let Some(p) = self.players.get(&id) {
            let state = self.world.get_block(pos[0], pos[1], pos[2]);
            p.send(Event::BlockChanged { x: pos[0], y: pos[1], z: pos[2], state, layer: true });
            // A sign's text goes with its block: to Bedrock a block update alone is a blank sign.
            if let Some(ev) = self.block_resent_event(pos, state) {
                p.send(ev);
            }
        }
    }

    /// Vanilla packet-handler bookkeeping that comes before the game acts on a packet: the
    /// idle timer (`resetLastActionTime`) and the floating check (`clientIsFloating`).
    pub(in crate::game::sim) fn on_packet(&mut self, msg: &ToGame) {
        if let ToGame::Leave { id } = msg {
            self.cmd.conns.remove(id);
            return;
        }
        if let ToGame::Move { id, pos, .. } = msg {
            self.check_floating(*id, *pos);
        }
        if let Some(id) = self.counts_as_action(msg) {
            self.cmd.conns.entry(id).or_default().last_action = Instant::now();
        }
    }

    /// The packets vanilla counts as doing something: player input, actions (digging,
    /// dropping, swapping hands), using items, the hotbar slot, commands, attacks and entity
    /// use, player commands, respawning, container clicks and buttons, recipe placement, and
    /// moving more than ~0.003 blocks.
    fn counts_as_action(&self, msg: &ToGame) -> Option<i32> {
        Some(match msg {
            ToGame::Move { id, pos, .. } => {
                let o = self.players.get(id)?.snap.pos;
                if (pos.x - o.x).powi(2) + (pos.y - o.y).powi(2) + (pos.z - o.z).powi(2) <= 1.0e-5 {
                    return None;
                }
                *id
            }
            ToGame::Sneak { id, .. }
            | ToGame::Dig { id, .. }
            | ToGame::UseItemOn { id, .. }
            | ToGame::UseItem { id, .. }
            | ToGame::ReleaseUse { id }
            | ToGame::SelectSlot { id, .. }
            | ToGame::SwapHands { id }
            | ToGame::DropHeld { id, .. }
            | ToGame::Command { id, .. }
            | ToGame::Attack { id, .. }
            | ToGame::Stab { id }
            | ToGame::InteractEntity { id, .. }
            | ToGame::Sprint { id, .. }
            | ToGame::Glide { id, .. }
            | ToGame::LeaveBed { id }
            | ToGame::Dismount { id }
            | ToGame::Respawn { id }
            | ToGame::Click { id, .. }
            | ToGame::StackRequest { id, .. }
            | ToGame::Button { id, .. }
            | ToGame::PlaceRecipe { id, .. } => *id,
            _ => return None,
        })
    }

    /// Vanilla `handleMovePlayer`'s `clientIsFloating`: not going down, not standing on
    /// anything, no air-free block around, and nothing that lets the player stay up
    /// (allow-flight, creative or spectator flight, levitation, elytra, a riptide spin).
    fn check_floating(&mut self, id: i32, to: crate::game::Pos) {
        let allow = self.cmd.admin.settings.allow_flight;
        let Some(p) = self.players.get(&id) else { return };
        let from = p.snap.pos;
        let floating = !allow
            && to.y - from.y >= -0.03125
            && !to.on_ground
            && p.gamemode != 1
            && p.gamemode != 3
            && p.effect(crate::game::effect::LEVITATION).is_none()
            && !p.fall_flying
            && !self.eng.spins.contains_key(&id)
            && self.no_blocks_around(to, if p.env.sneaking { 1.5 } else { 1.8 });
        self.cmd.conns.entry(id).or_default().floating = floating;
    }

    /// Vanilla `noBlocksAround`: every block in the player's box grown by 1/16 and stretched
    /// 0.55 down is air.
    fn no_blocks_around(&self, at: crate::game::Pos, height: f64) -> bool {
        let r = 0.3 + 0.0625;
        let (lo, hi) = ([at.x - r, at.y - 0.0625 - 0.55, at.z - r], [at.x + r, at.y + height + 0.0625, at.z + r]);
        for x in lo[0].floor() as i32..=hi[0].floor() as i32 {
            for y in lo[1].floor() as i32..=hi[1].floor() as i32 {
                for z in lo[2].floor() as i32..=hi[2].floor() as i32 {
                    if !registry().info(self.world.get_block(x, y, z)).has(flag::AIR) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Vanilla's chat and command throttles (`TickThrottler(20, 20 * threshold seconds)`):
    /// each message adds 20, each tick takes 1 away; reaching the limit kicks anyone but ops.
    pub(in crate::game::sim) fn count_spam(&mut self, id: i32, command: bool) {
        let settings = &self.cmd.admin.settings;
        let limit = 20 * if command { settings.command_spam_threshold_seconds } else { settings.chat_spam_threshold_seconds };
        let c = self.cmd.conns.entry(id).or_default();
        let count = if command { &mut c.commands } else { &mut c.chat };
        *count += 20;
        if limit <= 0 || *count < limit as u32 {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        if !self.cmd.admin.is_op(p.snap.uuid, &p.snap.name) {
            self.kick(id, Text::key("disconnect.spam"));
        }
    }

    /// Vanilla's per-connection tick: the spam counters run down, players floating too long
    /// without leave to fly are kicked, and so are players idle for longer than
    /// `player-idle-timeout` minutes (but not while they watch the credits).
    pub(in crate::game::sim) fn tick_connections(&mut self) {
        self.update_stat_scores();
        let minutes = self.cmd.admin.settings.player_idle_timeout;
        let idle_limit = (minutes > 0).then(|| std::time::Duration::from_secs(minutes as u64 * 60));
        let now = Instant::now();
        // (id, may float: not asleep, riding or dead; the most ticks gravity allows; watching the credits)
        let players: Vec<(i32, bool, u32, bool)> = self
            .players
            .all()
            .map(|p| {
                let g = p.attr(crate::game::mob::types_gen::attr::GRAVITY);
                let max = if g < 1.0e-5 { u32::MAX } else { (80.0 * (0.08 / g).max(1.0)).ceil() as u32 };
                (p.snap.id, p.sleep.bed.is_none() && !p.dead && self.vehicle_of(p.snap.id).is_none(), max, p.portal.won_game)
            })
            .collect();
        let mut kicks: Vec<(i32, &'static str)> = Vec::new();
        for (id, may_float, max, credits) in players {
            let c = self.cmd.conns.entry(id).or_default();
            c.chat = c.chat.saturating_sub(1);
            c.commands = c.commands.saturating_sub(1);
            if c.kicked {
                continue;
            }
            // `tickPlayer`: floating for longer than gravity allows.
            if c.floating && may_float {
                c.above_ground += 1;
                if c.above_ground > max {
                    c.kicked = true;
                    kicks.push((id, "multiplayer.disconnect.flying"));
                    continue;
                }
            } else {
                c.floating = false;
                c.above_ground = 0;
            }
            if idle_limit.is_some_and(|limit| now.duration_since(c.last_action) > limit) && !credits {
                c.kicked = true;
                kicks.push((id, "multiplayer.disconnect.idling"));
            }
        }
        for (id, key) in kicks {
            if let Some(p) = self.players.all().find(|p| p.snap.id == id) {
                if key == "multiplayer.disconnect.flying" {
                    log::warn!("{} was kicked for floating too long!", p.snap.name);
                }
                let reason = Text::key(key);
                log::info!("Kicked {}: {}", p.snap.name, reason.to_plain());
                p.send(Event::Kick(Arc::new(reason)));
            }
        }
    }
}

/// What vanilla keeps per connection (`ServerGamePacketListenerImpl`) that Flint keeps here.
pub(in crate::game::sim) struct ConnState {
    /// The last action (vanilla `lastActionTime`, which starts at the join).
    pub last_action: Instant,
    /// Chat and command throttles.
    pub chat: u32,
    pub commands: u32,
    /// The last move left the player floating, and for how many ticks they have been.
    pub floating: bool,
    pub above_ground: u32,
    /// Kicked already: the connection is closing.
    pub kicked: bool,
    /// What the scoreboard criteria health, food, air, armor, xp and level last saw
    /// (vanilla `lastHealthScore` and its kin), and whether the player was dead then.
    pub scores: [i32; 6],
    pub gone: bool,
}

impl Default for ConnState {
    fn default() -> Self {
        ConnState { last_action: Instant::now(), chat: 0, commands: 0, floating: false, above_ground: 0, kicked: false, scores: [i32::MIN; 6], gone: false }
    }
}

/// The block next to `p` on side `face` (0 down, 1 up, 2 north, 3 south, 4 west, 5 east).
pub(in crate::game::sim) fn face_step(p: [i32; 3], face: u8) -> [i32; 3] {
    let [x, y, z] = p;
    match face {
        0 => [x, y - 1, z],
        1 => [x, y + 1, z],
        2 => [x, y, z - 1],
        3 => [x, y, z + 1],
        4 => [x - 1, y, z],
        _ => [x + 1, y, z],
    }
}

#[cfg(test)]
mod tests {
    use super::super::admin::OpEntry;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::{sim, st};
    use crate::game::{Dig, Event, ToGame};

    fn overlay(rx: &mut tokio::sync::mpsc::UnboundedReceiver<std::sync::Arc<Event>>) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::Message { text, overlay: true } = &*e {
                out.push(format!("{:?}", text.0));
            }
        }
        out
    }

    #[test]
    fn spawn_protection_follows_vanilla_rules() {
        let mut t = sim("props-spawn");
        let (sx, _, sz) = t.worlds.overworld.spawn();
        let (sx, sz) = (sx.floor() as i32, sz.floor() as i32);
        let (id, _rx) = join(&mut t, [sx as f64 + 0.5, -60.0, sz as f64 + 0.5]);
        // No ops: nobody is protected against.
        assert!(!t.under_spawn_protection(id, [sx, -61, sz]));
        t.cmd.admin.ops.push(OpEntry { uuid: uuid::Uuid::from_u128(1), name: "Admin".into(), level: 4, bypasses_limit: false });
        assert!(t.under_spawn_protection(id, [sx + 16, 300, sz - 16]));
        assert!(!t.under_spawn_protection(id, [sx + 17, -61, sz]));
        assert!(!t.may_interact(id, [sx - 3, -61, sz]));
        t.cmd.admin.settings.spawn_protection = 0;
        assert!(!t.under_spawn_protection(id, [sx, -61, sz]));
        t.cmd.admin.settings.spawn_protection = 16;
        // Operators build anywhere.
        let (uuid, name) = { let p = &t.players[&id]; (p.snap.uuid, p.snap.name.to_string()) };
        t.cmd.admin.ops.push(OpEntry { uuid, name, level: 1, bypasses_limit: false });
        assert!(!t.under_spawn_protection(id, [sx, -61, sz]));
    }

    #[test]
    fn protected_blocks_cannot_be_broken_or_used() {
        let mut t = sim("props-dig");
        let (sx, _, sz) = t.worlds.overworld.spawn();
        let (sx, sz) = (sx.floor() as i32, sz.floor() as i32);
        let (id, mut rx) = join(&mut t, [sx as f64 + 0.5, -60.0, sz as f64 + 0.5]);
        t.cmd.admin.ops.push(OpEntry { uuid: uuid::Uuid::from_u128(1), name: "Admin".into(), level: 4, bypasses_limit: false });
        t.players.get_mut(&id).unwrap().gamemode = 1;
        let p = [sx + 1, -60, sz];
        let stone = st("stone", &[]);
        t.set_block_flags(p, stone, 2);
        t.dig(id, Dig::Start, p[0], p[1], p[2]);
        assert_eq!(t.world.get_block(p[0], p[1], p[2]), stone, "creative digging near spawn is refused");
        let msgs = overlay(&mut rx);
        assert!(msgs.iter().any(|m| m.contains("build.spawn_protection") && m.contains(&format!("{}, -60, {}", p[0], p[2]))), "{msgs:?}");
        // Placing on top is refused too.
        t.players.get_mut(&id).unwrap().inv.slots[36] = crate::game::item::ItemStack::new(crate::data::items::item_id("stone").unwrap(), 1);
        t.use_item_on(id, 0, p[0], p[1], p[2], 1, [0.5, 1.0, 0.5], false);
        assert_eq!(t.world.get_block(p[0], p[1] + 1, p[2]), st("air", &[]));
        // Without ops the same dig works.
        t.cmd.admin.ops.clear();
        t.dig(id, Dig::Start, p[0], p[1], p[2]);
        assert_eq!(t.world.get_block(p[0], p[1], p[2]), st("air", &[]));
    }

    #[test]
    fn idle_players_are_kicked() {
        let mut t = sim("props-idle");
        let (id, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
        t.cmd.admin.settings.player_idle_timeout = 1;
        let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(50);
        t.cmd.conns.entry(id).or_default().last_action = long_ago;
        t.tick_connections();
        assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, Event::Kick(_))), "50 s is not idle yet");
        // Turning the head is not an action; selecting a hotbar slot is.
        let pos = t.players[&id].snap.pos;
        t.on_packet(&ToGame::Move { id, pos: crate::game::Pos { yaw: 90.0, ..pos }, placed: 0 });
        assert_eq!(t.cmd.conns[&id].last_action, long_ago);
        t.on_packet(&ToGame::SelectSlot { id, slot: 2 });
        assert!(t.cmd.conns[&id].last_action > long_ago);
        t.cmd.conns.get_mut(&id).unwrap().last_action = std::time::Instant::now() - std::time::Duration::from_secs(61);
        t.tick_connections();
        let kicks: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| match &*e { Event::Kick(r) => Some(r.to_plain()), _ => None }).collect();
        assert_eq!(kicks, vec!["You have been idle for too long!".to_string()]);
        // Once.
        t.tick_connections();
        assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, Event::Kick(_))));
    }
}
