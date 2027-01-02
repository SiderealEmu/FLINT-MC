//! The turns of a level's entities (`ServerLevel.tick`: `entityTickList.forEach`): mobs,
//! vehicles, shots, dropped items, orbs, falling blocks and lit TNT, all in one order, the one
//! in which they came into the world. Each sees the world, and all the others, as those before
//! it left them, and what it does (a hit, a shove, a block it breaks, a blast) is done before
//! the next one's turn.
//!
//! - Who rides something ticks right after it, and theirs after them (`tickPassenger`). When
//!   its own turn comes it does nothing, unless its mount is gone: then it gets off and ticks.
//! - Who comes into the world meanwhile ticks from the next tick on.
//!
//! Most mobs do nothing in their turn that the others could notice but move and shove. Those
//! go through one loop that lends out one mob after another (`mob_turns`), with a picture of
//! all the others that is put right after each. All else goes one by one through `turn_of`.
//! With more than one core, what these mobs do is thought ahead (`ahead.rs`), and the loop only
//! has to take it over where nothing has come between.
//! Carts nobody rides roll in that loop, too, and push each other there, until they touch
//! somebody else (`cart_met`).
//! What a turn only tells clients (sounds, particles, animations) is sent later, in order.

use super::ahead::{Ahead, Look, Taken};
use super::mobs::{Awake, Env, Known, mob_ent};
use super::projectile::Flights;
use super::sections::{aside, turn};
use super::stacks::LightPass;
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::scene::Ent;
use crate::game::mob::vehicle::minecart::{self as cart, is_minecart};
use crate::game::mob::view::Region;
use crate::game::mob::{self, Action, Mob, MobType, slot};
use std::ops::Bound;

/// What the turns of one tick share.
pub(super) struct Turns<'w> {
    pub env: Env,
    /// Read by mobs. It holds on to the chunks it has read, so it is emptied before anything
    /// that may change blocks.
    pub region: Region<'w>,
    pub awake: Awake,
    /// The `minecart_improvements` experiment is on: how fast its carts may go.
    pub experiment: Option<i32>,
    /// Each cart has its turn by itself (with the experiment, and to compare in tests).
    pub carts_apart: bool,
    pub lights: LightPass,
    /// What has been done but not told yet, and the actions of the turn that is on.
    pub out: Vec<Action>,
    pub flights: Flights,
    /// Mobs thought ahead.
    pub ahead: Ahead,
    /// Nothing listens for what is heard: a step is only a sound.
    quiet: bool,
    /// Data packs have enchantments that do something in their wearers' ticks.
    fx: bool,
    /// Players whose place among the others is still to come.
    pub asks: Asks,
}

/// Players have their turn (`ServerPlayer.tick`, `Sim::is_asked`) among the entities of their level: after
/// those that were there before them, or right after what they ride.
#[derive(Default)]
pub(super) struct Asks {
    /// After which entity, and who.
    next: VecDeque<(i32, i32)>,
    riding: Vec<i32>,
}

/// Why the loop through the mobs stops at one.
enum Stop {
    /// Its turn takes more than this loop has.
    Turn,
    /// It had its turn: there is something to do now, or it carries somebody.
    After { act: bool },
    /// A cart that has rolled and now touches somebody who is no cart. What it did begins at `start`.
    Met { start: usize },
    /// A cart that is done but for what it carries. What it did begins at `start`.
    Cart { start: usize },
}

/// Whose turns come.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Who {
    All,
    /// While the game is frozen: only what carries a player goes on (`isEntityFrozen`).
    Carrying,
    /// (Tests tick them apart.)
    #[cfg(test)]
    Lights,
    #[cfg(test)]
    Mobs,
    #[cfg(test)]
    Shots,
}

