//! Steering: path navigation (vanilla `PathNavigation` and its ground, water, flying,
//! amphibious and wall climbing kinds) and the move, look, jump and body rotation controls
//! goals drive.

use super::blocks::PathType;
use super::path::{self, Eval, Finder, Path, PathMob};
use super::decor::solid::Ship;
use super::types_gen::attr;
use super::view::{self, BlockView};
use super::ways::Aboard;
use super::{Cx, Mob, rotlerp, wrap_degrees};
use crate::data::blocks::registry;
use crate::data::generated as ids;
use crate::data::reloaded::BlockTag;

/// Which kind of navigation a mob has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NavKind {
    #[default]
    Ground,
    /// Spiders: keep pushing towards the target when no path is found.
    WallClimber,
    /// Fish, squid, dolphins.
    Water,
    Fly,
    Amphibious,
}

/// Vanilla `PathNavigation` (one struct for every kind).
#[derive(Default)]
pub struct Navigation {
    pub kind: NavKind,
    pub path: Option<Path>,
    pub speed: f64,
    tick: i32,
    last_stuck_check: i32,
    last_stuck_pos: [f64; 3],
    timeout_node: [i32; 3],
    timeout_timer: u64,
    last_timeout_check: u64,
    timeout_limit: f64,
    pub max_dist_to_waypoint: f32,
    delayed_recompute: bool,
    last_recompute: u64,
    target: Option<[i32; 3]>,
    reach: i32,
    pub visited_multiplier: f32,
    pub stuck: bool,
    pub required_len: f32,
    // node evaluator settings
    pub can_float: bool,
    pub can_open_doors: bool,
    pub can_pass_doors: bool,
    pub can_walk_over_fences: bool,
    pub avoid_sun: bool,
    pub below_surface: bool,
    /// Only water is a place to go (`TurtlePathNavigation` while it roams the sea).
    pub only_water: bool,
    /// Any block but air below makes a stable place to go (`Bee.createNavigation`).
    pub over_any_block: bool,
    /// It does not move on along its path (a bee over a flower).
    pub paused: bool,
    /// Spiders' target when no path was found.
    climb_to: Option<[i32; 3]>,
    /// It has looked for a way through water and over land. From then on water costs the mob
    /// nothing (vanilla's `AmphibiousNodeEvaluator.prepare` never puts that cost back), so a
    /// frog that has gone anywhere also strolls to places in the water.
    pub waded: bool,
    /// It is looking for the way of an errand (`way_to`).
    sent: bool,
}

crate::clone_fields!(Navigation {
    kind, path, speed, tick, last_stuck_check, last_stuck_pos, timeout_node, timeout_timer, last_timeout_check, timeout_limit, max_dist_to_waypoint,
    delayed_recompute, last_recompute, target, reach, visited_multiplier, stuck, required_len, can_float, can_open_doors, can_pass_doors,
    can_walk_over_fences, avoid_sun, below_surface, only_water, over_any_block, paused, climb_to, waded, sent,
});

impl Navigation {
    /// Set up for a mob's navigation kind (from its behaviour).
    pub fn configure(&mut self, m: &Mob) {
        self.kind = m.b.nav_kind(m);
        self.visited_multiplier = 1.0;
        self.required_len = 16.0;
        self.can_pass_doors = self.kind != NavKind::Water;
        self.max_dist_to_waypoint = 0.5;
    }

    fn eval(&self, m: &Mob) -> Eval {
        match self.kind {
            NavKind::Ground | NavKind::WallClimber => Eval::Walk,
            NavKind::Water => Eval::Swim { breach: m.ty == super::types_gen::id::DOLPHIN },
            NavKind::Fly => Eval::Fly,
            NavKind::Amphibious => Eval::Amphibious { shallow: m.ty == super::types_gen::id::FROG },
        }
    }

    fn max_path_len(&self, m: &Mob) -> f32 {
        (m.attr(attr::FOLLOW_RANGE) as f32).max(self.required_len)
    }

    fn can_update_path(&self, m: &Mob) -> bool {
        match self.kind {
            NavKind::Ground | NavKind::WallClimber => m.on_ground || m.in_liquid(),
            NavKind::Water => m.ty == super::types_gen::id::DOLPHIN || m.in_liquid(),
            NavKind::Fly => true,
            NavKind::Amphibious => true,
        }
    }

    pub fn done(&self) -> bool {
        self.path.as_ref().is_none_or(|p| p.done())
    }
    pub fn in_progress(&self) -> bool {
        !self.done()
    }
    pub fn stop(&mut self) {
        self.path = None;
    }
    pub fn target_pos(&self) -> Option<[i32; 3]> {
        self.target
    }

    pub fn path_mob(&self, m: &Mob, cx: &Cx) -> PathMob {
        let mut malus = [0.0; super::blocks::PATH_TYPES];
        for (i, v) in malus.iter_mut().enumerate() {
            *v = m.ai.malus(PathType::from_u8(i as u8));
        }
        if let NavKind::Amphibious = self.kind {
            malus[PathType::Water as usize] = 0.0;
            malus[PathType::Walkable as usize] = 6.0;
            malus[PathType::WaterBorder as usize] = 4.0;
        }
        m.b.path_malus(m, &mut malus);
        let max_fall = m.b.max_fall_distance(m, cx.difficulty);
        PathMob {
            pos: m.pos,
            width: m.width() as f32,
            height: m.height() as f32,
            step: m.attr(attr::STEP_HEIGHT) as f32,
            on_ground: m.on_ground,
            in_water: m.in_water(),
            in_floatable: m.in_fluid(&super::fluid::FLOATABLE),
            malus,
            can_float: self.can_float,
            can_open_doors: self.can_open_doors,
            can_pass_doors: self.can_pass_doors,
            can_walk_over_fences: self.can_walk_over_fences,
            stands_on_lava: m.b.stands_on_lava(m),
            max_fall,
            min_y: cx.dim.min_y,
            sea_level: cx.sea_level,
            home: m.b.path_home(m),
            flat: m.b.path_is_flat(),
            askew: false,
        }
    }

