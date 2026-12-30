//! Commands on players and entities: gamemode, defaultgamemode, difficulty, teleport, give,
//! clear, kill, experience, effect, tag.

use super::super::travel::{Trip, Turn};
use super::*;
use crate::command::args::{Coords, ItemInput, ItemPredicate, ItemTest};
use crate::game::effect::{self, Effect};
use crate::game::mob::angle_of;
use crate::game::mob::view::Region;

/// Vanilla `CommandResponseTracker`: per-target values, reported as `.single` (naming the
/// one target) or `.multiple` (with the count).
pub(in crate::game::sim) struct Tracker {
    pub items: Vec<(i32, i32)>,
}

impl Tracker {
    pub fn new() -> Self {
        Tracker { items: Vec::new() }
    }
    pub fn track(&mut self, id: i32, v: i32) {
        self.items.push((id, v));
    }
    pub fn total(&self) -> i32 {
        self.items.iter().map(|i| i.1).sum()
    }
    /// What a command comes to that nobody hears of (`Sim::unheard`): how much it did, or that
    /// it did nothing.
    pub fn quietly(&self) -> CResult<i32> {
        match self.total() {
            0 => Err(CmdError::key("command.failed")),
            n => Ok(n),
        }
    }
    /// Targets counted: all of them, or (`nonzero`) those with a value.
    fn counted(&self, nonzero: bool) -> Vec<i32> {
        self.items.iter().filter(|i| !nonzero || i.1 != 0).map(|i| i.0).collect()
    }
}

/// Vanilla `String.format("%f")`.
pub(in crate::game::sim) fn fmt_f(v: f64) -> String {
    crate::command::snbt::java_fixed(v, 6)
}

impl Sim {
    /// Send a tracker's feedback: `single(name, total)` for one target, else
    /// `multiple(count, total)`. Fails with `zero` when nothing was counted.
    pub(in crate::game::sim) fn respond(&mut self, src: &Source, tr: &Tracker, nonzero: bool, broadcast: bool, zero: Option<&'static str>, single: impl Fn(Text, i32) -> Text, multiple: impl Fn(usize, i32) -> Text) -> CResult<i32> {
        if let Some(e) = zero
            && !tr.items.iter().any(|i| !nonzero || i.1 != 0)
        {
            return Err(CmdError::key(e));
        }
        if src.silent {
            return Ok(tr.total());
        }
        let ids = tr.counted(nonzero);
        let msg = if ids.len() == 1 { single(self.display_name(ids[0]), tr.total()) } else { multiple(ids.len(), tr.total()) };
        ok!(self, src, msg, broadcast);
        Ok(tr.total())
    }

