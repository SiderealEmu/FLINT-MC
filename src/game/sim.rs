//! The simulation loop: players, item entities and experience orbs, at vanilla's 20 ticks
//! per second while anyone is online.

use super::inventory::{self, mode};
use super::menu::{self, Menu, MenuKind};
use super::recipe;
use super::item::ItemStack;
use super::physics::{self, Aabb};
use super::place::{self, Ctx};
use super::player::{self, Dig as DigState, Player, Using};
use super::*;
use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::data::items::{self, block_extra, tags};
use crate::world::{ChunkPos, MIN_Y, World};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

/// Server rules that affect gameplay.
#[derive(Clone, Debug)]
pub struct Settings {
    pub max_players: usize,
    pub view_distance: i32,
    pub gamemode: u8,
    /// 0 peaceful, 1 easy, 2 normal, 3 hard.
    pub difficulty: u8,
    pub pvp: bool,
    pub keep_inventory: bool,
    pub natural_regeneration: bool,
    pub fall_damage: bool,
    pub show_death_messages: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { max_players: 100, view_distance: 10, gamemode: 0, difficulty: 1, pvp: true, keep_inventory: false, natural_regeneration: true, fall_damage: true, show_death_messages: true }
    }
}

const PLAYER_WIDTH: f64 = 0.6;
const PLAYER_HEIGHT: f64 = 1.8;
const ITEM_SIZE: f64 = 0.25;
const ORB_SIZE: f64 = 0.5;
const DESPAWN_AGE: u32 = 6000;
const SAVE_INTERVAL: u64 = 6000;

enum Body {
    Item { stack: ItemStack, pickup_delay: u16 },
    Xp { value: u16, count: u16 },
}

struct Entity {
    uuid: Uuid,
    pos: [f64; 3],
    vel: [f64; 3],
    on_ground: bool,
    age: u32,
    body: Body,
    sent_pos: [f64; 3],
    sent_vel: [f64; 3],
}

impl Entity {
    fn snapshot(&self, id: i32) -> EntitySnapshot {
        let kind = match &self.body {
            Body::Item { stack, .. } => EntityKind::Item(stack.clone()),
            Body::Xp { value, .. } => EntityKind::Xp(*value),
        };
        EntitySnapshot { id, uuid: self.uuid, pos: self.pos, vel: self.vel, kind }
    }
    fn size(&self) -> f64 {
        match self.body {
            Body::Item { .. } => ITEM_SIZE,
            Body::Xp { .. } => ORB_SIZE,
        }
    }
}

struct Sim {
    world: Arc<World>,
    s: Settings,
    players: HashMap<i32, Player>,
    entities: HashMap<i32, Entity>,
    next_id: i32,
    tick: u64,
    online: Arc<AtomicUsize>,
    any_moved: bool,
}

pub async fn run(mut rx: mpsc::UnboundedReceiver<ToGame>, world: Arc<World>, online: Arc<AtomicUsize>, settings: Settings) {
    let view = settings.view_distance;
    let mut sim = Sim { world: world.clone(), s: settings, players: HashMap::new(), entities: HashMap::new(), next_id: 1, tick: 0, online, any_moved: false };
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Keeps the chunks around players loaded (everything else unloads when idle).
    let mut keep = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let Some(msg) = msg else { break };
                sim.handle(msg);
            }
            _ = keep.tick(), if !sim.players.is_empty() => {
                for p in sim.players.values() {
                    let c = ChunkPos::of_block(p.snap.pos.x.floor() as i32, p.snap.pos.z.floor() as i32);
                    world.keep_loaded(c, view + 1);
                }
            }
            _ = tick.tick(), if !sim.players.is_empty() => sim.run_tick(),
        }
    }
    sim.save_all_blocking();
}

fn broadcast_to(players: &HashMap<i32, Player>, ev: Event) {
    let ev = Arc::new(ev);
    for p in players.values() {
        let _ = p.tx.send(ev.clone());
    }
}

fn rand_range(lo: f64, hi: f64) -> f64 {
    lo + fastrand::f64() * (hi - lo)
}

impl Sim {
    fn broadcast(&self, ev: Event) {
        broadcast_to(&self.players, ev);
    }

    fn alloc_id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    /// Open a block's screen for a player (closing whatever was open).
    fn open_screen(&mut self, id: i32, kind: MenuKind, block: [i32; 3]) {
        self.close_screen(id, false);
        let Some(p) = self.players.get_mut(&id) else { return };
        let window = p.next_window();
        p.menu = match kind {
            MenuKind::Crafting => Menu::crafting(window, block),
            MenuKind::Inventory => return,
        };
        p.using = None;
        p.send(Event::OpenScreen { window, kind, block: Some(block) });
        let slots = p.menu.contents(&[], &p.inv);
        p.send(Event::ScreenContent { window, state_id: p.inv.state_id, slots, cursor: p.inv.cursor.clone() });
    }