    /// The moving structure whose own blocks the mob's ways lead over: the one it stands on.
    fn deck<'a>(&self, m: &Mob, cx: &'a Cx) -> Option<&'a Ship> {
        if !m.on_ground || !matches!(self.kind, NavKind::Ground | NavKind::WallClimber) {
            return None;
        }
        // (`is_under` looks a little below its feet.)
        cx.scene.ships_in(&m.bb().inflate(0.5, 0.5, 0.5)).iter().find(|s| s.is_level() && s.is_under(&m.bb()))
    }

    /// The one its way leads over, if it does over any.
    fn ship<'a>(&self, cx: &'a Cx) -> Option<&'a Ship> {
        let id = self.path.as_ref()?.deck.as_ref()?.ship;
        cx.scene.ships().iter().find(|s| s.id == id)
    }

    /// `createPath(Set<BlockPos>, radiusOffset, above, reachRange)`.
    fn create(&mut self, m: &Mob, cx: &Cx, targets: &[[i32; 3]], reach: i32, max_len: Option<f32>) -> Option<Path> {
        if targets.is_empty() || m.pos[1] < cx.dim.min_y as f64 || !(self.sent || self.can_update_path(m)) {
            return None;
        }
        if let (Some(p), Some(t)) = (&self.path, self.target) {
            if !p.done() && targets.contains(&t) {
                return Some(p.clone());
            }
        }
        let Some(ship) = self.deck(m, cx) else { return self.search(m, cx, None, targets, reach, max_len) };
        let ways = cx.ways();
        let aboard = Aboard::new(ship, &ways);
        let cells: Vec<_> = targets.iter().map(|t| aboard.place(t.map(|v| v as f64 + 0.5))).collect();
        self.search(m, cx, Some(ship), &cells, reach, max_len)
    }

    /// Look for a way: over the world's blocks, or over a structure's own, whose places `targets` are then.
    fn search(&mut self, m: &Mob, cx: &Cx, ship: Option<&Ship>, targets: &[[i32; 3]], reach: i32, max_len: Option<f32>) -> Option<Path> {
        let max_len = max_len.unwrap_or_else(|| self.max_path_len(m));
        let mut pm = self.path_mob(m, cx);
        let visited = ((self.max_path_len(m) * 16.0).floor() * self.visited_multiplier) as i32;
        self.waded |= self.kind == NavKind::Amphibious;
        let ways = cx.ways();
        let p = match ship {
            None => Finder::new(ways.view(), &pm, self.eval(m)).of(m).telling(cx.tell_paths).sent(self.sent).find(targets, max_len, reach, visited),
            Some(ship) => {
                let aboard = Aboard::new(ship, &ways);
                aboard.takes(&mut pm);
                Finder::new(&aboard, &pm, self.eval(m)).of(m).sent(self.sent).find(targets, max_len, reach, visited).map(|p| p.over(ship, &aboard, &pm))
            }
        };
        if let Some(p) = &p {
            self.target = Some(p.target);
            self.reach = reach;
            self.reset_timeout();
        }
        p
    }

    /// A path to a block (ground navigations aim for the surface there).
    pub fn create_path(&mut self, m: &Mob, cx: &Cx, pos: [i32; 3], reach: i32) -> Option<Path> {
        self.path_to(m, cx, pos, pos.map(|v| v as f64 + 0.5), reach)
    }

    /// The same. `exact`: where in that block, as on a moving structure that makes a difference.
    fn path_to(&mut self, m: &Mob, cx: &Cx, mut pos: [i32; 3], exact: [f64; 3], reach: i32) -> Option<Path> {
        if matches!(self.kind, NavKind::Ground | NavKind::WallClimber) {
            if !cx.view.loaded(pos[0], pos[2]) {
                return None;
            }
            let (low, high) = (cx.dim.min_y, cx.dim.min_y + cx.dim.height - 1);
            let ways = cx.ways();
            if let Some(ship) = self.deck(m, cx) {
                if self.kind == NavKind::WallClimber {
                    self.climb_to = Some(pos);
                }
                if let Some(p) = self.path.as_ref().filter(|p| !p.done() && p.target == pos) {
                    return Some(p.clone());
                }
                let aboard = Aboard::new(ship, &ways);
                let mut at = aboard.place(exact);
                if !self.below_surface {
                    at = surface(&aboard, at, aboard.level(low), aboard.level(high));
                }
                return self.search(m, cx, Some(ship), &[at], reach, None);
            }
            if !self.below_surface {
                pos = surface(ways.view(), pos, low, high);
            }
            if self.kind == NavKind::WallClimber {
                self.climb_to = Some(pos);
            }
        }
        self.create(m, cx, &[pos], reach, None)
    }

    /// The way to where a plugin sends the mob: looked for as `create_path` does, but
    /// also while the mob is still falling, and as far as that is, with a long way round a wall
    /// (at most `FAR` blocks), not only as far as the mob would look by itself.
    pub fn way_to(&mut self, m: &Mob, cx: &Cx, to: [f64; 3]) -> Option<Path> {
        const FAR: f64 = 96.0;
        let to = super::errand::in_world(cx, to);
        let away = (0..3).map(|i| (to[i].floor() + 0.5 - m.pos[i]).powi(2)).sum::<f64>().sqrt();
        let usual = self.required_len;
        self.required_len = usual.max((away * 2.0 + 32.0).min(FAR) as f32);
        self.sent = true;
        let way = self.create_path_to_entity(m, cx, to, 0);
        (self.required_len, self.sent) = (usual, false);
        way
    }

    /// `createPath(BlockPos, reachRange, maxPathLength)`: a path no longer than that. Like the
    /// next one it takes the block as it is.
    pub fn create_path_within(&mut self, m: &Mob, cx: &Cx, pos: [i32; 3], reach: i32, max_len: f32) -> Option<Path> {
        self.create(m, cx, &[pos], reach, Some(max_len))
    }

    /// `createPath(Set<BlockPos>, reachRange)`: a path to whichever of the blocks is best
    /// reached. Unlike the one-block version it takes the blocks as they are.
    pub fn create_path_to_any(&mut self, m: &Mob, cx: &Cx, targets: &[[i32; 3]], reach: i32) -> Option<Path> {
        self.create(m, cx, targets, reach, None)
    }

    /// `other.getNavigation().createPath(pos, reach)` then `canReach()`, for another mob of
    /// the same kind standing where `other` stands (worked out with this mob's settings, so
    /// it changes nothing on either).
    pub fn other_can_reach(&self, m: &Mob, cx: &Cx, other: &super::scene::Ent, mut pos: [i32; 3], reach: i32) -> bool {
        let on_ground = other.has(super::scene::Ent::ON_GROUND);
        let liquid = other.has(super::scene::Ent::IN_WATER);
        let can_update = match self.kind {
            NavKind::Ground | NavKind::WallClimber => on_ground || liquid,
            NavKind::Water => liquid,
            NavKind::Fly | NavKind::Amphibious => true,
        };
        if other.pos[1] < cx.dim.min_y as f64 || !can_update {
            return false;
        }
        if matches!(self.kind, NavKind::Ground | NavKind::WallClimber) {
            if !cx.view.loaded(pos[0], pos[2]) {
                return false;
            }
            if !self.below_surface {
                pos = surface(cx.ways().view(), pos, cx.dim.min_y, cx.dim.min_y + cx.dim.height - 1);
            }
        }
        let mut pm = self.path_mob(m, cx);
        pm.pos = other.pos;
        pm.on_ground = on_ground;
        pm.in_water = liquid;
        pm.in_floatable = liquid;
        let visited = ((self.max_path_len(m) * 16.0).floor() * self.visited_multiplier) as i32;
        Finder::new(cx.ways().view(), &pm, self.eval(m)).of(m).find(&[pos], self.max_path_len(m), reach, visited).is_some_and(|p| p.reached)
    }

    pub fn create_path_to_entity(&mut self, m: &Mob, cx: &Cx, pos: [f64; 3], reach: i32) -> Option<Path> {
        // (Who stands on a structure stands on its floor to a hair.)
        self.path_to(m, cx, pos.map(|v| v.floor() as i32), [pos[0], pos[1] + 0.1, pos[2]], reach)
    }

    pub fn move_to_pos(&mut self, m: &Mob, cx: &Cx, pos: [f64; 3], reach: i32, speed: f64) -> bool {
        let p = self.create_path_to_entity(m, cx, pos, reach);
        self.move_along(m, cx, p, speed)
    }

    pub fn move_to(&mut self, m: &Mob, cx: &Cx, pos: [f64; 3], speed: f64) -> bool {
        self.move_to_pos(m, cx, pos, 1, speed)
    }

    /// `moveTo(Entity, speed)`: without a new path, as in the air, the old one stays (which
    /// `moveTo(x, y, z, speed)` gives up).
    pub fn move_to_entity(&mut self, m: &Mob, cx: &Cx, pos: [f64; 3], speed: f64) -> bool {
        let reach = if self.kind == NavKind::WallClimber { 0 } else { 1 };
        let p = self.create_path_to_entity(m, cx, pos, reach);
        if p.is_none() && self.kind == NavKind::WallClimber {
            self.climb_to = Some([pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32]);
            self.speed = speed;
            return true;
        }
        p.is_some() && self.move_along(m, cx, p, speed)
    }

    /// `moveTo(Path, speed)`.
    pub fn move_along(&mut self, m: &Mob, cx: &Cx, p: Option<Path>, speed: f64) -> bool {
        let Some(p) = p else {
            self.path = None;
            return false;
        };
        let changed = !self.path.as_ref().is_some_and(|o| p.same_as(o));
        if changed {
            self.path = Some(p);
        }
        if self.done() {
            return false;
        }
        self.trim(m, cx);
        if self.path.as_ref().is_none_or(|p| p.nodes.is_empty()) {
            return false;
        }
        self.speed = speed;
        if changed {
            self.reset_stuck(m, cx);
        }
        true
    }

    fn trim(&mut self, m: &Mob, cx: &Cx) {
        let Some(p) = &mut self.path else { return };
        static CAULDRONS: BlockTag = BlockTag::new("cauldrons");
        // (Not those of a moving structure, where the nodes are as places in the world.)
        for i in 0..if p.deck.is_some() { 0 } else { p.nodes.len() } {
            let n = p.nodes[i].clone();
            let s = cx.view.block(n.x, n.y, n.z);
            if CAULDRONS.has(registry().block_index(s)) {
                p.nodes[i].y = n.y + 1;
                // (`cloneAndMove`: the next one becomes one like this, not itself moved up.)
                if i + 1 < p.nodes.len() && n.y >= p.nodes[i + 1].y {
                    let (x, z) = (p.nodes[i + 1].x, p.nodes[i + 1].z);
                    p.nodes[i + 1] = n.moved_to(x, n.y + 1, z);
                }
            }
        }
        if self.avoid_sun && matches!(self.kind, NavKind::Ground | NavKind::WallClimber) {
            let here = [m.pos[0].floor() as i32, (m.pos[1] + 0.5).floor() as i32, m.pos[2].floor() as i32];
            if can_see_sky(cx.view, here) {
                return;
            }
            if let Some(i) = p.nodes.iter().position(|n| can_see_sky(cx.view, n.pos())) {
                p.truncate(i);
            }
        }
    }

    pub fn recompute(&mut self, m: &Mob, cx: &Cx) {
        if cx.tick.saturating_sub(self.last_recompute) <= 20 || !self.can_update_path(m) {
            self.delayed_recompute = true;
        } else if let Some(t) = self.target {
            self.path = None;
            let reach = self.reach;
            self.path = self.create(m, cx, &[t], reach, None);
            self.last_recompute = cx.tick;
            self.delayed_recompute = false;
        }
    }

    /// Whether a block change at `pos` may invalidate the path.
    pub fn should_recompute(&self, m: &Mob, pos: [i32; 3]) -> bool {
        if self.delayed_recompute {
            return false;
        }
        let Some(p) = &self.path else { return false };
        if p.done() || p.nodes.is_empty() {
            return false;
        }
        let e = p.end().unwrap();
        let mid = [(e.x as f64 + m.pos[0]) / 2.0, (e.y as f64 + m.pos[1]) / 2.0, (e.z as f64 + m.pos[2]) / 2.0];
        let d = [pos[0] as f64 + 0.5 - mid[0], pos[1] as f64 + 0.5 - mid[1], pos[2] as f64 + 0.5 - mid[2]];
        let r = (p.nodes.len() - p.next) as f64;
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < r * r
    }

    /// `ship`: the structure the way leads over. Then it is where on that one.
    fn temp_mob_pos(&self, m: &Mob, cx: &Cx, ship: Option<&Ship>) -> [f64; 3] {
        if let Some(ship) = ship {
            let at = ship.inside(m.pos);
            return [at[0], (at[1] + 0.5).floor(), at[2]];
        }
        match self.kind {
            NavKind::Ground | NavKind::WallClimber => [m.pos[0], self.surface_y(m, cx) as f64, m.pos[2]],
            NavKind::Water | NavKind::Amphibious => [m.pos[0], m.pos[1] + m.height() * 0.5, m.pos[2]],
            NavKind::Fly => m.pos,
        }
    }

    fn surface_y(&self, m: &Mob, cx: &Cx) -> i32 {
        if self.can_float && m.in_fluid(&super::fluid::FLOATABLE) {
            let mut y = m.pos[1].floor() as i32;
            let (x, z) = (m.pos[0].floor() as i32, m.pos[2].floor() as i32);
            let mut steps = 0;
            while super::fluid::of(cx.view.block(x, y, z)).is_in(&super::fluid::FLOATABLE) {
                y += 1;
                steps += 1;
                if steps > 16 {
                    return m.pos[1].floor() as i32;
                }
            }
            y
        } else {
            (m.pos[1] + 0.5).floor() as i32
        }
    }

    /// Where in the world a place on the way is, at the height of the ground there.
    fn on_ground(&self, cx: &Cx, ship: Option<&Ship>, t: [f64; 3]) -> [f64; 3] {
        let ways = cx.ways();
        match ship {
            Some(ship) => ship.outside([t[0], self.ground_y(&Aboard::new(ship, &ways), t), t[2]]),
            None => [t[0], self.ground_y(ways.view(), t), t[2]],
        }
    }

    fn ground_y(&self, v: &dyn BlockView, t: [f64; 3]) -> f64 {
        match self.kind {
            NavKind::Water | NavKind::Amphibious | NavKind::Fly => t[1],
            _ => {
                let b = [t[0].floor() as i32, t[1].floor() as i32, t[2].floor() as i32];
                if v.block(b[0], b[1] - 1, b[2]) == ids::AIR { t[1] } else { path::floor_level(v, b[0], b[1], b[2]) }
            }
        }
    }

    /// The way over a moving structure goes along with it. A new one is needed once the mob stands
    /// on another one than it leads over, or on land, or has less room as the structure turns.
    fn sail(&mut self, m: &Mob, cx: &Cx) {
        let of = self.path.as_ref().and_then(|p| p.deck.as_ref()).map(|d| d.ship);
        if self.done() || of.is_none() && cx.scene.ships_in(&m.bb()).is_empty() {
            return;
        }
        if of.is_some() {
            let ship = self.ship(cx);
            let Some((ship, p)) = ship.zip(self.path.as_mut()) else {
                self.path = None;
                return;
            };
            p.sail(ship);
            self.target = Some(p.target);
        }
        if !m.on_ground {
            return;
        }
        let on = self.deck(m, cx);
        let places = |width: f32| (width + 1.0) as i32;
        let was = self.path.as_ref().and_then(|p| p.deck.as_ref()).map(|d| places(d.width));
        if on.map(|s| s.id) != of || on.map(|s| places(s.girth(m.width() as f32))) != was {
            self.recompute(m, cx);
        }
    }

    /// One tick: follow the path and tell the move control where to go.
    pub fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if self.paused {
            return;
        }
        self.tick += 1;
        self.sail(m, cx);
        if self.delayed_recompute {
            self.recompute(m, cx);
        }
        if self.kind == NavKind::WallClimber && self.done() {
            if let Some(c) = self.climb_to {
                let w = m.width();
                let near = |p: [f64; 3]| {
                    let d = [c[0] as f64 + 0.5 - p[0], c[1] as f64 + 0.5 - p[1], c[2] as f64 + 0.5 - p[2]];
                    d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < w * w
                };
                let level = [m.pos[0], (m.pos[1]).floor() + 0.0, m.pos[2]];
                let near_level = {
                    let d = [c[0] as f64 + 0.5 - m.pos[0], m.pos[1].floor() + 0.5 - m.pos[1], c[2] as f64 + 0.5 - m.pos[2]];
                    let _ = level;
                    d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < w * w
                };
                if !near(m.pos) && (!(m.pos[1] > c[1] as f64) || !near_level) {
                    m.ai.mover.set_wanted([c[0] as f64, c[1] as f64, c[2] as f64], self.speed);
                } else {
                    self.climb_to = None;
                }
            }
            return;
        }
        if self.done() {
            return;
        }
        if self.can_update_path(m) {
            self.follow(m, cx);
        } else if self.path.is_some() {
            let ship = self.ship(cx);
            let at = ship.map_or(m.pos, |s| s.inside(m.pos));
            let surface = ship.map_or_else(|| self.surface_y(m, cx) as f64, |_| (at[1] + 0.5).floor());
            let p = self.path.as_mut().unwrap();
            if !p.done() {
                let pos = p.entity_pos_at(m.width(), p.next);
                if self.kind == NavKind::Fly {
                    if m.block_pos() == [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32] {
                        p.next += 1;
                    }
                } else {
                    let mp = [at[0], surface, at[2]];
                    if mp[1] > pos[1] && !m.on_ground && mp[0].floor() == pos[0].floor() && mp[2].floor() == pos[2].floor() {
                        p.next += 1;
                    }
                }
            }
        }
        if let Some(p) = &self.path {
            if !p.done() {
                let to = self.on_ground(cx, self.ship(cx), p.entity_pos_at(m.width(), p.next));
                m.ai.mover.set_wanted(to, self.speed);
            }
        }
    }

    fn follow(&mut self, m: &mut Mob, cx: &mut Cx) {
        let ship = self.ship(cx);
        let at = ship.map_or(m.pos, |s| s.inside(m.pos));
        let mp = self.temp_mob_pos(m, cx, ship);
        let w = ship.map_or(m.width() as f32, |s| s.girth(m.width() as f32));
        self.max_dist_to_waypoint = if w > 0.75 { w / 2.0 } else { 0.75 - w / 2.0 };
        let max_vertical = if self.kind == NavKind::Water { 0.5 } else { 1.0 };
        let Some(p) = &self.path else { return };
        let n = p.cell(p.next);
        let close = (at[0] - (n[0] as f64 + 0.5)).abs() < self.max_dist_to_waypoint as f64
            && (at[2] - (n[2] as f64 + 0.5)).abs() < self.max_dist_to_waypoint as f64
            && (at[1] - n[1] as f64).abs() < max_vertical;
        if close || (can_cut_corner(m, p.next_node().ty) && self.target_next_in_direction(m, cx, mp)) {
            self.advance(m, cx);
        }
        self.stuck_detection(m, cx, mp);
    }

    fn target_next_in_direction(&self, m: &Mob, cx: &Cx, mp: [f64; 3]) -> bool {
        let Some(p) = &self.path else { return false };
        if p.next + 1 >= p.nodes.len() {
            return false;
        }
        let n = p.cell(p.next);
        let cur = [n[0] as f64 + 0.5, n[1] as f64, n[2] as f64 + 0.5];
        let d2 = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
        if d2(mp, cur) >= 4.0 {
            return false;
        }
        if self.can_move_directly(m, cx, mp, p.entity_pos_at(m.width(), p.next)) {
            return true;
        }
        let nn = p.cell(p.next + 1);
        let next = [nn[0] as f64 + 0.5, nn[1] as f64, nn[2] as f64 + 0.5];
        let to_cur = [cur[0] - mp[0], cur[1] - mp[1], cur[2] - mp[2]];
        let to_next = [next[0] - mp[0], next[1] - mp[1], next[2] - mp[2]];
        let (lc, ln) = (to_cur.iter().map(|v| v * v).sum::<f64>(), to_next.iter().map(|v| v * v).sum::<f64>());
        if !(ln < lc) && !(lc < 0.5) {
            return false;
        }
        let (a, b) = (lc.sqrt(), ln.sqrt());
        if a == 0.0 || b == 0.0 {
            return false;
        }
        (to_cur[0] * to_next[0] + to_cur[1] * to_next[1] + to_cur[2] * to_next[2]) / (a * b) < 0.0
    }

    fn can_move_directly(&self, m: &Mob, cx: &Cx, from: [f64; 3], to: [f64; 3]) -> bool {
        match self.kind {
            NavKind::Water => clear_between(cx.view, m, from, to, false),
            NavKind::Fly => clear_between(cx.view, m, from, to, true),
            NavKind::Amphibious => m.in_liquid() && clear_between(cx.view, m, from, to, false),
            _ => false,
        }
    }

    fn advance(&mut self, m: &Mob, cx: &Cx) {
        if let Some(p) = &mut self.path {
            p.next += 1;
        }
        self.reset_stuck(m, cx);
    }

    fn reset_stuck(&mut self, m: &Mob, cx: &Cx) {
        self.last_stuck_check = self.tick;
        self.last_stuck_pos = self.temp_mob_pos(m, cx, self.ship(cx));
    }

    /// `getStuckCountdown`: ticks until it looks again whether it got anywhere.
    pub fn stuck_countdown(&self) -> i32 {
        (100 - (self.tick - self.last_stuck_check)).max(0)
    }

    fn reset_timeout(&mut self) {
        self.timeout_node = [0; 3];
        self.timeout_timer = 0;
        self.timeout_limit = 0.0;
        self.stuck = false;
    }

    fn stuck_detection(&mut self, m: &Mob, cx: &Cx, mp: [f64; 3]) {
        if self.tick - self.last_stuck_check > 100 {
            let s = m.speed;
            let eff = if s >= 1.0 { s } else { s * s };
            let thr = (eff * 100.0 * 0.25) as f64;
            let d = (mp[0] - self.last_stuck_pos[0]).powi(2) + (mp[1] - self.last_stuck_pos[1]).powi(2) + (mp[2] - self.last_stuck_pos[2]).powi(2);
            if d < thr * thr {
                self.stuck = true;
                self.stop();
            } else {
                self.stuck = false;
            }
            self.last_stuck_check = self.tick;
            self.last_stuck_pos = mp;
        }
        if let Some(p) = &self.path {
            if !p.done() {
                let pos = p.cell(p.next);
                let time = cx.tick;
                if pos == self.timeout_node {
                    self.timeout_timer += time - self.last_timeout_check;
                } else {
                    self.timeout_node = pos;
                    let c = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
                    let dist = ((mp[0] - c[0]).powi(2) + (mp[1] - c[1]).powi(2) + (mp[2] - c[2]).powi(2)).sqrt();
                    self.timeout_limit = if m.speed > 0.0 { dist / m.speed as f64 * 20.0 } else { 0.0 };
                }
                if self.timeout_limit > 0.0 && self.timeout_timer as f64 > self.timeout_limit * 3.0 {
                    self.reset_timeout();
                    self.stop();
                }
                self.last_timeout_check = time;
            }
        }
    }

    /// `isStableDestination`.
    pub fn stable_destination(&self, v: &dyn BlockView, p: [i32; 3]) -> bool {
        let reg = registry();
        if self.only_water {
            return reg.block_of(v.block(p[0], p[1], p[2])).name == "water";
        }
        if self.over_any_block {
            return !reg.info(v.block(p[0], p[1] - 1, p[2])).has(crate::data::blocks::flag::AIR);
        }
        match self.kind {
            NavKind::Water => !reg.info(v.block(p[0], p[1], p[2])).has(crate::data::blocks::flag::SOLID_RENDER),
            NavKind::Amphibious => v.block(p[0], p[1] - 1, p[2]) != ids::AIR,
            NavKind::Fly => view::has_shape(v.block(p[0], p[1], p[2])),
            _ => reg.info(v.block(p[0], p[1] - 1, p[2])).has(crate::data::blocks::flag::SOLID_RENDER),
        }
    }

    pub fn can_navigate_ground(&self) -> bool {
        !matches!(self.kind, NavKind::Water | NavKind::Fly)
    }

    /// The path type at a position for this mob (`NodeEvaluator.getPathType`).
    pub fn path_type(&self, m: &Mob, cx: &Cx, p: [i32; 3]) -> PathType {
        let pm = self.path_mob(m, cx);
        Finder::new(cx.ways().view(), &pm, self.eval(m)).of(m).type_at(p[0], p[1], p[2])
    }
}

