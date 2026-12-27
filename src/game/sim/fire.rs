//! Fire, ported from vanilla 26.4.1 `FireBlock`, `SoulFireBlock` and `BaseFireBlock`:
//! spreading, burning blocks away, rain putting it out, soul fire, flint and steel, fire
//! charges and dispensers lighting it, and lava setting things alight
//! (`LavaFluid.randomTick`). Lighting fire inside an obsidian frame makes a nether portal
//! (`PortalShape`); the portal breaks when its frame does (`NetherPortalBlock.updateShape`)
//! and now and then lets a zombified piglin out (`NetherPortalBlock.randomTick`).

use super::update::*;
use super::*;
use crate::data::behavior;
use crate::data::blocks::{flag, registry};
use crate::game::kind::Kind;
use crate::game::mob::Rng;


#[inline]
fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

#[inline]
fn class_of(state: u16) -> &'static str {
    crate::data::items::block_extra(kind::block(state)).class
}

#[inline]
fn in_tag(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(kind::block(state)))
}

#[inline]
fn is_air(state: u16) -> bool {
    registry().info(state).has(flag::AIR)
}

#[inline]
fn int(state: u16, name: &str) -> i32 {
    kind::value(state, name).and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[inline]
fn set_int(state: u16, name: &str, v: i32) -> u16 {
    kind::set_str(state, name, &v.to_string())
}

#[inline]
fn is_fire(state: u16) -> bool {
    class_of(state) == "FireBlock"
}

#[inline]
fn is_portal(state: u16) -> bool {
    class_of(state) == "NetherPortalBlock"
}

/// `FireBlock.getIgniteOdds(state)`: waterlogged blocks never catch.
fn ignite_odds(state: u16) -> i32 {
    if kind::get_bool(state, "waterlogged") { 0 } else { behavior::ignite_odds(kind::block(state)) as i32 }
}

/// `FireBlock.getBurnOdds(state)`.
fn burn_odds(state: u16) -> i32 {
    if kind::get_bool(state, "waterlogged") { 0 } else { behavior::burn_odds(kind::block(state)) as i32 }
}

/// `FireBlock.canBurn`.
#[inline]
fn can_burn(state: u16) -> bool {
    ignite_odds(state) > 0
}

/// `FireBlock.getFireTickDelay`.
fn fire_tick_delay() -> u32 {
    30 + fastrand::u32(0..10)
}

/// The fire property for a side (fire has no `down`).
fn side_prop(d: u8) -> Option<&'static str> {
    match d {
        UP => Some("up"),
        NORTH => Some("north"),
        SOUTH => Some("south"),
        WEST => Some("west"),
        EAST => Some("east"),
        _ => None,
    }
}

/// `PortalShape`: the inside of a nether portal frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct PortalShape {
    axis_x: bool,
    right: u8,
    portal_blocks: i32,
    bottom_left: P,
    width: i32,
    height: i32,
}

impl PortalShape {
    fn valid(&self) -> bool {
        (2..=21).contains(&self.width) && (3..=21).contains(&self.height)
    }

    fn complete(&self) -> bool {
        self.valid() && self.portal_blocks == self.width * self.height
    }
}

/// `PortalShape.isEmpty`: room a portal can fill.
fn portal_empty(state: u16) -> bool {
    is_air(state) || in_tag("fire", state) || is_portal(state)
}

/// `PortalShape.FRAME`.
fn portal_frame(state: u16) -> bool {
    in_tag("nether_portal_frame", state)
}

#[inline]
fn offset(p: P, d: u8, n: i32) -> P {
    let (dx, dy, dz) = place::DIRS[d as usize];
    [p[0] + dx * n, p[1] + dy * n, p[2] + dz * n]
}