/// Whether an action only tells clients something, so that it can wait for others.
pub(super) fn only_tells(a: &Action, quiet: bool) -> bool {
    match a {
        Action::GameEvent { .. } => quiet,
        // (3: a death, which plugins hear of. 4: a strike.)
        Action::EntityEvent { event, .. } => !matches!(event, 3 | 4),
        Action::Sound { .. }
        | Action::SoundFrom { .. }
        | Action::SoundExcept { .. }
        | Action::ActorSound { .. }
        | Action::LevelEvent { .. }
        | Action::GlobalEvent { .. }
        | Action::BreakEffect { .. }
        | Action::CrackBlock { .. }
        | Action::Particle { .. }
        | Action::Particles { .. }
        | Action::LandingDust { .. }
        | Action::MooshroomPuff { .. }
        | Action::Snowflake { .. }
        | Action::BubbleBurst { .. }
        | Action::Passed { .. }
        | Action::Drank { .. }
        | Action::BedrockAttack { .. }
        | Action::Fed { .. }
        | Action::Hearts { .. }
        | Action::GoesOut { .. }
        | Action::BedrockEvent { .. }
        | Action::ActorEvent { .. }
        | Action::TeleportTrail { .. }
        | Action::Shrugged { .. }
        | Action::Overlay { .. }
        | Action::ToPlayer { .. }
        // For the server's copy of a player's motion, which only a blow reads.
        | Action::Shove { .. } => true,
        _ => false,
    }
}

impl Turns<'_> {
    /// Whether it is a cart that the loop through the mobs can let roll: nobody rides or steers
    /// it, and it stands in no portal.
    #[inline]
    fn rolls_free(&self, m: &Mob) -> bool {
        is_minecart(m.ty) && !self.carts_apart && m.vehicle.is_none() && m.passengers.is_empty() && m.portal.inside.is_none()
    }
}

impl Asks {
    /// A player who came after entity `place`. (Those with a lower place first.)
    pub(super) fn later(&mut self, place: i32, id: i32, rides: bool) {
        if rides {
            self.riding.push(id);
        } else {
            self.next.push_back((place, id));
        }
    }

    /// Whether it is time for `id`, who rides.
    pub(super) fn ridden(&mut self, id: i32) -> bool {
        let at = self.riding.iter().position(|r| *r == id);
        at.map(|i| self.riding.remove(i)).is_some()
    }

    /// A rider got off as `vehicle` had its turn, without one of their own: that comes at their own place,
    /// if this is not over.
    pub(super) fn off(&mut self, id: i32, place: i32, vehicle: i32) {
        if self.ridden(id) && place >= vehicle {
            self.next.insert(self.next.partition_point(|a| a.0 <= place), (place, id));
        }
    }
}

impl Sim {
    fn carts_apart(&self) -> bool {
        #[cfg(test)]
        if self.mobs.carts_apart {
            return true;
        }
        self.cart_experiment().is_some()
    }

