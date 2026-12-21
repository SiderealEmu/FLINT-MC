//! Travel between dimensions, ported from vanilla 26.4.1. Standing in a nether portal
//! (`NetherPortalBlock`, `PortalProcessor`, `Entity.handlePortal`) takes players and items
//! to the other side, where the nearest portal is used or a new one is built
//! (`PortalForcer`), and they come out where they went in relative to the frame. End portals
//! (`EndPortalBlock`) lead to the End's obsidian platform (`EndPlatformFeature`) and back to
//! the respawn point, with the credits the first time.
//!
//! Flint finds portals without vanilla's point-of-interest storage: every world indexes
//! portal blocks as chunks load by reading section palettes (`World::portal_blocks`), so a
//! chunk without portals costs a few comparisons. While a survival player waits out the
//! portal delay, the chunks on the far side are read from disk and generated in the
//! background, so the trip itself rarely waits for the disk or the generator.

use super::update::*;
use super::*;
use crate::data::behavior;
use crate::game::player::{PortalKind, PortalTimer};
use crate::world::dim::Dim;
use crate::world::is_nether_portal;

/// `Player.getDimensionChangingDelay`: ticks before a player can use a portal again.
const PLAYER_COOLDOWN: i32 = 10;
/// `Entity.getDimensionChangingDelay` for everything else.
pub(super) const ENTITY_COOLDOWN: u16 = 300;
/// `ServerLevel.END_SPAWN_POINT`.
const END_SPAWN: P = [100, 50, 0];
/// The default world border's half size (the Nether and End have their own borders, which
/// Flint does not change yet).
const BORDER_MAX: f64 = 29_999_984.0;

/// `BlockUtil.FoundRectangle` of a portal: the bottom corner on the axis' negative side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub min: P,
    pub width: i32,
    pub height: i32,
}

/// How the traveller's rotation changes (vanilla `Relative` flags of the transition).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Rot {
    /// Turned by this many degrees (nether portals: 0 or 90).
    Add(f32),
    /// Facing this way, pitch kept (into the End: west).
    Yaw(f32),
    /// Facing this way (a respawn point's angles).
    Both(f32, f32),
}

/// Where a portal leads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Exit {
    pub dim: Dim,
    pub pos: [f64; 3],
    pub rot: Rot,
    /// `TeleportTransition.PLAY_PORTAL_SOUND` (not when leaving the End).
    pub sound: bool,
}

/// What `portal_exit` needs to know about whoever goes through.
pub(super) struct Traveller {
    pub pos: [f64; 3],
    pub width: f64,
    pub height: f64,
    /// Living entities come out in the middle of the frame's depth.
    pub living: bool,
    pub player: Option<i32>,
    pub spectator: bool,
}

#[inline]
fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

/// The portal's `axis` is x.
#[inline]
fn axis_x(state: u16) -> bool {
    kind::value(state, "axis") != Some("z")
}