    /// Change a player's game mode (vanilla `setGameMode`). False if it already was.
    pub(in crate::game::sim) fn set_gamemode(&mut self, id: i32, g: u8) -> bool {
        if !self.players.get(&id).is_some_and(|p| p.gamemode != g) || !self.plugin_game_mode(id, g) {
            return false;
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        let was_spectator = p.gamemode == 3;
        p.previous_gamemode = Some(p.gamemode);
        p.gamemode = g;
        p.refresh_attrs();
        p.snap.gamemode = g;
        // (`updateInvisibilityStatus`: a spectator is invisible, to itself as well.)
        p.effects_dirty |= was_spectator || g == 3;
        p.effects_again = true;
        p.end_fall();
        // `GameType.updatePlayerAbilities`: survival and adventure stop flying
        // (unless a plugin lets them), spectators fly.
        p.flying = match g {
            0 | 2 => p.flying && p.fly_allowed,
            3 => true,
            _ => p.flying,
        };
        // `isInRangeOfGround`: just above the ground they stand on it instead.
        let lands = p.flying && g != 3 && p.snap.edition == crate::game::Edition::Java;
        let lands = lands && self.just_above_ground(id);
        let Some(p) = self.players.get_mut(&id) else { return false };
        // (Vanilla forgets no digging here; a Bedrock game does not say that it stopped.)
        if p.snap.edition == crate::game::Edition::Bedrock {
            (p.dig, p.late_dig) = (None, None);
        }
        let (uuid, bedrock) = (p.snap.uuid, p.snap.edition == crate::game::Edition::Bedrock);
        p.flying &= !lands;
        p.send(Event::GameMode { mode: g, lands });
        if g == 3 {
            self.drop_shoulder_parrots(id);
            // (An open screen stays; spectators may look but not touch.)
            if bedrock {
                self.close_screen(id, true);
            }
            self.stop_riding(id);
            self.cease_using(id);
        } else if was_spectator {
            // Vanilla `setGameMode`: leaving spectator mode lets go of the camera.
            self.set_camera(id, None);
        }
        self.broadcast(Event::Cmd(Arc::new(command_out::CmdEvent::PlayerGameMode { id, uuid, gamemode: g })));
        true
    }

    pub(super) fn cmd_gamemode(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let Some(Arg::Gamemode(g)) = a.get("gamemode") else { return Err(CmdError::key("argument.gamemode.invalid")) };
        let g = *g;
        let targets = if a.has("target") { self.arg_players(a, "target", src)? } else { vec![self.source_player(src)?] };
        let mut n = 0;
        for id in targets {
            n += self.change_gamemode(src, id, g) as i32;
        }
        Ok(n)
    }

    /// `GameModeCommand.setGameMode`: and say so. False if it already was.
    pub(super) fn change_gamemode(&mut self, src: &Source, id: i32, g: u8) -> bool {
        if !self.set_gamemode(id, g) {
            return false;
        }
        let mode = gamemode_text(g);
        if src.entity == Some(id) {
            ok!(self, src, Text::tr("commands.gamemode.success.self", vec![mode]), true);
            return true;
        }
        if self.rules.bool("send_command_feedback") {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Message { text: Arc::new(Text::tr("gameMode.changed", vec![mode.clone()])), overlay: false });
            }
        }
        let name = self.display_name(id);
        ok!(self, src, Text::tr("commands.gamemode.success.other", vec![name, mode]), true);
        true
    }

    /// The source's player (`getPlayerOrException`).
    pub(in crate::game::sim) fn source_player(&self, src: &Source) -> CResult<i32> {
        src.entity.filter(|id| self.is_player(*id)).ok_or_else(|| CmdError::key("permissions.requires.player"))
    }

    /// The source's entity (`getEntityOrException`).
    pub(in crate::game::sim) fn source_entity(&self, src: &Source) -> CResult<i32> {
        src.entity.filter(|id| self.ent_level(*id).is_some()).ok_or_else(|| CmdError::key("permissions.requires.entity"))
    }

    /// Keep in flint.toml what somebody typed. Vanilla forgets a typed difficulty or default game
    /// mode when it stops, and goes back to its server.properties; what a function or a command
    /// block sets is forgotten here, too.
    fn keep_typed(&self, src: &Source, key: &str, value: &str) {
        if matches!(src.origin, Origin::Console | Origin::Rcon | Origin::Player(_)) && !src.silent {
            crate::config::save_setting(key, &crate::config::toml_string(value));
        }
    }

    pub(super) fn cmd_defaultgamemode(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let Some(Arg::Gamemode(g)) = a.get("gamemode") else { return Err(CmdError::key("argument.gamemode.invalid")) };
        let g = *g;
        self.keep_typed(src, "gamemode", crate::config::GAMEMODES[g as usize & 3]);
        let n = self.default_gamemode(g);
        ok!(self, src, Text::tr("commands.defaultgamemode.success", vec![Text::key(&format!("gameMode.{}", gamemode_key(g)))]), true);
        Ok(n)
    }

    /// Newcomers play in this mode from now on; how many were put into it (`force-gamemode`).
    pub(super) fn default_gamemode(&mut self, g: u8) -> i32 {
        self.s.gamemode = g;
        self.cmd.control.gamemode.store(g, std::sync::atomic::Ordering::Relaxed);
        self.broadcast_all(Event::Cmd(Arc::new(crate::game::command_out::CmdEvent::DefaultGameMode(g))));
        let mut n = 0;
        if self.cmd.admin.settings.force_gamemode {
            let ids: Vec<i32> = self.players.all_ids().copied().collect();
            for id in ids {
                if self.set_gamemode(id, g) {
                    n += 1;
                }
            }
        }
        n
    }

    pub(super) fn cmd_difficulty(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        const NAMES: [&str; 4] = crate::config::DIFFICULTIES;
        let path = a.path();
        let Some(&name) = path.get(1) else {
            let d = self.difficulty_of_all();
            ok!(self, src, Text::tr("commands.difficulty.query", vec![Text::key(&format!("options.difficulty.{}", NAMES[d as usize & 3]))]), false);
            return Ok(d as i32);
        };
        let d = NAMES.iter().position(|n| *n == name).unwrap_or(1) as u8;
        let text = Text::key(&format!("options.difficulty.{name}"));
        if self.difficulty_of_all() == d {
            return Err(CmdError::tr("commands.difficulty.failure", vec![text]));
        }
        self.keep_typed(src, "difficulty", name);
        // Vanilla `setDifficulty`: a hardcore world stays on hard (the reply says otherwise).
        let d = if self.cmd.admin.settings.hardcore { 3 } else { d };
        self.set_difficulty_of_all(d);
        self.tell_difficulty();
        ok!(self, src, Text::tr("commands.difficulty.success", vec![text]), true);
        Ok(0)
    }

    // ---------- teleport ----------

    /// Move a player or a mob within its level (players are told; others' clients see the
    /// move). `rot` is for players: they face that way, or as they did.
    pub(in crate::game::sim) fn teleport_ent(&mut self, id: i32, pos: [f64; 3], rot: Option<[f32; 2]>) {
        // `ServerPlayer.teleportTo` gets a sleeper up first (bed.rs).
        self.wake_up(id);
        let known = self.known_motion(id);
        if let Some(p) = self.players.get_mut(&id) {
            let mut np = p.snap.pos;
            np.x = pos[0];
            np.y = pos[1];
            np.z = pos[2];
            if let Some([yaw, pitch]) = rot {
                np.yaw = yaw;
                np.pitch = pitch.clamp(-90.0, 90.0);
            }
            p.snap.pos = np;
            p.end_fall();
            p.moved = true;
            // (What they keep is how their client moved last.)
            p.melee.server_vel = if rot.is_some() { [0.0; 3] } else { known };
            p.send(if rot.is_some() {
                Event::Teleport(np)
            } else {
                // `ServerPlayer.teleportTo(x, y, z)`: they keep their speed and turn.
                Event::TeleportBy { pos: np, by: Pos { yaw: 0.0, pitch: 0.0, ..np }, rel: KEEP_MOTION }
            });
            self.any_moved = true;
        } else {
            self.shift_mob(id, pos);
        }
    }

    /// `Entity.teleportTo` with a level: a passenger gets off first, its own passengers come
    /// along; players see through their own eyes again. Leaves the entity's old level the
    /// active one. Returns its id over there (new in another dimension, but for players).
    pub(in crate::game::sim) fn teleport_to(&mut self, id: i32, trip: &Trip) -> Option<i32> {
        self.enter_ent(id);
        if self.is_player(id) {
            self.wake_up(id);
            self.set_camera(id, None);
        }
        let there = self.travel(id, trip, false);
        if there.is_some() && self.is_player(id) {
            // `resetFlyingTicks`: who is held in the air by a pack is not thrown out for floating.
            self.cmd.conns.entry(id).or_default().above_ground = 0;
        }
        there
    }

    /// `TeleportCommand.performTeleport` (`trip.pos` is where it ends): then look at something,
    /// and stand still on the ground. (Of something that is not a player and left for another dimension, vanilla
    /// does that to the old entity: the new one falls on as it did, facing as before.)
    fn tp_one(&mut self, id: i32, trip: &Trip, look: Option<&Look>) {
        self.enter_ent(id);
        let same = self.dim() == trip.dim;
        if self.is_player(id) && !self.plugin_teleport(id, trip.dim, trip.pos, crate::plugin::TeleportCause::Command) {
            return;
        }
        // The coordinates that go by steps from where it is go to it as those steps.
        let mut trip = *trip;
        if let Some(e) = self.ent(id) {
            (0..3).filter(|&a| trip.near[a]).for_each(|a| trip.pos[a] -= e.pos[a]);
        }
        let trip = &trip;
        if self.teleport_to(id, trip).is_none() {
            return;
        }
        if self.is_player(id) {
            if let Some(l) = look {
                self.enter(trip.dim);
                self.turn_to(id, l);
            }
            if let Some(p) = self.players.get_mut(&id).filter(|p| !p.fall_flying) {
                p.melee.server_vel[1] = 0.0;
                p.stands(true, p.feet(), [0.0; 3]);
            }
            return;
        }
        if !same {
            return;
        }
        if let Some(l) = look {
            self.turn_to(id, l);
        }
        let world = self.world.clone();
        let v = Region::new(&world);
        if let Some(e) = self.entities.get_mut(&id) {
            e.vel[1] = 0.0;
            e.stands(&v);
        } else if let Some(m) = self.mob_mut(id) {
            m.vel[1] = 0.0;
            mob::motion::stands(m, &v);
            m.ai.nav.stop();
        }
    }

    /// `LookAt.perform` (in the entity's level).
    fn turn_to(&mut self, id: i32, l: &Look) {
        let Some(e) = self.ent(id) else { return };
        // `LookAt.LookAtEntity`: where the other entity is by now (it may be this one).
        let there = l.entity.and_then(|(f, eyes)| Some((self.ent_anywhere(f)?, eyes)));
        let at = there.map_or(l.at, |(f, eyes)| [f.pos[0], f.pos[1] + if eyes { f.eye } else { 0.0 }, f.pos[2]]);
        let rot = look_at([e.pos[0], e.pos[1] + if l.from_eyes { e.eye } else { 0.0 }, e.pos[2]], at);
        if let Some(p) = self.players.get_mut(&id) {
            p.faces(rot);
            p.send(Event::LookAt { pos: p.snap.pos, from_eyes: l.from_eyes, at, entity: l.entity });
            self.any_moved = true;
        } else {
            self.turn_ent(id, rot);
        }
    }

    /// The `facingEntity`/`facingAnchor` or `facingLocation` arguments, if given.
    fn arg_look(&mut self, a: &Args, src: &Source) -> CResult<Option<Look>> {
        if a.has("facingEntity") {
            let f = self.arg_entity(a, "facingEntity", src)?;
            let e = self.ent_anywhere(f).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
            let eyes = matches!(a.get("facingAnchor"), Some(Arg::Anchor(true)));
            let at = [e.pos[0], e.pos[1] + if eyes { e.eye } else { 0.0 }, e.pos[2]];
            return Ok(Some(Look { from_eyes: src.eyes, at, entity: Some((f, eyes)) }));
        }
        if a.has("facingLocation") {
            return Ok(Some(Look { from_eyes: src.eyes, at: self.arg_pos(a, "facingLocation", src)?, entity: None }));
        }
        Ok(None)
    }

    /// `/rotate`.
    pub(super) fn cmd_rotate(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = self.arg_entity(a, "target", src)?;
        let e = self.ent_anywhere(id).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
        if let Some(l) = self.arg_look(a, src)? {
            self.in_ent_level(id, |s| s.turn_to(id, &l));
        } else if let Some((yaw, pitch)) = self.arg_turns(a, src, e.rot) {
            // `Entity.forceSetRotation`.
            let rot = [yaw.of(e.rot[0]), pitch.of(e.rot[1]).clamp(-90.0, 90.0)];
            self.in_ent_level(id, |s| {
                if let Some(p) = s.players.get_mut(&id) {
                    p.faces(rot);
                    p.send(Event::Turned { pos: p.snap.pos, by: [yaw.angle(), pitch.angle()], rel: [yaw.is_by(), pitch.is_by()] });
                    s.any_moved = true;
                } else {
                    s.turn_ent(id, rot);
                }
            });
        }
        ok!(self, src, Text::tr("commands.rotate.success", vec![self.display_name(id)]), true);
        Ok(1)
    }

    /// The `rotation` argument for something facing `own`: relative angles count from the
    /// source's rotation, and go to the entity as the turn that takes.
    fn arg_turns(&self, a: &Args, src: &Source, own: [f32; 2]) -> Option<(Turn, Turn)> {
        let rot = self.arg_rot(a, "rotation", src)?;
        let Some(Arg::Rotation([y, p])) = a.get("rotation") else { return None };
        let turn = |i: usize, rel: bool| if rel { Turn::By(rot[i] - own[i]) } else { Turn::To(rot[i]) };
        Some((turn(0, y.is_rel()), turn(1, p.is_rel())))
    }

    pub(super) fn cmd_teleport(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = if a.has("targets") { self.arg_entities(a, "targets", src)? } else { vec![self.source_entity(src)?] };
        // Something that changes dimension is another entity after it.
        let first = self.name_told(targets[0], src);
        if a.has("destination") {
            let dest = self.arg_entity(a, "destination", src)?;
            for &id in &targets {
                let d = self.ent_anywhere(dest).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
                let to = self.ent_level(dest).unwrap_or(src.dim);
                self.tp_one(id, &Trip::to(to, d.pos, Some(d.rot.map(wrap_degrees))), None);
            }
            self.enter(src.dim);
            let dname = self.name_told(dest, src);
            if targets.len() == 1 {
                let n = first;
                ok!(self, src, Text::tr("commands.teleport.success.entity.single", vec![n, dname]), true);
            } else {
                ok!(self, src, Text::tr("commands.teleport.success.entity.multiple", vec![t(targets.len()), dname]), true);
            }
            return Ok(targets.len() as i32);
        }
        let Some(Arg::Pos(coords)) = a.get("location") else { return Err(CmdError::key("argument.pos.missing.double")) };
        // Relative coordinates keep the entity's speed along them.
        let relative = match coords {
            Coords::World(c) => c.map(|c| c.is_rel()),
            Coords::Local(_) | Coords::Flat(_) => [true; 3],
        };
        let pos = self.resolve_pos(coords, src);
        let look = self.arg_look(a, src)?;
        let mut n = 0;
        for &id in &targets {
            let Some(e) = self.ent_anywhere(id) else { continue };
            if !super::living::spawnable(pos.map(|v| v.floor() as i32)) {
                return Err(CmdError::key("commands.teleport.invalidPosition"));
            }
            let (yaw, pitch) = self.arg_turns(a, src, e.rot).unwrap_or((Turn::By(0.0), Turn::By(0.0)));
            let near = if self.ent_level(id) == Some(src.dim) { relative } else { [false; 3] };
            // The source's dimension (`execute in`): an entity elsewhere travels there.
            let trip = Trip { yaw: yaw.wrapped(), pitch: pitch.wrapped(), keep: relative, near, ..Trip::to(src.dim, pos, None) };
            self.tp_one(id, &trip, look.as_ref());
            n += 1;
        }
        self.enter(src.dim);
        if src.silent {
            return Ok(n);
        }
        let [x, y, z] = pos.map(|v| t(fmt_f(v)));
        if targets.len() == 1 {
            ok!(self, src, Text::tr("commands.teleport.success.location.single", vec![first, x, y, z]), true);
        } else {
            ok!(self, src, Text::tr("commands.teleport.success.location.multiple", vec![t(targets.len()), x, y, z]), true);
        }
        Ok(n)
    }

    // ---------- items ----------

    pub(super) fn cmd_give(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let Some(Arg::Item(input)) = a.get("item") else { return Err(CmdError::key("argument.item.id.invalid")) };
        let count = a.int("count").unwrap_or(1);
        let proto = input.stack(1)?;
        let max = ItemInput::most(&proto);
        if count > max * 100 {
            return Err(CmdError::tr("commands.give.failed.toomanyitems", vec![t(max * 100), self.item_display(&proto)]));
        }
        for &id in &targets {
            // Items that do not fit drop where the player is.
            self.enter_ent(id);
            // (Of nothing, nothing is added or dropped.)
            let mut remaining = if proto.is_empty() { 0 } else { count };
            while remaining > 0 {
                let size = remaining.min(max);
                remaining -= size;
                let mut stack = proto.clone();
                stack.count = size as u8;
                let Some(p) = self.players.get_mut(&id) else { break };
                let left = p.add_item(stack);
                self.tell_inventory(id);
                if left.is_empty() {
                    self.show_gift(id, proto.clone());
                    self.gift_sound(id);
                } else {
                    self.drop_gift(id, left);
                }
            }
        }
        self.enter(src.dim);
        if src.silent {
            return Ok(targets.len() as i32);
        }
        let item = self.item_display(&proto);
        if targets.len() == 1 {
            let n = self.display_name(targets[0]);
            ok!(self, src, Text::tr("commands.give.success.single", vec![t(count), item, n]), true);
        } else {
            ok!(self, src, Text::tr("commands.give.success.multiple", vec![t(count), item, t(targets.len())]), true);
        }
        Ok(targets.len() as i32)
    }

    /// An item's display name with its hover (vanilla `ItemStack.getDisplayName`): the
    /// name in brackets (italic when renamed), in its rarity's colour.
    pub(in crate::game::sim) fn item_display(&self, stack: &ItemStack) -> Text {
        let name = select::item_name(stack);
        // `Component.empty().append(getHoverName())`, plain names written as strings.
        let mut inner = crate::nbt::Compound::new();
        inner.insert("text", crate::nbt::Tag::String(String::new()));
        let extra = match name.0 {
            crate::nbt::Tag::String(s) => crate::nbt::Tag::List(8, vec![crate::nbt::Tag::String(s)]),
            other => crate::nbt::Tag::List(10, vec![crate::nbt::Tag::Compound(Text(other).into_compound())]),
        };
        inner.insert("extra", extra);
        if stack.is_empty() {
            // Nothing to show: vanilla adds the hover only for a stack that holds something,
            // and a Java client cannot read a hover that shows air (it leaves the server).
            return Text::tr("chat.square_brackets", vec![Text(crate::nbt::Tag::Compound(inner))]);
        }
        let comps = stack.components.as_deref();
        if comps.is_some_and(|c| c.get("minecraft:custom_name").is_some()) {
            inner.insert("italic", crate::nbt::Tag::Byte(1));
        }
        let name = Text(crate::nbt::Tag::Compound(inner));
        // `getRarity`: the component or the item's own, one step up when enchanted.
        let mut rarity = match comps.and_then(|c| c.get("minecraft:rarity")) {
            Some(crate::nbt::Tag::String(r)) => ["common", "uncommon", "rare", "epic"].iter().position(|x| x == r).unwrap_or(0) as u8,
            _ => crate::plugin::traits::rarity(stack).unwrap_or_else(|| default_rarity(crate::data::items::item(stack.id).name)),
        };
        let enchanted = match comps.and_then(|c| c.get("minecraft:enchantments")) {
            Some(crate::nbt::Tag::Compound(e)) => !e.compound("levels").unwrap_or(e).0.is_empty(),
            _ => false,
        };
        if enchanted {
            rarity = rarity.max(1) + 1;
            rarity = rarity.min(3);
        }
        let color = ["white", "yellow", "aqua", "light_purple"][rarity as usize];
        let mut hover = crate::nbt::Compound::new();
        hover.insert("action", crate::nbt::Tag::String("show_item".into()));
        hover.insert("id", crate::nbt::Tag::String(format!("minecraft:{}", crate::data::items::item(stack.id).name)));
        if stack.count > 1 {
            hover.insert("count", crate::nbt::Tag::Int(stack.count as i32));
        }
        if let Some(c) = &stack.components {
            hover.insert("components", crate::nbt::Tag::Compound((**c).clone()));
        }
        let mut c = Text::tr("chat.square_brackets", vec![name]).color(color).into_compound();
        c.insert("hover_event", crate::nbt::Tag::Compound(hover));
        Text(crate::nbt::Tag::Compound(c))
    }

    pub(super) fn cmd_clear(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = if a.has("targets") { self.arg_players(a, "targets", src)? } else { vec![self.source_player(src)?] };
        let pred = match a.get("item") {
            Some(Arg::ItemPred(p)) => Some(p.clone()),
            _ => None,
        };
        let max = a.int("maxCount").unwrap_or(-1);
        let counting = max == 0;
        let mut tr = Tracker::new();
        for &id in &targets {
            let Some(p) = self.players.get_mut(&id) else { continue };
            let mut removed = 0i32;
            // (Body armour and saddle come after the other hand. What the grid makes is not theirs yet.)
            use crate::game::inventory::{CRAFT, RESULT};
            let tack = p.inv.slots.len();
            for i in (0..CRAFT).chain([tack, tack + 1]).chain(CRAFT..RESULT) {
                let s = p.inv.slots.get(i).unwrap_or_else(|| &p.inv.tack[i - tack]);
                if s.is_empty() || !pred.as_ref().is_none_or(|pr| item_matches(pr, s)) {
                    continue;
                }
                // A count of 0 only counts what matches (`clearOrCountMatchingItems`).
                let take = if max <= 0 { s.count as i32 } else { (max - removed).min(s.count as i32) };
                if take <= 0 {
                    break;
                }
                removed += take;
                if counting {
                } else if i >= tack {
                    p.inv.tack[i - tack].split(take as u8);
                } else {
                    p.inv.remove(i, take as u8);
                    if p.inv.slots[i].is_empty() {
                        p.forget_worn(i);
                    }
                }
            }
            let cursor = p.inv.cursor.clone();
            if !cursor.is_empty() && pred.as_ref().is_none_or(|pr| item_matches(pr, &cursor)) && (max <= 0 || removed < max) {
                let take = if max <= 0 { cursor.count as i32 } else { (max - removed).min(cursor.count as i32) };
                removed += take;
                if !counting {
                    let mut c = cursor;
                    c.count -= take as u8;
                    p.inv.set_cursor(if c.count == 0 { ItemStack::default() } else { c });
                }
            }
            if !counting {
                p.own_grid_changed();
            }
            tr.track(id, removed);
            self.tell_inventory(id);
        }
        if self.unheard(src) {
            return tr.quietly();
        }
        if tr.total() == 0 {
            return Err(if targets.len() == 1 { CmdError::tr("clear.failed.single", vec![self.display_name(targets[0])]) } else { CmdError::tr("clear.failed.multiple", vec![t(targets.len())]) });
        }
        let key = if counting { "commands.clear.test" } else { "commands.clear.success" };
        self.respond(src, &tr, true, true, None, |n, v| Text::tr(&format!("{key}.single"), vec![t(v), n]), |c, v| Text::tr(&format!("{key}.multiple"), vec![t(v), t(c)]))
    }

    // ---------- kill, experience, effects, tags ----------

    pub(super) fn cmd_kill(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = if a.has("targets") { self.arg_entities(a, "targets", src)? } else { vec![self.source_entity(src)?] };
        let mut tr = Tracker::new();
        // Removed world entities by level (each level's players are told).
        let mut gone: Vec<Vec<i32>> = Dim::every().map(|_| Vec::new()).collect();
        // Vanilla names the (now removed) entity object: keep the name before it goes.
        let first = (targets.len() == 1 && !src.silent).then(|| self.display_name(targets[0]));
        for &id in &targets {
            // Each entity dies in its own level.
            self.enter_ent(id);
            if self.is_player(id) {
                self.hurt(id, f32::MAX, DamageKind::Kill, None, 0.0);
            } else if self.mob(id).is_some() {
                self.hurt_mob(id, f32::MAX, DamageKind::Kill, None);
                self.scores_killed(id);
            } else if let Some(e) = self.remove_light(id) {
                self.game_event(GameEvent::EntityDie, e.pos, GameCtx::by(id));
                gone[self.dim().index()].push(id);
                self.keep_gone(id, e);
            }
            tr.track(id, 1);
        }
        for (d, ids) in Dim::every().zip(gone) {
            if !ids.is_empty() {
                self.enter(d);
                self.broadcast(Event::EntitiesRemoved(ids));
            }
        }
        self.enter(src.dim);
        if let Some(name) = first {
            ok!(self, src, Text::tr("commands.kill.success.single", vec![name]), true);
            return Ok(1);
        }
        self.respond(src, &tr, false, true, None, |n, _| Text::tr("commands.kill.success.single", vec![n]), |c, _| Text::tr("commands.kill.success.multiple", vec![t(c)]))
    }

    pub(super) fn cmd_experience(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let op = path.get(1).copied().unwrap_or("");
        let levels = a.has("levels");
        let kind = if levels { "levels" } else { "points" };
        if op == "query" {
            let id = self.arg_player(a, "target", src)?;
            let p = &self.players[&id];
            let v = if levels { p.xp_level } else { (p.xp_progress * Player::xp_needed(p.xp_level) as f32).floor() as i32 };
            let name = self.display_name(id);
            ok!(self, src, Text::tr(&format!("commands.experience.query.{kind}"), vec![name, t(v)]), false);
            return Ok(v);
        }
        let targets = self.arg_players(a, "target", src)?;
        let amount = a.int("amount").unwrap_or(0);
        let mut tr = Tracker::new();
        for &id in &targets {
            let Some(p) = self.players.get_mut(&id) else { continue };
            let (told, was) = (!p.xp_dirty, (p.xp_level, p.xp_progress));
            let ok = match (op, levels) {
                ("add", false) => {
                    p.give_xp(amount);
                    true
                }
                ("add", true) => {
                    p.give_levels(amount);
                    true
                }
                ("set", false) => {
                    let need = Player::xp_needed(p.xp_level);
                    if amount >= need {
                        false
                    } else {
                        p.xp_progress = amount as f32 / need as f32;
                        true
                    }
                }
                _ => {
                    p.xp_level = amount.max(0);
                    true
                }
            };
            // (A client hears of what is new to it.)
            p.xp_dirty = !told || if op == "add" { amount != 0 } else { was != (p.xp_level, p.xp_progress) };
            tr.track(id, ok as i32);
        }
        let zero = (op == "set" && !levels).then_some("commands.experience.set.points.invalid");
        self.respond(src, &tr, true, true, zero, |n, _| Text::tr(&format!("commands.experience.{op}.{kind}.success.single"), vec![t(amount), n]), |c, _| Text::tr(&format!("commands.experience.{op}.{kind}.success.multiple"), vec![t(amount), t(c)]))
    }

    pub(super) fn cmd_effect(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let give = path.get(1) == Some(&"give");
        let effects: Option<Vec<u8>> = match a.get("effect") {
            None => None,
            Some(Arg::Id(id)) => Some(effect::by_name(crate::command::reader::short_id(id)).into_iter().collect()),
            Some(Arg::TagId(tag)) => Some(effect_tag(tag)),
            _ => Some(Vec::new()),
        };
        if give {
            let targets = self.arg_entities(a, "targets", src)?;
            let list = effects.unwrap_or_default();
            if list.is_empty() {
                return Err(CmdError::key("commands.effect.no_effects"));
            }
            let infinite = a.has("infinite");
            let secs = a.int("seconds");
            let amp = a.int("amplifier").unwrap_or(0).clamp(0, 255) as u8;
            let hide = a.bool("hideParticles").unwrap_or(false);
            let mut tr = Tracker::new();
            for &id in &targets {
                self.enter_ent(id);
                let mut added = 0;
                for &e in &list {
                    let instant = effect::is_instant(e);
                    let duration = if infinite { -1 } else if let Some(s) = secs { if instant { s } else { s * 20 } } else if instant { 1 } else { 600 };
                    let mut eff = Effect::new(e, duration, amp);
                    (eff.particles, eff.icon) = (!hide, !hide);
                    let took = if self.is_player(id) { self.add_effect_from(id, eff, src.entity) } else { self.mob_add_effect(id, eff, src.entity) };
                    added += took as i32;
                }
                tr.track(id, added);
            }
            self.enter(src.dim);
            let n = list.len();
            if tr.total() == 0 {
                return Err(if targets.len() == 1 { CmdError::tr("commands.effect.give.failed.single", vec![t(n), self.display_name(targets[0])]) } else { CmdError::tr("commands.effect.give.failed.multiple", vec![t(n), t(targets.len())]) });
            }
            return self.respond(src, &tr, true, true, None, |nm, v| Text::tr("commands.effect.give.success.single", vec![t(v), nm]), |c, v| Text::tr("commands.effect.give.success.multiple", vec![t(v), t(c)]));
        }
        let targets = if a.has("targets") { self.arg_entities(a, "targets", src)? } else { vec![self.source_entity(src)?] };
        let mut tr = Tracker::new();
        match effects {
            None => {
                for &id in &targets {
                    self.enter_ent(id);
                    let r = if self.is_player(id) { self.clear_effects(id) } else { self.mob_clear_effects(id) };
                    tr.track(id, r as i32);
                }
                self.enter(src.dim);
                self.respond(src, &tr, true, true, Some("commands.effect.clear.everything.failed"), |n, _| Text::tr("commands.effect.clear.everything.success.single", vec![n]), |c, _| Text::tr("commands.effect.clear.everything.success.multiple", vec![t(c)]))
            }
            Some(list) => {
                if list.is_empty() {
                    return Err(CmdError::key("commands.effect.no_effects"));
                }
                for &id in &targets {
                    self.enter_ent(id);
                    let mut n = 0;
                    for &e in &list {
                        if if self.is_player(id) { self.remove_effect(id, e) } else { self.mob_remove_effect(id, e) } {
                            n += 1;
                        }
                    }
                    tr.track(id, n);
                }
                self.enter(src.dim);
                if self.unheard(src) {
                    return tr.quietly();
                }
                if tr.total() == 0 {
                    return Err(if targets.len() == 1 { CmdError::tr("commands.effect.clear.specific.failed.single", vec![self.display_name(targets[0])]) } else { CmdError::tr("commands.effect.clear.specific.failed.multiple", vec![t(targets.len())]) });
                }
                self.respond(src, &tr, true, true, None, |n, v| Text::tr("commands.effect.clear.specific.success.single", vec![t(v), n]), |c, v| Text::tr("commands.effect.clear.specific.success.multiple", vec![t(v), t(c)]))
            }
        }
    }

    pub(super) fn cmd_tag(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let op = path.get(2).copied().unwrap_or("");
        let name = a.str("name").unwrap_or("");
        let targets = if op == "remove" && self.unheard(src) { self.arg_tagged(a, "targets", src, name)? } else { self.arg_entities(a, "targets", src)? };
        let mut tr = Tracker::new();
        if matches!(op, "add" | "remove") {
            let on = op == "add";
            let mobs = if targets.len() > 1 { self.mobs.list.set_tags(&targets, name, on) } else { Vec::new() };
            for (i, &id) in targets.iter().enumerate() {
                let changed = mobs.get(i).copied().flatten().unwrap_or_else(|| self.set_ent_tag(id, name, on));
                tr.track(id, changed as i32);
            }
        }
        match op {
            "add" => {
                self.respond(src, &tr, true, true, Some("commands.tag.add.failed"), |n, _| Text::tr("commands.tag.add.success.single", vec![t(name), n]), |c, _| Text::tr("commands.tag.add.success.multiple", vec![t(name), t(c)]))
            }
            "remove" => {
                self.respond(src, &tr, true, true, Some("commands.tag.remove.failed"), |n, _| Text::tr("commands.tag.remove.success.single", vec![t(name), n]), |c, _| Text::tr("commands.tag.remove.success.multiple", vec![t(name), t(c)]))
            }
            _ => {
                let mut all: Vec<Arc<str>> = Vec::new();
                for &id in &targets {
                    let tags = self.in_ent_level(id, |s| s.ent_tags(id).into_owned());
                    // (Only those with tags count: a lone entity without any is "0 entities".)
                    tr.track(id, tags.len() as i32);
                    for tag in tags {
                        if !all.contains(&tag) {
                            all.push(tag);
                        }
                    }
                }
                if all.is_empty() {
                    self.respond(src, &tr, true, false, None, |n, _| Text::tr("commands.tag.list.single.empty", vec![n]), |c, _| Text::tr("commands.tag.list.multiple.empty", vec![t(c)]))?;
                } else {
                    let list = Text::name_list(all.iter().map(|t| t.to_string()).collect());
                    self.respond(src, &tr, true, false, None, |n, _| Text::tr("commands.tag.list.single.success", vec![n, t(all.len()), list.clone()]), |c, _| Text::tr("commands.tag.list.multiple.success", vec![t(c), t(all.len()), list.clone()]))?;
                }
                Ok(all.len() as i32)
            }
        }
    }
}