/// Whether lava at `p` lights nothing with these dice (`Sim::lava_random_tick`), whatever the rules
/// say. `at` tells whether the block of a place is of some sort: `Some(None)` where there are none, `None`
/// if it cannot say.
pub(super) fn lava_rests(p: P, dice: &mut Rng, at: impl Fn(P, &dyn Fn(u16) -> bool) -> Option<Option<bool>>) -> bool {
    let burns = |q: P| at(q, &|s| behavior::ignited_by_lava(kind::block(s))).is_none_or(|s| s == Some(true));
    let stopping = crate::data::items::tags().block("blocks_lava_fire_spread");
    let passes = dice.int(3);
    let mut t = p;
    for _ in 0..passes {
        t = [t[0] + dice.int(3) - 1, t[1] + 1, t[2] + dice.int(3) - 1];
        match at(t, &is_air) {
            None => return false,
            Some(None) => return true,
            Some(Some(true)) => {
                if ALL_DIRS.iter().any(|&d| burns(rel(t, d))) {
                    return false;
                }
            }
            Some(Some(false)) => {
                if stopping.is_some_and(|tag| at(t, &|s| tag.contains(kind::block(s))) == Some(Some(true))) {
                    return true;
                }
            }
        }
    }
    passes > 0 || (0..3).all(|_| !burns([p[0] + dice.int(3) - 1, p[1], p[2] + dice.int(3) - 1]))
}

impl Sim {
    /// `BaseFireBlock.inPortalDimension`: the overworld and the Nether light portals.
    fn portal_dimension(&self) -> bool {
        matches!(self.dim(), crate::world::dim::Dim::Overworld | crate::world::dim::Dim::Nether)
    }

    // ---------- states and survival ----------

    /// `BaseFireBlock.getState`: soul fire on soul sand and soul soil, else fire, which clings
    /// to the sides of burnable blocks when there is nothing to stand on.
    pub(super) fn fire_state_at(&self, p: P) -> u16 {
        let below = self.bs(rel(p, DOWN));
        if in_tag("soul_fire_base_blocks", below) {
            return def("soul_fire");
        }
        let mut s = def("fire");
        if !can_burn(below) && !sturdy(self.sup(rel(p, DOWN)), UP) {
            for d in ALL_DIRS {
                if let Some(k) = side_prop(d) {
                    s = kind::set_bool(s, k, can_burn(self.bs(rel(p, d))));
                }
            }
        }
        s
    }

    /// `FireBlock.getStateWithAge`.
    fn fire_state_with_age(&self, p: P, age: i32) -> u16 {
        let s = self.fire_state_at(p);
        if is_fire(s) { set_int(s, "age", age) } else { s }
    }

    /// `FireBlock.isValidFireLocation`: something burnable touches it.
    fn valid_fire_location(&self, p: P) -> bool {
        ALL_DIRS.iter().any(|&d| can_burn(self.bs(rel(p, d))))
    }

    /// `canSurvive` of fire and soul fire.
    pub(super) fn fire_survives(&self, state: u16, p: P) -> bool {
        let below = self.bs(rel(p, DOWN));
        if class_of(state) == "SoulFireBlock" {
            return in_tag("soul_fire_base_blocks", below);
        }
        sturdy(self.sup(rel(p, DOWN)), UP) || self.valid_fire_location(p)
    }

    /// `BaseFireBlock.canBePlacedAt`: empty air where fire would stay, or the inside of an
    /// unlit portal frame.
    pub(super) fn fire_can_be_placed_at(&self, p: P, forward: u8) -> bool {
        if !is_air(self.bs(p)) {
            return false;
        }
        (self.in_height(p[1]) && self.fire_survives(self.fire_state_at(p), p)) || self.fire_lights_portal(p, forward)
    }

    /// `BaseFireBlock.isPortal`: next to a frame block, with an empty frame around.
    fn fire_lights_portal(&self, p: P, forward: u8) -> bool {
        if !self.portal_dimension() {
            return false;
        }
        if !ALL_DIRS.iter().any(|&d| portal_frame(self.bs(rel(p, d)))) {
            return false;
        }
        // Facing north or south prefers a portal along x (the counter-clockwise axis).
        let preferred_x = match forward {
            NORTH | SOUTH => true,
            EAST | WEST => false,
            _ => fastrand::bool(),
        };
        self.find_empty_portal(p, preferred_x).is_some()
    }

    // ---------- block behaviour hooks ----------

