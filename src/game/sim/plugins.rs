//! The game as plugins see it: the [`Host`] the plugin runtime calls into, and the places
//! the game tells plugins what is happening. Nothing here knows about editions: a plugin's
//! message, teleport or block change goes through the same events as the game's own, so
//! Java and Bedrock players see it alike.

use super::*;
use crate::command::args::{Arg, ParseCtx};
use crate::command::reader::Reader;
use crate::command::tree::Parser;
use crate::plugin::{self as pl, CommandSender, Ev, Queued};
use crate::text::Text;
use commands::Origin;

/// Text without `§` formatting codes (the console's copy).
fn strip_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// A block state as text: `minecraft:oak_stairs[facing=east,half=bottom,...]`.
fn state_string(state: u16) -> String {
    let reg = registry();
    let mut s = format!("minecraft:{}", reg.block_of(state).name);
    let props: Vec<String> = reg.props(state).map(|(k, v)| format!("{k}={v}")).collect();
    if !props.is_empty() {
        s.push('[');
        s.push_str(&props.join(","));
        s.push(']');
    }
    s
}

fn api_stack(s: &ItemStack) -> Option<pl::ItemStack> {
    (!s.is_empty()).then(|| pl::ItemStack { id: format!("minecraft:{}", s.info().name), count: s.count })
}

fn game_stack(s: &pl::ItemStack) -> Result<ItemStack, String> {
    let name = s.id.strip_prefix("minecraft:").unwrap_or(&s.id);
    let id = items::item_id(name).filter(|&i| i != 0).ok_or_else(|| format!("unknown item {}", s.id))?;
    Ok(ItemStack::new(id, s.count))
}

fn api_loc(p: Pos) -> pl::Location {
    pl::Location { x: p.x, y: p.y, z: p.z, yaw: p.yaw, pitch: p.pitch }
}

fn api_pos([x, y, z]: [i32; 3]) -> pl::BlockPos {
    pl::BlockPos { x, y, z }
}

fn api_mode(g: u8) -> pl::GameMode {
    match g {
        1 => pl::GameMode::Creative,
        2 => pl::GameMode::Adventure,
        3 => pl::GameMode::Spectator,
        _ => pl::GameMode::Survival,
    }
}

impl Sim {
    /// Load the plugins and start them (once, before the game loop).
    pub(super) fn start_plugins(&mut self, s: &pl::Settings) {
        self.plugin_settings = s.clone();
        self.plugins = pl::Plugins::load(s);
        self.with_plugins(|rt, h| rt.enable_all(h));
    }

    /// Stop the plugins (shutdown).
    pub(super) fn stop_plugins(&mut self) {
        self.with_plugins(|rt, h| rt.disable_all(h));
    }