/// `Relative.DELTA` and `Relative.ROTATION`: a teleport that leaves speed and turn alone.
pub(in crate::game::sim) const KEEP_MOTION: u16 = 0x1f8;
/// `Relative.ROTATION`: a teleport that leaves the turn alone.
pub(in crate::game::sim) const KEEP_TURN: u16 = 0x18;

/// Something to turn to (`LookAt`).
struct Look {
    /// From the entity's eyes (`execute anchored eyes`) or its feet.
    from_eyes: bool,
    at: [f64; 3],
    /// The entity there, and whether it is its eyes.
    entity: Option<(i32, bool)>,
}

/// Yaw and pitch looking from `from` to `to` (vanilla `lookAt`).
pub(in crate::game::sim) fn look_at(from: [f64; 3], to: [f64; 3]) -> [f32; 2] {
    let (dx, dy, dz) = (to[0] - from[0], to[1] - from[1], to[2] - from[2]);
    let h = (dx * dx + dz * dz).sqrt();
    let pitch = wrap_degrees(-angle_of(dy, h));
    let yaw = wrap_degrees(angle_of(dz, dx) - 90.0);
    [yaw, pitch]
}

/// The effects in a mob effect tag (data pack `tags/mob_effect`).
fn effect_tag(tag: &str) -> Vec<u8> {
    let path = crate::command::reader::short_id(tag);
    let Some(j) = crate::data::items::datapack_json(&format!("tags/mob_effect/{path}")) else { return Vec::new() };
    j.get("values").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_str()).filter_map(|s| effect::by_name(crate::command::reader::short_id(s))).collect()).unwrap_or_default()
}

