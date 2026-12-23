//! A cart's tick in a world with the `minecart_improvements` experiment (vanilla
//! `NewMinecartBehavior.tick` and `moveAlongTrack`): the simulation's side, because every
//! move of the cart may push or pick up what it touches before the cart goes on
//! (`AbstractMinecart.move` with the experiment). What the cart works out by itself is in
//! `mob::vehicle::cart_track`.

use super::minecarts::Touched;
use super::mobs::Env;
use super::turns::Turns;
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::vehicle::cart_track::{self as ct, Iteration, TINY, V};
use crate::game::mob::vehicle::minecart::{self as mc, Intent, RailKind};
use crate::game::mob::view::{BlockView, Region};
use crate::game::mob::{Action, Cx, Mob, motion};

/// One cart's tick: the cart (out of the mob list) and what it reads and writes.
struct Run<'a, 'w> {
    sim: &'a mut Sim,
    env: &'a Env,
    region: &'a Region<'w>,
    out: &'a mut Vec<Action>,
    /// The cart; in the mob list instead only while a mob climbs in.
    m: Option<Box<Mob>>,
    intent: Intent,
    /// The `max_minecart_speed` game rule.
    rule: i32,
}

impl Sim {
    /// `NewMinecartBehavior.tick` for a cart out of the mob list: onto the rails on its first
    /// tick, gravity, then along the track. Returns the cart.
    pub(super) fn cart_track_tick(&mut self, m: Box<Mob>, t: &mut Turns, intent: Intent, rule: i32) -> Box<Mob> {
        let Turns { env, region, out, .. } = t;
        let mut run = Run { sim: self, env, region, out, m: Some(m), intent, rule };
        run.tick();
        run.m.take().expect("the cart is back after its tick")
    }

    /// `moveEntityByPiston` for the experiment's carts: they push or pick up what a piston
    /// moves them into, as on their own way (`AbstractMinecart.move`), and are off their rail.
    pub(super) fn piston_moves_cart(&mut self, id: i32, d: V) {
        let env = self.mob_env();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let first = self.limit_piston_movement(id, d);
        let Some(m) = self.mobs.list.remove(&id) else { return };
        let from = m.pos;
        let mut run = Run { sim: self, env: &env, region: &region, out: &mut out, m: Some(m), intent: None, rule: 0 };
        run.piston_step(first);
        if run.push_and_pickup() {
            let rest = ct::sub(ct::add(from, d), run.m().pos);
            let rest = run.sim.limit_piston_movement(id, rest);
            run.piston_step(rest);
        }
        with_cart(run.m(), |_, c| c.on_rails = false);
        run.with_cx(|m, cx| motion::moved_by_piston(m, cx, from));
        let mut m = run.m.take().expect("the cart");
        m.mark_moved();
        self.mobs.list.insert(id, m);
        self.run_mob_actions(&env, &region, out);
    }
}

/// Run `f` on the cart with its cart state taken out alongside.
fn with_cart<R>(m: &mut Mob, f: impl FnOnce(&mut Mob, &mut mc::Cart) -> R) -> Option<R> {
    let crate::game::mob::kinds::Kind::Minecart(mut c) = std::mem::take(&mut m.kind) else { return None };
    let r = f(m, &mut c);
    m.kind = crate::game::mob::kinds::Kind::Minecart(c);
    Some(r)
}

impl Run<'_, '_> {
    /// Runs `f` with the cart, which is out of the list, and what is around it.
    fn with_cx<R>(&mut self, f: impl FnOnce(&mut Mob, &mut Cx) -> R) -> R {
        let scene = self.sim.scene_now();
        let m = self.m.as_mut().expect("the cart");
        f(m, &mut self.env.cx(self.region, &scene, self.out))
    }

    fn m(&mut self) -> &mut Mob {
        self.m.as_mut().expect("the cart is out of the list")
    }

