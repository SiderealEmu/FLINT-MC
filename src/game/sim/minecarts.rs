//! Minecarts in the world: the simulation's side of `AbstractMinecart` and its kinds (the
//! carts themselves are `mob::vehicle::minecart`).
//!
//! A cart has its turn among the mobs, in the order they joined the world (`turns.rs`):
//! it rolls along its rails, then shoves the carts it touches and scoops up mobs. It sees where
//! those before it went and how fast they now roll, the way vanilla ticks one entity after
//! another; a train of carts bumping along comes out the same that way. Living things standing
//! in a cart shove it in their own turns.
//!
//! Also here: carts placed from their items and from dispensers, the carts a detector
//! rail feels, TNT carts blowing up and command block carts running their command.

use super::turns::Turns;
use super::*;
use crate::game::gameevent::GameEvent;
use crate::game::mob::scene::{Ent, Scene};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::vehicle::boat;
use crate::game::mob::vehicle::minecart::{self as mc, Cargo};
use crate::game::mob::view::Region;
use crate::game::mob::{self, Mob, SpawnReason, motion};

/// What a cart needs to know of something its reach box touches.
pub(super) struct Touched {
    pub id: i32,
    pub ty: u16,
    pub player: bool,
    pub pos: [f64; 3],
    pub bb: Aabb,
    /// Shulkers and sleepers do not push back (`Shulker.push`, `LivingEntity.push`).
    pub idle: bool,
}

impl Sim {
    /// Whom a cart can push or take in within `area` (`EntitySelector.pushableBy`), or with
    /// `carts` only the other carts there.
    pub(super) fn cart_meets(&self, scene: &Scene, m: &Mob, area: &Aabb, carts: bool) -> Vec<Touched> {
        let mut found = scene.bumped(area, m.id);
        if carts {
            found.retain(|e| e.pushable() && mc::is_minecart(e.ty));
        } else {
            let region = Region::new(&self.world);
            let team = if scene.teams().rules.is_empty() { None } else { scene.team_of(m) };
            found.retain(|e| scene.takes_shoves(e, m.pos) && !motion::climbing(e, e.pos, &region) && scene.teams().may_push(&team, &e.team));
        }
        let idle = |e: &Ent| e.ty == ty::SHULKER || e.living() && e.has(Ent::SLEEPING);
        found.into_iter().map(|e| Touched { id: e.id, ty: e.ty, player: e.player, pos: e.pos, bb: e.bb, idle: idle(e) }).collect()
    }

    /// The `minecart_improvements` experiment: its carts move by other rules, as fast as the
    /// `max_minecart_speed` game rule lets them.
    pub(super) fn cart_experiment(&self) -> Option<i32> {
        self.experimental_carts().then(|| self.rules.int("max_minecart_speed"))
    }

    /// The tick of a cart (`turns.rs`), and what it did.
    pub(super) fn tick_cart(&mut self, id: i32, t: &mut Turns) {
        let mut scene = Some(self.scene_now());
        // Out of the list while it ticks, so it can reach the other carts.
        let Some(mut m) = self.mobs.list.remove(&id) else { return };
        mc::turn_begins(&mut m);
        let intent = self.rider_intent(&m);
        let start = t.out.len();
        let alive = {
            let mut cx = t.env.cx(&t.region, scene.as_ref().expect("made just now"), &mut t.out);
            let alive = mc::tick_start(&mut m, &mut cx);
            if alive && t.experiment.is_none() {
                mc::tick_move(&mut m, &mut cx, intent);
            }
            alive
        };
        if let Some(rule) = t.experiment
            && alive
        {
            // The experiment's carts push and pick up as they go.
            scene = None;
            m = self.cart_track_tick(m, t, intent, rule);
        } else if alive {
            // (One that lava has just burned still bumps the others in this tick.)
            m = self.cart_push_and_pickup(m, scene.take().expect("still here"));
        }
        if alive && !m.removed {
            let scene = scene.unwrap_or_else(|| self.scene_now());
            let mut cx = t.env.cx(&t.region, &scene, &mut t.out);
            mc::tick_end(&mut m, &mut cx);
        }
        self.mobs.list.insert(id, m);
        self.cart_done(id, t, start);
    }