fn can_cut_corner(m: &Mob, t: PathType) -> bool {
    // Frogs keep to the middle at the water's edge (`FrogPathNavigation`).
    if t == PathType::WaterBorder && m.ty == super::types_gen::id::FROG {
        return false;
    }
    !matches!(t, PathType::FireInNeighbor | PathType::DamagingInNeighbor | PathType::WalkableDoor)
}

fn clear_between(v: &dyn BlockView, m: &Mob, from: [f64; 3], to: [f64; 3], fluids: bool) -> bool {
    let to = [to[0], to[1] + m.height() * 0.5, to[2]];
    view::clip(v, from, to, fluids).is_none()
}

/// `canSeeSky`: full sky light at the block.
pub fn can_see_sky(v: &dyn BlockView, p: [i32; 3]) -> bool {
    v.light(p[0], p[1], p[2]).0 >= 15
}

/// `GroundPathNavigation.findSurfacePosition`.
fn surface(v: &dyn BlockView, pos: [i32; 3], min_y: i32, max_y: i32) -> [i32; 3] {
    let reg = registry();
    let solid = |s: u16| reg.info(s).has(crate::data::blocks::flag::SOLID);
    let [x, mut y, z] = pos;
    if v.block(x, y, z) == ids::AIR {
        let mut c = y - 1;
        while c >= min_y && v.block(x, c, z) == ids::AIR {
            c -= 1;
        }
        if c >= min_y {
            return [x, c + 1, z];
        }
        c = y + 1;
        while c <= max_y && v.block(x, c, z) == ids::AIR {
            c += 1;
        }
        y = c;
    }
    if !solid(v.block(x, y, z)) {
        return [x, y, z];
    }
    let mut c = y + 1;
    while c <= max_y && solid(v.block(x, c, z)) {
        c += 1;
    }
    [x, c, z]
}