    /// `updateShape` of fire, soul fire and nether portals.
    pub(super) fn fire_update_shape(&mut self, state: u16, p: P, dir: u8, nstate: u16) -> Option<u16> {
        Some(match class_of(state) {
            "FireBlock" => {
                if self.fire_survives(state, p) {
                    self.fire_state_with_age(p, int(state, "age"))
                } else {
                    crate::data::generated::AIR
                }
            }
            "SoulFireBlock" => {
                if self.fire_survives(state, p) {
                    def("soul_fire")
                } else {
                    crate::data::generated::AIR
                }
            }
            "NetherPortalBlock" => {
                // Only the frame's own plane matters: neighbours along the portal's axis or
                // above and below.
                let axis_x = kind::value(state, "axis") == Some("x");
                let along = match dir {
                    WEST | EAST => Some(true),
                    NORTH | SOUTH => Some(false),
                    _ => None,
                };
                let wrong_axis = along.is_some_and(|a| a != axis_x);
                if !wrong_axis && !is_portal(nstate) && !self.find_portal(p, axis_x).complete() {
                    crate::data::generated::AIR
                } else {
                    state
                }
            }
            _ => return None,
        })
    }

    /// `onPlace` of fire (`BaseFireBlock.onPlace`, then `FireBlock` schedules its tick): a
    /// new fire inside an empty frame lights a portal, and fire that cannot stay goes out.
    pub(super) fn fire_on_place(&mut self, state: u16, p: P, old: u16) {
        let cls = class_of(state);
        if cls != "FireBlock" && cls != "SoulFireBlock" {
            return;
        }
        if kind::block(old) != kind::block(state) {
            let lit = self.portal_dimension()
                && match self.find_empty_portal(p, true) {
                    Some(shape) => self.create_portal_blocks(shape),
                    None => false,
                };
            if !lit && !self.fire_survives(state, p) {
                self.remove_block(p, false);
            }
        }
        if cls == "FireBlock" {
            self.schedule_block(p, kind::block(state), fire_tick_delay(), 0);
        }
    }

