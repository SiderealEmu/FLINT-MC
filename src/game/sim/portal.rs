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
use crate::game::collide::Who;
use crate::game::mob::free_spot;
use crate::game::mob::view::Region;
use crate::game::player::{PortalKind, PortalTimer, PortalTrip};
use crate::plugin::PortalWay;
use crate::world::dim::Dim;
use crate::world::is_nether_portal;

/// `Player.getDimensionChangingDelay`: ticks before a player can use a portal again.
pub(super) const PLAYER_COOLDOWN: i32 = 10;
/// `ServerLevel.END_SPAWN_POINT`.
pub(super) const END_SPAWN: P = [100, 50, 0];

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
    /// A block of the nether portal found on the far side: the chunks around it are kept
    /// going for a while (None: those around where the traveller arrives).
    pub portal: Option<P>,
}

/// What `portal_exit` needs to know about whoever goes through.
pub(super) struct Traveller {
    pub pos: [f64; 3],
    pub width: f64,
    pub height: f64,
    pub id: i32,
    /// Living entities, boats and minecarts come out in the middle of the frame's depth.
    pub centred: bool,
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

/// How many chunks around its exit a portal looks for another one, and builds.
pub(super) fn search_chunks(to: Dim) -> i32 {
    if to == Dim::Nether { 2 } else { 9 }
}

/// The chunks a new portal near `approx` may be in or reach: it stands within 16 blocks.
pub(super) fn build_chunks(approx: P) -> impl Iterator<Item = ChunkPos> {
    crate::world::ready::near_column(approx[0], approx[2], 16 + 3)
}

impl Sim {
    // ---------- standing in portals ----------

    /// `Entity.setAsInsidePortal` for a player (from the blocks they stand in).
    pub(super) fn player_in_portal(&mut self, id: i32, kind: PortalKind, pos: P) {
        let in_end = self.dim() == Dim::End;
        if kind == PortalKind::Gateway {
            // `EndGatewayBlock.entityInside`: only living, waking players, and only through a
            // gateway that isn't cooling down (which then starts cooling down).
            let Some(p) = self.players.get(&id).filter(|p| !p.dead && !p.portal.won_game && p.sleep.bed.is_none() && p.vehicle.is_none()) else { return };
            let (at, pose) = (p.snap.pos, p.stance.pose);
            let body = Aabb::at([at.x, at.y, at.z], crate::game::stance::width(pose), crate::game::stance::height(pose));
            if !self.gateway_admits(pos, body, [0.0; 3]) {
                return;
            }
        }
        let delay = self.rules.int("players_nether_portal_default_delay");
        let Some(p) = self.players.get_mut(&id) else { return };
        // `canUsePortal`: a rider goes where its vehicle does.
        if p.dead || p.portal.won_game || p.vehicle.is_some() {
            return;
        }
        // `EndPortalBlock.entityInside`: the first way out of the End rolls the credits.
        if kind == PortalKind::End && in_end && !super::travel::seen_credits(p) {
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
        // A plugin may keep them here (`on-portal`).
        if !self.plugin_portal(id, kind) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let at = p.snap.pos;
        p.portal.trip = Some(PortalTrip { kind, entry, dim: p.snap.dim, pos: [at.x, at.y, at.z], clicked: false });
        self.trip_goes_on(id);
    }

    /// `ServerPlayerGameMode.useItemOn`: a spectator who clicks on a portal goes through it.
    /// False if there is none.
    pub(super) fn spectator_uses_portal(&mut self, id: i32, at: P) -> bool {
        let kind = match registry().block_of(self.bs(at)).name {
            "nether_portal" => PortalKind::Nether,
            "end_portal" => PortalKind::End,
            "end_gateway" => PortalKind::Gateway,
            _ => return false,
        };
        if self.plugin_portal(id, kind)
            && let Some(p) = self.players.get_mut(&id)
        {
            let pos = p.feet();
            p.portal.trip = Some(PortalTrip { kind, entry: at, dim: p.snap.dim, pos, clicked: true });
            self.trip_goes_on(id);
        }
        true
    }

    /// A player whose time in a portal is up goes through as soon as the far side is there.
    /// False when they are not on such a trip.
    pub(super) fn trip_goes_on(&mut self, id: i32) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let Some(t) = p.portal.trip else { return false };
        let at = p.snap.pos;
        if p.dead || p.snap.dim != t.dim || !t.clicked && [at.x, at.y, at.z] != t.pos {
            // Something else took them away.
            p.portal.trip = None;
            return false;
        }
        if self.exit_ready(Some(id), [at.x, at.y, at.z], t.kind, t.entry) {
            if let Some(p) = self.players.get_mut(&id) {
                p.portal.trip = None;
            }
            self.player_use_portal(id, t.kind, t.entry, t.clicked);
        }
        true
    }