#[inline]
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn dist2(a: P, b: P) -> i64 {
    let d = [(a[0] - b[0]) as i64, (a[1] - b[1]) as i64, (a[2] - b[2]) as i64];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// `BlockPos.spiralAround`: the square of columns around `center`, nearest first, in
/// vanilla's order (it decides between equally near spots).
fn spiral(center: P, radius: i32, first: P, second: P) -> Vec<P> {
    let neg = |d: P| [-d[0], -d[1], -d[2]];
    let dirs = [first, second, neg(first), neg(second)];
    let mut out = Vec::with_capacity(((2 * radius + 1) * (2 * radius + 1)) as usize);
    let mut last = add(center, second);
    let legs = 4 * radius;
    let (mut leg, mut leg_size, mut leg_index) = (-1i32, 0i32, 0i32);
    loop {
        let cur = add(last, dirs[((leg + 4) % 4) as usize]);
        last = cur;
        if leg_index >= leg_size {
            if leg >= legs {
                break;
            }
            leg += 1;
            leg_index = 0;
            leg_size = leg / 2 + 1;
        }
        leg_index += 1;
        out.push(cur);
    }
    out
}

/// `BlockUtil.getMaxRectangleLocation`: the largest rectangle under a histogram, as
/// (first column, last column) and height.
fn max_rectangle(columns: &[i32]) -> ((i32, i32), i32) {
    let (mut max_start, mut max_end, mut max_height) = (0i32, 0i32, 0i32);
    let mut stack: Vec<usize> = vec![0];
    for column in 1..=columns.len() {
        let height = if column == columns.len() { 0 } else { columns[column] };
        while let Some(&top) = stack.last() {
            let stack_height = columns[top];
            if height >= stack_height {
                stack.push(column);
                break;
            }
            stack.pop();
            let start = stack.last().map_or(0, |&t| t + 1);
            if stack_height * (column - start) as i32 > max_height * (max_end - max_start) {
                max_end = column as i32;
                max_start = start as i32;
                max_height = stack_height;
            }
        }
        if stack.is_empty() {
            stack.push(column);
        }
    }
    ((max_start, max_end - 1), max_height)
}

/// `BlockUtil.getLargestRectangleAround` along a horizontal axis and up, 21 blocks each way
/// at most: the biggest rectangle of blocks passing `test` that holds `center`.
pub(super) fn largest_rectangle(center: P, along_x: bool, test: impl Fn(P) -> bool) -> Rect {
    let at = |a: i32, b: i32| if along_x { [center[0] + a, center[1] + b, center[2]] } else { [center[0], center[1] + b, center[2] + a] };
    // `getLimit`: how many blocks in a row pass, stepping (da, db) from (a, b).
    let limit = |a: i32, b: i32, da: i32, db: i32, lim: i32| {
        let mut m = 0;
        while m < lim && test(at(a + da * (m + 1), b + db * (m + 1))) {
            m += 1;
        }
        m
    };
    let neg1 = limit(0, 0, -1, 0, 21);
    let pos1 = limit(0, 0, 1, 0, 21);
    let ci1 = neg1 as usize;
    let mut bounds = vec![(0i32, 0i32); ci1 + 1 + pos1 as usize];
    bounds[ci1] = (limit(0, 0, 0, -1, 21), limit(0, 0, 0, 1, 21));
    let ci2 = bounds[ci1].0;
    for i in 1..=neg1 {
        let last = bounds[ci1 - (i as usize - 1)];
        bounds[ci1 - i as usize] = (limit(-i, 0, 0, -1, last.0), limit(-i, 0, 0, 1, last.1));
    }
    for i in 1..=pos1 {
        let last = bounds[ci1 + i as usize - 1];
        bounds[ci1 + i as usize] = (limit(i, 0, 0, -1, last.0), limit(i, 0, 0, 1, last.1));
    }
    let (mut min1, mut min2, mut size1, mut size2) = (0, 0, 0, 0);
    let mut columns = vec![0i32; bounds.len()];
    for i2 in (0..=ci2).rev() {
        for (i1, &(bmin, bmax)) in bounds.iter().enumerate() {
            let (lo, hi) = (ci2 - bmin, ci2 + bmax);
            columns[i1] = if i2 >= lo && i2 <= hi { hi + 1 - i2 } else { 0 };
        }
        let ((a, b), h) = max_rectangle(&columns);
        let (n1, n2) = (1 + b - a, h);
        if n1 * n2 > size1 * size2 {
            min1 = a;
            min2 = i2;
            size1 = n1;
            size2 = n2;
        }
    }
    Rect { min: at(min1 - ci1 as i32, min2 - ci2), width: size1, height: size2 }
}

/// `PortalShape.getRelativePosition`: where in the portal (0..1 across, 0..1 up, blocks
/// off the frame's middle) an entity of this size stands.
pub(super) fn relative_position(r: &Rect, along_x: bool, pos: [f64; 3], width: f64, height: f64) -> [f64; 3] {
    let (a, f) = if along_x { (0, 2) } else { (2, 0) };
    let w = r.width as f64 - width;
    let h = r.height as f64 - height;
    let right = if w > 0.0 { ((pos[a] - (r.min[a] as f64 + width / 2.0)) / w).clamp(0.0, 1.0) } else { 0.5 };
    let up = if h > 0.0 { ((pos[1] - r.min[1] as f64) / h).clamp(0.0, 1.0) } else { 0.0 };
    [right, up, pos[f] - (r.min[f] as f64 + 0.5)]
}

impl Sim {
    // ---------- standing in portals ----------

    /// `Entity.setAsInsidePortal` for a player (from the blocks they stand in).
    pub(super) fn player_in_portal(&mut self, id: i32, kind: PortalKind, pos: P) {
        let in_end = self.dim() == Dim::End;
        if kind == PortalKind::Gateway {
            // `EndGatewayBlock.entityInside`: only living, waking players, and only through a
            // gateway that isn't cooling down (which then starts cooling down).
            let can = self.players.get(&id).is_some_and(|p| !p.dead && !p.portal.won_game && p.sleep.bed.is_none());
            if !can || !self.gateway_admits(pos) {
                return;
            }
        }
        let delay = self.rules.int("players_nether_portal_default_delay");
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.portal.won_game {
            return;
        }
        // `EndPortalBlock.entityInside`: the first way out of the End rolls the credits.
        if kind == PortalKind::End && in_end && p.extra.int("seenCredits").unwrap_or(0) == 0 {
            self.show_credits(id);
            return;
        }
        let waits = kind == PortalKind::Nether && delay > 1 && p.survival_like();
        let st = &mut p.portal;
        if st.cooldown > 0 {
            st.cooldown = PLAYER_COOLDOWN;
            return;
        }
        if let Some(t) = st.timer.as_mut().filter(|t| t.kind == kind) {
            if !t.inside {
                t.entry = pos;
                t.inside = true;
            }
            return;
        }
        st.timer = Some(PortalTimer { kind, entry: pos, time: 0, inside: true });
        if waits {
            self.prefetch_exit(id);
        }
    }

    /// `Entity.handlePortal` for a player, once a tick after the blocks they stand in: time
    /// in the portal adds up (and drains 4 a tick outside it) until the portal's delay.
    pub(super) fn player_portal_tick(&mut self, id: i32) {
        let (creative_delay, default_delay) = (self.rules.int("players_nether_portal_creative_delay"), self.rules.int("players_nether_portal_default_delay"));
        let Some(p) = self.players.get_mut(&id) else { return };
        // `ServerPlayer.processPortalCooldown`: not while the client is still arriving.
        if !p.portal.changing && p.portal.cooldown > 0 {
            p.portal.cooldown -= 1;
        }
        let invulnerable = p.gamemode == 1 || p.gamemode == 3;
        let alive = !p.dead;
        let Some(t) = p.portal.timer.as_mut() else { return };
        if !t.inside || !alive {
            if !t.inside {
                t.time = (t.time - 4).max(0);
            }
            if t.time <= 0 {
                p.portal.timer = None;
            }
            return;
        }
        t.inside = false;
        // `getPortalTransitionTime`: the game rule delays for nether portals, none for the End.
        let delay = match t.kind {
            PortalKind::Nether => (if invulnerable { creative_delay } else { default_delay }).max(0),
            PortalKind::End | PortalKind::Gateway => 0,
        };
        let time = t.time;
        t.time += 1;
        if time < delay {
            return;
        }
        let (kind, entry) = (t.kind, t.entry);
        p.portal.cooldown = PLAYER_COOLDOWN;
        self.player_use_portal(id, kind, entry);
    }

    /// Send a player through a portal (`teleportToPortalDestination`).
    fn player_use_portal(&mut self, id: i32, kind: PortalKind, entry: P) {
        // A plugin may keep them here (`on-portal`).
        if !self.plugin_portal(id, kind) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let height = if p.env.sneaking { 1.5 } else { PLAYER_HEIGHT };
        let t = Traveller {
            pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
            width: PLAYER_WIDTH,
            height,
            living: true,
            player: Some(id),
            spectator: p.gamemode == 3,
        };
        let old = p.snap.pos;
        let Some(exit) = self.portal_exit(&t, kind, entry) else { return };
        let (yaw, pitch) = match exit.rot {
            Rot::Add(d) => (old.yaw + d, old.pitch),
            Rot::Yaw(y) => (y, old.pitch),
            Rot::Both(y, pi) => (y, pi),
        };
        let pos = Pos { x: exit.pos[0], y: exit.pos[1], z: exit.pos[2], yaw, pitch, on_ground: false };
        let back = self.dim();
        if exit.dim == back {
            self.teleport_ent(id, exit.pos, Some([yaw, pitch]));
        } else {
            self.change_dimension(id, exit.dim, pos, false);
            self.enter(back);
        }
        if exit.sound {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::PortalTravel);
            }
        }
    }

    /// `ServerPlayer.showEndCredits`.
    fn show_credits(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if !p.portal.won_game {
            p.portal.won_game = true;
            p.portal.timer = None;
            p.extra.insert("seenCredits", crate::nbt::Tag::Byte(1));
            p.send(Event::ShowCredits);
        }
    }

    /// After the credits (vanilla `PERFORM_RESPAWN` with `wonGame`): to the respawn point,
    /// keeping everything.
    pub(super) fn credits_respawn(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if !p.portal.won_game {
            return;
        }
        p.portal.won_game = false;
        let from = p.snap.dim;
        let (dim, at, yaw, pitch) = self.respawn_target(id, false, true);
        let pos = Pos { x: at[0], y: at[1], z: at[2], yaw, pitch, on_ground: true };
        let back = self.dim();
        if dim == from {
            self.enter(from);
            self.teleport_ent(id, at, Some([yaw, pitch]));
        } else {
            self.change_dimension(id, dim, pos, false);
        }
        self.enter(back);
    }

    /// Where a player goes when they respawn: their spawn point if it still works, else the
    /// world spawn (`findRespawnPositionAndUseSpawnBlock`, bed.rs). `consume`: an anchor
    /// loses a charge. A missing or blocked spawn point tells the player, and respawning
    /// (`forget`) forgets it (vanilla `PlayerList.respawn` doesn't copy it).
    pub(super) fn respawn_target(&mut self, id: i32, consume: bool, forget: bool) -> (Dim, [f64; 3], f32, f32) {
        match self.find_respawn(id, consume) {
            super::bed::Respawn::At(d, at, yaw, pitch) => (d, at, yaw, pitch),
            // Somewhere around the world spawn (`TeleportTransition.createDefault`).
            super::bed::Respawn::World => (Dim::Overworld, self.shared_spawn_pos(), 0.0, 0.0),
            super::bed::Respawn::Missing => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.send(Event::Cmd(Arc::new(super::command_out::CmdEvent::NoRespawnBlock)));
                    if forget {
                        p.extra.remove("respawn");
                    }
                }
                (Dim::Overworld, self.shared_spawn_pos(), 0.0, 0.0)
            }
        }
    }

    /// The portal block (if any) a box of this size at `pos` is inside: nether portals fill
    /// their block, end portals only their middle (vanilla inside shapes).
    pub(super) fn portal_touching(&self, pos: [f64; 3], width: f64, height: f64) -> Option<(PortalKind, P)> {
        let b = Aabb::at(pos, width, height);
        let e = 1.0e-5_f32 as f64;
        let (lo, hi) = (b.min.map(|v| (v + e).floor() as i32), b.max.map(|v| (v - e).floor() as i32));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let s = self.world.get_block(x, y, z);
                    match crate::game::mob::blocks::special(s) {
                        crate::game::mob::blocks::Special::NetherPortal => return Some((PortalKind::Nether, [x, y, z])),
                        crate::game::mob::blocks::Special::EndGateway => return Some((PortalKind::Gateway, [x, y, z])),
                        crate::game::mob::blocks::Special::EndPortal => {
                            let shape =
                                Aabb { min: [x as f64, y as f64 + 6.0 / 16.0, z as f64], max: [x as f64 + 1.0, y as f64 + 12.0 / 16.0, z as f64 + 1.0] };
                            if shape.intersects(&b) {
                                return Some((PortalKind::End, [x, y, z]));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        None
    }

    /// Items, orbs, falling blocks and TNT in portals (`Entity.handlePortal`): they go
    /// through at once and wait 300 ticks before the next trip.
    pub(super) fn entity_portals(&mut self) {
        let mut going: Vec<(i32, PortalKind, P)> = Vec::new();
        let ids: Vec<i32> = self.entities.keys().copied().collect();
        for id in ids {
            let Some(e) = self.entities.get(&id) else { continue };
            let size = e.size();
            let inside = self.portal_touching(e.pos, size, size);
            let Some(e) = self.entities.get_mut(&id) else { continue };
            e.portal_cooldown = e.portal_cooldown.saturating_sub(1);
            let Some((kind, at)) = inside else { continue };
            if kind == PortalKind::Gateway && !self.gateway_admits(at) {
                continue;
            }
            let Some(e) = self.entities.get_mut(&id) else { continue };
            if e.portal_cooldown > 0 {
                e.portal_cooldown = ENTITY_COOLDOWN;
                continue;
            }
            e.portal_cooldown = ENTITY_COOLDOWN;
            going.push((id, kind, at));
        }
        for (id, kind, at) in going {
            if !self.plugin_portal(id, kind) {
                continue;
            }
            let Some(e) = self.entities.get(&id) else { continue };
            let size = e.size();
            let t = Traveller { pos: e.pos, width: size, height: size, living: false, player: None, spectator: false };
            if let Some(exit) = self.portal_exit(&t, kind, at) {
                self.move_entity(id, exit.dim, exit.pos);
            }
        }
    }

    /// Move an item, orb, falling block or TNT into another dimension.
    fn move_entity(&mut self, id: i32, to: Dim, pos: [f64; 3]) {
        let from = self.dim();
        if to == from {
            if let Some(e) = self.entities.get_mut(&id) {
                e.pos = pos;
                e.sent_pos = pos;
                let vel = e.vel;
                self.broadcast(Event::EntitiesMoved(vec![(id, pos, vel)]));
            }
            return;
        }
        let Some(mut e) = self.entities.remove(&id) else { return };
        self.item_index.0 = u64::MAX;
        self.broadcast(Event::EntitiesRemoved(vec![id]));
        e.pos = pos;
        e.sent_pos = pos;
        e.on_ground = false;
        self.enter(to);
        self.entities.insert(id, e);
        self.item_index.0 = u64::MAX;
        self.show_entity(id);
        self.enter(from);
    }

    // ---------- where portals lead ----------

    /// The far side of a portal for someone standing in it (`getPortalDestination`), building
    /// the exit portal or the End platform if need be. None when the trip can't happen.
    pub(super) fn portal_exit(&mut self, t: &Traveller, kind: PortalKind, entry: P) -> Option<Exit> {
        match kind {
            PortalKind::Nether => self.nether_exit(t, entry),
            PortalKind::End => Some(self.end_exit(t)),
            PortalKind::Gateway => self.gateway_exit(entry),
        }
    }

    /// `EndPortalBlock.getPortalDestination`.
    fn end_exit(&mut self, t: &Traveller) -> Exit {
        let from = self.dim();
        if from == Dim::End {
            if let Some(id) = t.player {
                let (dim, pos, yaw, pitch) = self.respawn_target(id, false, false);
                return Exit { dim, pos, rot: Rot::Both(yaw, pitch), sound: false };
            }
            // `Entity.adjustSpawnLocation`: on top of the world spawn's column.
            let (sx, _, sz) = self.worlds.overworld.spawn();
            let (bx, bz) = (sx.floor() as i32, sz.floor() as i32);
            let top = self.worlds.overworld.read_chunk(ChunkPos::of_block(bx, bz), |c| {
                c.heightmaps[crate::game::mob::view::HM_MOTION_BLOCKING_NO_LEAVES][(((bz & 15) << 4) | (bx & 15)) as usize] as i32 + MIN_Y
            });
            return Exit { dim: Dim::Overworld, pos: [bx as f64 + 0.5, top as f64, bz as f64 + 0.5], rot: Rot::Add(0.0), sound: true };
        }
        if !t.spectator {
            self.enter(Dim::End);
            self.end_platform([END_SPAWN[0], END_SPAWN[1] - 1, END_SPAWN[2]], true);
            self.enter(from);
        }
        let y = if t.player.is_some() { END_SPAWN[1] as f64 - 1.0 } else { END_SPAWN[1] as f64 };
        Exit { dim: Dim::End, pos: [END_SPAWN[0] as f64 + 0.5, y, END_SPAWN[2] as f64 + 0.5], rot: Rot::Yaw(90.0), sound: true }
    }

    /// `EndPlatformFeature.createEndPlatform`: a 5x5 obsidian floor with room above, in the
    /// active level.
    pub(super) fn end_platform(&mut self, origin: P, drops: bool) {
        let (obsidian, air) = (def("obsidian"), def("air"));
        for dz in -2..=2 {
            for dx in -2..=2 {
                for dy in -1..3 {
                    let q = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    let want = if dy == -1 { obsidian } else { air };
                    if kind::block(self.bs(q)) != kind::block(want) {
                        if drops {
                            self.destroy_block_world(q, true, UPDATE_LIMIT);
                        }
                        self.set_and_update(q, want);
                    }
                }
            }
        }
    }

    /// `NetherPortalBlock.getPortalDestination` and `getExitPortal`.
    fn nether_exit(&mut self, t: &Traveller, entry: P) -> Option<Exit> {
        let from = self.dim();
        let to = if from == Dim::Nether { Dim::Overworld } else { Dim::Nether };
        // `isAllowedToEnterPortal` (vanilla asks after finding the exit; asking first builds
        // no portal in a Nether nobody may enter).
        if to == Dim::Nether && !self.rules.bool("allow_entering_nether_using_portals") {
            return None;
        }
        // Where in its portal the traveller stands.
        let entry_state = self.bs(entry);
        let (along_x, offset) = if is_nether_portal(entry_state) {
            let ax = axis_x(entry_state);
            let rect = largest_rectangle(entry, ax, |q| self.bs(q) == entry_state);
            let mut o = relative_position(&rect, ax, t.pos, t.width, t.height);
            if t.living {
                o[2] = 0.0;
            }
            (ax, o)
        } else {
            (true, [0.5, 0.0, 0.0])
        };
        let approx = self.approximate_exit(t.pos, from, to);
        self.enter(to);
        let rect = match self.find_exit_portal(to, approx) {
            Some(at) => {
                let st = self.bs(at);
                largest_rectangle(at, axis_x(st), |q| self.bs(q) == st)
            }
            None if t.spectator => {
                self.enter(from);
                return None;
            }
            None => match self.create_portal(to, approx, along_x) {
                Some(r) => r,
                None => {
                    log::error!("Unable to create a portal, likely target out of worldborder");
                    self.enter(from);
                    return None;
                }
            },
        };
        // `createDimensionTransition`.
        let exit_state = self.bs(rect.min);
        let exit_x = !is_nether_portal(exit_state) || axis_x(exit_state);
        let turn = if along_x == exit_x { 0.0 } else { 90.0 };
        let right = t.width / 2.0 + (rect.width as f64 - t.width) * offset[0];
        let up = (rect.height as f64 - t.height) * offset[1];
        let forward = 0.5 + offset[2];
        let target =
            [rect.min[0] as f64 + if exit_x { right } else { forward }, rect.min[1] as f64 + up, rect.min[2] as f64 + if exit_x { forward } else { right }];
        let pos = self.collision_free(target, t.width, t.height);
        self.enter(from);
        Some(Exit { dim: to, pos, rot: Rot::Add(turn), sound: true })
    }

    /// The block a nether trip aims for: the position scaled by the dimensions' coordinate
    /// scales, inside the destination's border.
    fn approximate_exit(&self, pos: [f64; 3], from: Dim, to: Dim) -> P {
        let scale = from.coordinate_scale() / to.coordinate_scale();
        let (x, z) = self.border_clamp(to, pos[0] * scale, pos[2] * scale);
        [x.floor() as i32, pos[1].floor() as i32, z.floor() as i32]
    }

    fn border_clamp(&self, d: Dim, x: f64, z: f64) -> (f64, f64) {
        if d == Dim::Overworld {
            return self.cmd.border.clamp(x, z);
        }
        let e = 1.0e-5_f32 as f64;
        (x.clamp(-BORDER_MAX, BORDER_MAX - e), z.clamp(-BORDER_MAX, BORDER_MAX - e))
    }

    pub(super) fn border_contains(&self, d: Dim, p: P) -> bool {
        let (x, z) = (p[0] as f64, p[2] as f64);
        if d == Dim::Overworld {
            return self.cmd.border.contains(x, z);
        }
        let m = BORDER_MAX.min(self.cmd.border.max as f64);
        (-m..m).contains(&x) && (-m..m).contains(&z)
    }

    /// The chunks a portal search around `approx` looks in (16 blocks into the Nether, 128
    /// out of it, in a square).
    fn search_chunks(approx: P, to_nether: bool) -> Vec<ChunkPos> {
        let r = if to_nether { 16 } else { 128 };
        let mut out = Vec::new();
        for cz in (approx[2] - r) >> 4..=(approx[2] + r) >> 4 {
            for cx in (approx[0] - r) >> 4..=(approx[0] + r) >> 4 {
                out.push(ChunkPos { x: cx, z: cz });
            }
        }
        out
    }

    /// `PortalForcer.findClosestPortalPosition` in the active level: the nearest portal block
    /// in the square (then the lowest).
    fn find_exit_portal(&self, d: Dim, approx: P) -> Option<P> {
        let to_nether = d == Dim::Nether;
        let r = if to_nether { 16 } else { 128 };
        let chunks = Self::search_chunks(approx, to_nether);
        self.world.load_existing(&chunks);
        let mut best: Option<(i64, P)> = None;
        for cp in chunks {
            for q in self.world.portal_blocks(cp) {
                if (q[0] - approx[0]).abs() > r || (q[2] - approx[2]).abs() > r || !self.border_contains(d, q) || !is_nether_portal(self.bs(q)) {
                    continue;
                }
                let d2 = dist2(q, approx);
                if best.is_none_or(|(bd, bq)| d2 < bd || (d2 == bd && q[1] < bq[1])) {
                    best = Some((d2, q));
                }
            }
        }
        best.map(|(_, q)| q)
    }

    /// `PortalForcer.canPortalReplaceBlock`.
    fn portal_can_replace(&self, p: P) -> bool {
        let s = self.bs(p);
        behavior::replaceable(s) && crate::game::fluid::of(s).is_empty()
    }

    /// `PortalForcer.canHostFrame`: solid ground under the frame and room for it, shifted
    /// `off` blocks sideways.
    fn can_host_frame(&self, base: P, dir: P, cw: P, off: i32) -> bool {
        for w in -1..3 {
            for h in -1..4 {
                let q = [base[0] + dir[0] * w + cw[0] * off, base[1] + h, base[2] + dir[2] * w + cw[2] * off];
                if h < 0 && !behavior::solid(self.bs(q)) {
                    return false;
                }
                if h >= 0 && !self.portal_can_replace(q) {
                    return false;
                }
            }
        }
        true
    }

    /// The first free block above a column's top motion-blocking block.
    fn motion_blocking_height(&self, x: i32, z: i32) -> i32 {
        self.world.read_chunk(ChunkPos::of_block(x, z), |c| {
            c.heightmaps[crate::game::mob::view::HM_MOTION_BLOCKING][(((z & 15) << 4) | (x & 15)) as usize] as i32 + MIN_Y
        })
    }

    /// `PortalForcer.createPortal` in the active level: the nearest spot within 16 blocks with
    /// ground and room for a 2x3 portal (sideways room too if any spot has it), else a
    /// platform carved at `origin`; then the obsidian frame and the portal.
    pub(super) fn create_portal(&mut self, d: Dim, origin: P, along_x: bool) -> Option<Rect> {
        let dir: P = if along_x { [1, 0, 0] } else { [0, 0, 1] };
        // `Direction.getClockWise`: east -> south, south -> west.
        let cw: P = if along_x { [0, 0, 1] } else { [-1, 0, 0] };
        let min_y = d.min_y();
        let max_placeable = (d.max_y() - 1).min(min_y + d.logical_height() - 1);
        let mut full: Option<(i64, P)> = None;
        let mut partial: Option<(i64, P)> = None;
        for col in spiral(origin, 16, [1, 0, 0], [0, 0, 1]) {
            let height = max_placeable.min(self.motion_blocking_height(col[0], col[2]));
            if !self.border_contains(d, col) || !self.border_contains(d, add(col, dir)) {
                continue;
            }
            let mut y = height;
            while y >= min_y {
                if self.portal_can_replace([col[0], y, col[2]]) {
                    let first_empty = y;
                    while y > min_y && self.portal_can_replace([col[0], y - 1, col[2]]) {
                        y -= 1;
                    }
                    let dy = first_empty - y;
                    if y + 4 <= max_placeable && (dy <= 0 || dy >= 3) {
                        let base = [col[0], y, col[2]];
                        if self.can_host_frame(base, dir, cw, 0) {
                            let d2 = dist2(origin, base);
                            if self.can_host_frame(base, dir, cw, -1) && self.can_host_frame(base, dir, cw, 1) && full.is_none_or(|(fd, _)| fd > d2) {
                                full = Some((d2, base));
                            }
                            if full.is_none() && partial.is_none_or(|(pd, _)| pd > d2) {
                                partial = Some((d2, base));
                            }
                        }
                    }
                }
                y -= 1;
            }
        }
        let (obsidian, air) = (def("obsidian"), def("air"));
        let base = match full.or(partial) {
            Some((_, b)) => b,
            None => {
                let min_start = (min_y + 1).max(70);
                let max_start = max_placeable - 9;
                if max_start < min_start {
                    return None;
                }
                let (x, z) = self.border_clamp(d, (origin[0] - dir[0]) as f64, (origin[2] - dir[2]) as f64);
                let b = [x.floor() as i32, origin[1].clamp(min_start, max_start), z.floor() as i32];
                for side in -1..2 {
                    for w in 0..2 {
                        for h in -1..3 {
                            let q = [b[0] + w * dir[0] + side * cw[0], b[1] + h, b[2] + w * dir[2] + side * cw[2]];
                            self.set_and_update(q, if h < 0 { obsidian } else { air });
                        }
                    }
                }
                b
            }
        };
        for w in -1..3 {
            for h in -1..4 {
                if w == -1 || w == 2 || h == -1 || h == 3 {
                    self.set_and_update([base[0] + w * dir[0], base[1] + h, base[2] + w * dir[2]], obsidian);
                }
            }
        }
        let portal = kind::set_str(def("nether_portal"), "axis", if along_x { "x" } else { "z" });
        for w in 0..2 {
            for h in 0..3 {
                self.set_block_flags([base[0] + w * dir[0], base[1] + h, base[2] + w * dir[2]], portal, fl::CLIENTS | fl::KNOWN_SHAPE);
            }
        }
        Some(Rect { min: base, width: 2, height: 3 })
    }

    /// `PortalShape.findCollisionFreePosition`: the spot nearest `bottom` (within half a width
    /// sideways and a block up) where the box fits, else `bottom`.
    fn collision_free(&self, bottom: [f64; 3], width: f64, height: f64) -> [f64; 3] {
        if width > 4.0 || height > 4.0 {
            return bottom;
        }
        let view = crate::game::mob::view::Region::new(&self.world);
        let fits = |p: [f64; 3]| !crate::game::mob::view::has_collision(&view, &Aabb::at(p, width, height));
        if fits(bottom) {
            return bottom;
        }
        let mut spots: Vec<[f64; 3]> = Vec::new();
        for i in -2..=2 {
            for k in -2..=2 {
                for j in 0..=8 {
                    spots.push([bottom[0] + i as f64 * width / 4.0, bottom[1] + j as f64 / 8.0, bottom[2] + k as f64 * width / 4.0]);
                }
            }
        }
        let d2 = |p: &[f64; 3]| (p[0] - bottom[0]).powi(2) + (p[1] - bottom[1]).powi(2) + (p[2] - bottom[2]).powi(2);
        spots.sort_by(|a, b| d2(a).total_cmp(&d2(b)));
        spots.into_iter().find(|&p| fits(p)).unwrap_or(bottom)
    }

    /// Start reading and generating the far side of a nether portal while the player waits in
    /// it: the chunks the portal search looks at (only those already made) and the ones a new
    /// portal could go in.
    fn prefetch_exit(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let from = self.dim();
        let to = if from == Dim::Nether { Dim::Overworld } else { Dim::Nether };
        if to == Dim::Nether && !self.rules.bool("allow_entering_nether_using_portals") {
            return;
        }
        let approx = self.approximate_exit([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], from, to);
        let search = Self::search_chunks(approx, to == Dim::Nether);
        let near: Vec<ChunkPos> = Self::search_chunks(approx, true);
        let world = self.worlds.get(to);
        let spawned = std::thread::Builder::new().name("portal-prefetch".into()).spawn(move || {
            world.load_existing(&search);
            for c in near {
                world.load_if_ready(c);
            }
        });
        if let Err(e) = spawned {
            log::warn!("portal prefetch: {e}");
        }
    }
}