    /// `ServerLevel.canSpreadFireAround`: a player (not spectating) within the game rule's
    /// `fire_spread_radius_around_player` blocks of the block's corner; -1 means anywhere.
    pub(super) fn can_spread_fire_around(&self, p: P) -> bool {
        let radius = self.rules.int("fire_spread_radius_around_player");
        if radius == -1 {
            return true;
        }
        let t = [p[0] as f64, p[1] as f64, p[2] as f64];
        self.players.values().any(|pl| {
            let d = [pl.snap.pos.x - t[0], pl.snap.pos.y - t[1], pl.snap.pos.z - t[2]];
            pl.gamemode != 3 && (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < radius as f64
        })
    }

    /// `FireBlock.isNearRain`.
    fn is_near_rain(&self, p: P) -> bool {
        [p, rel(p, WEST), rel(p, EAST), rel(p, NORTH), rel(p, SOUTH)].iter().any(|&q| self.is_raining_at(q))
    }

    /// `FireBlock.tick`: age, go out in the rain or without fuel, burn neighbours away and
    /// spread to the air around. Returns false for other blocks.
    pub(super) fn fire_tick(&mut self, state: u16, p: P) -> bool {
        if !is_fire(state) {
            return false;
        }
        self.schedule_block(p, kind::block(state), fire_tick_delay(), 0);
        if !self.can_spread_fire_around(p) {
            return true;
        }
        // Vanilla carries on with the old state even after removing a fire that can't stay.
        if !self.fire_survives(state, p) {
            self.remove_block(p, false);
        }
        let infiniburn = crate::world::dimtype::get(self.dim()).burns_forever(self.bs(rel(p, DOWN)));
        let age = int(state, "age");
        if !infiniburn && self.is_raining() && self.is_near_rain(p) && fastrand::f32() < 0.2 + age as f32 * 0.03 {
            self.remove_block(p, false);
            return true;
        }
        let new_age = (age + fastrand::i32(0..3) / 2).min(15);
        if age != new_age {
            self.set_block_flags(p, set_int(state, "age", new_age), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
        }
        if !infiniburn {
            if !self.valid_fire_location(p) {
                if !sturdy(self.sup(rel(p, DOWN)), UP) || age > 3 {
                    self.remove_block(p, false);
                }
                return true;
            }
            if age == 15 && fastrand::i32(0..4) == 0 && !can_burn(self.bs(rel(p, DOWN))) {
                self.remove_block(p, false);
                return true;
            }
        }
        let increased = self.env(Attr::INCREASED_FIRE_BURNOUT, p).as_bool();
        let extra = if increased { -50 } else { 0 };
        self.check_burn_out(rel(p, EAST), 300 + extra, age);
        self.check_burn_out(rel(p, WEST), 300 + extra, age);
        self.check_burn_out(rel(p, DOWN), 250 + extra, age);
        self.check_burn_out(rel(p, UP), 250 + extra, age);
        self.check_burn_out(rel(p, NORTH), 300 + extra, age);
        self.check_burn_out(rel(p, SOUTH), 300 + extra, age);
        let difficulty = self.s.difficulty as i32;
        for xx in -1..=1 {
            for zz in -1..=1 {
                for yy in -1..=4 {
                    if xx == 0 && yy == 0 && zz == 0 {
                        continue;
                    }
                    let rate = if yy > 1 { 100 + (yy - 1) * 100 } else { 100 };
                    let t = [p[0] + xx, p[1] + yy, p[2] + zz];
                    let ignite = self.spread_ignite_odds(t);
                    if ignite <= 0 {
                        continue;
                    }
                    let mut odds = (ignite + 40 + difficulty * 7) / (age + 30);
                    if increased {
                        odds /= 2;
                    }
                    if odds > 0 && fastrand::i32(0..rate) <= odds && (!self.is_raining() || !self.is_near_rain(t)) {
                        let spread_age = (age + fastrand::i32(0..5) / 4).min(15);
                        let s = self.fire_state_with_age(t, spread_age);
                        self.set_and_update(t, s);
                    }
                }
            }
        }
        true
    }

    /// `FireBlock.getIgniteOdds(level, pos)`: air takes the odds of its most flammable
    /// neighbour.
    fn spread_ignite_odds(&self, p: P) -> i32 {
        if !is_air(self.bs(p)) {
            return 0;
        }
        ALL_DIRS.iter().map(|&d| ignite_odds(self.bs(rel(p, d)))).max().unwrap_or(0)
    }

    /// `FireBlock.checkBurnOut`: a burning neighbour turns to fire or vanishes; TNT is lit.
    fn check_burn_out(&mut self, p: P, chance: i32, age: i32) {
        let old = self.bs(p);
        if fastrand::i32(0..chance) >= burn_odds(old) {
            return;
        }
        let noted = self.noted_as(super::history::By::Thing("fire"), "");
        if fastrand::i32(0..age + 10) < 5 && !self.is_raining_at(p) {
            let new_age = (age + fastrand::i32(0..5) / 4).min(15);
            let s = self.fire_state_with_age(p, new_age);
            self.set_and_update(p, s);
        } else {
            self.remove_block(p, false);
        }
        self.noted_back(noted);
        if kind::of(old) == Kind::Tnt {
            self.prime_tnt(p, None);
        }
    }

    /// `NetherPortalBlock.randomTick`: with monsters spawning, a zombified piglin may step out
    /// onto the frame of a portal in the overworld (odds of the difficulty in 2000).
    pub(super) fn portal_random_tick(&mut self, state: u16, mut p: P) -> bool {
        use crate::game::mob::{SpawnReason, blocks::SpawnClass, types_gen::id};
        if !is_portal(state) {
            return false;
        }
        let difficulty = self.s.difficulty as i32;
        let monsters = self.rules.bool("spawn_mobs") && self.rules.bool("spawn_monsters");
        if !monsters || difficulty == 0 || !self.env(Attr::NETHER_PORTAL_SPAWNS_PIGLINS, p).as_bool() || fastrand::i32(0..2000) >= difficulty {
            return true;
        }
        // `anyPlayerCloseEnoughForSpawning`: within 128 blocks of the chunk's centre.
        let cp = ChunkPos::of_block(p[0], p[2]);
        let (cx, cz) = (cp.x as f64 * 16.0 + 8.0, cp.z as f64 * 16.0 + 8.0);
        let near = self.players.values().any(|pl| {
            let (dx, dz) = (pl.snap.pos.x - cx, pl.snap.pos.z - cz);
            pl.gamemode != 3 && dx * dx + dz * dz < 16384.0
        });
        if !near {
            return true;
        }
        while is_portal(self.bs(p)) {
            p = rel(p, DOWN);
        }
        if crate::game::mob::blocks::valid_spawn(self.bs(p), SpawnClass::FireImmune) {
            let new = self.spawn_mob(id::ZOMBIFIED_PIGLIN, [p[0] as f64 + 0.5, p[1] as f64 + 1.0, p[2] as f64 + 0.5], SpawnReason::Structure, None);
            // It doesn't turn round and go back at once.
            let mount = self.vehicle_of(new);
            for i in [Some(new), mount].into_iter().flatten() {
                if let Some(m) = self.mobs.list.get_mut(&i) {
                    m.portal.cooldown = crate::game::mob::portal::delay(m, false);
                }
            }
        }
        true
    }

    // ---------- lighting fire ----------

    /// Flint and steel or a fire charge used on a block that has no candle or campfire to
    /// light (`FlintAndSteelItem.useOn`, `FireChargeItem.useOn`): fire goes on the clicked
    /// face. False when it can't go there.
    pub(super) fn ignite_from_item(&mut self, at: P, forward: u8, flint: bool) -> bool {
        if !self.fire_can_be_placed_at(at, forward) {
            return false;
        }
        let s = self.fire_state_at(at);
        let c = [at[0] as f64 + 0.5, at[1] as f64 + 0.5, at[2] as f64 + 0.5];
        if flint {
            self.set_block_flags(at, s, fl::ALL | fl::IMMEDIATE);
            self.flint_and_steel_sound(at, true);
        } else {
            let pitch = (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0;
            self.broadcast_near(c, 16.0, Event::Sound { java: "item.firecharge.use", bedrock: "", pos: c, volume: 1.0, pitch });
            self.fire_charge_heard(at);
            self.set_and_update(at, s);
        }
        true
    }

    /// Bedrock hears a fire charge used by a level event (a ghast's fireball, at pitch 1.2).
    pub(super) fn fire_charge_heard(&self, at: P) {
        self.broadcast(Event::LevelEvent { x: at[0], y: at[1], z: at[2], java: 0, bedrock: 1008, data: 78_642 });
    }

    /// `FlintAndSteelItem.playSound`. `bedrock`: whether Bedrock players hear it (not from a
    /// dispenser).
    pub(super) fn flint_and_steel_sound(&self, at: P, bedrock: bool) {
        let c = [at[0] as f64 + 0.5, at[1] as f64 + 0.5, at[2] as f64 + 0.5];
        let pitch = fastrand::f32() * 0.4 + 0.8;
        self.broadcast_near(c, 16.0, Event::Sound { java: "item.flintandsteel.use", bedrock: if bedrock { "ignite" } else { "" }, pos: c, volume: 1.0, pitch });
    }

    /// `LavaFluid.randomTick`: lava lights the air above it next to things lava ignites, or
    /// the top of such blocks around it.
    pub(super) fn lava_random_tick(&mut self, p: P, dice: &mut Rng) {
        if !self.can_spread_fire_around(p) {
            return;
        }
        let loaded = |s: &Self, q: P| s.in_height(q[1]) && s.world.is_loaded(ChunkPos::of_block(q[0], q[2]));
        let passes = dice.int(3);
        if passes > 0 {
            let mut t = p;
            for _ in 0..passes {
                t = [t[0] + dice.int(3) - 1, t[1] + 1, t[2] + dice.int(3) - 1];
                if !loaded(self, t) {
                    return;
                }
                let st = self.bs(t);
                if is_air(st) {
                    if ALL_DIRS.iter().any(|&d| self.lava_flammable(rel(t, d))) {
                        let s = self.fire_state_at(t);
                        self.set_and_update(t, s);
                        return;
                    }
                } else if in_tag("blocks_lava_fire_spread", st) {
                    return;
                }
            }
        } else {
            for _ in 0..3 {
                let t = [p[0] + dice.int(3) - 1, p[1], p[2] + dice.int(3) - 1];
                if !loaded(self, t) {
                    return;
                }
                let up = rel(t, UP);
                if is_air(self.bs(up)) && self.lava_flammable(t) {
                    // Vanilla works out the fire for the block below (soul fire on soul soil
                    // that lava ignites never happens, so it is always plain fire).
                    let s = self.fire_state_at(t);
                    self.set_and_update(up, s);
                }
            }
        }
    }

    /// `LavaFluid.isFlammable`.
    fn lava_flammable(&self, p: P) -> bool {
        if self.in_height(p[1]) && !self.world.is_loaded(ChunkPos::of_block(p[0], p[2])) {
            return false;
        }
        behavior::ignited_by_lava(kind::block(self.bs(p)))
    }

    // ---------- nether portals ----------

    /// `PortalShape.findEmptyPortalShape`: a valid frame with no portal in it yet, along the
    /// preferred axis first.
    pub(super) fn find_empty_portal(&self, p: P, preferred_x: bool) -> Option<PortalShape> {
        let ok = |s: &PortalShape| s.valid() && s.portal_blocks == 0;
        let first = self.find_portal(p, preferred_x);
        if ok(&first) {
            return Some(first);
        }
        let other = self.find_portal(p, !preferred_x);
        ok(&other).then_some(other)
    }

    /// `PortalShape.findAnyShape`.
    fn find_portal(&self, p: P, axis_x: bool) -> PortalShape {
        let right = if axis_x { WEST } else { SOUTH };
        let none = |bottom_left| PortalShape { axis_x, right, portal_blocks: 0, bottom_left, width: 0, height: 0 };
        let Some(bottom_left) = self.portal_bottom_left(right, p) else { return none(p) };
        let width = self.portal_width(bottom_left, right);
        if width == 0 {
            return none(bottom_left);
        }
        let mut portal_blocks = 0;
        let height = self.portal_height(bottom_left, right, width, &mut portal_blocks);
        PortalShape { axis_x, right, portal_blocks, bottom_left, width, height }
    }

    fn portal_bottom_left(&self, right: u8, mut p: P) -> Option<P> {
        let min_y = self.dim().min_y().max(p[1] - 21);
        while p[1] > min_y && portal_empty(self.bs(rel(p, DOWN))) {
            p = rel(p, DOWN);
        }
        let left = opposite(right);
        let edge = self.portal_distance_to_edge(p, left) - 1;
        (edge >= 0).then(|| offset(p, left, edge))
    }

    fn portal_width(&self, bottom_left: P, right: u8) -> i32 {
        let w = self.portal_distance_to_edge(bottom_left, right);
        if (2..=21).contains(&w) { w } else { 0 }
    }

    /// `getDistanceUntilEdgeAboveFrame`: empty blocks on frame blocks up to a frame block.
    fn portal_distance_to_edge(&self, p: P, d: u8) -> i32 {
        for w in 0..=21 {
            let q = offset(p, d, w);
            let s = self.bs(q);
            if !portal_empty(s) {
                if portal_frame(s) {
                    return w;
                }
                break;
            }
            if !portal_frame(self.bs(rel(q, DOWN))) {
                break;
            }
        }
        0
    }

    fn portal_height(&self, bottom_left: P, right: u8, width: i32, portal_blocks: &mut i32) -> i32 {
        let h = self.portal_distance_to_top(bottom_left, right, width, portal_blocks);
        let top = |i: i32| portal_frame(self.bs(offset([bottom_left[0], bottom_left[1] + h, bottom_left[2]], right, i)));
        if (3..=21).contains(&h) && (0..width).all(top) { h } else { 0 }
    }

    /// `getDistanceUntilTop`: rows with frame blocks on both ends and room between.
    fn portal_distance_to_top(&self, bottom_left: P, right: u8, width: i32, portal_blocks: &mut i32) -> i32 {
        for h in 0..21 {
            let row = [bottom_left[0], bottom_left[1] + h, bottom_left[2]];
            if !portal_frame(self.bs(offset(row, right, -1))) || !portal_frame(self.bs(offset(row, right, width))) {
                return h;
            }
            for i in 0..width {
                let s = self.bs(offset(row, right, i));
                if !portal_empty(s) {
                    return h;
                }
                if is_portal(s) {
                    *portal_blocks += 1;
                }
            }
        }
        21
    }

    /// `PortalShape.createPortalBlocks`: fills the frame with flags 18 (`betweenClosed`
    /// order: x fastest, then y, then z).
    fn create_portal_blocks(&mut self, shape: PortalShape) -> bool {
        let state = kind::set_str(def("nether_portal"), "axis", if shape.axis_x { "x" } else { "z" });
        let a = shape.bottom_left;
        let b = offset([a[0], a[1] + shape.height - 1, a[2]], shape.right, shape.width - 1);
        let along = |i: usize| a[i].min(b[i])..=a[i].max(b[i]);
        let blocks: Vec<P> = along(2).flat_map(|z| along(1).flat_map(move |y| along(0).map(move |x| [x, y, z]))).collect();
        let may = self.plugin_portal_open(crate::plugin::PortalWay::Lit, blocks.iter().copied());
        if may {
            for p in blocks {
                self.set_block_flags(p, state, fl::CLIENTS | fl::KNOWN_SHAPE);
            }
        }
        may
    }
}