    /// The rest of the turn of a cart that has rolled among the mobs (`mob_turns`) and touches
    /// somebody now.
    pub(super) fn cart_met(&mut self, id: i32, t: &mut Turns, start: usize) {
        self.plugins.behind = crate::plugin::Behind::who(id);
        self.settle_shoves();
        let scene = self.scene_now();
        let Some(m) = self.mobs.list.remove(&id) else { return };
        let mut m = self.cart_push_and_pickup(m, scene);
        if !m.removed {
            let scene = self.scene_now();
            mc::tick_end(&mut m, &mut t.env.cx(&t.region, &scene, &mut t.out));
        }
        self.mobs.list.insert(id, m);
        self.cart_done(id, t, start);
    }

    /// The end of a cart's turn: its blast, its command, its spawner, and what it did to others
    /// (in `t.out` from `start` on).
    pub(super) fn cart_done(&mut self, id: i32, t: &mut Turns, start: usize) {
        // (A blast or a command changes blocks: nobody holds on to the old ones.)
        t.region.forget();
        self.cart_blasts(id);
        self.cart_command(id);
        self.cart_spawner(id);
        if t.out.len() > start {
            self.act_now(t);
        }
        // `MinecartHopper.tick`: after everything else, a hopper cart that is switched on takes
        // an item in.
        if self.mobs.list.get(&id).is_some_and(|m| !m.removed && mc::hopper_enabled(m)) {
            self.hopper_cart_suck(id);
        }
        t.region.forget();
    }

    /// `LivingEntity.pushEntities` -> `AbstractMinecart.push(entity)`: a mob whose box overlaps
    /// the cart shoves it away, and is shoved back a quarter as hard. (Armor stands do it by a
    /// rule of their own, `decor::stand`.)
    pub(super) fn push_cart_from(&mut self, cart: i32, by: i32) {
        let Some(at) = self.mobs.list.get(&by).filter(|m| !m.removed).map(|m| m.pos) else { return };
        let Some(back) = self.mobs.list.get_mut(&cart).filter(|m| !m.removed).and_then(|m| mc::pushed_by(m, at)) else { return };
        if let Some(m) = self.mobs.list.get_mut(&by) {
            mob::motion::nudge(m, back);
        }
    }

    /// The way the player in the cart's first seat steers (`getLastClientMoveIntent`): the
    /// keys held, turned by where the player looks.
    fn rider_intent(&self, m: &Mob) -> mc::Intent {
        use boat::key;
        let p = self.players.get(m.passengers.first()?)?;
        let k = p.ride_keys;
        let axis = |a: u8, b: u8| match (k & a != 0, k & b != 0) {
            (true, false) => 1.0_f64,
            (false, true) => -1.0,
            _ => 0.0,
        };
        let (left, forward) = (axis(key::LEFT, key::RIGHT), axis(key::UP, key::DOWN));
        // Entity.getInputVector(input, 1, yRot)
        let len2 = left * left + forward * forward;
        if len2 < 1.0e-7 {
            return None;
        }
        let (mx, mz) = if len2 > 1.0 {
            let l = len2.sqrt();
            (left / l, forward / l)
        } else {
            (left, forward)
        };
        let yaw = p.snap.pos.yaw;
        let (sin, cos) = (mob::sin(yaw * mob::DEG) as f64, mob::cos(yaw * mob::DEG) as f64);
        Some([mx * cos - mz * sin, mz * cos + mx * sin])
    }

    /// `OldMinecartBehavior.pushAndPickupEntities`: a rolling empty cart takes in the mobs
    /// it reaches and shoves what it cannot carry; any other cart only bumps carts. The
    /// cart is out of the mob list and comes back the same way.
    fn cart_push_and_pickup(&mut self, mut m: Box<Mob>, scene: Arc<Scene>) -> Box<Mob> {
        let id = m.id;
        let hit = mc::reach(&m);
        let pickup = mc::picks_up(&m);
        let found = self.cart_meets(&scene, &m, &hit, !pickup);
        drop(scene);
        // In a heap of carts everyone shoves everyone. That changes only how fast they go, which
        // the picture is told by hand: else all of them would be looked at anew at every turn.
        let mut shoves_only = self.only_touched(id);
        let mut speeds = Vec::with_capacity(if shoves_only { found.len() } else { 0 });
        for e in &found {
            let other_is_cart = mc::is_minecart(e.ty);
            if !pickup {
                // Only carts, and never the cart's own passenger.
                if !m.passengers.contains(&e.id)
                    && let Some(speed) = self.mobs.list.shove(e.id, |other| {
                        mc::push_cart(other, &mut m, false);
                        other.vel
                    })
                {
                    speeds.push((e.id, speed));
                }
                continue;
            }
            let riding = self.vehicle_of(e.id).is_some();
            if !e.player && e.ty != ty::IRON_GOLEM && !other_is_cart && m.passengers.is_empty() && !riding && !m.removed {
                // entity.startRiding(cart): the cart has to be in the world for that.
                shoves_only = false;
                self.mobs.list.insert(id, m);
                self.start_riding(e.id, id, false);
                m = self.mobs.list.remove(&id).expect("the cart was just put back");
                continue;
            }
            self.touched_pushes_cart(&mut m, e, false);
            speeds.extend(self.mobs.list.get(&e.id).map(|o| (e.id, o.vel)));
        }
        if shoves_only {
            self.were_shoved(id, speeds);
        }
        m
    }