/// How a mob turns its wishes into movement (vanilla `MoveControl` and its kinds).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum MoveKind {
    #[default]
    Standard,
    /// `FlyingMoveControl(maxTurn, hoversInPlace)`.
    Flying { max_turn: i32, hovers: bool },
    /// `SmoothSwimmingMoveControl`.
    SmoothSwimming { max_turn_x: i32, max_turn_y: i32, in_water: f32, outside: f32, gravity: bool },
    /// The mob's behaviour moves it (`Behavior::move_tick`).
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Op {
    #[default]
    Wait,
    MoveTo,
    Strafe,
    Jumping,
}

#[derive(Clone, Debug, Default)]
pub struct MoveControl {
    pub kind: MoveKind,
    pub wanted: [f64; 3],
    pub speed: f64,
    pub strafe_fwd: f32,
    pub strafe_right: f32,
    pub op: Op,
    /// The last speed above zero that was asked for (a rabbit's next jump).
    pub last_speed: f64,
}

impl MoveControl {
    pub fn has_wanted(&self) -> bool {
        self.op == Op::MoveTo
    }
    pub fn set_wanted(&mut self, p: [f64; 3], speed: f64) {
        self.wanted = p;
        self.speed = speed;
        if speed > 0.0 {
            self.last_speed = speed;
        }
        if self.op != Op::Jumping {
            self.op = Op::MoveTo;
        }
    }
    pub fn strafe(&mut self, fwd: f32, right: f32) {
        self.op = Op::Strafe;
        self.strafe_fwd = fwd;
        self.strafe_right = right;
        self.speed = 0.25;
    }
    pub fn set_wait(&mut self) {
        self.op = Op::Wait;
    }
}

