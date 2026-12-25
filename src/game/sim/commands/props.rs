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
        let spawn = self.world.spawn_point();
        if radius <= 0 || self.dim() != spawn.dim || self.cmd.admin.ops.is_empty() {
            return false;
        }
        let Some(p) = self.players.get(&id) else { return false };
        if self.cmd.admin.is_op(p.snap.uuid, &p.snap.name) {
            return false;
        }
        let [sx, _, sz] = spawn.pos;
        (pos[0] - sx).abs().max((pos[2] - sz).abs()) <= radius
    }

    /// Vanilla `ServerLevel.mayInteract` for a player: not under spawn protection and inside
    /// the world border.
    pub(in crate::game::sim) fn may_interact(&self, id: i32, pos: [i32; 3]) -> bool {
        !self.under_spawn_protection(id, pos) && self.border_for(id).contains_block(pos)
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
    /// idle timer (`resetLastActionTime`).
    pub(in crate::game::sim) fn on_packet(&mut self, msg: &ToGame) {
        if let ToGame::Leave { id } = msg {
            self.cmd.conns.remove(id);
            return;
        }
        let acts = self.counts_as_action(msg);
        if let Some(id) = acts.or_else(|| self.shows_life(msg)) {
            let c = self.cmd.conns.entry(id).or_default();
            c.last_sign = self.tick;
            if acts.is_some() {
                c.last_action = Instant::now();
            }
        }
    }

    /// For how many ticks a player has shown no sign of life, as plugins are told.
    pub(in crate::game::sim) fn idle_ticks(&self, id: i32) -> u64 {
        self.cmd.conns.get(&id).map_or(0, |c| self.tick.saturating_sub(c.last_sign))
    }

    /// What vanilla's idle timer takes no note of, but somebody who is there does: they look
    /// around, write, or answer a form.
    fn shows_life(&self, msg: &ToGame) -> Option<i32> {
        let turns = |id: &i32, yaw: f32, pitch: f32| self.players.get(id).is_some_and(|p| (p.snap.pos.yaw, p.snap.pos.pitch) != (yaw, pitch));
        match msg {
            ToGame::Move { id, pos, turns: true, .. } if turns(id, pos.yaw, pos.pitch) => Some(*id),
            ToGame::Turn { id, yaw, pitch } if turns(id, *yaw, *pitch) => Some(*id),
            ToGame::Chat { id, .. } | ToGame::FormAnswer { id, .. } | ToGame::MenuPick { id, .. } => Some(*id),
            _ => None,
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
            | ToGame::ClickTooSoon { id, .. }
            | ToGame::UseItem { id, .. }
            | ToGame::ReleaseUse { id }
            | ToGame::CancelUse { id }
            | ToGame::SelectSlot { id, .. }
            | ToGame::SwapHands { id }
            | ToGame::DropHeld { id, .. }
            | ToGame::DropFrom { id, .. }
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
            | ToGame::Guess { id, .. }
            | ToGame::StackRequest { id, .. }
            | ToGame::Button { id, .. }
            | ToGame::RequestStats { id }
            | ToGame::Ask { id, ask: ClientAsk::Spectate(_) | ClientAsk::RuleValues }
            | ToGame::PlaceRecipe { id, .. } => *id,
            _ => return None,
        })
    }

    /// Vanilla `handleMovePlayer`'s `clientIsFloating`: a client's move by `dy` left it in the
    /// air without going down, nothing had `held_up` the server's copy of it before, there is
    /// only air around it, and nothing lets it stay up (allow-flight, creative or spectator
    /// flight, levitation, elytra, a riptide spin).
    pub(in crate::game::sim) fn note_floating(&mut self, id: i32, dy: f64, held_up: bool) {
        let allow = self.cmd.admin.settings.allow_flight;
        let Some(p) = self.players.get(&id) else { return };
        let floating = !allow
            && dy >= -0.03125
            && !held_up
            && !p.may_fly()
            && p.effect(crate::game::effect::LEVITATION).is_none()
            && !p.fall_flying
            && !self.eng.spins.contains_key(&id)
            && !self.on_structure(id)
            && self.no_blocks_around(&p.bb());
        self.cmd.conns.entry(id).or_default().floating = floating;
    }

    /// The same for the vehicle a client moved to `pos` (`clientVehicleIsFloating`): `hovers` is
    /// its box, if all but the setting and the blocks around it say so.
    pub(in crate::game::sim) fn vehicle_went(&mut self, id: i32, pos: [f64; 3], hovers: Option<Aabb>) {
        let floating = !self.cmd.admin.settings.allow_flight && hovers.is_some_and(|b| self.no_blocks_around(&b));
        let c = self.cmd.conns.entry(id).or_default();
        c.vehicle_floating = floating;
        if let Some(g) = &mut c.steers {
            g.last = pos;
        }
    }

    /// Where vehicle `v` was when the last tick ended, if player `id` steered it then.
    pub(in crate::game::sim) fn vehicle_good(&self, id: i32, v: i32) -> Option<VehicleGood> {
        self.cmd.conns.get(&id)?.steers.filter(|g| g.vehicle == v)
    }

    /// The end of a player's turn (`tickPlayer`): it is thrown out if it, or the vehicle its
    /// client moves, floats for longer than gravity allows; and where that vehicle is counts
    /// for its next moves.
    pub(in crate::game::sim) fn count_floating(&mut self, id: i32) {
        // `getMaximumFlyingTicks`.
        let most = |g: f64| if g < 1.0e-5_f32 as f64 { u32::MAX } else { (80.0 * (0.08 / g).max(1.0)).ceil() as u32 };
        // A Bedrock client says where it is in every tick, but only news gets here: who stays where
        // it is may have come to stand on something since. (Java clients repeat themselves.)
        let hangs = self.cmd.conns.get(&id).is_some_and(|c| c.floating);
        if let Some(p) = self.players.get(&id).filter(|p| hangs && p.snap.edition == crate::game::Edition::Bedrock) {
            self.note_floating(id, 0.0, p.melee.stopped_below);
        }
        let Some(p) = self.players.get(&id) else { return };
        let on_foot = p.sleep.bed.is_none() && !p.dead && p.vehicle.is_none();
        let own = on_foot.then(|| most(p.attr(crate::game::mob::types_gen::attr::GRAVITY)));
        let steered = self.controlled_vehicle(id).and_then(|v| self.mobs.list.get(&v));
        let vehicle = steered.map(|m| most(crate::game::mob::motion::gravity(m)));
        let steers = steered.map(|m| VehicleGood { vehicle: m.id, first: m.pos, last: m.pos });
        let c = self.cmd.conns.entry(id).or_default();
        c.steers = steers;
        let long = |floats: &mut bool, ticks: &mut u32, most: Option<u32>| match most.filter(|_| *floats) {
            Some(most) => {
                *ticks += 1;
                *ticks > most
            }
            None => {
                (*floats, *ticks) = (false, 0);
                false
            }
        };
        if !c.kicked && (long(&mut c.floating, &mut c.above_ground, own) || long(&mut c.vehicle_floating, &mut c.vehicle_above_ground, vehicle)) {
            c.kicked = true;
            log::warn!("{} was kicked for floating too long!", self.players.get(&id).map_or("", |p| &p.snap.name));
            self.kick(id, Text::key("multiplayer.disconnect.flying"));
        }
    }

    /// Java `MOVE_VEHICLE` from somebody who does not steer what they ride: their client is
    /// told where it is, once a second or when it is a block off.
    pub(in crate::game::sim) fn steers_nothing(&mut self, id: i32, pos: [f64; 3]) {
        let root = self.root_vehicle(id);
        let Some(at) = self.entity_pos(root).filter(|_| root != id) else { return };
        let off = crate::game::mob::motion::len2([pos[0] - at[0], pos[1] - at[1], pos[2] - at[2]]);
        let tick = self.tick;
        let c = self.cmd.conns.entry(id).or_default();
        if tick > c.vehicle_told + 20 || off > 1.0 {
            c.vehicle_told = tick;
            self.send_vehicle_pos(id, root);
        }
    }

    /// Vanilla `noBlocksAround`: every block in the box grown by 1/16 and stretched 0.55 down
    /// is air.
    fn no_blocks_around(&self, bb: &Aabb) -> bool {
        let lo = [bb.min[0] - 0.0625, bb.min[1] - 0.0625 - 0.55, bb.min[2] - 0.0625].map(|v| v.floor() as i32);
        let hi = bb.max.map(|v| (v + 0.0625).floor() as i32);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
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

    /// Vanilla's per-connection tick: the spam counters run down, and players idle for longer
    /// than `player-idle-timeout` minutes are kicked (but not while they watch the credits).
    pub(in crate::game::sim) fn tick_connections(&mut self) {
        self.update_stat_scores();
        let minutes = self.cmd.admin.settings.player_idle_timeout;
        let idle_limit = (minutes > 0).then(|| std::time::Duration::from_secs(minutes as u64 * 60));
        let now = Instant::now();
        // (id; watching the credits)
        let players: Vec<(i32, bool)> = self.players.all().map(|p| (p.snap.id, p.portal.won_game)).collect();
        let (mut idle, mut asking) = (Vec::new(), Vec::new());
        for (id, credits) in players {
            let c = self.cmd.conns.entry(id).or_default();
            c.chat = c.chat.saturating_sub(1);
            c.commands = c.commands.saturating_sub(1);
            c.thrown = c.thrown.saturating_sub(1);
            c.answered = false;
            if c.asked.is_some() {
                asking.push(id);
            }
            if !c.kicked && idle_limit.is_some_and(|limit| now.duration_since(c.last_action) > limit) && !credits {
                c.kicked = true;
                idle.push(id);
            }
        }
        for p in self.players.all_mut().filter(|p| idle.contains(&p.snap.id)) {
            let reason = Arc::new(Text::key("multiplayer.disconnect.idling"));
            log::info!("Kicked {}: {}", p.snap.name, reason.to_plain());
            p.kicked = Some(reason.clone());
            p.send(Event::Kick(reason));
        }
        for id in asking {
            self.answer_suggestion(id);
        }
        self.refresh_command_lists();
        // `absSnapTo`, each tick: whom a command turned further than once around is back within it.
        for p in self.players.all_mut().filter(|p| p.snap.pos.yaw.abs() >= 360.0) {
            p.snap.pos.yaw %= 360.0;
        }
    }
}