    /// Close a player's screen; `tell` when the server (not the client) closes it.
    fn close_screen(&mut self, id: i32, tell: bool) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let (drops, closed) = p.close_menu();
        if let (true, Some(window)) = (tell, closed) {
            p.send(Event::ScreenClosed { window });
        }
        for d in drops {
            self.throw_from(id, d, false);
        }
    }

    /// Close screens whose block is gone or out of reach (vanilla `stillValid`).
    fn check_screens(&mut self) {
        let world = self.world.clone();
        let mut close = Vec::new();
        for p in self.players.values() {
            let Some([x, y, z]) = p.menu.block else { continue };
            let pos = &p.snap.pos;
            let (dx, dy, dz) = (x as f64 + 0.5 - pos.x, y as f64 + 0.5 - pos.y, z as f64 + 0.5 - pos.z);
            let here = menu::screen_of(registry().block_of(world.get_block(x, y, z)).name);
            if p.dead || dx * dx + dy * dy + dz * dz > 64.0 || here != Some(p.menu.kind) {
                close.push(p.snap.id);
            }
        }
        for id in close {
            self.close_screen(id, true);
        }
    }

    fn handle(&mut self, msg: ToGame) {
        match msg {
            ToGame::Join { uuid, name, edition, properties, bedrock, saved, tx, reply } => self.join(uuid, name, edition, properties, bedrock, saved, tx, reply),
            ToGame::Leave { id } => {
                // Whatever was on the cursor or in a crafting grid goes back in, like vanilla
                // on disconnect; what does not fit drops where the player stood.
                self.close_screen(id, false);
                if let Some(p) = self.players.remove(&id) {
                    self.online.store(self.players.len(), Ordering::Relaxed);
                    log::info!("{} left; {} online", p.snap.name, self.players.len());
                    self.save_player(&p);
                    self.broadcast(Event::PlayerLeft { id, uuid: p.snap.uuid });
                    self.broadcast(Event::Chat(format!("§e{} left the game", p.snap.name).into()));
                }
            }
            ToGame::Move { id, pos } => self.moved(id, pos),
            ToGame::Chat { id, msg } => {
                if let Some(p) = self.players.get(&id) {
                    let line: Arc<str> = format!("<{}> {}", p.snap.name, msg).into();
                    log::info!("{line}");
                    self.broadcast(Event::Chat(line));
                }
            }
            ToGame::Swing { id } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.attack_ticker = 0;
                }
                self.broadcast(Event::Swing { id });
            }
            ToGame::Dig { id, action, x, y, z, seq } => {
                self.dig(id, action, x, y, z);
                self.ack(id, seq);
            }
            ToGame::UseItemOn { id, hand, x, y, z, face, cursor, sneaking, seq } => {
                self.use_item_on(id, hand, x, y, z, face, cursor, sneaking);
                self.ack(id, seq);
            }
            ToGame::UseItem { id, hand, seq } => {
                self.use_item(id, hand);
                self.ack(id, seq);
            }
            ToGame::ReleaseUse { id } => self.stop_using(id),
            ToGame::SelectSlot { id, slot } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.inv.selected = (slot as usize).min(8);
                }
            }
            ToGame::SwapHands { id } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if p.dead || p.gamemode == 3 {
                        return;
                    }
                    let (h, o) = (p.inv.held().clone(), p.inv.slots[inventory::OFFHAND].clone());
                    let sel = p.inv.selected;
                    p.inv.set(sel, o);
                    p.inv.set(inventory::OFFHAND, h);
                    p.using = None;
                }
            }
            ToGame::DropHeld { id, all } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if p.dead || p.gamemode == 3 {
                        return;
                    }
                    let sel = p.inv.selected;
                    let n = if all { 64 } else { 1 };
                    let s = p.inv.remove(sel, n);
                    if !s.is_empty() {
                        self.throw_from(id, s, false);
                    }
                }
            }
            ToGame::Click { id, window, state_id, slot, button, mode } => {
                let Some(p) = self.players.get_mut(&id) else { return };
                if p.dead || window != p.menu.window {
                    return;
                }
                let stale = state_id != p.inv.state_id;
                let drops = p.view().click(slot, button, mode);
                if stale || mode == mode::QUICK_CRAFT || mode == mode::PICKUP_ALL {
                    // The client's view may differ from ours: resend everything.
                    resync(p);
                }
                for d in drops {
                    self.throw_from(id, d, false);
                }
            }
            ToGame::StackRequest { id, req, actions } => {
                let Some(p) = self.players.get_mut(&id) else { return };
                let result = if p.dead { Err("dead") } else { p.view().apply_request(&actions) };
                match result {
                    Ok((changed, drops)) => {
                        // The response carries these slots; no separate update for them.
                        let slots = changed
                            .into_iter()
                            .map(|s| match s {
                                inventory::ReqSlot::Slot(i) => {
                                    p.inv.dirty &= !(1u64 << i);
                                    (s, p.inv.slots[i as usize].clone())
                                }
                                inventory::ReqSlot::Menu(i) => (s, p.menu.mark_sent(i as usize, &[], &mut p.inv)),
                                _ => {
                                    p.inv.cursor_dirty = false;
                                    (s, p.inv.cursor.clone())
                                }
                            })
                            .collect();
                        p.send(Event::StackResponse { req, ok: true, slots });
                        for d in drops {
                            self.throw_from(id, d, false);
                        }
                    }
                    Err(e) => {
                        log::debug!("{}: item stack request {req} refused: {e}", p.snap.name);
                        p.send(Event::StackResponse { req, ok: false, slots: Vec::new() });
                    }
                }
            }
            ToGame::CloseScreen { id } => self.close_screen(id, false),
            ToGame::PlaceRecipe { id, window, display, max } => {
                let Some(p) = self.players.get_mut(&id) else { return };
                if p.dead || p.gamemode == 3 || window != p.menu.window {
                    return;
                }
                let Some(d) = recipe::recipes().displays.get(display as usize) else { return };
                if !p.book.known.contains(&d.recipe) {
                    return;
                }
                let (ghost, drops) = p.view().place_recipe(d.recipe, max);
                if ghost {
                    p.send(Event::GhostRecipe { window, display });
                }
                for s in drops {
                    self.throw_from(id, s, false);
                }
            }
            ToGame::BookSettings { id, book, open, filtering } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if let Some(b) = p.book.settings.get_mut(book as usize) {
                        *b = [open, filtering];
                    }
                }
            }
            ToGame::RecipeSeen { id, display } => {
                if let (Some(p), Some(d)) = (self.players.get_mut(&id), recipe::recipes().displays.get(display as usize)) {
                    p.book.highlight.remove(&d.recipe);
                }
            }
            ToGame::CreativeSet { id, slot, item } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if p.gamemode != 1 {
                        return;
                    }
                    match slot {
                        Some(i) if (i as usize) < inventory::SIZE && i as usize != inventory::RESULT => p.inv.set(i as usize, item),
                        Some(_) => {}
                        None => {
                            if !item.is_empty() {
                                self.throw_from(id, item, false);
                            }
                        }
                    }
                }
            }
            ToGame::PickBlock { id, x, y, z } => self.pick_block(id, x, y, z),
            ToGame::Attack { id, target } => self.attack(id, target),
            ToGame::Sprint { id, on } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.sprinting = on;
                }
            }
            ToGame::Respawn { id } => self.respawn(id),
            ToGame::Save { reply } => {
                self.save_all_blocking();
                let _ = reply.send(());
            }
        }
        // Inventory, health and equipment changes go out right away, not at the next tick.
        self.flush();
    }

    #[allow(clippy::too_many_arguments)]
    fn join(&mut self, uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, saved: Option<crate::nbt::Compound>, tx: EventTx, reply: oneshot::Sender<Result<JoinInfo, String>>) {
        // Same account again (reconnect after a crash): the new login wins, like vanilla, and
        // keeps the old session's unsaved state.
        let mut saved = saved;
        let stale: Vec<i32> = self.players.values().filter(|p| p.snap.uuid == uuid || *p.snap.name == *name).map(|p| p.snap.id).collect();
        for old in stale {
            if let Some(p) = self.players.remove(&old) {
                log::info!("{} logged in again; dropping the old connection", p.snap.name);
                if p.snap.uuid == uuid {
                    saved = Some(p.to_nbt());
                }
                self.save_player(&p);
                self.broadcast(Event::PlayerLeft { id: old, uuid: p.snap.uuid });
            }
        }
        if self.players.len() >= self.s.max_players {
            let _ = reply.send(Err("The server is full".into()));
            return;
        }
        let id = self.alloc_id();
        let (sx, sy, sz) = self.world.spawn;
        let spawn = Pos { x: sx, y: sy, z: sz, yaw: 0.0, pitch: 0.0, on_ground: true };
        let snap = PlayerSnapshot { id, uuid, name: name.clone(), edition, pos: spawn, properties, bedrock, equipment: Arc::new(Default::default()) };
        let mut p = Player::new(snap, tx, self.s.gamemode);
        if let Some(c) = saved {
            if let Some(pos) = p.load_nbt(c) {
                p.snap.pos = pos;
            }
        }
        p.last_held = (p.inv.selected, p.inv.held().id);
        p.snap.equipment = Arc::new(p.equipment());
        let others = self.players.values().map(|o| o.snap.clone()).collect();
        let entities = self.entities.iter().map(|(&eid, e)| e.snapshot(eid)).collect();
        let info = JoinInfo { id, spawn: p.snap.pos, gamemode: p.gamemode, others, entities };
        self.broadcast(Event::PlayerJoined(p.snap.clone()));
        self.broadcast(Event::Chat(format!("§e{name} joined the game").into()));
        log::info!("{name} joined ({edition:?}, entity {id}); {} online", self.players.len() + 1);
        if reply.send(Ok(info)).is_err() {
            return;
        }
        // Initial state, sent after the connection has its join reply.
        p.inv.all_dirty();
        p.health_dirty = true;
        p.xp_dirty = true;
        p.send(Event::SelectSlot(p.inv.selected as u8));
        let recipes = p.book.known.iter().map(|&r| (r, p.book.highlight.contains(&r))).collect();
        p.send(Event::RecipeBook { settings: p.book.settings, recipes });
        let mut new = p.book.check_tick();
        let held: Vec<u16> = p.inv.slots.iter().filter(|s| !s.is_empty()).map(|s| s.id).collect();
        new.extend(p.book.check_inventory(&p.inv, &held));
        if !new.is_empty() {
            p.send(Event::RecipesUnlocked(new));
        }
        if p.dead {
            p.send(Event::YouDied { message: format!("{name} died").into() });
        }
        self.players.insert(id, p);
        self.online.store(self.players.len(), Ordering::Relaxed);
    }

    fn ack(&self, id: i32, seq: i32) {
        if seq > 0 {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::BlockAck(seq));
            }
        }
    }

    // ---------- movement, falling, hunger from movement ----------

    fn moved(&mut self, id: i32, pos: Pos) {
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.snap.pos == pos {
            return;
        }
        let old = p.snap.pos;
        p.snap.pos = pos;
        p.moved = true;
        self.any_moved = true;
        if !p.survival_like() {
            p.fall_distance = 0.0;
            return;
        }
        let (dx, dy, dz) = (pos.x - old.x, pos.y - old.y, pos.z - old.z);
        let horiz = (dx * dx + dz * dz).sqrt().min(10.0);
        let feet = world.get_block(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        let in_water = is_water(feet);
        if old.on_ground && !pos.on_ground && dy > 0.0 {
            p.add_exhaustion(if p.sprinting { 0.2 } else { 0.05 });
        }
        if in_water {
            p.add_exhaustion(0.01 * horiz as f32);
        } else if p.sprinting && pos.on_ground {
            p.add_exhaustion(0.1 * horiz as f32);
        }
        let climbable = tags().block("climbable").is_some_and(|t| t.contains(registry().block_index(feet)));
        if in_water || climbable || dy.abs() > 64.0 {
            p.fall_distance = 0.0;
        } else if pos.on_ground {
            let fell = std::mem::take(&mut p.fall_distance);
            if fell > 0.0 {
                let below = world.get_block(pos.x.floor() as i32, (pos.y - 0.2).floor() as i32, pos.z.floor() as i32);
                let mult = match block_extra(registry().block_index(below)).class {
                    "SlimeBlock" => 0.0,
                    "HayBlock" | "HoneyBlock" => 0.2,
                    "BedBlock" | "StrawBedBlock" => 0.5,
                    "PowderSnowBlock" => 0.0,
                    _ => 1.0,
                };
                let dmg = ((fell - 3.0) * mult).ceil();
                if dmg > 0.0 && self.s.fall_damage {
                    self.hurt(id, dmg as f32, DamageKind::Fall, None, fell);
                }
            }
        } else if dy < 0.0 {
            p.fall_distance -= dy;
        }
    }

    // ---------- the tick ----------

    fn run_tick(&mut self) {
        self.tick += 1;
        let ids: Vec<i32> = self.players.keys().copied().collect();
        for id in ids {
            self.tick_player(id);
        }
        self.tick_entities();
        if self.tick % 5 == 0 {
            self.check_screens();
        }
        if self.any_moved {
            self.any_moved = false;
            let moves: Vec<MoveUpdate> = self.players.values_mut().filter_map(|p| std::mem::take(&mut p.moved).then_some(MoveUpdate { id: p.snap.id, pos: p.snap.pos })).collect();
            if !moves.is_empty() {
                self.broadcast(Event::Moves(moves));
            }
        }
        if self.tick % SAVE_INTERVAL == 0 {
            for p in self.players.values() {
                self.save_player(p);
            }
        }
        self.flush();
    }

    fn tick_player(&mut self, id: i32) {
        let difficulty = self.s.difficulty;
        let regen = self.s.natural_regeneration;
        let tick = self.tick;
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead {
            p.death_ticks += 1;
            if p.death_ticks == 20 {
                // The body vanishes for everyone else.
                let ev = Arc::new(Event::EntitiesRemoved(vec![id]));
                for o in self.players.values().filter(|o| o.snap.id != id) {
                    let _ = o.tx.send(ev.clone());
                }
            }
            return;
        }
        p.attack_ticker = p.attack_ticker.saturating_add(1);
        p.invulnerable = p.invulnerable.saturating_sub(1);
        p.spawn_protection = p.spawn_protection.saturating_sub(1);
        p.xp_delay = p.xp_delay.saturating_sub(1);
        let held = (p.inv.selected, p.inv.held().id);
        if held != p.last_held {
            p.last_held = held;
            p.attack_ticker = 0;
        }
        // Boat recipes are learned by standing in water (vanilla enter_block).
        if tick % 10 == (id as u64 % 10) && p.book.wants_water() {
            let pos = p.snap.pos;
            let feet = world.get_block(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
            if registry().block_of(feet).name == "water" {
                let new = p.book.check_water();
                if !new.is_empty() {
                    p.send(Event::RecipesUnlocked(new));
                }
            }
        }

        // Mining progress: crack overlay for others, and delayed breaks.
        let mut finish_dig = None;
        if let Some((x, y, z, dstate, start, finishing, stage0)) = p.dig.as_ref().map(|d| (d.x, d.y, d.z, d.state, d.start, d.finishing, d.stage)) {
            let state = world.get_block(x, y, z);
            if state != dstate {
                p.dig = None;
            } else {
                let per_tick = destroy_progress(&world, p, state);
                let progress = per_tick * (tick - start + 1) as f32;
                let stage = ((progress * 10.0) as i32).clamp(0, 9) as i8;
                if finishing && progress >= 1.0 {
                    finish_dig = Some((x, y, z));
                } else if stage != stage0 {
                    p.dig.as_mut().unwrap().stage = stage;
                    broadcast_to(&self.players, Event::BreakProgress { by: id, x, y, z, stage, ticks: (1.0 / per_tick.max(1e-4)).ceil().min(60000.0) as u16 });
                }
            }
        }
        if let Some((x, y, z)) = finish_dig {
            self.destroy_block(id, x, y, z);
        }

        // Eating and drinking.
        let Some(p) = self.players.get_mut(&id) else { return };
        if let Some(u) = &p.using {
            let stack = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
            if stack.id != u.item {
                p.using = None;
                broadcast_to(&self.players, Event::Using { id, hand: None });
            } else {
                let info = stack.info();
                if info.consume_ticks > 0 && tick - u.start >= info.consume_ticks as u64 {
                    self.finish_using(id);
                }
            }
        }

        // Hunger and natural regeneration (vanilla FoodData.tick).
        let Some(p) = self.players.get_mut(&id) else { return };
        let mut hurt_by_hunger = false;
        if p.survival_like() {
            if p.exhaustion > 4.0 {
                p.exhaustion -= 4.0;
                if p.saturation > 0.0 {
                    p.saturation = (p.saturation - 1.0).max(0.0);
                } else if difficulty != 0 {
                    p.food = p.food.saturating_sub(1);
                }
                p.health_dirty = true;
            }
            let hurt = p.health < 20.0;
            if regen && p.saturation > 0.0 && hurt && p.food >= 20 {
                p.food_timer += 1;
                if p.food_timer >= 10 {
                    let f = p.saturation.min(6.0);
                    p.health = (p.health + f / 6.0).min(20.0);
                    p.add_exhaustion(f);
                    p.food_timer = 0;
                    p.health_dirty = true;
                }
            } else if regen && p.food >= 18 && hurt {
                p.food_timer += 1;
                if p.food_timer >= 80 {
                    p.health = (p.health + 1.0).min(20.0);
                    p.add_exhaustion(6.0);
                    p.food_timer = 0;
                    p.health_dirty = true;
                }
            } else if p.food == 0 {
                p.food_timer += 1;
                if p.food_timer >= 80 {
                    if p.health > 10.0 || difficulty == 3 || (p.health > 1.0 && difficulty == 2) {
                        hurt_by_hunger = true;
                    }
                    p.food_timer = 0;
                }
            } else {
                p.food_timer = 0;
            }
            // Peaceful: health and hunger refill on their own.
            if difficulty == 0 && regen {
                if tick % 20 == 0 && p.health < 20.0 {
                    p.health = (p.health + 1.0).min(20.0);
                    p.health_dirty = true;
                }
                if tick % 10 == 0 && p.food < 20 {
                    p.food += 1;
                    p.health_dirty = true;
                }
            }
        }
        let below_world = p.snap.pos.y < (MIN_Y - 64) as f64;
        if hurt_by_hunger {
            self.hurt(id, 1.0, DamageKind::Starve, None, 0.0);
        }
        if below_world {
            self.hurt(id, 4.0, DamageKind::Void, None, 0.0);
        }
    }

    /// Send what changed for each player: inventory slots, health, experience, and the
    /// equipment others see.
    fn flush(&mut self) {
        let mut equip = Vec::new();
        for p in self.players.values_mut() {
            if p.menu.kind != MenuKind::Inventory {
                let slots = p.menu.take_changes(&[], &p.inv);
                if !slots.is_empty() {
                    p.send(Event::ScreenSlots { window: p.menu.window, state_id: p.inv.state_id, slots });
                }
            }
            if p.inv.dirty != 0 || p.inv.cursor_dirty {
                // Vanilla's inventory_changed trigger: new items may teach recipes.
                let changed: Vec<u16> = (0..41).filter(|&i| p.inv.dirty & (1u64 << i) != 0 && !p.inv.slots[i].is_empty()).map(|i| p.inv.slots[i].id).collect();
                if !changed.is_empty() {
                    let new = p.book.check_inventory(&p.inv, &changed);
                    if !new.is_empty() {
                        p.send(Event::RecipesUnlocked(new));
                    }
                }
                let (slots, cursor) = p.inv.take_dirty();
                let slots = slots.into_iter().map(|i| (i as u8, p.inv.slots[i].clone())).collect();
                let cursor = cursor.then(|| p.inv.cursor.clone());
                p.send(Event::Inventory { slots, cursor, state_id: p.inv.state_id });
            }
            if std::mem::take(&mut p.health_dirty) {
                p.send(Event::Health { health: p.health.max(0.0), food: p.food, saturation: p.saturation });
            }
            if std::mem::take(&mut p.xp_dirty) {
                p.send(Event::Experience { progress: p.xp_progress, level: p.xp_level, total: p.xp_total });
            }
            let now = p.equipment();
            if *p.snap.equipment != now {
                p.snap.equipment = Arc::new(now);
                equip.push((p.snap.id, p.snap.equipment.clone()));
            }
        }
        for (id, equipment) in equip {
            self.broadcast(Event::Equipment { id, equipment });
        }
    }

    // ---------- mining ----------

    fn dig(&mut self, id: i32, action: Dig, x: i32, y: i32, z: i32) {
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.gamemode == 3 || !in_reach(p, x, y, z) {
            return;
        }
        let state = world.get_block(x, y, z);
        match action {
            Dig::Start => {
                if registry().info(state).has(flag::AIR) {
                    return;
                }
                if p.gamemode == 1 {
                    let held = p.inv.held().info();
                    let sword_like = held.name.ends_with("_sword") || matches!(held.name, "mace" | "trident" | "debug_stick");
                    if !sword_like {
                        self.destroy_block(id, x, y, z);
                    }
                    return;
                }
                if p.gamemode == 2 {
                    return; // adventure: only with can_break items (not yet)
                }
                let per_tick = destroy_progress(&world, p, state);
                if per_tick >= 1.0 {
                    self.destroy_block(id, x, y, z);
                } else {
                    p.dig = Some(DigState { x, y, z, state, start: self.tick, stage: -1, finishing: false });
                }
            }
            Dig::Abort => {
                if let Some(d) = p.dig.take() {
                    self.broadcast(Event::BreakProgress { by: id, x: d.x, y: d.y, z: d.z, stage: -1, ticks: 0 });
                }
            }
            Dig::Finish => {
                let Some(d) = &mut p.dig else { return };
                if (d.x, d.y, d.z) != (x, y, z) {
                    return;
                }
                let per_tick = destroy_progress(&world, p, state);
                let d = p.dig.as_mut().unwrap();
                let progress = per_tick * (self.tick - d.start + 1) as f32;
                if progress >= 0.7 {
                    self.destroy_block(id, x, y, z);
                } else {
                    d.finishing = true;
                }
            }
        }
    }

    /// A player breaks a block: drops, experience, tool wear, hunger.
    fn destroy_block(&mut self, id: i32, x: i32, y: i32, z: i32) {
        let world = self.world.clone();
        let reg = registry();
        let state = world.get_block(x, y, z);
        let Some(p) = self.players.get_mut(&id) else { return };
        if let Some(d) = p.dig.take() {
            if (d.x, d.y, d.z) != (x, y, z) || d.stage >= 0 {
                self.broadcast(Event::BreakProgress { by: id, x: d.x, y: d.y, z: d.z, stage: -1, ticks: 0 });
            }
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        if reg.info(state).has(flag::AIR) || reg.info(state).hardness < 0.0 && p.gamemode != 1 {
            return;
        }
        let survival = p.survival_like();
        let tool = p.inv.held().clone();
        let block = reg.block_index(state);
        let harvest = !reg.info(state).has(flag::REQUIRES_TOOL) || tool.info().tool.is_some_and(|t| t.correct_for_drops(block));
        let hardness = reg.info(state).hardness;
        if survival {
            p.add_exhaustion(0.005);
            if hardness != 0.0 {
                if let Some(t) = tool.info().tool {
                    if t.damage_per_block > 0 {
                        let sel = p.inv.selected;
                        damage_item(p, sel, t.damage_per_block as u16);
                    }
                }
            }
        }
        // The other half of a door, bed or tall plant goes without dropping anything.
        if let Some((ox, oy, oz)) = place::other_half(x, y, z, state) {
            let o = world.get_block(ox, oy, oz);
            if reg.block_of(o).name == reg.block_of(state).name {
                let rest = if reg.prop(o, "waterlogged") == Some("true") { ids::WATER } else { ids::AIR };
                self.set_block(ox, oy, oz, rest, false);
            }
        }
        let after = if reg.prop(state, "waterlogged") == Some("true") { ids::WATER } else { ids::AIR };
        self.set_block(x, y, z, after, true);
        self.broadcast(Event::BlockBroken { by: id, x, y, z, state });
        if survival && harvest {
            let drops = super::loot::block_drops(place::loot_half(state), Some(&tool));
            for d in drops {
                self.pop_resource(x, y, z, d);
            }
            if tool.enchantment("silk_touch") == 0 {
                let xp = ore_xp(reg.block_of(state).name);
                if xp > 0 {
                    self.award_xp([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5], xp);
                }
            }
        }
    }

    /// Set a block and run vanilla-style neighbour updates (support, connections).
    fn set_block(&mut self, x: i32, y: i32, z: i32, state: u16, update: bool) {
        if self.world.set_block(x, y, z, state).is_none() {
            return;
        }
        self.broadcast(Event::BlockChanged { x, y, z, state });
        if update {
            self.update_neighbours(x, y, z);
        }
    }

    fn update_neighbours(&mut self, x: i32, y: i32, z: i32) {
        let mut queue: VecDeque<(i32, i32, i32)> = place::DIRS.iter().map(|(dx, dy, dz)| (x + dx, y + dy, z + dz)).collect();
        let mut budget = 512;
        while let Some((nx, ny, nz)) = queue.pop_front() {
            budget -= 1;
            if budget == 0 {
                break;
            }
            let old = self.world.get_block(nx, ny, nz);
            let new = place::shape(&self.world, nx, ny, nz, old);
            if new == old {
                continue;
            }
            let gone = new == ids::AIR || (new == ids::WATER && old != ids::WATER);
            self.world.set_block(nx, ny, nz, new);
            self.broadcast(Event::BlockChanged { x: nx, y: ny, z: nz, state: new });
            if gone {
                // Lost its support: pops off as an item (vanilla `destroyBlock` with drops).
                self.broadcast(Event::BlockBroken { by: 0, x: nx, y: ny, z: nz, state: old });
                for d in super::loot::block_drops(place::loot_half(old), None) {
                    self.pop_resource(nx, ny, nz, d);
                }
            }
            for (dx, dy, dz) in place::DIRS {
                queue.push_back((nx + dx, ny + dy, nz + dz));
            }
        }
    }

    // ---------- using items ----------

    #[allow(clippy::too_many_arguments)]
    fn use_item_on(&mut self, id: i32, hand: u8, x: i32, y: i32, z: i32, face: u8, cursor: [f32; 3], sneaking: bool) {
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.gamemode == 3 || !in_reach(p, x, y, z) || face > 5 {
            return;
        }
        let c = Ctx { x, y, z, face, cursor, yaw: p.snap.pos.yaw, pitch: p.snap.pos.pitch };
        let clicked = world.get_block(x, y, z);
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let both_empty = p.inv.held().is_empty() && p.inv.slots[inventory::OFFHAND].is_empty();
        // Block interactions first (doors, gates...), unless sneaking with something in hand.
        if !sneaking || both_empty {
            if let Some(kind) = menu::screen_of(registry().block_of(clicked).name) {
                self.open_screen(id, kind, [x, y, z]);
                return;
            }
            if let Some(changes) = place::interact(&world, x, y, z, clicked, &c) {
                for (cx, cy, cz, s) in changes {
                    self.set_block(cx, cy, cz, s, true);
                }
                return;
            }
        }
        if stack.is_empty() {
            return;
        }
        let info = stack.info();
        if p.gamemode == 2 {
            return; // adventure: only with can_place_on items (not yet)
        }
        if let Some((changes, roots)) = place::tool_action(&world, x, y, z, clicked, face, info.class) {
            let survival = p.survival_like();
            if survival && info.max_damage > 0 {
                damage_item(p, slot, 1);
            }
            for (cx, cy, cz, s) in changes {
                self.set_block(cx, cy, cz, s, true);
            }
            if roots && survival {
                if let Some(id) = items::item_id("hanging_roots") {
                    self.pop_resource(x, y, z, ItemStack::new(id, 1));
                }
            }
            self.broadcast(Event::Swing { id });
            return;
        }
        if info.block == items::NONE {
            return;
        }
        let Some(changes) = place::place(&world, &c, info.block, info.wall_block, info.name) else { return };
        // Never place a solid block inside a player.
        for &(cx, cy, cz, s) in &changes {
            let reg = registry();
            let boxes = &reg.shapes[reg.info(s).shape as usize];
            if boxes.is_empty() {
                continue;
            }
            for o in self.players.values() {
                if o.dead || o.gamemode == 3 {
                    continue;
                }
                let pb = Aabb::at([o.snap.pos.x, o.snap.pos.y, o.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT);
                for b in boxes {
                    let bb = Aabb { min: [cx as f64 + b[0] as f64, cy as f64 + b[1] as f64, cz as f64 + b[2] as f64], max: [cx as f64 + b[3] as f64, cy as f64 + b[4] as f64, cz as f64 + b[5] as f64] };
                    if bb.intersects(&pb) {
                        return;
                    }
                }
            }
        }
        for (cx, cy, cz, s) in changes {
            self.set_block(cx, cy, cz, s, true);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.gamemode != 1 {
            let mut s = p.inv.slots[slot].clone();
            s.shrink(1);
            p.inv.set(slot, s);
        }
        self.broadcast(Event::Swing { id });
    }

    fn use_item(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.gamemode == 3 {
            return;
        }
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if stack.is_empty() {
            return;
        }
        let info = stack.info();
        let item = stack.id;
        if info.consume_ticks > 0 {
            if let Some(f) = &info.food {
                if !(f.always || p.food < 20 || p.gamemode == 1) {
                    return;
                }
            }
            p.using = Some(Using { hand, start: self.tick, item });
            self.broadcast(Event::Using { id, hand: Some(hand) });
        } else if info.blocks_attacks {
            p.using = Some(Using { hand, start: self.tick, item });
            self.broadcast(Event::Using { id, hand: Some(hand) });
        }
    }

    fn stop_using(&mut self, id: i32) {
        if let Some(p) = self.players.get_mut(&id) {
            if p.using.take().is_some() {
                self.broadcast(Event::Using { id, hand: None });
            }
        }
    }

    fn finish_using(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let Some(u) = p.using.take() else { return };
        let slot = if u.hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let mut stack = p.inv.slots[slot].clone();
        let info = stack.info();
        if let Some(f) = &info.food {
            p.food = (p.food as u32 + f.nutrition as u32).min(20) as u8;
            p.saturation = (p.saturation + f.saturation).clamp(0.0, p.food as f32);
            p.health_dirty = true;
        }
        if info.name == "milk_bucket" {
            // Clears effects once effects exist; the bucket comes back below.
        }
        p.send(Event::UseFinished);
        if p.gamemode != 1 {
            stack.shrink(1);
            let remainder = if !info.remainder.is_empty() {
                items::item_id(info.remainder)
            } else if info.name.ends_with("_bucket") {
                items::item_id("bucket")
            } else if info.name == "potion" || info.name == "honey_bottle" {
                items::item_id("glass_bottle")
            } else {
                None
            };
            if let Some(r) = remainder {
                let r = ItemStack::new(r, 1);
                if stack.is_empty() {
                    stack = r;
                } else {
                    let rest = p.inv.add(r);
                    if !rest.is_empty() {
                        self.players.get_mut(&id).unwrap().inv.set(slot, stack);
                        self.throw_from(id, rest, false);
                        self.broadcast(Event::Using { id, hand: None });
                        return;
                    }
                }
            }
            p.inv.set(slot, stack);
        }
        self.broadcast(Event::Using { id, hand: None });
    }

    fn pick_block(&mut self, id: i32, x: i32, y: i32, z: i32) {
        let state = self.world.get_block(x, y, z);
        let Some(item) = items::item_for_block(registry().block_index(state)) else { return };
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.gamemode == 3 || !in_reach(p, x, y, z) {
            return;
        }
        if let Some(i) = (0..9).find(|&i| p.inv.slots[i].id == item && !p.inv.slots[i].is_empty()) {
            p.inv.selected = i;
        } else if let Some(i) = (9..36).find(|&i| p.inv.slots[i].id == item && !p.inv.slots[i].is_empty()) {
            // Swap it into the hotbar (the selected slot if empty, else the first empty one).
            let target = if p.inv.held().is_empty() { p.inv.selected } else { (0..9).find(|&h| p.inv.slots[h].is_empty()).unwrap_or(p.inv.selected) };
            let (a, b) = (p.inv.slots[i].clone(), p.inv.slots[target].clone());
            p.inv.set(target, a);
            p.inv.set(i, b);
            p.inv.selected = target;
        } else if p.gamemode == 1 {
            let target = if p.inv.held().is_empty() { p.inv.selected } else { (0..9).find(|&h| p.inv.slots[h].is_empty()).unwrap_or(p.inv.selected) };
            p.inv.set(target, ItemStack::new(item, 1));
            p.inv.selected = target;
        } else {
            return;
        }
        p.send(Event::SelectSlot(p.inv.selected as u8));
    }

    // ---------- combat ----------

    fn attack(&mut self, id: i32, target: i32) {
        if id == target || !self.s.pvp {
            return;
        }
        let Some(a) = self.players.get_mut(&id) else { return };
        if a.dead || a.gamemode == 3 {
            return;
        }
        let weapon = a.inv.held().clone();
        let info = weapon.info();
        let mut damage = 1.0 + info.attack_damage;
        let sharp = weapon.enchantment("sharpness");
        let mut bonus = if sharp > 0 { 0.5 * sharp as f32 + 0.5 } else { 0.0 };
        let speed = (4.0 + info.attack_speed).max(0.1);
        let delay = 20.0 / speed;
        let scale = ((a.attack_ticker as f32 + 0.5) / delay).clamp(0.0, 1.0);
        a.attack_ticker = 0;
        damage *= 0.2 + scale * scale * 0.8;
        bonus *= scale;
        let sprint_knock = scale > 0.9 && a.sprinting;
        let crit = scale > 0.9 && a.fall_distance > 0.0 && !a.snap.pos.on_ground && !a.sprinting;
        if crit {
            damage *= 1.5;
        }
        let (apos, ayaw) = ([a.snap.pos.x, a.snap.pos.y, a.snap.pos.z], a.snap.pos.yaw);
        let knock_ench = weapon.enchantment("knockback") as f32;
        let survival = a.survival_like();
        let Some(t) = self.players.get(&target) else { return };
        if t.dead || t.gamemode == 3 {
            return;
        }
        let tp = t.snap.pos;
        let (dx, dy, dz) = (tp.x - apos[0], tp.y - apos[1], tp.z - apos[2]);
        if dx * dx + dy * dy + dz * dz > 6.0 * 6.0 {
            return; // out of reach (with room for latency)
        }
        if !self.hurt(target, damage + bonus, DamageKind::PlayerAttack, Some(id), 0.0) {
            return;
        }
        // Knockback: the base push from being hit, plus sprinting and the enchantment.
        let t = self.players.get_mut(&target).unwrap();
        let kres = (t.inv.slots[inventory::FEET..=inventory::HEAD].iter().map(|s| s.info().knockback_resistance).sum::<f32>()).clamp(0.0, 1.0) as f64;
        let mut vel = [0.0, 0.0, 0.0];
        let on_ground = tp.on_ground;
        let push = |vel: &mut [f64; 3], strength: f64, x: f64, z: f64| {
            let strength = strength * (1.0 - kres);
            if strength <= 0.0 {
                return;
            }
            let len = (x * x + z * z).sqrt().max(1e-5);
            let (vx, vz) = (x / len * strength, z / len * strength);
            *vel = [vel[0] / 2.0 - vx, if on_ground { (vel[1] / 2.0 + strength).min(0.4) } else { vel[1] }, vel[2] / 2.0 - vz];
        };
        push(&mut vel, 0.4, apos[0] - tp.x, apos[2] - tp.z);
        let extra = sprint_knock as u8 as f32 + knock_ench;
        if extra > 0.0 {
            let r = (ayaw as f64).to_radians();
            push(&mut vel, extra as f64 * 0.5, r.sin(), -r.cos());
        }
        t.send(Event::Velocity(vel));
        if crit {
            self.broadcast(Event::Crit { id: target });
        }
        let a = self.players.get_mut(&id).unwrap();
        if sprint_knock {
            a.sprinting = false;
        }
        a.add_exhaustion(0.1);
        if survival && info.weapon_damage > 0 {
            let sel = a.inv.selected;
            damage_item(a, sel, info.weapon_damage as u16);
        }
    }

    /// Damage a player. Returns whether it took effect.
    fn hurt(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>, fell: f64) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        if p.dead || amount <= 0.0 {
            return false;
        }
        let bypass = matches!(kind, DamageKind::Void | DamageKind::Kill);
        if !bypass && (!p.survival_like() || p.spawn_protection > 0) {
            return false;
        }
        let mut dealt;
        if p.invulnerable > 10 && kind != DamageKind::Kill {
            if amount <= p.last_hurt {
                return false;
            }
            dealt = amount - p.last_hurt;
            p.last_hurt = amount;
        } else {
            p.last_hurt = amount;
            p.invulnerable = 20;
            dealt = amount;
        }
        let armor_applies = matches!(kind, DamageKind::Generic | DamageKind::PlayerAttack);
        if armor_applies {
            let armor: f32 = p.inv.slots[inventory::FEET..=inventory::HEAD].iter().map(|s| s.info().armor).sum();
            let tough: f32 = p.inv.slots[inventory::FEET..=inventory::HEAD].iter().map(|s| s.info().toughness).sum();
            let f = 2.0 + tough / 4.0;
            let eff = (armor - dealt / f).clamp(armor * 0.2, 20.0);
            dealt *= 1.0 - eff / 25.0;
            // Armor wears down by a quarter of the damage, at least 1.
            let wear = ((amount / 4.0) as u16).max(1);
            for slot in inventory::FEET..=inventory::HEAD {
                if p.inv.slots[slot].info().armor > 0.0 {
                    damage_item(p, slot, wear);
                }
            }
        }
        // Protection enchantments (vanilla "enchantment protection factor", capped at 20).
        if kind != DamageKind::Void && kind != DamageKind::Kill && kind != DamageKind::Starve {
            let mut epf = 0u32;
            for slot in inventory::FEET..=inventory::HEAD {
                let s = &p.inv.slots[slot];
                epf += s.enchantment("protection") as u32;
                if kind == DamageKind::Fall {
                    epf += 3 * s.enchantment("feather_falling") as u32;
                }
            }
            dealt *= 1.0 - epf.min(20) as f32 / 25.0;
        }
        let absorbed = dealt.min(p.absorption);
        p.absorption -= absorbed;
        dealt -= absorbed;
        p.health -= dealt;
        p.health_dirty = true;
        if !matches!(kind, DamageKind::Starve | DamageKind::Void | DamageKind::Kill) {
            p.add_exhaustion(0.1);
        }
        let dead = p.health <= 0.0;
        self.broadcast(Event::Hurt { id, kind, attacker });
        if dead {
            self.die(id, kind, attacker, fell);
        }
        true
    }

    fn die(&mut self, id: i32, kind: DamageKind, attacker: Option<i32>, fell: f64) {
        let killer = attacker.and_then(|a| self.players.get(&a)).map(|a| a.snap.name.clone());
        let keep = self.s.keep_inventory;
        let Some(p) = self.players.get_mut(&id) else { return };
        // A totem of undying in either hand saves the player.
        for slot in [p.inv.selected, inventory::OFFHAND] {
            if p.inv.slots[slot].info().name == "totem_of_undying" {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
                p.health = 1.0;
                p.health_dirty = true;
                self.broadcast(Event::Crit { id });
                return;
            }
        }
        let name = p.snap.name.clone();
        let message: Arc<str> = match (kind, killer) {
            (DamageKind::Fall, _) if fell > 5.0 => format!("{name} fell from a high place"),
            (DamageKind::Fall, _) => format!("{name} hit the ground too hard"),
            (DamageKind::Void, _) => format!("{name} fell out of the world"),
            (DamageKind::Starve, _) => format!("{name} starved to death"),
            (DamageKind::PlayerAttack, Some(k)) => format!("{name} was slain by {k}"),
            (DamageKind::Kill, _) => format!("{name} was killed"),
            _ => format!("{name} died"),
        }
        .into();
        p.dead = true;
        p.death_ticks = 0;
        p.health = 0.0;
        p.dig = None;
        p.using = None;
        p.fall_distance = 0.0;
        p.health_dirty = true;
        p.send(Event::YouDied { message: message.clone() });
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let mut drops = Vec::new();
        let mut xp = 0;
        // The open screen closes: cursor and grid go back in first.
        let (back, closed) = p.close_menu();
        drops.extend(back);
        if let Some(window) = closed {
            p.send(Event::ScreenClosed { window });
        }
        if !keep {
            for i in 0..inventory::SIZE {
                if !p.inv.slots[i].is_empty() {
                    let s = std::mem::take(&mut p.inv.slots[i]);
                    p.inv.set(i, ItemStack::EMPTY);
                    if s.enchantment("vanishing_curse") == 0 {
                        drops.push(s);
                    }
                }
            }
            p.inv.all_dirty();
            xp = p.death_xp();
            p.xp_level = 0;
            p.xp_progress = 0.0;
            p.xp_total = 0;
            p.xp_dirty = true;
        }
        log::info!("{message}");
        if self.s.show_death_messages {
            self.broadcast(Event::Chat(message));
        }
        let ev = Arc::new(Event::Died { id });
        for o in self.players.values().filter(|o| o.snap.id != id) {
            let _ = o.tx.send(ev.clone());
        }
        for s in drops {
            self.throw_from(id, s, true);
        }
        if xp > 0 {
            self.award_xp(pos, xp);
        }
    }

    fn respawn(&mut self, id: i32) {
        let (sx, sy, sz) = self.world.spawn;
        let Some(p) = self.players.get_mut(&id) else { return };
        if !p.dead {
            return;
        }
        p.dead = false;
        p.health = 20.0;
        p.absorption = 0.0;
        p.food = 20;
        p.saturation = 5.0;
        p.exhaustion = 0.0;
        p.food_timer = 0;
        p.fall_distance = 0.0;
        p.invulnerable = 0;
        p.spawn_protection = 60;
        p.health_dirty = true;
        p.xp_dirty = true;
        p.inv.all_dirty();
        p.snap.pos = Pos { x: sx, y: sy, z: sz, yaw: 0.0, pitch: 0.0, on_ground: true };
        p.snap.equipment = Arc::new(p.equipment());
        p.send(Event::YouRespawned { pos: p.snap.pos });
        let snap = p.snap.clone();
        let ev = Arc::new(Event::PlayerRespawned(snap));
        for o in self.players.values().filter(|o| o.snap.id != id) {
            let _ = o.tx.send(ev.clone());
        }
    }

    // ---------- entities ----------

    fn spawn_entity(&mut self, pos: [f64; 3], vel: [f64; 3], body: Body) {
        let id = self.alloc_id();
        let e = Entity { uuid: Uuid::from_u128(fastrand::u128(..)), pos, vel, on_ground: false, age: 0, body, sent_pos: pos, sent_vel: vel };
        self.broadcast(Event::EntitySpawned(e.snapshot(id)));
        self.entities.insert(id, e);
    }

    /// Vanilla `Block.popResource`: an item at a random spot in the block, hopping up.
    fn pop_resource(&mut self, x: i32, y: i32, z: i32, stack: ItemStack) {
        if stack.is_empty() {
            return;
        }
        let pos = [x as f64 + 0.5 + rand_range(-0.25, 0.25), y as f64 + 0.5 + rand_range(-0.25, 0.25) - ITEM_SIZE / 2.0, z as f64 + 0.5 + rand_range(-0.25, 0.25)];
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
    }

    /// A player throws a stack (Q, dragging out of the inventory, or scattering on death).
    fn throw_from(&mut self, id: i32, stack: ItemStack, scatter: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let pp = p.snap.pos;
        let pos = [pp.x, pp.y + 1.62 - 0.3, pp.z];
        let vel = if scatter {
            let f = fastrand::f64() * 0.5;
            let a = fastrand::f64() * std::f64::consts::TAU;
            [-a.sin() * f, 0.2, a.cos() * f]
        } else {
            let (pitch, yaw) = ((pp.pitch as f64).to_radians(), (pp.yaw as f64).to_radians());
            let a = fastrand::f64() * std::f64::consts::TAU;
            let r = 0.02 * fastrand::f64();
            [-yaw.sin() * pitch.cos() * 0.3 + a.cos() * r, -pitch.sin() * 0.3 + 0.1 + (fastrand::f64() - fastrand::f64()) * 0.1, yaw.cos() * pitch.cos() * 0.3 + a.sin() * r]
        };
        self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 40 });
    }

    /// Experience orbs worth `amount` in total (vanilla `ExperienceOrb.award`).
    fn award_xp(&mut self, pos: [f64; 3], mut amount: i32) {
        const SIZES: [i32; 11] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];
        while amount > 0 {
            let v = *SIZES.iter().find(|&&s| amount >= s).unwrap_or(&1);
            amount -= v;
            let vel = [(fastrand::f64() * 0.2 - 0.1) * 2.0, fastrand::f64() * 0.2 * 2.0, (fastrand::f64() * 0.2 - 0.1) * 2.0];
            self.spawn_entity(pos, vel, Body::Xp { value: v as u16, count: 1 });
        }
    }

    fn tick_entities(&mut self) {
        if self.entities.is_empty() {
            return;
        }
        let world = self.world.clone();
        let tick = self.tick;
        let mut removed = Vec::new();
        let mut moved = Vec::new();
        // Nearest living player for each orb to fly to.
        let targets: Vec<(i32, [f64; 3])> = self.players.values().filter(|p| !p.dead && p.gamemode != 3).map(|p| (p.snap.id, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z])).collect();
        for (&id, e) in self.entities.iter_mut() {
            e.age += 1;
            if e.age >= DESPAWN_AGE {
                removed.push(id);
                continue;
            }
            let in_water = is_water(world.get_block(e.pos[0].floor() as i32, (e.pos[1] + 0.1).floor() as i32, e.pos[2].floor() as i32));
            match &mut e.body {
                Body::Item { pickup_delay, .. } => {
                    *pickup_delay = pickup_delay.saturating_sub(1);
                    if in_water {
                        e.vel = [e.vel[0] * 0.99, e.vel[1] + if e.vel[1] < 0.06 { 5e-4 } else { 0.0 }, e.vel[2] * 0.99];
                    } else {
                        e.vel[1] -= 0.04;
                    }
                }
                Body::Xp { .. } => {
                    if in_water {
                        e.vel = [e.vel[0] * 0.99, (e.vel[1] + 5e-4).min(0.06), e.vel[2] * 0.99];
                    } else {
                        e.vel[1] -= 0.03;
                    }
                    let mut best: Option<(f64, [f64; 3])> = None;
                    for (_, tp) in &targets {
                        let v = [tp[0] - e.pos[0], tp[1] + 0.81 - e.pos[1], tp[2] - e.pos[2]];
                        let d2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
                        if d2 < 64.0 && best.is_none_or(|(b, _)| d2 < b) {
                            best = Some((d2, v));
                        }
                    }
                    if let Some((d2, v)) = best {
                        let d = d2.sqrt().max(1e-4);
                        let k = 1.0 - d / 8.0;
                        for a in 0..3 {
                            e.vel[a] += v[a] / d * k * k * 0.1;
                        }
                    }
                }
            }
            let speed2 = e.vel[0] * e.vel[0] + e.vel[2] * e.vel[2];
            if !e.on_ground || speed2 > 1e-5 || (tick as i64 + id as i64) % 4 == 0 || matches!(e.body, Body::Xp { .. }) {
                let size = e.size();
                let b = Aabb::at(e.pos, size, size);
                let m = physics::move_box(&world, &b, e.vel);
                for a in 0..3 {
                    e.pos[a] += m.delta[a];
                }
                e.on_ground = m.on_ground;
                let mut f = 0.98;
                if e.on_ground {
                    f = physics::friction_below(&world, e.pos) as f64 * 0.98;
                }
                if m.hit[0] {
                    e.vel[0] = 0.0;
                }
                if m.hit[2] {
                    e.vel[2] = 0.0;
                }
                if m.hit[1] {
                    e.vel[1] = 0.0;
                }
                e.vel = [e.vel[0] * f, e.vel[1] * 0.98, e.vel[2] * f];
                if e.on_ground && e.vel[1] < 0.0 {
                    e.vel[1] *= -0.5;
                }
            }
            if e.pos[1] < (MIN_Y - 64) as f64 {
                removed.push(id);
                continue;
            }
            // Clients simulate entity motion themselves; send corrections once a second
            // (vanilla's update interval for items and orbs is 20 ticks).
            if (tick as i64 + id as i64) % 20 == 0 {
                let dp = (0..3).map(|a| (e.pos[a] - e.sent_pos[a]).abs()).fold(0.0, f64::max);
                let dv = (0..3).map(|a| (e.vel[a] - e.sent_vel[a]).abs()).fold(0.0, f64::max);
                if dp > 1e-3 || dv > 1e-3 {
                    e.sent_pos = e.pos;
                    e.sent_vel = e.vel;
                    moved.push((id, e.pos, e.vel));
                }
            }
        }
        for id in &removed {
            self.entities.remove(id);
        }
        if !removed.is_empty() {
            self.broadcast(Event::EntitiesRemoved(removed));
        }
        if !moved.is_empty() {
            self.broadcast(Event::EntitiesMoved(moved));
        }
        self.merge_items();
        self.pickups();
    }

    /// Nearby identical stacks combine, and so do orbs (vanilla `mergeWithNeighbours`).
    fn merge_items(&mut self) {
        if self.tick % 2 != 0 || self.entities.len() < 2 {
            return;
        }
        let ids: Vec<i32> = self.entities.keys().copied().collect();
        let mut changed = Vec::new();
        let mut removed = Vec::new();
        for (i, &a) in ids.iter().enumerate() {
            if removed.contains(&a) {
                continue;
            }
            for &b in &ids[i + 1..] {
                if removed.contains(&b) {
                    continue;
                }
                let (Some(ea), Some(eb)) = (self.entities.get(&a), self.entities.get(&b)) else { continue };
                let close = (ea.pos[0] - eb.pos[0]).abs() <= 0.5 + ea.size() && (ea.pos[2] - eb.pos[2]).abs() <= 0.5 + ea.size() && (ea.pos[1] - eb.pos[1]).abs() <= ea.size();
                if !close {
                    continue;
                }
                let merge = match (&ea.body, &eb.body) {
                    (Body::Item { stack: sa, .. }, Body::Item { stack: sb, .. }) => sa.stacks_with(sb) && sa.count as u32 + sb.count as u32 <= sa.max_stack() as u32,
                    (Body::Xp { value: va, .. }, Body::Xp { value: vb, .. }) => va == vb,
                    _ => false,
                };
                if !merge {
                    continue;
                }
                // The bigger stack absorbs the smaller.
                let count = |e: &Entity| match &e.body {
                    Body::Item { stack, .. } => stack.count as u32,
                    Body::Xp { count, .. } => *count as u32,
                };
                let (keep, gone) = if count(ea) >= count(eb) { (a, b) } else { (b, a) };
                let g = self.entities.remove(&gone).unwrap();
                let k = self.entities.get_mut(&keep).unwrap();
                k.age = k.age.min(g.age);
                match (&mut k.body, g.body) {
                    (Body::Item { stack, pickup_delay }, Body::Item { stack: s2, pickup_delay: d2 }) => {
                        stack.count += s2.count;
                        *pickup_delay = (*pickup_delay).max(d2);
                    }
                    (Body::Xp { count, .. }, Body::Xp { count: c2, .. }) => *count = count.saturating_add(c2),
                    _ => {}
                }
                changed.push(keep);
                removed.push(gone);
                if gone == a {
                    break;
                }
            }
        }
        if !removed.is_empty() {
            for id in changed {
                if let Some(e) = self.entities.get(&id) {
                    self.broadcast(Event::EntityChanged(e.snapshot(id)));
                }
            }
            self.broadcast(Event::EntitiesRemoved(removed));
        }
    }

    fn pickups(&mut self) {
        let mut removed = Vec::new();
        let mut events = Vec::new();
        for p in self.players.values_mut() {
            if p.dead || p.gamemode == 3 {
                continue;
            }
            let reach = Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT).inflate(1.0, 0.5, 1.0);
            for (&eid, e) in self.entities.iter_mut() {
                if removed.contains(&eid) {
                    continue;
                }
                let s = e.size();
                if !Aabb::at(e.pos, s, s).intersects(&reach) {
                    continue;
                }
                match &mut e.body {
                    Body::Item { stack, pickup_delay } => {
                        if *pickup_delay > 0 {
                            continue;
                        }
                        let before = stack.count;
                        let rest = p.inv.add(stack.clone());
                        let taken = before - rest.count;
                        if taken == 0 {
                            continue;
                        }
                        events.push(Event::TakeItem { collector: p.snap.id, item: eid, count: taken });
                        if rest.is_empty() {
                            removed.push(eid);
                        } else {
                            *stack = rest;
                            events.push(Event::EntityChanged(e.snapshot(eid)));
                        }
                    }
                    Body::Xp { value, count } => {
                        if p.xp_delay > 0 {
                            continue;
                        }
                        p.xp_delay = 2;
                        let v = *value as i32;
                        // Mending repairs a random damaged mending item first (2 durability per point).
                        let mut left = v;
                        let mending: Vec<usize> = (0..inventory::SIZE).filter(|&i| p.inv.slots[i].enchantment("mending") > 0 && p.inv.slots[i].damage() > 0).collect();
                        if !mending.is_empty() {
                            let i = mending[fastrand::usize(..mending.len())];
                            let mut s = p.inv.slots[i].clone();
                            let fix = (left as u16 * 2).min(s.damage());
                            s.set_damage(s.damage() - fix);
                            p.inv.set(i, s);
                            left -= fix.div_ceil(2) as i32;
                        }
                        if left > 0 {
                            p.give_xp(left);
                        }
                        events.push(Event::TakeItem { collector: p.snap.id, item: eid, count: 1 });
                        *count -= 1;
                        if *count == 0 {
                            removed.push(eid);
                        }
                    }
                }
            }
        }
        for id in &removed {
            self.entities.remove(id);
        }
        for ev in events {
            self.broadcast(ev);
        }
        if !removed.is_empty() {
            self.broadcast(Event::EntitiesRemoved(removed));
        }
    }

    // ---------- saving ----------

    fn save_player(&self, p: &Player) {
        let path = player::data_path(&self.world.dir, &p.snap.uuid);
        let data = p.to_nbt();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = player::write_file(&path, &data) {
                log::warn!("could not save {}: {e}", path.display());
            }
        });
    }

    fn save_all_blocking(&self) {
        for p in self.players.values() {
            let path = player::data_path(&self.world.dir, &p.snap.uuid);
            if let Err(e) = player::write_file(&path, &p.to_nbt()) {
                log::warn!("could not save {}: {e}", path.display());
            }
        }
    }
}