/// `MoveControl.tick` (and the flying and swimming kinds).
pub fn move_tick(m: &mut Mob, cx: &mut Cx) {
    let kind = m.ai.mover.kind;
    match kind {
        MoveKind::Standard => standard_move(m, cx),
        MoveKind::Flying { max_turn, hovers } => flying_move(m, max_turn, hovers),
        MoveKind::SmoothSwimming { max_turn_x, max_turn_y, in_water, outside, gravity } => {
            smooth_swim_move(m, max_turn_x, max_turn_y, in_water, outside, gravity)
        }
        MoveKind::Custom => {
            let b = m.b;
            b.move_tick(m, cx);
        }
    }
}

/// The plain `MoveControl.tick` (custom move controls fall back on it).
pub fn standard_move(m: &mut Mob, cx: &mut Cx) {
    let mc = &mut m.ai.mover;
    match mc.op {
        Op::Strafe => {
            let speed = m.attrs.get(attr::MOVEMENT_SPEED) as f32;
            let sm = mc.speed as f32 * speed;
            let (mut xa, mut za) = (mc.strafe_fwd, mc.strafe_right);
            let mut dist = (xa * xa + za * za).sqrt();
            if dist < 1.0 {
                dist = 1.0;
            }
            dist = sm / dist;
            xa *= dist;
            za *= dist;
            let (s, c) = (super::sin(m.yaw * super::DEG), super::cos(m.yaw * super::DEG));
            let dx = xa * c - za * s;
            let dz = za * c + xa * s;
            let p = [(m.pos[0] + dx as f64).floor() as i32, m.pos[1].floor() as i32, (m.pos[2] + dz as f64).floor() as i32];
            let walkable = m.ai.nav.path_type(m, cx, p) == PathType::Walkable;
            let mc = &mut m.ai.mover;
            if !walkable {
                mc.strafe_fwd = 1.0;
                mc.strafe_right = 0.0;
            }
            let (f, r) = (mc.strafe_fwd, mc.strafe_right);
            mc.op = Op::Wait;
            m.set_speed(sm);
            m.zza = f;
            m.xxa = r;
        }
        Op::MoveTo => {
            mc.op = Op::Wait;
            let w = mc.wanted;
            let (xd, yd, zd) = (w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]);
            if xd * xd + yd * yd + zd * zd < 2.5000003e-7 {
                m.zza = 0.0;
                return;
            }
            if !m.ai.look.held {
                let target = super::angle_of(zd, xd) - 90.0;
                m.yaw = rotlerp(m.yaw, target, 90.0);
            }
            m.set_speed((m.ai.mover.speed * m.attrs.get(attr::MOVEMENT_SPEED)) as f32);
            let bp = m.block_pos();
            let s = cx.view.block(bp[0], bp[1], bp[2]);
            let shape = view::has_shape(s);
            let reg = registry();
            let door_or_fence = reg.acts_as(s).ends_with("_door") || crate::data::items::block_extra(reg.block_index(s)).class == "FenceBlock";
            let step = m.attrs.get(attr::STEP_HEIGHT);
            if (yd > step && xd * xd + zd * zd < m.width().max(1.0)) || (shape && m.pos[1] < view::shape_top(s) + bp[1] as f64 && !door_or_fence) {
                m.ai.jump.jump();
                m.ai.mover.op = Op::Jumping;
            }
        }
        Op::Jumping => {
            let s = (mc.speed * m.attrs.get(attr::MOVEMENT_SPEED)) as f32;
            m.set_speed(s);
            if m.on_ground || (m.in_liquid() && m.b.affected_by_fluids(m)) {
                m.ai.mover.op = Op::Wait;
            }
        }
        Op::Wait => m.zza = 0.0,
    }
}