    fn tick(&mut self) {
        let view: &dyn BlockView = self.region;
        let m = self.m();
        with_cart(m, |m, c| {
            c.experimental = true;
            if c.first_tick {
                let p = ct::rail_pos(m, view);
                let state = view.block(p[0], p[1], p[2]);
                c.on_rails = mc::rail(state).is_some();
                ct::adjust_to_rails(m, c, p, state, true);
            }
        });
        mc::apply_gravity(m);
        self.move_along_track();
    }

    /// `moveAlongTrack`: as many rails as the cart's speed takes it over this tick.
    fn move_along_track(&mut self) {
        let view: &dyn BlockView = self.region;
        let (intent, rule) = (self.intent, self.rule);
        let mut it = Iteration::new();
        while it.more() && !self.m().removed {
            let m = self.m();
            let initial = m.vel;
            let p = ct::rail_pos(m, view);
            let state = view.block(p[0], p[1], p[2]);
            let r = mc::rail(state);
            with_cart(m, |m, c| {
                if c.on_rails != r.is_some() {
                    c.on_rails = r.is_some();
                    ct::adjust_to_rails(m, c, p, state, false);
                }
            });
            if let Some(r) = r {
                // resetFallDistance, setOldPosAndRot
                m.fall_distance = 0.0;
                m.old_pos = m.pos;
                m.old_yaw = m.yaw;
                if r.kind == RailKind::Activator {
                    self.with_cx(|m, cx| with_cart(m, |m, c| mc::activate(m, c, cx, r.powered)));
                    self.act_now();
                }
                let m = self.m();
                let v = with_cart(m, |m, c| ct::track_speed(m, c, view, ct::horizontal(initial), &mut it, p, r, intent, rule)).unwrap_or(initial);
                if it.first {
                    it.left = ct::hlen(v);
                } else {
                    it.left += ct::hlen(v) - ct::hlen(initial);
                }
                m.vel = v;
                it.left = self.step_along_track(p, r.shape, it.left);
            } else {
                self.come_off_track();
                it.left = 0.0;
            }
            let m = self.m();
            let start = m.old_pos;
            let max = ct::max_speed(m, rule);
            let length = with_cart(m, |m, c| ct::after_step(m, c, start, initial, max)).unwrap_or(0.0);
            if length > TINY || it.first {
                self.with_cx(|m, cx| {
                    motion::block_effects(m, cx);
                    motion::block_effects(m, cx);
                });
                self.act_now();
            }
            it.first = false;
        }
    }

    /// What the cart just did to its riders or to the rail under it happens before it rolls on: they get
    /// off where it is now, and a detector rail powers the rail it comes to next.
    fn act_now(&mut self) {
        let mut now = Vec::new();
        for a in std::mem::take(self.out) {
            if matches!(a, Action::Eject { .. } | Action::Touch { .. }) { now.push(a) } else { self.out.push(a) }
        }
        if now.is_empty() {
            return;
        }
        let m = self.m.take().expect("the cart");
        let id = m.id;
        self.sim.mobs.list.insert(id, m);
        self.sim.run_mob_actions(self.env, self.region, now);
        self.m = self.sim.mobs.list.remove(&id);
        // (What was seen of the rails is from before.)
        self.region.forget();
    }

    /// `stepAlongTrack`: toward the rail's far end, as far as the speed left goes.
    fn step_along_track(&mut self, p: [i32; 3], shape: usize, left: f64) -> f64 {
        let m = self.m();
        let old = m.pos;
        let Some((d, out_pos, rest, mv)) = ct::plan_step(m, p, shape, left) else { return 0.0 };
        let new_pos = ct::add(old, d);
        self.cart_move(d);
        let view: &dyn BlockView = self.region;
        ct::finish_step(self.m(), view, shape, old, new_pos, out_pos, rest, mv)
    }

    /// `comeOffTrack`: off the rails the cart slides along the ground or falls.
    fn come_off_track(&mut self) {
        let rule = self.rule;
        let m = self.m();
        let max = mc::cart_max_speed(m, ct::max_speed(m, rule));
        m.vel = [m.vel[0].clamp(-max, max), m.vel[1], m.vel[2].clamp(-max, max)];
        if m.on_ground {
            m.vel = ct::scale(m.vel, 0.5);
        }
        let v = m.vel;
        self.cart_move(v);
        let m = self.m();
        if !m.on_ground {
            m.vel = ct::scale(m.vel, 0.95_f32 as f64);
        }
    }