    /// Send a player through a portal (`teleportToPortalDestination`).
    fn player_use_portal(&mut self, id: i32, kind: PortalKind, entry: P, clicked: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let height = p.height();
        let t = Traveller {
            pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
            width: p.width(),
            height,
            id,
            centred: true,
            player: Some(id),
            spectator: p.gamemode == 3,
        };
        let Some(exit) = self.portal_exit(&t, kind, entry) else {
            // (Where nobody may enter the Nether, they hear nothing.)
            if clicked && (kind != PortalKind::Nether || self.dim() == Dim::Nether || self.rules.bool("allow_entering_nether_using_portals")) {
                self.overlay(id, Text::key("spectator.cannot_teleport").color("red"));
            }
            return;
        };
        if clicked {
            self.set_camera(id, None);
        }
        self.travel(id, &super::travel::Trip::out_of(&exit), false);
    }

    /// `ServerPlayer.showEndCredits`: whoever reads is out of the world until they are done. The
    /// others lose sight of them and they of the others, and nothing can happen to them.
    pub(super) fn show_credits(&mut self, id: i32) {
        self.body_off_its_seat(id);
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.portal.won_game) else { return };
        p.portal.won_game = true;
        p.portal.timer = None;
        p.extra.insert("seenCredits", crate::nbt::Tag::Byte(1));
        self.screens_go(id);
        self.body_vanishes(id);
        self.players[&id].send(Event::ShowCredits);
    }