/// `Entity.setXRot`. (`rotlerp` never answers with less than 0: whoever flies up a little and keeps its
/// pitch, as angry bees do, looks straight down.)
fn set_x_rot(m: &mut Mob, x: f32) {
    m.pitch = (x % 360.0).clamp(-90.0, 90.0);
}

fn flying_move(m: &mut Mob, max_turn: i32, hovers: bool) {
    if m.ai.mover.op == Op::MoveTo {
        m.ai.mover.op = Op::Wait;
        m.set_no_gravity(true);
        let w = m.ai.mover.wanted;
        let (xd, yd, zd) = (w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]);
        if xd * xd + yd * yd + zd * zd < 2.5000003e-7 {
            m.yya = 0.0;
            m.zza = 0.0;
            return;
        }
        let target = super::angle_of(zd, xd) - 90.0;
        m.yaw = rotlerp(m.yaw, target, 90.0);
        let speed = if m.on_ground { m.ai.mover.speed * m.attrs.get(attr::MOVEMENT_SPEED) } else { m.ai.mover.speed * m.attrs.get(attr::FLYING_SPEED) } as f32;
        m.set_speed(speed);
        let sd = (xd * xd + zd * zd).sqrt();
        if yd.abs() > 1e-5 || sd.abs() > 1e-5 {
            let xr = -super::angle_of(yd, sd);
            set_x_rot(m, rotlerp(m.pitch, xr, max_turn as f32));
            m.yya = if yd > 0.0 { speed } else { -speed };
        }
    } else {
        if !hovers {
            m.set_no_gravity(false);
        }
        m.yya = 0.0;
        m.zza = 0.0;
    }
}