    /// Every entity of the level has its turn, but for players (sim.rs).
    pub(super) fn entities_have_their_turns(&mut self, who: Who) {
        let began = std::time::Instant::now();
        let world = self.world.clone();
        let (lights, mobs) = match who {
            Who::All => (true, true),
            Who::Carrying => (false, true),
            #[cfg(test)]
            Who::Lights => (true, false),
            #[cfg(test)]
            Who::Mobs | Who::Shots => (false, true),
        };
        let mut mounts = Vec::new();
        if who == Who::Carrying {
            mounts.extend(self.players.values().filter_map(|p| p.vehicle).map(|v| self.root_vehicle(v)));
            mounts.sort_unstable();
            mounts.dedup();
        }
        let some = lights && !self.entities.is_empty();
        let mut lights = match who {
            Who::Carrying => mounts.iter().copied().filter(|m| self.entities.contains_key(m)).collect(),
            _ if lights => self.lights_to_tick(),
            _ => Vec::new(),
        };
        let newest = self.mobs.list.last_key_value().filter(|_| mobs).map_or(i32::MIN, |l| *l.0);
        // (Who is there by now has a turn in this tick, whom the players' advancements summon in the next.)
        let asks = if mobs { self.players_are_asked(who == Who::Carrying, lights.first().copied()) } else { Asks::default() };
        if mobs {
            self.stop_dead_spins();
        }
        let all = mobs && who != Who::Carrying;
        let early = if all { self.thought_meanwhile() } else { None };
        let mut t = Turns {
            env: self.mob_env(),
            region: Region::new(&world),
            awake: self.awake(),
            experiment: self.cart_experiment(),
            carts_apart: self.carts_apart(),
            lights: self.light_pass(some || !lights.is_empty()),
            out: Vec::new(),
            flights: Flights::default(),
            ahead: Ahead::new(newest, self.mobs.list.busy_ones(), &mut self.mobs.luck, early),
            quiet: self.eng.listeners.is_empty(),
            fx: crate::game::enchant_fx::any(),
            asks,
        };
        #[cfg(test)]
        let all = all && who != Who::Shots;
        if all {
            let up = self.mobs.list.rest.turns_begin(|(cx, cz)| t.awake.at(&t.region, [(cx << 4) as f64, 0.0, (cz << 4) as f64]));
            up.into_iter().for_each(|id| self.mobs.list.wake(id));
            self.wake_by_surroundings();
        }
        let outer = self.mobs.updates.replace(Vec::new());
        debug_assert!(outer.is_none());
        let (mut last, mut next) = (i32::MIN, 0);
        loop {
            if who == Who::Carrying {
                // (Around players everything is awake.)
                for id in mounts {
                    self.turn_of(id, &mut t);
                }
                break;
            }
            if self.mobs.list.rest.any_beside() || self.entities.rest.any_beside() {
                // (Something had its turn just now: whoever comes after it has his beside what it did.)
                self.wake_by_blocks();
            }
            for id in std::mem::take(&mut self.entities.rest.woken) {
                if let Err(at) = lights[next..].binary_search(&id) {
                    lights.insert(next + at, id);
                }
            }
            let light = lights.get(next).copied();
            while let Some(&(place, id)) = t.asks.next.front() {
                let upto = place.min(newest);
                if light.is_some_and(|l| l <= place) || last < upto && self.mobs.list.range((Bound::Excluded(last), Bound::Included(upto))).next().is_some() {
                    break;
                }
                t.asks.next.pop_front();
                self.entities.rest.pass(place);
                self.asked_in_turn(id, &mut t);
            }
            if !self.entities.rest.woken.is_empty() {
                continue;
            }
            let place = t.asks.next.front().map(|a| a.0);
            let upto = newest.min(light.unwrap_or(newest)).min(place.unwrap_or(newest));
            #[cfg(test)]
            if who == Who::Shots {
                // Only those.
                let Some(id) = self.mobs.list.range((Bound::Excluded(last), Bound::Unbounded)).find(|m| pj::sim_ticked(m.1.ty)).map(|m| *m.0) else { break };
                last = id;
                if id <= newest && t.awake.at(&t.region, self.mobs.list[&id].pos) {
                    self.turn_of(id, &mut t);
                }
                continue;
            }
            let stop = self.mob_turns(&mut last, upto, &mut t);
            if stop.is_none() {
                last = last.max(upto);
            }
            self.mobs.list.rest.pass(last);
            self.entities.rest.pass(last);
            match stop {
                Some(Stop::Turn) => self.turn_of(last, &mut t),
                Some(Stop::After { act }) => {
                    if act {
                        self.plugins.behind = crate::plugin::Behind::who(last);
                        self.act_now(&mut t);
                    }
                    self.riders_of(last, &mut t, 0);
                }
                Some(Stop::Met { start }) => {
                    self.cart_met(last, &mut t, start);
                    self.riders_of(last, &mut t, 0);
                }
                Some(Stop::Cart { start }) => {
                    self.plugins.behind = crate::plugin::Behind::who(last);
                    self.settle_shoves();
                    self.cart_done(last, &mut t, start);
                }
                None => {
                    let Some(id) = light.filter(|l| place.is_none_or(|p| *l <= p)) else {
                        if place.is_none() {
                            break;
                        }
                        continue;
                    };
                    next += 1;
                    self.entities.rest.pass(id);
                    #[cfg(test)]
                    if self.mobs.dice_by_turn {
                        fastrand::seed(self.tick << 32 | id as u64);
                    }
                    if self.item_rests(id, &t.lights) {
                        // (It only grew older.)
                    } else if self.mobs.stacked.contains(&id) {
                        self.turn_of(id, &mut t);
                    } else {
                        self.tick_entity(id, &mut t);
                    }
                }
            }
        }
        #[cfg(test)]
        if self.mobs.dice_by_turn {
            fastrand::seed(self.tick);
        }
        // (Whose vehicle had no turn.)
        for id in std::mem::take(&mut t.asks.riding) {
            self.asked_in_turn(id, &mut t);
        }
        self.mobs.list.rest.turns_end();
        self.entities.rest.turns_end();
        if mobs {
            self.riders_over();
            if who != Who::Carrying {
                let n = self.mobs.list.busy_ones();
                self.mobs.luck.took(began.elapsed(), n);
            }
        }
        self.settle_shoves();
        t.region.forget();
        if !t.out.is_empty() {
            let out = std::mem::take(&mut t.out);
            self.run_mob_actions(&t.env, &t.region, out);
        }
        let updates = self.mobs.updates.take().unwrap_or_default();
        if !updates.is_empty() {
            self.broadcast(Event::MobUpdates(updates.into()));
        }
        self.tell_flights(t.flights);
        if some || !lights.is_empty() {
            self.lights_ticked(t.lights);
        }
    }