    /// `entity.push(cart)`: something the cart ran into pushes back. Another cart shares
    /// its speed with it (`pushOtherMinecart`; `experimental`: by the experiment's rule);
    /// anything else shoves it and is shoved, each side only while it carries nobody.
    pub(super) fn touched_pushes_cart(&mut self, m: &mut Mob, e: &Touched, experimental: bool) {
        let id = m.id;
        if mc::is_minecart(e.ty) {
            self.mobs.list.shove(e.id, |other| mc::push_cart(other, m, experimental));
            return;
        }
        // AbstractBoat.push: only something no higher than the boat's bottom.
        if boat::is_boat(e.ty) && m.bb().min[1] > e.bb.min[1] {
            return;
        }
        // Entity.push(cart) as the touched entity does it: not within one stack of
        // riders, and each side moves only if it carries nobody.
        if e.idle || self.root_vehicle(e.id) == id {
            return;
        }
        let Some((theirs, ours)) = mc::entity_push(e.pos, m.pos) else { return };
        if let Some(p) = self.players.get_mut(&e.id) {
            // (Its game moves it by itself: this is the server's copy of its motion.)
            p.pushed([theirs[0], 0.0, theirs[1]]);
        } else if self.mobs.list.get(&e.id).is_some_and(|o| o.passengers.is_empty()) {
            self.mobs.list.shove(e.id, |o| motion::nudge(o, theirs));
        }
        if m.passengers.is_empty() {
            motion::nudge(m, ours);
        }
    }

    /// `MinecartTNT.explode` for every blast the cart asked for: with the `tnt_explodes`
    /// rule a blast as strong as the cart was fast, after which the cart is gone; without
    /// it a primed cart just disappears.
    pub(super) fn cart_blasts(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let Some(c) = mc::cart_mut(m) else { return };
        if c.explosions.is_empty() {
            return;
        }
        let blasts = std::mem::take(&mut c.explosions);
        let Cargo::Tnt { fuse, power, speed_factor, igniter } = c.cargo else { return };
        let allowed = self.rules.bool("tnt_explodes");
        for speed2 in blasts {
            if allowed {
                let Some(m) = self.mobs.list.get_mut(&id) else { return };
                let speed = speed2.sqrt().min(5.0);
                let strength = (power as f64 + speed_factor as f64 * m.rng.double() * 1.5 * speed) as f32;
                let at = m.pos;
                // A primed cart's blast leaves rails and what they lie on alone.
                let special = super::explosion::Special { rails_safe: fuse > -1, ..Default::default() };
                self.explode_ext(at, strength, false, super::explosion::Interaction::Tnt, Some(id), igniter, special);
                // (Only now is the cart gone: loot tables may ask about it.)
                self.mobs.list.get_mut(&id).into_iter().for_each(|m| m.removed = true);
            } else if fuse > -1
                && let Some(m) = self.mobs.list.get_mut(&id)
            {
                m.removed = true;
            }
        }
    }

    /// `MinecartSpawner.tick`: after the cart's own tick its spawner works, at the block the
    /// cart is in now.
    fn cart_spawner(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        if m.removed || m.ty != mob::types_gen::id::SPAWNER_MINECART {
            return;
        }
        let p = m.pos.map(|v| v.floor() as i32);
        self.base_spawner_tick(super::spawners::SpawnerAt::Cart(id), p);
    }