fn smooth_swim_move(m: &mut Mob, max_x: i32, max_y: i32, in_water: f32, outside: f32, gravity: bool) {
    if gravity && m.in_water() {
        m.vel[1] += 0.005;
    }
    if m.ai.mover.op == Op::MoveTo && !m.ai.nav.done() {
        let w = m.ai.mover.wanted;
        let (xd, yd, zd) = (w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]);
        if xd * xd + yd * yd + zd * zd < 2.5000003e-7 {
            m.zza = 0.0;
            return;
        }
        let target = super::angle_of(zd, xd) - 90.0;
        m.yaw = rotlerp(m.yaw, target, max_y as f32);
        m.body_yaw = m.yaw;
        m.head_yaw = m.yaw;
        let speed = (m.ai.mover.speed * m.attrs.get(attr::MOVEMENT_SPEED)) as f32;
        if m.in_water() {
            m.set_speed(speed * in_water);
            let sq = (xd * xd + zd * zd).sqrt();
            if yd.abs() > 1e-5 || sq.abs() > 1e-5 {
                let xr = -super::angle_of(yd, sq);
                let xr = wrap_degrees(xr).clamp(-max_x as f32, max_x as f32);
                m.pitch = rotate_towards(m.pitch, xr, 5.0);
            }
            let (c, s) = (super::cos(m.pitch * super::DEG), super::sin(m.pitch * super::DEG));
            m.zza = c * speed;
            m.yya = -s * speed;
        } else {
            let left = wrap_degrees(m.yaw - target).abs();
            let f = 1.0 - ((left - 10.0) / 50.0).clamp(0.0, 1.0);
            m.set_speed(speed * outside * f);
        }
    } else {
        m.set_speed(0.0);
        m.xxa = 0.0;
        m.yya = 0.0;
        m.zza = 0.0;
    }
}

/// `Control.rotateTowards`.
pub fn rotate_towards(from: f32, to: f32, max: f32) -> f32 {
    from + wrap_degrees(to - from).clamp(-max, max)
}

