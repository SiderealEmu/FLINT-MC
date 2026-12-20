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
            p.send(Event::BlockChanged { x: pos[0], y: pos[1], z: pos[2], state });
        }
    }

    /// Note that a player did something (vanilla `resetLastActionTime`): the packets vanilla
    /// counts are player input, actions (digging, dropping, swapping hands), using items, the
    /// hotbar slot, signed commands, attacks and entity use, player commands, respawning,
    /// container clicks and buttons, recipe placement, and moving more than ~0.003 blocks.
    pub(in crate::game::sim) fn note_activity(&mut self, msg: &ToGame) {
        let id = match msg {
            ToGame::Move { id, pos } => match self.players.get(id) {
                Some(p) => {
                    let o = p.snap.pos;
                    if (pos.x - o.x).powi(2) + (pos.y - o.y).powi(2) + (pos.z - o.z).powi(2) <= 1.0e-5 {
                        return;
                    }
                    *id
                }
                None => return,
            },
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
            ToGame::Leave { id } => {
                self.cmd.last_action.remove(id);
                return;
            }
            _ => return,
        };
        self.cmd.last_action.insert(id, Instant::now());
    }

    /// Kick players idle for longer than `player-idle-timeout` minutes ("You have been idle
    /// for too long!"); players watching the credits stay.
    pub(in crate::game::sim) fn kick_idle(&mut self) {
        let minutes = self.cmd.admin.settings.player_idle_timeout;
        if minutes <= 0 {
            return;
        }
        let limit = std::time::Duration::from_secs(minutes as u64 * 60);
        let now = Instant::now();
        let reason = Arc::new(Text::key("multiplayer.disconnect.idling"));
        for p in self.players.all() {
            let last = self.cmd.last_action.entry(p.snap.id).or_insert(now);
            if now.duration_since(*last) > limit && !p.portal.won_game {
                // Kicked once: the connection closes and `Leave` follows.
                *last = now + std::time::Duration::from_secs(3600 * 24 * 365);
                log::info!("Kicked {}: {}", p.snap.name, reason.to_plain());
                p.send(Event::Kick(reason.clone()));
            }
        }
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
        t.cmd.last_action.insert(id, long_ago);
        t.kick_idle();
        assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, Event::Kick(_))), "50 s is not idle yet");
        // Turning the head is not an action; selecting a hotbar slot is.
        let pos = t.players[&id].snap.pos;
        t.note_activity(&ToGame::Move { id, pos: crate::game::Pos { yaw: 90.0, ..pos } });
        assert_eq!(t.cmd.last_action[&id], long_ago);
        t.note_activity(&ToGame::SelectSlot { id, slot: 2 });
        assert!(t.cmd.last_action[&id] > long_ago);
        t.cmd.last_action.insert(id, std::time::Instant::now() - std::time::Duration::from_secs(61));
        t.kick_idle();
        let kicks: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| match &*e { Event::Kick(r) => Some(r.to_plain()), _ => None }).collect();
        assert_eq!(kicks, vec!["You have been idle for too long!".to_string()]);
        // Once.
        t.kick_idle();
        assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, Event::Kick(_))));
    }
}