    /// Lend the simulation to the plugins for one call (None: no plugins, or they are
    /// busy). Afterwards: command lists go out again if plugin commands changed, and the
    /// events that happened during the call are delivered.
    fn with_plugins<R>(&mut self, f: impl FnOnce(&mut pl::Runtime, &mut (dyn pl::Host + 'static)) -> R) -> Option<R> {
        let mut rt = self.plugins.begin()?;
        let r = f(&mut rt, self);
        self.plugins.end(rt);
        if std::mem::take(&mut self.plugins.commands_changed) {
            for id in self.players.keys().copied().collect::<Vec<_>>() {
                self.send_commands(id);
            }
        }
        for q in std::mem::take(&mut self.plugins.queue) {
            match q {
                Queued::Join(id) => self.plugin_join(id),
                Queued::Death(id, msg) => self.plugin_death(id, &msg),
                Queued::Respawn(id) => self.plugin_respawn(id),
                Queued::Command(Some(id), line) => self.player_command(id, &line),
                Queued::Command(None, line) => {
                    let saved = std::mem::take(&mut self.cmd.out);
                    for l in self.console_command(&line, false) {
                        log::info!("{l}");
                    }
                    self.cmd.out = saved;
                }
            }
        }
        Some(r)
    }

    fn api_player(&self, id: i32) -> Option<pl::Player> {
        self.players.get(&id).map(|p| self.to_api(p))
    }

    fn to_api(&self, p: &Player) -> pl::Player {
        pl::Player {
            id: p.snap.id,
            uuid: p.snap.uuid.to_string(),
            name: p.snap.name.to_string(),
            edition: match p.snap.edition {
                Edition::Java => pl::Edition::Java,
                Edition::Bedrock => pl::Edition::Bedrock,
            },
            location: api_loc(p.snap.pos),
            game_mode: api_mode(p.gamemode),
            health: p.health,
            max_health: p.attr(super::attribute::MAX_HEALTH) as f32,
            food: p.food,
            level: p.xp_level,
            op_level: self.cmd.admin.level(p.snap.uuid, &p.snap.name),
            held_item: api_stack(p.inv.held()),
        }
    }

    /// Send a player the blocks at these positions again (a plugin cancelled what their
    /// client already showed).
    fn restore_blocks(&mut self, id: i32, positions: &[[i32; 3]]) {
        let Some(p) = self.players.get(&id) else { return };
        for &[x, y, z] in positions {
            let state = self.world.get_block(x, y, z);
            p.send(Event::BlockChanged { x, y, z, state });
            if let (Some(ty), Some(data)) = (crate::data::block_entities::of_block(registry().block_of(state).name), self.world.block_entity(x, y, z)) {
                p.send(Event::BlockEntityData { x, y, z, state, ty, data: Arc::new(data) });
            }
        }
    }

    /// The six blocks around a position and itself.
    fn around([x, y, z]: [i32; 3]) -> [[i32; 3]; 7] {
        [[x, y, z], [x + 1, y, z], [x - 1, y, z], [x, y + 1, z], [x, y - 1, z], [x, y, z + 1], [x, y, z - 1]]
    }

    // ---------- events ----------

    pub(super) fn plugin_join(&mut self, id: i32) {
        if !self.plugins.subscribed(Ev::Join) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::Join(id));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_join(h, &p));
    }

    /// Before the player is removed, so plugins still find them online.
    pub(super) fn plugin_quit(&mut self, id: i32) {
        if !self.plugins.wants(Ev::Quit) || self.plugins.busy() {
            return;
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_quit(h, &p));
    }

    /// The chat message to send (None: a plugin cancelled it).
    pub(super) fn plugin_chat(&mut self, id: i32, msg: String) -> Option<String> {
        if !self.plugins.wants(Ev::Chat) || self.plugins.busy() {
            return Some(msg);
        }
        let Some(p) = self.api_player(id) else { return Some(msg) };
        let fallback = msg.clone();
        self.with_plugins(|rt, h| rt.on_chat(h, &p, msg)).unwrap_or(Some(fallback))
    }

    /// A player is breaking a block: false when a plugin cancelled (they get it back).
    pub(super) fn plugin_block_break(&mut self, id: i32, pos: [i32; 3], state: u16) -> bool {
        if !self.plugins.wants(Ev::BlockBreak) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let block = state_string(state);
        let ok = self.with_plugins(|rt, h| rt.on_block_break(h, &p, api_pos(pos), &block)).unwrap_or(true);
        if !ok {
            if let Some(pl) = self.players.get_mut(&id) {
                pl.dig = None;
            }
            broadcast_to(&self.players, Event::BreakProgress { by: id, x: pos[0], y: pos[1], z: pos[2], stage: -1, ticks: 0 });
            self.restore_blocks(id, &[pos]);
        }
        ok
    }