    /// The turns of the mobs after `last`, up to `upto`, until one needs more than the loop
    /// has: `last` is that one then. `None`: that was all of them.
    fn mob_turns(&mut self, last: &mut i32, upto: i32, t: &mut Turns) -> Option<Stop> {
        // Those that need more: they don't need the picture lent.
        if *last >= upto {
            return None;
        }
        let mut next = self.mobs.list.busy_in(*last, upto);
        let (mut seat, mut mount) = (0, None);
        loop {
            let (id, m) = next.next()?;
            if m.removed || !t.awake.at(&t.region, m.pos) {
                *last = id;
            } else if alone(m, t.fx) && !t.rolls_free(m) {
                *last = id;
                // (Those of a model mostly come in the order of their seats.)
                if mount.is_none_or(|(v, _)| Some(v) != m.vehicle) {
                    mount = m.vehicle.and_then(|v| Some((v, self.mobs.list.get(&v)?)));
                }
                if let Some((_, v)) = mount.filter(|(id, v)| Some(*id) == m.vehicle && !v.removed) {
                    let place = if v.passengers.get(seat) == Some(&id) { Some(seat) } else { v.passengers.iter().position(|p| *p == id) };
                    if let Some(place) = place {
                        // It had its turn with its mount, or that one is still to come (`turn_of`).
                        seat = place + 1;
                        continue;
                    }
                }
                return Some(Stop::Turn);
            } else {
                break;
            }
        }
        drop(next);
        let mut kept = self.lend_picture();
        let scene = Arc::make_mut(&mut kept.scene);
        let hives = &self.eng.spawners.hive;
        let hive_full = |p: [i32; 3]| hives.get(&p).is_some_and(|h| h.full());
        let look = Look { env: &t.env, world: t.region.world(), poi: &self.mobs.poi, hive_full: &hive_full, forced: self.forced.version };
        let (mut stop, mut carried) = (None, false);
        t.ahead.go_on(look.world, &self.mobs.list);
        loop {
            let mut due = false;
            let (mut list, sections) = self.mobs.list.turns(*last, upto);
            while let Some((id, m)) = list.next() {
                if t.ahead.due(id) {
                    due = true;
                    break;
                }
                *last = id;
                let start = t.out.len();
                let awake = |pos| t.awake.at(&t.region, pos);
                let ridden;
                let mut met = false;
                match t.ahead.turn(id, m, scene, &self.mobs.shoves, &look, &mut self.mobs.luck, &mut t.out, awake) {
                    Taken::Asleep => continue,
                    // Thought ahead: the mob itself need not be looked at, which is most of the
                    // time this takes.
                    Taken::Same => {
                        sections.stayed(&mut m.listed);
                        #[cfg(test)]
                        super::ahead::nothing_new(m, scene);
                        ridden = false;
                    }
                    Taken::Now(mut ent) => {
                        sections.had_turn_at(&mut m.listed, ent.pos, &ent.bb, aside(ent.ty));
                        ent.turn = turn(&m.listed, ent.pos);
                        ridden = ent.has(Ent::RIDDEN);
                        scene.had_turn(m, ent);
                    }
                    Taken::Gone => {
                        sections.had_turn(m);
                        scene.take_out(id);
                        scene.put_kin(id, None);
                        ridden = !m.passengers.is_empty();
                    }
                    Taken::No => {
                        if m.removed || !awake(m.pos) {
                            continue;
                        }
                        if alone(m, t.fx) {
                            if !t.rolls_free(m) {
                                stop = Some(Stop::Turn);
                                break;
                            }
                            self.mobs.shoves.give(m);
                            if cart::rolls(m, &mut t.env.cx(&t.region, scene, &mut t.out)) {
                                // In a train everyone shoves everyone, which changes only how fast they go.
                                match cart::bumps(m, scene, |id| self.mobs.shoves.nudges_wait_for(id)) {
                                    Some(others) => {
                                        for (id, other) in others {
                                            self.mobs.shoves.goes_on(id, other.vel, other.force);
                                            scene.shoved(id, other.vel);
                                        }
                                        if !m.removed {
                                            cart::tick_end(m, &mut t.env.cx(&t.region, scene, &mut t.out));
                                        }
                                    }
                                    None => met = true,
                                }
                            }
                        } else {
                            self.mobs.shoves.give(m);
                            let mut cx = t.env.cx_at(&t.region, scene, &mut t.out, [m.pos[0], m.pos[2]]);
                            cx.poi = look.poi;
                            cx.hive_full = &hive_full;
                            mob::tick::tick(m, &mut cx);
                        }
                        ridden = !m.passengers.is_empty();
                        if mob::decor::display::is_inert(m.ty, m.t.base) && !ridden {
                            // (It only grew older.)
                            continue;
                        }
                        sections.had_turn(m);
                        if m.removed {
                            scene.take_out(id);
                            scene.put_kin(id, None);
                        } else {
                            let mut ent = mob_ent(m);
                            ent.turn = turn(&m.listed, m.pos);
                            scene.had_turn(m, ent);
                        }
                    }
                }
                if met {
                    stop = Some(Stop::Met { start });
                    break;
                }
                if is_minecart(m.ty) && cart::wants_more(m) {
                    stop = Some(Stop::Cart { start });
                    break;
                }
                let act = t.out.len() > start && self.mobs.shoves.collect(&mut t.out, start, t.quiet);
                if act || ridden {
                    stop = Some(Stop::After { act });
                    carried = m.passengers.iter().any(|p| self.players.contains_key(p));
                    break;
                }
            }
            if !due {
                break;
            }
            let (rules, fx) = (&t.awake.rules, t.fx);
            let has_turn = |m: &Mob, region: &Region, known: &mut Known| (!m.removed && rules.at(known, region, m.pos)).then(|| !alone(m, fx));
            t.ahead.think(*last, &mut self.mobs.list, scene, &mut self.mobs.luck, &look, has_turn);
        }
        self.keep_picture(kept, carried);
        stop
    }