fn is_water(state: u16) -> bool {
    state == ids::WATER || registry().block_of(state).name == "water" || registry().prop(state, "waterlogged") == Some("true")
}

/// Resend a player's whole open screen (after a click the client predicted differently).
fn resync(p: &mut Player) {
    if p.menu.kind == MenuKind::Inventory {
        p.inv.all_dirty();
    } else {
        let slots = p.menu.contents(&[], &p.inv);
        p.send(Event::ScreenContent { window: p.menu.window, state_id: p.inv.state_id, slots, cursor: p.inv.cursor.clone() });
    }
}

fn in_reach(p: &Player, x: i32, y: i32, z: i32) -> bool {
    let e = p.eye();
    let (dx, dy, dz) = (x as f64 + 0.5 - e[0], y as f64 + 0.5 - e[1], z as f64 + 0.5 - e[2]);
    // Vanilla allows block_interaction_range (4.5, creative 5) + 1 + leeway for latency.
    let r = if p.gamemode == 1 { 8.0 } else { 7.0 };
    dx * dx + dy * dy + dz * dz <= r * r && y >= MIN_Y
}

/// Vanilla `BlockBehaviour.getDestroyProgress`: the fraction of a block mined per tick.
fn destroy_progress(world: &World, p: &Player, state: u16) -> f32 {
    let reg = registry();
    let info = reg.info(state);
    let hardness = info.hardness;
    if hardness < 0.0 {
        return 0.0;
    }
    if hardness == 0.0 {
        return 1.0;
    }
    let block = reg.block_index(state);
    let tool = p.inv.held();
    let t = tool.info().tool;
    let mut speed = t.map_or(1.0, |t| t.speed(block));
    if speed > 1.0 {
        let eff = tool.enchantment("efficiency") as f32;
        if eff > 0.0 {
            speed += eff * eff + 1.0;
        }
    }
    let e = p.eye();
    let head = world.get_block(e[0].floor() as i32, e[1].floor() as i32, e[2].floor() as i32);
    let aqua = p.inv.slots[inventory::HEAD].enchantment("aqua_affinity") > 0;
    if is_water(head) && !aqua {
        speed *= 0.2;
    }
    if !p.snap.pos.on_ground {
        speed /= 5.0;
    }
    let correct = !info.has(flag::REQUIRES_TOOL) || t.is_some_and(|t| t.correct_for_drops(block));
    speed / hardness / if correct { 30.0 } else { 100.0 }
}