    /// `BaseCommandBlock.performCommand` for a command block cart an activator rail set
    /// off: the command runs as the cart, with the rights of a command block.
    fn cart_command(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let (pos, rot, removed) = (m.pos, [m.yaw, m.pitch], m.removed);
        let Some(c) = mc::cart_mut(m) else { return };
        if !c.run_command {
            return;
        }
        c.run_command = false;
        let Cargo::Command(cmd) = &mut c.cargo else { return };
        let now = self.world.game_time() as i64;
        if removed || now == cmd.last_execution {
            return;
        }
        let (command, track) = (cmd.command.clone(), cmd.track_output);
        // `BaseCommandBlock.performCommand`, with the cart as the command source: what it is
        // told becomes its last output, which its synced data shows on every message.
        // (successes, the new last output if it changed, whether a message told the cart)
        let (success, output, told) = if command.eq_ignore_ascii_case("Searge") {
            (1, Some(Some(crate::nbt::Tag::String("#itzlipofutzli".into()))), false)
        } else if self.rules.bool("command_blocks_work") && !command.is_empty() {
            let src = commands::Source {
                origin: commands::Origin::Block,
                level: 2,
                entity: Some(id),
                pos,
                rot,
                eyes: false,
                silent: false,
                told: Default::default(),
                dim: self.dim(),
            };
            let name = self.display_name(id);
            let (successes, out) = self.run_as_command_block(src, &command, track, name);
            let told = out.is_some();
            (successes, Some(out), told)
        } else {
            (0, None, false)
        };
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let Some(Cargo::Command(cmd)) = mc::cart_mut(m).map(|c| &mut c.cargo) else { return };
        cmd.success_count = success;
        // "Searge" returns before the time is noted.
        if !command.eq_ignore_ascii_case("Searge") {
            cmd.last_execution = if cmd.update_last_execution { now } else { -1 };
        }
        if let Some(out) = output {
            cmd.last_output = out;
        }
        if told {
            let (command, out) = (cmd.command.clone(), cmd.last_output.clone());
            mc::sync_command(m, &command, out);
        }
    }

    /// `handleSetCommandMinecart`: an operator in creative mode gives a command block cart
    /// its command; everyone watching the cart learns of it through its synced data.
    pub(super) fn set_cart_command(&mut self, player: i32, entity: i32, command: String, track_output: bool) {
        let Some(p) = self.players.get(&player) else { return };
        // canUseGameMasterBlocks
        if p.gamemode != 1 || self.cmd.admin.level(p.snap.uuid, &p.snap.name) < 2 {
            p.send(Event::Message { text: Arc::new(crate::text::Text::tr("advMode.notAllowed", Vec::new())), overlay: false });
            return;
        }
        let Some(m) = self.mobs.list.get_mut(&entity).filter(|m| !m.removed) else { return };
        let Some(Cargo::Command(cmd)) = mc::cart_mut(m).map(|c| &mut c.cargo) else { return };
        cmd.command = command.clone();
        cmd.success_count = 0;
        cmd.track_output = track_output;
        if !track_output {
            cmd.last_output = None;
        }
        let output = cmd.last_output.clone();
        let works = self.rules.bool("command_blocks_work");
        if works {
            mc::sync_command(m, &command, output);
        }
        if let Some(p) = self.players.get(&player).filter(|_| !command.is_empty()) {
            let key = if works { "advMode.setCommand.success" } else { "advMode.setCommand.disabled" };
            let text = crate::text::Text::tr(key, vec![crate::text::Text::plain(command)]);
            p.send(Event::Message { text: Arc::new(text), overlay: false });
        }
    }

    // ----- placing carts -----

    /// The cart an item stack makes (`AbstractMinecart.createMinecart`): the type its
    /// `entity_data` names (the item's own cart otherwise), with the stack's custom name
    /// and, for carts anyone may fill in, the rest of that data. Not yet in the world.
    fn cart_from_item(&mut self, stack: &ItemStack, at: [f64; 3], op: bool) -> Option<Mob> {
        let ty = match mob::from_item::data_type(stack) {
            Some(t) => t.filter(|&t| mc::is_minecart(t))?,
            None => mc::of_item(stack.info().name)?,
        };
        let mut m = Mob::new(ty, self.alloc_id(), at, SpawnReason::Dispenser);
        mob::from_item::apply_components(&mut m, stack);
        m = mob::from_item::apply_entity_data(m, stack, op);
        m.pos = at;
        m.old_pos = at;
        // `createMinecart`: with the experiment the new cart sits on its rail at once.
        if self.experimental_carts() {
            let world = self.world.clone();
            let view = mob::view::Region::new(&world);
            mob::vehicle::cart_track::place_on_rails(&mut m, &view);
        }
        Some(m)
    }

    /// Whether carts move by the `minecart_improvements` experiment's rules.
    pub(super) fn experimental_carts(&self) -> bool {
        self.s.features.has(crate::game::features::Flag::MinecartImprovements)
    }