    /// A player is placing `state` at `pos` from inventory slot `slot`: false when a
    /// plugin cancelled (their client gets the blocks and the item back).
    pub(super) fn plugin_block_place(&mut self, id: i32, pos: [i32; 3], state: u16, slot: usize) -> bool {
        if !self.plugins.wants(Ev::BlockPlace) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let block = state_string(state);
        let ok = self.with_plugins(|rt, h| rt.on_block_place(h, &p, api_pos(pos), &block)).unwrap_or(true);
        if !ok {
            self.restore_blocks(id, &Self::around(pos));
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.dirty |= 1u64 << slot;
            }
        }
        ok
    }

    /// A right-click with `hand`, on `block` or in the air: false when a plugin cancelled.
    pub(super) fn plugin_interact(&mut self, id: i32, hand: u8, block: Option<[i32; 3]>) -> bool {
        if !self.plugins.wants(Ev::Interact) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.players.get(&id) else { return true };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let item = api_stack(&p.inv.slots[slot]);
        let player = self.to_api(p);
        let h = if hand == 0 { pl::Hand::MainHand } else { pl::Hand::OffHand };
        let ok = self.with_plugins(|rt, host| rt.on_interact(host, &player, h, item.as_ref(), block.map(api_pos))).unwrap_or(true);
        if !ok {
            if let Some(b) = block {
                self.restore_blocks(id, &Self::around(b));
            }
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.dirty |= 1u64 << slot;
            }
        }
        ok
    }

    /// A player moved from `from` to `to`: false when a plugin cancelled (they go back).
    pub(super) fn plugin_move(&mut self, id: i32, from: Pos, to: Pos) -> bool {
        if self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let ok = self.with_plugins(|rt, h| rt.on_move(h, &p, api_loc(from), api_loc(to))).unwrap_or(true);
        if !ok {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Teleport(from));
            }
        }
        ok
    }

    /// A player is about to be hurt: false when a plugin cancelled.
    pub(super) fn plugin_damage(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>) -> bool {
        if !self.plugins.wants(Ev::Damage) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let cause = format!("minecraft:{}", kind.name());
        self.with_plugins(|rt, h| rt.on_damage(h, &p, amount, &cause, attacker)).unwrap_or(true)
    }

    pub(super) fn plugin_death(&mut self, id: i32, message: &str) {
        if !self.plugins.subscribed(Ev::Death) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::Death(id, message.to_string()));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_death(h, &p, message));
    }

    pub(super) fn plugin_respawn(&mut self, id: i32) {
        if !self.plugins.subscribed(Ev::Respawn) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::Respawn(id));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_respawn(h, &p));
    }

    /// Run plugin timers that are due (every tick, also while nobody is online).
    pub(super) fn plugin_tick(&mut self) {
        if self.plugins.timers {
            self.with_plugins(|rt, h| rt.tick(h));
            self.flush();
        }
    }

    // ---------- commands ----------

    /// Run `/plugins` or a plugin command. False when `line` is neither (or the player may
    /// not use it, which vanilla reports as an unknown command).
    pub(super) fn try_plugin_command(&mut self, who: Option<i32>, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line);
        let mut words = line.split_whitespace();
        let Some(name) = words.next() else { return false };
        let args: Vec<String> = words.map(String::from).collect();
        let origin = who.map_or(Origin::Console, Origin::Player);
        if name == "plugins" && self.plugins.enabled {
            self.cmd_plugins(who, origin, &args);
            return true;
        }
        let Some(cmd) = self.plugins.command(name) else { return false };
        if who.is_some_and(|id| self.level_of(id) < cmd.op_level) {
            return false;
        }
        if self.plugins.busy() {
            // Run from inside a plugin call: it runs once that call returns.
            self.plugins.queue.push(Queued::Command(who, line.to_string()));
            return true;
        }
        let sender = match who {
            Some(id) => match self.api_player(id) {
                Some(p) => CommandSender::Player(p),
                None => return true,
            },
            None => CommandSender::Console,
        };
        let ok = self.with_plugins(|rt, h| rt.on_command(h, &cmd, sender, &args)).unwrap_or(true);
        if !ok {
            self.send_to(origin, Text::plain(format!("§cUsage: {}", cmd.usage)));
        }
        true
    }

    /// `/plugins` lists the plugins; `/plugins reload` (level 4) loads them all again.
    fn cmd_plugins(&mut self, who: Option<i32>, origin: Origin, args: &[String]) {
        match args.first().map(String::as_str) {
            None | Some("list") => {
                let list = self.plugins.list();
                let names: Vec<String> = list.iter().map(|(n, v, ok)| format!("{}{n} {v}", if *ok { "§a" } else { "§c" })).collect();
                let msg = if names.is_empty() { "§7No plugins".to_string() } else { format!("Plugins ({}): {}", names.len(), names.join("§r, ")) };
                self.send_to(origin, Text::plain(msg));
            }
            Some("reload") if who.is_none_or(|id| self.level_of(id) >= 4) => {
                if self.plugins.busy() {
                    return;
                }
                self.stop_plugins();
                self.plugins.replace(None);
                let s = self.plugin_settings.clone();
                let rt = pl::Runtime::load(&s).map(Box::new);
                let n = rt.as_ref().map_or(0, |r| r.list().len());
                self.plugins.replace(rt);
                self.with_plugins(|rt, h| rt.enable_all(h));
                if std::mem::take(&mut self.plugins.commands_changed) {
                    for id in self.players.keys().copied().collect::<Vec<_>>() {
                        self.send_commands(id);
                    }
                }
                self.send_to(origin, Text::plain(format!("§aReloaded {n} plugin(s)")));
            }
            _ => self.send_to(origin, Text::plain("§cUsage: /plugins [list|reload]")),
        }
    }

    /// Java tab completion inside a plugin command: where the last word starts (chars)
    /// and the candidates. None when `line` (no `/`) is not one.
    pub(super) fn plugin_suggestions(&mut self, id: i32, line: &str) -> Option<(u32, Vec<(String, Option<Text>)>)> {
        let (name, rest) = line.split_once(' ')?;
        let mut args: Vec<String> = rest.split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
        if rest.is_empty() || rest.ends_with(' ') {
            args.push(String::new());
        }
        let last = args.last().cloned().unwrap_or_default();
        let start = (line.chars().count() - last.chars().count()) as u32;
        let list: Vec<String> = if name == "plugins" && self.plugins.enabled {
            if args.len() == 1 { vec!["list".into(), "reload".into()] } else { Vec::new() }
        } else {
            let cmd = self.plugins.command(name)?;
            if self.level_of(id) < cmd.op_level || !self.plugins.wants(Ev::Complete) || self.plugins.busy() {
                return Some((start, Vec::new()));
            }
            let p = self.api_player(id)?;
            self.with_plugins(|rt, h| rt.on_complete(h, &cmd, CommandSender::Player(p), &args)).unwrap_or_default()
        };
        let mut list: Vec<String> = list.into_iter().filter(|s| s.starts_with(&last)).collect();
        list.sort();
        list.dedup();
        Some((start, list.into_iter().map(|s| (s, None)).collect()))
    }
}