    /// One entity's turn, whatever it is, and its riders'.
    fn turn_of(&mut self, id: i32, t: &mut Turns) {
        if let Some(v) = self.vehicle_of(id) {
            // (It had its turn with its mount, or that one is still to come.)
            if self.carries(v, id) {
                return;
            }
            self.stop_riding(id);
        }
        self.tick_entity(id, t);
        self.riders_of(id, t, 0);
    }

    /// `Entity.tick` of whatever `id` is, and what comes of it.
    pub(super) fn tick_entity(&mut self, id: i32, t: &mut Turns) {
        self.settle_shoves();
        t.region.forget();
        self.plugins.behind = crate::plugin::Behind::who(id);
        if self.held_by_portal(id) {
            return;
        }
        let Some(m) = self.mobs.list.get(&id) else { return self.tick_light(id, &mut t.lights) };
        if m.removed {
        } else if is_minecart(m.ty) {
            self.tick_cart(id, t);
        } else if pj::sim_ticked(m.ty) {
            self.shot_turn(id, &mut t.flights);
        } else {
            self.tick_mob(id, t);
        }
    }

    fn tick_mob(&mut self, id: i32, t: &mut Turns) {
        let mut scene = self.scene_now();
        // What it wears finds it a tick older.
        let awake = self.mobs.list.get(&id).is_some_and(|m| worn_comes_first(m, t.fx));
        if awake {
            let Some(m) = self.mobs.list.get_mut(&id) else { return };
            if !mob::tick::wakes(m, &mut t.env.cx_at(&t.region, &scene, &mut t.out, [m.pos[0], m.pos[2]])) {
                return;
            }
            drop(scene);
            self.worn_things_act(id, t.fx);
            scene = self.scene_now();
        }
        // A rider steering its mount gets the mount lent for the tick: its goals plan and move
        // with the mount's navigation (jockeys).
        let mount = self.mobs.list.get(&id).and_then(|m| m.vehicle).filter(|v| self.mobs.list.get(v).is_some_and(|v| v.controlled_by_mob && v.controller == Some(id)));
        let mut lent = mount.and_then(|v| self.mobs.list.remove(&v));
        let gear = t.fx && lent.is_none() && self.mobs.list.get(&id).is_some_and(|m| fx_gear_on(m));
        let mut start = t.out.len();
        if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed) {
            if lent.is_some() || m.controlled.is_some() {
                m.controlled = lent;
            }
            let hives = &self.eng.spawners.hive;
            let hive_full = |p: [i32; 3]| hives.get(&p).is_some_and(|h| h.full());
            let mut cx = t.env.cx_at(&t.region, &scene, &mut t.out, [m.pos[0], m.pos[2]]);
            cx.poi = &self.mobs.poi;
            cx.hive_full = &hive_full;
            let goes_on = (awake || mob::tick::wakes(m, &mut cx)) && mob::tick::begin(m, &mut cx);
            if !gear {
                if goes_on {
                    mob::tick::lives(m, &mut cx);
                }
            } else if goes_on {
                // What packs' enchantments do as soon as they are put on, or come into another place.
                if t.out.len() > start {
                    self.act_now(t);
                    start = 0;
                }
                self.fx_gear(id);
                drop(scene);
                scene = self.scene_now();
                if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed) {
                    let hives = &self.eng.spawners.hive;
                    let hive_full = |p: [i32; 3]| hives.get(&p).is_some_and(|h| h.full());
                    let mut cx = t.env.cx_at(&t.region, &scene, &mut t.out, [m.pos[0], m.pos[2]]);
                    cx.poi = &self.mobs.poi;
                    cx.hive_full = &hive_full;
                    mob::tick::lives(m, &mut cx);
                }
            }
            lent = self.mobs.list.get_mut(&id).and_then(|m| m.rare_mut()?.controlled.take());
        }
        if let Some(v) = lent {
            self.mobs.list.insert(v.id, v);
        }
        drop(scene);
        if t.fx && !gear {
            self.fx_gear(id);
        }
        if t.out.len() > start && self.mobs.shoves.collect(&mut t.out, start, t.quiet) {
            self.act_now(t);
        }
    }

    /// A player's turn among the others.
    pub(super) fn asked_in_turn(&mut self, id: i32, t: &mut Turns) {
        // (It may run functions.)
        self.act_now(t);
        self.plugins.behind = crate::plugin::Behind::who(id);
        self.is_asked(id);
        t.region.forget();
        t.quiet = self.eng.listeners.is_empty();
    }

    /// What the turns so far did, now.
    pub(super) fn act_now(&mut self, t: &mut Turns) {
        self.settle_shoves();
        t.region.forget();
        let out = std::mem::take(&mut t.out);
        self.run_mob_actions(&t.env, &t.region, out);
        t.region.forget();
        t.quiet = self.eng.listeners.is_empty();
    }

    /// Whoever was shoved moves on with it from here.
    pub(super) fn settle_shoves(&mut self) {
        // (A picture that is up to date was told already how fast carts go that were pushed.)
        let told = self.mobs.shoves.all_told() && self.mobs.kept.is_some() && self.nobody_touched();
        self.mobs.shoves.rest(&mut self.mobs.list);
        if told {
            self.picture_has_read();
        }
    }

    /// The turns of those who ride `vehicle`, which just had its own, and of theirs
    /// (`ServerLevel.tickPassenger`).
    fn riders_of(&mut self, vehicle: i32, t: &mut Turns, depth: u32) {
        if depth > 64 || self.riders(vehicle).is_empty() {
            return;
        }
        self.settle_shoves();
        let gone = self.mobs.list.get(&vehicle).map_or_else(|| !self.entities.contains_key(&vehicle), |v| v.removed);
        let riders = self.passengers_of(vehicle);
        let mut next = 0;
        while let Some(&p) = riders.get(next) {
            if !gone {
                let parts = self.parts_ride(vehicle, &riders, next, t);
                if parts > 0 {
                    next += parts;
                    continue;
                }
            }
            next += 1;
            if gone {
                // `Entity.setRemoved`: they got off as it went. Whose turn is still to come has
                // it then.
                if self.vehicle_of(p) == Some(vehicle) {
                    self.stop_riding(p);
                }
            } else if self.rider_turn(vehicle, p, t) {
                self.riders_of(p, t, depth + 1);
            }
        }
    }

    /// What the things a mob wears do at the start of its turn: boots that freeze water or
    /// speed it up on soul blocks, and what enchantments of data packs do
    /// (`EnchantmentHelper.tickEffects`).
    fn worn_things_act(&mut self, id: i32, fx: bool) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        if !m.t.has(MobType::LIVING) {
            return;
        }
        if boots_step(m) {
            self.mob_boots(id);
        }
        if fx {
            self.fx_tick(id);
        }
    }
}

/// Whether its turn takes more than the loop through the mobs has.
#[inline]
pub(super) fn alone(m: &Mob, fx: bool) -> bool {
    m.vehicle.is_some() || m.portal.inside.is_some() || is_minecart(m.ty) || pj::sim_ticked(m.ty) || worn_comes_first(m, fx)
}

/// Whether what a mob wears has something to do before the mob moves.
#[inline]
fn worn_comes_first(m: &Mob, fx: bool) -> bool {
    m.t.has(MobType::LIVING) && (boots_step(m) || fx && fx_gear_on(m))
}

/// Whether enchantments of data packs are at work on it.
#[inline]
fn fx_gear_on(m: &Mob) -> bool {
    m.t.has(MobType::LIVING) && (m.fx.is_some() || m.equipment.iter().any(crate::game::enchant_fx::has_any))
}

/// Whether its boots are on another block than last tick.
#[inline]
fn boots_step(m: &Mob) -> bool {
    (!m.equipment[slot::FEET].is_empty() || mob::kinds::sulfur_cube::minds_place(m)) && m.boots_at != Some(m.pos.map(|v| v.floor() as i32))
}