    /// `MinecartItem.useOn`: a minecart item used on a rail sets its cart on it. Returns
    /// whether the click was the item's (a cart was placed).
    pub(super) fn use_minecart_item(&mut self, id: i32, hand: u8, p: [i32; 3]) -> bool {
        let Some(rail) = mc::rail(self.bs(p)) else { return false };
        let Some(pl) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { pl.inv.selected } else { inventory::OFFHAND };
        let stack = pl.inv.slots[slot].clone();
        let creative = pl.gamemode == 1;
        let op = self.cmd.admin.is_op(pl.snap.uuid, &pl.snap.name);
        let offset = if mc::shape::is_slope(rail.shape) { 0.5 } else { 0.0 };
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.0625 + offset, p[2] as f64 + 0.5];
        let Some(mut m) = self.cart_from_item(&stack, at, op) else { return false };
        m.data.set_cart(true, -1); // (its place on Bedrock from the start)
        // With the experiment a cart is not put where another one is.
        if self.experimental_carts() && self.mobs.carts.iter().any(|c| self.mobs.list.get(c).is_some_and(|o| !o.removed && o.bb().intersects(&m.bb()))) {
            return false;
        }
        self.add_mob(m);
        let below = self.bs([p[0], p[1] - 1, p[2]]);
        self.game_event_at(GameEvent::EntityPlace, p, super::gameevent::GameCtx { source: Some(id), state: Some(below) });
        if let Some(pl) = self.players.get_mut(&id) {
            if !creative {
                let mut s = pl.inv.slots[slot].clone();
                s.shrink(1);
                pl.inv.set(slot, s);
            }
        }
        self.swing(id);
        true
    }

    /// `PlaceMinecartDispenseBehavior`: a dispenser sets a cart on the rail in front of it,
    /// or on the rail below the air in front. Returns whether a cart was placed.
    pub(super) fn dispense_minecart(&mut self, p: [i32; 3], facing: u8, stack: &ItemStack) -> bool {
        use super::update::DOWN;
        let (dx, dy, dz) = place::DIRS[facing as usize];
        let center = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let front = [p[0] + dx, p[1] + dy, p[2] + dz];
        let front_state = self.bs(front);
        let slope = |r: mc::Rail| mc::shape::is_slope(r.shape);
        let y_offset = if let Some(r) = mc::rail(front_state) {
            if slope(r) { 0.6 } else { 0.1 }
        } else {
            if !registry().info(front_state).has(flag::AIR) {
                return false;
            }
            let Some(r) = mc::rail(self.bs([front[0], front[1] - 1, front[2]])) else { return false };
            if facing != DOWN && slope(r) { -0.4 } else { -0.9 }
        };
        let at = [center[0] + dx as f64 * 1.125, center[1].floor() + dy as f64 + y_offset, center[2] + dz as f64 * 1.125];
        let Some(m) = self.cart_from_item(stack, at, false) else { return false };
        self.add_mob(m);
        true
    }

    // ----- detector rails -----

    /// The minecarts a detector rail at `p` feels (`getInteractingMinecartOfType`), in the
    /// order they joined the world.
    pub(super) fn carts_on_detector(&self, p: [i32; 3]) -> Vec<i32> {
        let area = Aabb { min: [p[0] as f64 + 0.2, p[1] as f64, p[2] as f64 + 0.2], max: [p[0] as f64 + 0.8, p[1] as f64 + 0.8, p[2] as f64 + 0.8] };
        self.mobs.carts.iter().copied().filter(|id| self.mobs.list.get(id).is_some_and(|m| !m.removed && m.bb().intersects(&area))).collect()
    }

    /// `DetectorRailBlock.getAnalogOutputSignal` for a powered detector rail: a command
    /// block cart's success count, else how full the first cart with a chest is.
    pub(super) fn detector_signal(&mut self, p: [i32; 3]) -> i32 {
        let carts = self.carts_on_detector(p);
        for id in &carts {
            if let Some(Cargo::Command(cmd)) = self.mobs.list.get(id).and_then(|m| mc::cart(m)).map(|c| &c.cargo) {
                return cmd.success_count;
            }
        }
        for id in carts {
            if self.mobs.list.get(&id).is_some_and(|m| mob::vehicle::chest(m).is_some()) {
                self.unpack_vehicle_loot(id, None);
                if let Some(chest) = self.mobs.list.get(&id).and_then(|m| mob::vehicle::chest(m)) {
                    return mc::fullness(&chest.items);
                }
            }
        }
        0
    }
}