/// What plugins may do, done the way the game's own commands do it.
impl pl::Host for Sim {
    fn players(&self) -> Vec<pl::Player> {
        let mut v: Vec<pl::Player> = self.players.values().map(|p| self.to_api(p)).collect();
        v.sort_by_key(|p| p.id);
        v
    }

    fn player(&self, id: i32) -> Option<pl::Player> {
        self.api_player(id)
    }

    fn find_player(&self, name: &str) -> Option<pl::Player> {
        self.players.values().find(|p| p.snap.name.eq_ignore_ascii_case(name)).map(|p| self.to_api(p))
    }

    fn broadcast(&mut self, msg: &str) {
        log::info!("{}", strip_codes(msg));
        broadcast_to(&self.players, Event::Chat(msg.into()));
    }

    fn send_message(&mut self, id: i32, msg: &str) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Message { text: Arc::new(Text::plain(msg)), overlay: false });
        }
    }

    fn send_action_bar(&mut self, id: i32, msg: &str) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Message { text: Arc::new(Text::plain(msg)), overlay: true });
        }
    }

    fn send_title(&mut self, id: i32, title: &str, subtitle: &str, [fade_in, stay, fade_out]: [u32; 3]) {
        use crate::game::command_out::{CmdEvent, TitleKind};
        let Some(p) = self.players.get(&id) else { return };
        let ticks = |t: u32| t.min(i32::MAX as u32) as i32;
        p.send(Event::Cmd(Arc::new(CmdEvent::TitleTimes { fade_in: ticks(fade_in), stay: ticks(stay), fade_out: ticks(fade_out) })));
        if !subtitle.is_empty() {
            p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind: TitleKind::Subtitle, text: Text::plain(subtitle) })));
        }
        p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind: TitleKind::Title, text: Text::plain(title) })));
    }

    fn console_reply(&mut self, msg: &str) {
        self.cmd.out.push(strip_codes(msg));
    }

    fn kick(&mut self, id: i32, reason: &str) {
        Sim::kick(self, id, Text::plain(reason));
    }

    fn teleport(&mut self, id: i32, to: pl::Location) {
        if self.players.contains_key(&id) {
            self.teleport_ent(id, [to.x, to.y, to.z], Some([to.yaw, to.pitch]));
        }
    }

    fn set_game_mode(&mut self, id: i32, mode: pl::GameMode) {
        let g = match mode {
            pl::GameMode::Survival => 0,
            pl::GameMode::Creative => 1,
            pl::GameMode::Adventure => 2,
            pl::GameMode::Spectator => 3,
        };
        self.set_gamemode(id, g);
    }

    fn set_health(&mut self, id: i32, health: f32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead {
            return;
        }
        if health <= 0.0 {
            self.die(id, DamageKind::Generic, None, 0.0);
        } else {
            p.health = health.min(p.max_health());
            p.health_dirty = true;
        }
    }

    fn set_food(&mut self, id: i32, food: u8) {
        if let Some(p) = self.players.get_mut(&id) {
            p.food = food.min(20);
            p.health_dirty = true;
        }
    }

    fn give_item(&mut self, id: i32, item: &pl::ItemStack) -> Result<(), String> {
        let proto = game_stack(&pl::ItemStack { count: 1, ..item.clone() })?;
        if !self.players.contains_key(&id) {
            return Err("that player is not online".into());
        }
        let max = proto.max_stack().max(1) as u32;
        let mut remaining = item.count as u32;
        while remaining > 0 {
            let mut stack = proto.clone();
            stack.count = remaining.min(max) as u8;
            remaining -= stack.count as u32;
            let Some(p) = self.players.get_mut(&id) else { break };
            let left = p.inv.add(stack);
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            if left.is_empty() {
                let pitch = ((fastrand::f32() - fastrand::f32()) * 0.7 + 1.0) * 2.0;
                self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.item.pickup", bedrock: "random.pop", pos, volume: 0.2, pitch });
            } else {
                self.spawn_entity([pos[0], pos[1] + 1.32, pos[2]], [0.0; 3], Body::Item { stack: left, pickup_delay: 0 });
            }
        }
        Ok(())
    }

    fn inventory(&self, id: i32) -> Vec<Option<pl::ItemStack>> {
        self.players.get(&id).map(|p| p.inv.slots[..=inventory::OFFHAND].iter().map(api_stack).collect()).unwrap_or_default()
    }

    fn set_slot(&mut self, id: i32, slot: u8, item: Option<&pl::ItemStack>) -> Result<(), String> {
        if slot as usize > inventory::OFFHAND {
            return Err(format!("slot {slot} is not 0..=40"));
        }
        let stack = match item {
            Some(s) if s.count > 0 => game_stack(s)?,
            _ => ItemStack::EMPTY,
        };
        let p = self.players.get_mut(&id).ok_or("that player is not online")?;
        p.inv.set(slot as usize, stack);
        Ok(())
    }

    fn get_block(&self, pos: pl::BlockPos) -> String {
        state_string(self.world.get_block(pos.x, pos.y, pos.z))
    }

    fn set_block(&mut self, pos: pl::BlockPos, block: &str) -> Result<(), String> {
        let at = [pos.x, pos.y, pos.z];
        if !(MIN_Y..MIN_Y + crate::world::HEIGHT).contains(&pos.y) || pos.x.abs() >= 30_000_000 || pos.z.abs() >= 30_000_000 {
            return Err("outside the world".into());
        }
        if !self.world.is_loaded(ChunkPos::of_block(pos.x, pos.z)) {
            return Err("that position is not loaded".into());
        }
        let Ok(Arg::Block(b)) = crate::command::args::parse(&Parser::BlockState, &mut Reader::new(block), &ParseCtx { level: 4 }) else {
            return Err(format!("unknown block {block}"));
        };
        let old = self.world.get_block(pos.x, pos.y, pos.z);
        self.place_input(&b, at, false);
        self.update_neighbours_on_block_set(at, old);
        self.send_block_changes();
        Ok(())
    }

    fn spawn_location(&self) -> pl::Location {
        let (x, y, z) = self.world.spawn();
        pl::Location { x, y, z, yaw: 0.0, pitch: 0.0 }
    }

    fn run_command(&mut self, line: &str) -> Vec<String> {
        // Keep the output of the console command this may be running inside.
        let saved = std::mem::take(&mut self.cmd.out);
        let out = self.console_command(line, false);
        self.cmd.out = saved;
        out
    }

    fn run_command_as(&mut self, id: i32, line: &str) {
        if self.players.contains_key(&id) {
            self.player_command(id, line);
        }
    }
}