    /// `AbstractMinecart.move` with the experiment: the move, then what the cart touches is
    /// pushed or climbs in; when a mob climbed in and nothing else was in the way, the cart
    /// goes on the rest of the way.
    fn cart_move(&mut self, d: V) {
        let to = ct::add(self.m().pos, d);
        self.with_cx(|m, cx| motion::do_move(m, cx, d));
        if self.push_and_pickup() {
            let rest = ct::sub(to, self.m().pos);
            self.with_cx(|m, cx| motion::do_move(m, cx, rest));
        }
    }

    /// A move by a piston; none if pistons have taken it as far as they may this tick.
    fn piston_step(&mut self, d: Option<V>) {
        if let Some(d) = d {
            self.with_cx(|m, cx| motion::piston_step(m, cx, d));
        }
    }

    /// `NewMinecartBehavior.pushAndPickupEntities`: an empty cart takes in a mob it reaches;
    /// after running into something it pushes what it cannot carry. True: a mob climbed in
    /// and nothing was pushed.
    fn push_and_pickup(&mut self) -> bool {
        let m = self.m.take().expect("the cart");
        let (mut m, picked) = self.pickup(m);
        let pushed = if m.h_collision || m.v_collision { Some(self.push(&mut m)) } else { None };
        self.m = Some(m);
        pushed.is_some_and(|p| picked && !p)
    }

    /// `pickupEntities`: the first mob in reach that may ride climbs in.
    fn pickup(&mut self, mut m: Box<Mob>) -> (Box<Mob>, bool) {
        if !mc::rideable(&m) || !m.passengers.is_empty() {
            return (m, false);
        }
        let id = m.id;
        let hit = m.bb().inflate(0.2, 0.0, 0.2);
        let found: Vec<(i32, bool, u16)> =
            self.sim.scene_now().bumped(&hit, id).into_iter().filter(|e| e.pushable()).map(|e| (e.id, e.player, e.ty)).collect();
        for (eid, player, t) in found {
            if player || t == ty::IRON_GOLEM || mc::is_minecart(t) || !m.passengers.is_empty() || self.sim.vehicle_of(eid).is_some() {
                continue;
            }
            // entity.startRiding(cart): the cart has to be in the world for that.
            self.sim.mobs.list.insert(id, m);
            let ok = self.sim.start_riding(eid, id, false);
            m = self.sim.mobs.list.remove(&id).expect("the cart was just put back");
            if ok {
                return (m, true);
            }
        }
        (m, false)
    }

    /// `pushEntities`: a cart one could ride pushes players, iron golems, carts, and (when it
    /// carries someone) everything; any other cart pushes only carts. True: it pushed.
    fn push(&mut self, m: &mut Mob) -> bool {
        let id = m.id;
        let hit = m.bb().inflate(1.0e-7, 1.0e-7, 1.0e-7);
        let rideable = mc::rideable(m);
        let passengers = m.passengers.clone();
        let found: Vec<Touched> = self
            .sim
            .scene_now()
            .bumped(&hit, id)
            .into_iter()
            .filter(|e| if rideable { e.pushable() } else { !passengers.contains(&e.id) && e.pushable() && mc::is_minecart(e.ty) })
            .map(|e| Touched { id: e.id, ty: e.ty, player: e.player, pos: e.pos, bb: e.bb })
            .collect();
        let mut pushed = false;
        for e in found {
            if rideable && !(e.player || e.ty == ty::IRON_GOLEM || mc::is_minecart(e.ty) || !m.passengers.is_empty() || self.sim.vehicle_of(e.id).is_some()) {
                continue;
            }
            self.sim.touched_pushes_cart(m, &e, true);
            pushed = true;
        }
        pushed
    }
}