/// Wear an item down (with Unbreaking's chance to skip), breaking it when worn out.
fn damage_item(p: &mut Player, slot: usize, amount: u16) {
    let mut s = p.inv.slots[slot].clone();
    if s.is_empty() || !s.is_damageable() || s.component("unbreakable").is_some() {
        return;
    }
    let unbreaking = s.enchantment("unbreaking") as f64;
    let armor = (inventory::FEET..=inventory::HEAD).contains(&slot);
    let mut n = 0;
    for _ in 0..amount {
        let skip = unbreaking > 0.0 && if armor { fastrand::f64() < 0.6 * unbreaking / (unbreaking + 1.0) } else { fastrand::f64() < unbreaking / (unbreaking + 1.0) };
        if !skip {
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    let d = s.damage() + n;
    if d >= s.max_damage() {
        p.inv.set(slot, ItemStack::EMPTY);
        let which = match slot {
            inventory::OFFHAND => 1,
            inventory::FEET => 2,
            inventory::LEGS => 3,
            inventory::CHEST => 4,
            inventory::HEAD => 5,
            _ => 0,
        };
        p.send(Event::ItemBroke { id: p.snap.id, slot: which });
    } else {
        s.set_damage(d);
        p.inv.set(slot, s);
    }
}

/// Experience from mining ores and sculk (vanilla `DropExperienceBlock` ranges).
fn ore_xp(name: &str) -> i32 {
    let (lo, hi) = match name.strip_prefix("deepslate_").unwrap_or(name) {
        "coal_ore" => (0, 2),
        "diamond_ore" | "emerald_ore" => (3, 7),
        "lapis_ore" | "nether_quartz_ore" => (2, 5),
        "redstone_ore" => (1, 5),
        "nether_gold_ore" => (0, 1),
        "sculk" => (1, 1),
        "sculk_catalyst" | "sculk_shrieker" | "sculk_sensor" | "calibrated_sculk_sensor" => (5, 5),
        "spawner" => (15, 43),
        _ => return 0,
    };
    fastrand::i32(lo..=hi)
}