/// `count` in an item predicate: a number or a range.
fn count_matches(want: &crate::nbt::Tag, s: &ItemStack) -> bool {
    crate::game::predicate::bounds(want).is_ok_and(|b| b.matches(s.count as f64))
}

/// Whether a stack matches an item predicate (`*`, item or tag, and component tests).
pub(in crate::game::sim) fn item_matches(p: &ItemPredicate, s: &ItemStack) -> bool {
    if s.is_empty() {
        return false;
    }
    if !p.any {
        if let Some(id) = p.item {
            if s.id != id {
                return false;
            }
        }
        if let Some(tag) = &p.tag {
            if !s.in_tag(crate::command::reader::short_id(tag)) {
                return false;
            }
        }
    }
    p.tests.iter().all(|group| {
        group.iter().any(|test| match test {
            ItemTest::Component { name, value, negate } => {
                let key = crate::command::reader::short_id(name);
                let hit = match value {
                    // (`count` is no component, but may be asked for like one.)
                    None => key == "count" || s.whole(key).is_some(),
                    Some(v) if key == "count" => count_matches(v, s),
                    Some(v) => s.whole(key).is_some_and(|have| *have == *v),
                };
                hit != *negate
            }
            ItemTest::Predicate { name, value, negate } => {
                let key = crate::command::reader::short_id(name);
                let hit = match key {
                    "count" => count_matches(value, s),
                    _ => crate::game::component_tests::component(key, value, &|k| s.whole(k)),
                };
                hit != *negate
            }
        })
    })
}