    /// After the credits (vanilla `PERFORM_RESPAWN` with `wonGame`): to the respawn point,
    /// keeping everything.
    pub(super) fn credits_respawn(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if !p.portal.won_game {
            return;
        }
        p.portal.won_game = false;
        p.lands_in_a_new_body(self.s.gamemode);
        let from = p.snap.dim;
        self.has_a_new_body(id);
        self.starts_over(id);
        let (dim, at, yaw, pitch) = self.respawn_target(id, false, true);
        let pos = Pos { x: at[0], y: at[1], z: at[2], yaw, pitch, on_ground: true };
        let back = self.dim();
        if dim == from {
            self.enter(from);
            self.back_in_the_same_level(id, pos, Crossing::Poem);
            self.tell_all_about_them(id);
        } else {
            self.change_dimension_by(id, dim, pos, (pos, 0), Crossing::Poem);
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
            super::bed::Respawn::World => self.respawn_in_world(),
            super::bed::Respawn::Missing => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.send(Event::Cmd(Arc::new(super::command_out::CmdEvent::NoRespawnBlock)));
                    if forget {
                        p.extra.remove("respawn");
                    }
                }
                self.respawn_in_world()
            }
        }
    }

    pub(super) fn respawn_in_world(&mut self) -> (Dim, [f64; 3], f32, f32) {
        let at = self.world.spawn_point();
        (at.dim, self.shared_spawn_pos(at), at.yaw, at.pitch)
    }

    // ---------- where portals lead ----------

    /// The far side of a portal for someone standing in it (`getPortalDestination`), building
    /// the exit portal or the End platform if need be. None when the trip can't happen.
    pub(super) fn portal_exit(&mut self, t: &Traveller, kind: PortalKind, entry: P) -> Option<Exit> {
        if kind != PortalKind::Gateway {
            // The way out is in another level.
            self.reach(None);
        }
        match kind {
            PortalKind::Nether => self.nether_exit(t, entry),
            PortalKind::End => self.end_exit(t),
            PortalKind::Gateway => self.gateway_exit(entry),
        }
    }

    /// `EndPortalBlock.getPortalDestination`. None in a world without the End.
    fn end_exit(&mut self, t: &Traveller) -> Option<Exit> {
        let from = self.dim();
        if from == Dim::End {
            if let Some(id) = t.player {
                let (dim, pos, yaw, pitch) = self.respawn_target(id, false, false);
                return Some(Exit { dim, pos, rot: Rot::Both(yaw, pitch), sound: false, portal: None });
            }
            // `Entity.adjustSpawnLocation`: on top of the world spawn's column.
            let at = self.world.spawn_point();
            let [bx, _, bz] = at.pos;
            let top = self.worlds.get(at.dim).read_chunk(ChunkPos::of_block(bx, bz), |c| {
                c.top(crate::game::mob::view::HM_MOTION_BLOCKING_NO_LEAVES, bx, bz)
            });
            return Some(Exit { dim: at.dim, pos: [bx as f64 + 0.5, top as f64, bz as f64 + 0.5], rot: Rot::Add(at.yaw), sound: true, portal: None });
        }
        if !Dim::End.there() {
            return None;
        }
        if !t.spectator {
            self.plugins.behind = crate::plugin::Behind::who(t.id);
            self.enter(Dim::End);
            self.end_platform([END_SPAWN[0], END_SPAWN[1] - 1, END_SPAWN[2]], true);
            self.enter(from);
        }
        let y = if t.player.is_some() { END_SPAWN[1] as f64 - 1.0 } else { END_SPAWN[1] as f64 };
        Some(Exit { dim: Dim::End, pos: [END_SPAWN[0] as f64 + 0.5, y, END_SPAWN[2] as f64 + 0.5], rot: Rot::Yaw(90.0), sound: true, portal: None })
    }

    /// `EndPlatformFeature.createEndPlatform`: a 5x5 obsidian floor with room above, in the
    /// active level.
    pub(super) fn end_platform(&mut self, origin: P, drops: bool) {
        let (obsidian, air) = (def("obsidian"), def("air"));
        let places = || (-2..=2).flat_map(move |dz| (-2..=2).flat_map(move |dx| (-1..3).map(move |dy| ([origin[0] + dx, origin[1] + dy, origin[2] + dz], if dy == -1 { obsidian } else { air }))));
        let is = |s: &Self, q: P, want: u16| kind::block(s.bs(q)) == kind::block(want);
        let anew: Vec<P> = places().filter(|&(q, want)| !is(self, q, want)).map(|(q, _)| q).collect();
        if anew.is_empty() || !self.plugin_portal_open(PortalWay::Platform, anew) {
            return;
        }
        for (q, want) in places() {
            if !is(self, q, want) {
                if drops {
                    self.destroy_block_world(q, true, UPDATE_LIMIT);
                }
                self.set_and_update(q, want);
            }
        }
    }

    /// `NetherPortalBlock.getPortalDestination` and `getExitPortal`.
    fn nether_exit(&mut self, t: &Traveller, entry: P) -> Option<Exit> {
        let from = self.dim();
        let to = if from == Dim::Nether { Dim::Overworld } else { Dim::Nether };
        // `isAllowedToEnterPortal` (vanilla asks after finding the exit; asking first builds
        // no portal in a Nether nobody may enter).
        if !to.there() || to == Dim::Nether && !self.rules.bool("allow_entering_nether_using_portals") {
            return None;
        }
        // Where in its portal the traveller stands.
        let entry_state = self.bs(entry);
        let (along_x, offset) = if is_nether_portal(entry_state) {
            let ax = axis_x(entry_state);
            let rect = largest_rectangle(entry, ax, |q| self.bs(q) == entry_state);
            let mut o = relative_position(&rect, ax, t.pos, t.width, t.height);
            if t.centred {
                o[2] = 0.0;
            }
            (ax, o)
        } else {
            (true, [0.5, 0.0, 0.0])
        };
        let approx = self.approximate_exit(t.pos, from, to);
        self.plugins.behind = crate::plugin::Behind::who(t.id);
        self.enter(to);
        let found = self.find_exit_portal(to, approx);
        let rect = match found {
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
        let pos = self.collision_free(&Who::thing(t.pos[1]), target, t.width, t.height);
        self.enter(from);
        Some(Exit { dim: to, pos, rot: Rot::Add(turn), sound: true, portal: found })
    }

    /// The block a nether trip aims for: the position scaled by the dimensions' coordinate
    /// scales, inside the destination's border.
    pub(super) fn approximate_exit(&self, pos: [f64; 3], from: Dim, to: Dim) -> P {
        let scale = from.coordinate_scale() / to.coordinate_scale();
        let (x, z) = self.world.border_of(to).clamp(pos[0] * scale, pos[2] * scale);
        [x.floor() as i32, pos[1].floor() as i32, z.floor() as i32]
    }

    pub(super) fn border_contains(&self, d: Dim, p: P) -> bool {
        self.world.border_of(d).contains_block(p)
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
    pub(super) fn find_exit_portal(&self, d: Dim, approx: P) -> Option<P> {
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
            c.top(crate::game::mob::view::HM_MOTION_BLOCKING, x, z)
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
        // `Level.getHeight` says the bottom of the world where no chunk is loaded, and only the look at the block
        // there loads it. So the first column asked for in each such chunk is passed over: far from everybody
        // the new portal never stands right where one would expect it.
        let mut read = rustc_hash::FxHashSet::default();
        for col in spiral(origin, 16, [1, 0, 0], [0, 0, 1]) {
            if !self.border_contains(d, col) || !self.border_contains(d, add(col, dir)) {
                continue;
            }
            let chunk = ChunkPos::of_block(col[0], col[2]);
            let height = if !read.insert(chunk) || self.chunk_held(chunk) { max_placeable.min(self.motion_blocking_height(col[0], col[2])) } else { min_y };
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
        let found = full.or(partial).map(|f| f.1);
        let base = match found {
            Some(b) => b,
            None => {
                let min_start = (min_y + 1).max(70);
                let max_start = max_placeable - 9;
                if max_start < min_start {
                    log::error!("Unable to create a portal, likely target out of worldborder");
                    return None;
                }
                let (x, z) = self.world.border_of(d).clamp((origin[0] - dir[0]) as f64, (origin[2] - dir[2]) as f64);
                [x.floor() as i32, origin[1].clamp(min_start, max_start), z.floor() as i32]
            }
        };
        // Room for it where there is none, then the frame.
        let sides = if found.is_none() { -1..2 } else { 0..0 };
        let room = sides.flat_map(|side| (0..2).flat_map(move |w| (-1..3).map(move |h| (side, w, h))));
        let room: Vec<(P, u16)> =
            room.map(|(side, w, h)| ([base[0] + w * dir[0] + side * cw[0], base[1] + h, base[2] + w * dir[2] + side * cw[2]], if h < 0 { obsidian } else { air })).collect();
        let at = |w: i32, h: i32| [base[0] + w * dir[0], base[1] + h, base[2] + w * dir[2]];
        if self.plugins.subscribed(crate::plugin::Ev::PortalOpen) {
            let mut blocks: Vec<P> = (-1..3).flat_map(|w| (-1..4).map(move |h| (w, h))).map(|(w, h)| at(w, h)).chain(room.iter().map(|r| r.0)).collect();
            blocks.sort_unstable();
            blocks.dedup();
            if !self.plugin_portal_open(PortalWay::Exit, blocks) {
                return None;
            }
        }
        for (q, state) in room {
            self.set_and_update(q, state);
        }
        for w in -1..3 {
            for h in -1..4 {
                if w == -1 || w == 2 || h == -1 || h == 3 {
                    self.set_and_update(at(w, h), obsidian);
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
    /// sideways and a block up) where the box fits, else `bottom`. `who` is still where it was.
    fn collision_free(&self, who: &Who, bottom: [f64; 3], width: f64, height: f64) -> [f64; 3] {
        if width > 4.0 || height > 4.0 {
            return bottom;
        }
        let center = [bottom[0], bottom[1] + height / 2.0, bottom[2]];
        let mut centers = free_spot::around(center, [width, 0.0, width]);
        centers.max[1] += 1.0;
        let centers = centers.inflate(1.0e-6, 1.0e-6, 1.0e-6);
        let spot = free_spot::free_spot(&Region::new(&self.world), who, &centers, center, [width, height, width]);
        spot.map_or(bottom, |c| [c[0], c[1] - height / 2.0, c[2]])
    }

    /// Start reading and generating the far side of a nether portal while the player waits in
    /// it: the chunks the portal search looks at (only those already made) and the ones a new
    /// portal could go in.
    fn prefetch_exit(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let from = self.dim();
        let to = if from == Dim::Nether { Dim::Overworld } else { Dim::Nether };
        if !to.there() || to == Dim::Nether && !self.rules.bool("allow_entering_nether_using_portals") {
            return;
        }
        let approx = self.approximate_exit([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], from, to);
        let search = Self::search_chunks(approx, to == Dim::Nether);
        let near: Vec<ChunkPos> = build_chunks(approx).collect();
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