/// `Mth.rotateIfNecessary`.
pub fn rotate_if_necessary(base: f32, target: f32, max: f32) -> f32 {
    target - wrap_degrees(target - base).clamp(-max, max)
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum LookKind {
    #[default]
    Standard,
    /// `SmoothSwimmingLookControl(maxYRotFromCenter)`.
    SmoothSwimming(i32),
    /// Keeps the head pitch (`resetXRotOnTick` false), e.g. for mobs that aim.
    KeepPitch,
    /// The behaviour turns the head (`Behavior::look_tick`).
    Custom,
}

#[derive(Clone, Debug, Default)]
pub struct LookControl {
    pub kind: LookKind,
    pub wanted: [f64; 3],
    pub y_speed: f32,
    pub x_max: f32,
    pub cooldown: i32,
    /// A command turned the mob: it looks that way for this tick (`overrideLookControl`).
    pub held: bool,
}

impl LookControl {
    /// Look at a point at the mob's default turning speed.
    pub fn set(&mut self, m_head_speed: f32, m_max_x: f32, p: [f64; 3]) {
        self.set_with(p, m_head_speed, m_max_x);
    }
    pub fn set_with(&mut self, p: [f64; 3], y_speed: f32, x_max: f32) {
        self.wanted = p;
        self.y_speed = y_speed;
        self.x_max = x_max;
        self.cooldown = 2;
    }
    pub fn looking(&self) -> bool {
        self.cooldown > 0
    }
}

/// Make a mob look at a point at its default speeds (`setLookAt(x, y, z)`).
pub fn look_at(m: &mut Mob, p: [f64; 3]) {
    let (ys, xm) = (m.b.head_rot_speed(m) as f32, m.b.max_head_x_rot(m) as f32);
    m.ai.look.set_with(p, ys, xm);
}

fn x_rot_d(m: &Mob, w: [f64; 3]) -> Option<f32> {
    let e = m.eye();
    let (xd, yd, zd) = (w[0] - m.pos[0], w[1] - e[1], w[2] - m.pos[2]);
    let sd = (xd * xd + zd * zd).sqrt();
    if yd.abs() <= 1e-5 && sd.abs() <= 1e-5 { None } else { Some(-super::angle_of(yd, sd)) }
}

fn y_rot_d(m: &Mob, w: [f64; 3]) -> Option<f32> {
    let (xd, zd) = (w[0] - m.pos[0], w[2] - m.pos[2]);
    if zd.abs() <= 1e-5 && xd.abs() <= 1e-5 { None } else { Some(super::angle_of(zd, xd) - 90.0) }
}

/// The plain `LookControl.tick` (custom look controls fall back on it); `level` lets the
/// head come back to level (`resetXRotOnTick`).
pub fn standard_look(m: &mut Mob, level: bool) {
    let max_y = m.b.max_head_y_rot(m) as f32;
    if level {
        m.pitch = 0.0;
    }
    let l = m.ai.look.clone();
    if l.cooldown > 0 {
        m.ai.look.cooldown -= 1;
        if let Some(y) = y_rot_d(m, l.wanted) {
            m.head_yaw = rotate_towards(m.head_yaw, y, l.y_speed);
        }
        if let Some(x) = x_rot_d(m, l.wanted) {
            m.pitch = rotate_towards(m.pitch, x, l.x_max);
        }
    } else {
        m.head_yaw = rotate_towards(m.head_yaw, m.body_yaw, 10.0);
    }
    if !m.ai.nav.done() || m.b.stiff_neck(m) {
        m.head_yaw = rotate_if_necessary(m.head_yaw, m.body_yaw, max_y);
    }
}

/// `LookControl.tick`.
pub fn look_tick(m: &mut Mob, cx: &mut Cx) {
    match m.ai.look.kind {
        LookKind::Standard => standard_look(m, true),
        LookKind::KeepPitch => standard_look(m, false),
        LookKind::SmoothSwimming(max_center) => {
            let l = m.ai.look.clone();
            if l.cooldown > 0 {
                m.ai.look.cooldown -= 1;
                if let Some(y) = y_rot_d(m, l.wanted) {
                    m.head_yaw = rotate_towards(m.head_yaw, y + 20.0, l.y_speed);
                }
                if let Some(x) = x_rot_d(m, l.wanted) {
                    set_x_rot(m, rotate_towards(m.pitch, x + 10.0, l.x_max));
                }
            } else {
                if m.ai.nav.done() {
                    m.pitch = rotate_towards(m.pitch, 0.0, 5.0);
                }
                m.head_yaw = rotate_towards(m.head_yaw, m.body_yaw, l.y_speed);
            }
            let d = wrap_degrees(m.head_yaw - m.body_yaw);
            if d < -(max_center as f32) {
                m.body_yaw -= 4.0;
            } else if d > max_center as f32 {
                m.body_yaw += 4.0;
            }
        }
        LookKind::Custom => {
            let b = m.b;
            b.look_tick(m, cx);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct JumpControl {
    pub jump: bool,
}

impl JumpControl {
    pub fn jump(&mut self) {
        self.jump = true;
    }
}

/// `BodyRotationControl` (vanilla runs its `clientTick` on the server too).
#[derive(Clone, Debug, Default)]
pub struct BodyRotation {
    pub stable_time: i32,
    pub last_stable_head: f32,
}

pub fn body_tick(m: &mut Mob) {
    if !m.b.turns_body(m) {
        return;
    }
    let max = m.b.max_head_y_rot(m) as f32;
    let (xd, zd) = (m.pos[0] - m.old_pos[0], m.pos[2] - m.old_pos[2]);
    if xd * xd + zd * zd > 2.5000003e-7 {
        m.body_yaw = m.yaw;
        m.head_yaw = rotate_if_necessary(m.head_yaw, m.body_yaw, max);
        m.ai.body.last_stable_head = m.head_yaw;
        m.ai.body.stable_time = 0;
    } else if (m.head_yaw - m.ai.body.last_stable_head).abs() > 15.0 {
        m.ai.body.stable_time = 0;
        m.ai.body.last_stable_head = m.head_yaw;
        m.body_yaw = rotate_if_necessary(m.body_yaw, m.head_yaw, max);
    } else {
        m.ai.body.stable_time += 1;
        if m.ai.body.stable_time > 10 {
            let t = m.ai.body.stable_time - 10;
            let f = (t as f32 / 10.0).clamp(0.0, 1.0);
            let remaining = max * (1.0 - f);
            m.body_yaw = rotate_if_necessary(m.body_yaw, m.head_yaw, remaining);
        }
    }
}