/// An item's default rarity (0 common .. 3 epic), from vanilla's item components.
fn default_rarity(item: &str) -> u8 {
    match item {
        "angler_pottery_sherd" | "archer_pottery_sherd" | "arms_up_pottery_sherd" | "blade_pottery_sherd" |
            "bolt_armor_trim_smithing_template" | "brewer_pottery_sherd" | "burn_pottery_sherd" |
            "chainmail_boots" | "chainmail_chestplate" | "chainmail_helmet" | "chainmail_leggings" |
            "coast_armor_trim_smithing_template" | "conduit" | "creeper_banner_pattern" | "creeper_head" |
            "danger_pottery_sherd" | "disc_fragment_5" | "dragon_breath" |
            "dune_armor_trim_smithing_template" | "echo_shard" | "experience_bottle" |
            "explorer_pottery_sherd" | "flow_armor_trim_smithing_template" | "flow_pottery_sherd" |
            "friend_pottery_sherd" | "goat_horn" | "guster_pottery_sherd" | "heart_of_the_sea" |
            "heart_pottery_sherd" | "heartbreak_pottery_sherd" | "host_armor_trim_smithing_template" |
            "howl_pottery_sherd" | "miner_pottery_sherd" | "mourner_pottery_sherd" | "music_disc_11" |
            "music_disc_13" | "music_disc_5" | "music_disc_blocks" | "music_disc_bounce" | "music_disc_cat" |
            "music_disc_chirp" | "music_disc_creator_music_box" | "music_disc_far" | "music_disc_flurry" |
            "music_disc_mall" | "music_disc_mellohi" | "music_disc_precipice" | "music_disc_relic" |
            "music_disc_stal" | "music_disc_strad" | "music_disc_tears" | "music_disc_wait" |
            "music_disc_ward" | "nautilus_shell" | "netherite_upgrade_smithing_template" | "ominous_bottle" |
            "piglin_banner_pattern" | "piglin_head" | "player_head" | "plenty_pottery_sherd" |
            "prize_pottery_sherd" | "raiser_armor_trim_smithing_template" | "recovery_compass" |
            "rib_armor_trim_smithing_template" | "scrape_pottery_sherd" |
            "sentry_armor_trim_smithing_template" | "shaper_armor_trim_smithing_template" |
            "sheaf_pottery_sherd" | "shelter_pottery_sherd" | "skeleton_skull" | "skull_pottery_sherd" |
            "sniffer_egg" | "snort_pottery_sherd" | "snout_armor_trim_smithing_template" |
            "tide_armor_trim_smithing_template" | "totem_of_undying" |
            "wayfinder_armor_trim_smithing_template" | "wild_armor_trim_smithing_template" | "zombie_head" => 1,
        "beacon" | "enchanted_book" | "enchanted_golden_apple" | "eye_armor_trim_smithing_template" |
            "flow_banner_pattern" | "guster_banner_pattern" | "mojang_banner_pattern" |
            "music_disc_creator" | "music_disc_lava_chicken" | "music_disc_otherside" |
            "music_disc_pigstep" | "nether_star" | "skull_banner_pattern" |
            "spire_armor_trim_smithing_template" | "trident" | "vex_armor_trim_smithing_template" |
            "ward_armor_trim_smithing_template" | "wither_skeleton_skull" => 2,
        "barrier" | "chain_command_block" | "command_block" | "command_block_minecart" | "debug_stick" |
            "dragon_egg" | "dragon_head" | "elytra" | "heavy_core" | "jigsaw" | "knowledge_book" | "light" |
            "mace" | "repeating_command_block" | "silence_armor_trim_smithing_template" | "structure_block" |
            "structure_void" | "test_block" | "test_instance_block" => 3,
        _ => 0,
    }
}