/// A vehicle somebody steers: where it was when the last tick ended, and where its client's last
/// move since then left it (`vehicleFirstGood`, `vehicleLastGood`).
#[derive(Clone, Copy)]
pub(in crate::game::sim) struct VehicleGood {
    pub vehicle: i32,
    pub first: [f64; 3],
    pub last: [f64; 3],
}

/// What vanilla keeps per connection (`ServerGamePacketListenerImpl`) that Flint keeps here.
pub(in crate::game::sim) struct ConnState {
    /// The last action (vanilla `lastActionTime`, which starts at the join).
    pub last_action: Instant,
    /// The tick of the last sign of life (`idle_ticks`).
    pub last_sign: u64,
    /// Chat and command throttles.
    pub chat: u32,
    pub commands: u32,
    /// The same for things thrown out of the creative screen.
    pub thrown: u32,
    /// The last move left the player floating, and for how many ticks they have been.
    pub floating: bool,
    pub above_ground: u32,
    /// The same for the vehicle its client moves.
    pub vehicle_floating: bool,
    pub vehicle_above_ground: u32,
    /// The vehicle it steered when the last tick ended.
    pub steers: Option<VehicleGood>,
    /// The tick the client was last told where a vehicle is that it does not steer.
    pub vehicle_told: u64,
    /// Kicked already: the connection is closing.
    pub kicked: bool,
    /// The camera `/camera` last set on Bedrock and how the keys move the player with it
    /// (`/controlscheme`), by number.
    pub camera: Option<u8>,
    pub scheme: u8,
    /// What the scoreboard criteria health, food, air, armor, xp and level last saw
    /// (vanilla `lastHealthScore` and its kin), and whether the player was dead then.
    pub scores: [i32; 6],
    pub gone: bool,
    /// A tab completion the client waits for, and whether it had one this tick.
    pub asked: Option<(i32, String)>,
    pub answered: bool,
    /// The names of this world a Bedrock client was told of, to complete commands with.
    pub lists: Option<Arc<crate::command::live::Lists>>,
    /// How far it is in the demo (`--demo`).
    pub demo: crate::game::sim::demo::Played,
}

impl Default for ConnState {
    fn default() -> Self {
        ConnState {
            last_action: Instant::now(),
            last_sign: 0,
            chat: 0,
            commands: 0,
            thrown: 0,
            floating: false,
            above_ground: 0,
            vehicle_floating: false,
            vehicle_above_ground: 0,
            steers: None,
            vehicle_told: 0,
            kicked: false,
            camera: None,
            scheme: 0,
            scores: [i32::MIN; 6],
            gone: false,
            asked: None,
            answered: false,
            lists: None,
            demo: Default::default(),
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
        t.cmd.conns.entry(id).or_default().last_action = long_ago;
        t.tick_connections();
        assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(&*e, Event::Kick(_))), "50 s is not idle yet");
        // Turning the head is not an action; selecting a hotbar slot is.
        let pos = t.players[&id].snap.pos;
        t.on_packet(&ToGame::Move { id, pos: crate::game::Pos { yaw: 90.0, ..pos }, placed: 0, turns: false });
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
