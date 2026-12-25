//! Eyes of ender, ported from vanilla 26.4.1 `EyeOfEnder`, `EnderEyeItem` and
//! `EndPortalFrameBlock.getOrCreatePortalShape`.
//!
//! Thrown, an eye flies towards the nearest stronghold (`#eye_of_ender_located`, within 100
//! chunks): up and 12 blocks its way when the stronghold is further, easing in as it nears
//! the spot. After 4 seconds it drops back as an item four times in five, else it shatters.
//! Used on an empty end portal frame it fills it, and a ring of twelve filled frames opens
//! the portal in its middle.

use super::*;
use crate::game::kind;

/// `EndPortalFrameBlock.getOrCreatePortalShape`'s rows: frames with an eye facing north
/// (`v`), west (`>`), east (`<`) and south (`^`); `?` is anything.
const PORTAL_SHAPE: [&[u8; 5]; 5] = [b"?vvv?", b">???<", b">???<", b">???<", b"?^^^?"];
/// Unit steps of the 3D data value directions (down, up, north, south, west, east).
const DIRS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// `EyeOfEnder.updateDeltaMovement`: ease sideways towards the target (slower inside a
/// block of it) and drift up or down towards its height.
fn eye_motion(old: [f64; 3], pos: [f64; 3], target: [f64; 3]) -> [f64; 3] {
    let h = [target[0] - pos[0], target[2] - pos[2]];
    let len = (h[0] * h[0] + h[1] * h[1]).sqrt();
    let mut speed = 0.0025 * (len - (old[0] * old[0] + old[2] * old[2]).sqrt()) + (old[0] * old[0] + old[2] * old[2]).sqrt();
    let mut y = old[1];
    if len < 1.0 {
        speed *= 0.8;
        y *= 0.8;
    }
    let wanted = if pos[1] - old[1] < target[1] { 1.0 } else { -1.0 };
    // Vanilla divides by the distance even when it is 0 (and the eye goes NaN); it stops here.
    let k = if len == 0.0 { 0.0 } else { speed / len };
    [h[0] * k, y + (wanted - y) * 0.015, h[1] * k]
}

impl Sim {
    /// `EyeOfEnder.tick`.
    pub(super) fn eye_tick(&mut self, m: &mut Mob) {
        self.projectile_base_tick(m);
        let to = add(m.pos, m.vel);
        if let Some(t) = pj::proj(m).and_then(|p| p.signal) {
            m.vel = eye_motion(m.vel, to, t);
        }
        m.pos = to;
        let p = pj::proj_mut(m).unwrap();
        p.life += 1;
        if p.life <= 80 {
            return;
        }
        let (survive, item) = (p.survive, p.item.clone());
        m.removed = true;
        self.sound_of(m, "entity.ender_eye.death", 1.0, 1.0);
        if survive {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(m.pos, vel, Body::Item { stack: item, pickup_delay: 0 });
        } else {
            let [x, y, z] = m.pos.map(|v| v.floor() as i32);
            self.broadcast_near(m.pos, 64.0, Event::LevelEvent { x, y, z, java: 2003, bedrock: 2003, data: 0 });
        }
    }

    /// `EnderEyeItem.use`: throw an eye towards the nearest stronghold, unless the player
    /// looks at an end portal frame (the eye goes in there instead). Without a stronghold
    /// to find (flat worlds) nothing happens and the eye is kept.
    pub(super) fn throw_ender_eye(&mut self, id: i32, hand: u8) -> bool {
        let Some(s) = self.shooter(id) else { return false };
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let (creative, height) = (p.gamemode == 1, p.height());
        let reach = p.attr(mob::types_gen::attr::BLOCK_INTERACTION_RANGE);
        let eye = [s.pos[0], s.pos[1] + s.eye_height, s.pos[2]];
        let look = mob::motion::view_vector(s.pitch, s.yaw);
        let end = [eye[0] + look[0] * reach, eye[1] + look[1] * reach, eye[2] + look[2] * reach];
        if let Some(h) = clip_blocks_for(&self.world, &Who::player(p), eye, end) {
            if registry().block_of(self.world.get_block(h.block[0], h.block[1], h.block[2])).name == "end_portal_frame" {
                return false;
            }
        }
        // `startUsingItem`: the hand is up until the button is let go (Bedrock games raise none). It is
        // heard now, and at the end if any eye is left then.
        let java = p.snap.edition == Edition::Java;
        if !java || p.using.is_none() {
            self.start_vibration(id, slot);
        }
        if java {
            self.start_using(id, hand);
        }
        let Some(target) = self.nearest_eye_structure([s.pos[0].floor() as i32, s.pos[1].floor() as i32, s.pos[2].floor() as i32]) else {
            return true;
        };
        let mut m = pj::eye_of_ender([s.pos[0], s.pos[1] + height * 0.5, s.pos[2]], stack.clone());
        pj::signal_to(&mut m, target.map(|v| v as f64));
        self.game_event(GameEvent::ProjectileShoot, m.pos, GameCtx::by(id));
        self.add_mob(m);
        self.adv_ender_eye(id, target.map(|v| v as f64));
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        let pitch = 0.33 + fastrand::f32() * (0.5 - 0.33);
        self.projectile_sound(s.pos, "entity.ender_eye.launch", 1.0, pitch);
        if !creative {
            let (mut st, st_id) = (stack.clone(), stack.id);
            st.shrink(1);
            if let Some(p) = self.players.get_mut(&id) {
                // (The last one thrown, the player goes on using nothing.)
                if let Some(u) = p.using.as_mut().filter(|u| st.is_empty() && u.item == st_id) {
                    u.item = 0;
                    p.emit.using = None;
                }
                p.inv.set(slot, st);
            }
        }
        self.swing_server(id);
        true
    }

    /// `ServerLevel.findNearestMapStructure(#eye_of_ender_located, pos, 100, false)`.
    fn nearest_eye_structure(&self, pos: [i32; 3]) -> Option<[i32; 3]> {
        let world = self.world.clone();
        let g = world.structure_generator().filter(|_| world.generates_structures())?; // none without structures
        let wanted = crate::world::worldgen::structure::named(&serde_json::json!("#minecraft:eye_of_ender_located"));
        if wanted.is_empty() {
            return None;
        }
        crate::world::worldgen::structure::locate::find_nearest(g, &wanted, pos, 100, &mut |_, _| true).map(|(at, _)| at)
    }

    /// `EnderEyeItem.useOn`: an eye into an empty end portal frame, and the portal opens
    /// when that completes the ring. False when the block is no empty frame (the client
    /// then throws the eye).
    pub(in crate::game::sim) fn use_ender_eye_on(&mut self, id: i32, slot: usize, p: P) -> bool {
        let state = self.world.get_block(p[0], p[1], p[2]);
        if registry().block_of(state).name != "end_portal_frame" || kind::get_bool(state, "eye") {
            return false;
        }
        let filled = kind::set_bool(state, "eye", true);
        self.push_entities_up(p, state, filled);
        self.set_block_flags(p, filled, fl::CLIENTS);
        self.update_neighbour_for_output_signal(p, registry().block_index(filled));
        self.used_stat(id, slot);
        if let Some(pl) = self.players.get_mut(&id) {
            if pl.gamemode != 1 {
                let mut st = pl.inv.slots[slot].clone();
                st.shrink(1);
                pl.inv.set(slot, st);
            }
        }
        let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        // Level event 1503: the fill sound and smoke (Bedrock: its own sound).
        self.broadcast_near(c, 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 1503, bedrock: 0, data: 0 });
        let top = |p: P| [p[0] as f64 + 0.5, p[1] as f64 + 1.0, p[2] as f64 + 0.5];
        self.broadcast_near(c, 16.0, Event::LevelSound { pos: top(p), name: "block.end_portal_frame.fill", extra: -1, state: 0, entity: "" });
        if let Some(front_top_left) = self.find_portal_shape(p) {
            let corner = [front_top_left[0] - 3, front_top_left[1], front_top_left[2] - 3];
            let portal = registry().block("end_portal").map_or(0, |b| b.default);
            for x in 0..3 {
                for z in 0..3 {
                    let at = [corner[0] + x, corner[1], corner[2] + z];
                    self.destroy_block_world(at, true, UPDATE_LIMIT);
                    self.set_block_flags(at, portal, fl::CLIENTS);
                }
            }
            // Java hears it all over the server, Bedrock where it is.
            let middle = [corner[0] + 1, corner[1], corner[2] + 1];
            self.global_level_event(1038, middle, 0, "");
            self.broadcast_near(top(middle), 64.0, Event::LevelSound { pos: top(middle), name: "block.end_portal.spawn", extra: -1, state: 0, entity: "" });
        }
        self.swing(id);
        true
    }

    /// `Block.pushEntitiesUp`: whoever is in the space the new state adds (the eye on top of the
    /// frame, the last sixteenth of trampled farmland) is lifted onto it.
    pub(in crate::game::sim) fn push_entities_up(&mut self, p: P, old: u16, new: u16) {
        let added = collide::added(old, new, p);
        let Some(first) = added.first().copied() else { return };
        let all = added.iter().fold(first, |a, b| Aabb { min: std::array::from_fn(|i| a.min[i].min(b.min[i])), max: std::array::from_fn(|i| a.max[i].max(b.max[i])) });
        let mut lift: Vec<(i32, [f64; 3], Aabb)> = self.players.values().filter_map(|pl| self.target_of(pl.snap.id)).map(|t| (t.id, t.pos, t.bb)).collect();
        lift.extend(self.mobs.list.near(&all).into_iter().map(|m| (m.id, m.pos, m.bb())));
        lift.extend(self.entities.near(&all).into_iter().map(|e| (e.listed.id, e.pos, e.bb())));
        for (id, pos, bb) in lift.into_iter().filter(|l| all.intersects(&l.2)) {
            // Where its feet land, coming down from a block higher.
            let from = Aabb { min: [bb.min[0], bb.min[1] + 1.0, bb.min[2]], max: [bb.max[0], bb.max[1] + 1.0, bb.max[2]] };
            let up = 1.0 + mob::motion::collide_with([0.0, -1.0, 0.0], &from, &added)[1];
            let to = [pos[0], pos[1] + up, pos[2]];
            if up == 0.0 {
                continue;
            }
            match self.entities.get_mut(&id) {
                Some(e) => e.pos = to,
                None => self.teleport_ent(id, to, None),
            }
        }
    }

    /// `BlockPattern.find` for the portal shape: each spot in the 5x5x5 box from `origin`
    /// up, in each orientation, in vanilla's order. Returns the match's front top left.
    fn find_portal_shape(&self, origin: P) -> Option<P> {
        for dz in 0..5 {
            for dy in 0..5 {
                for dx in 0..5 {
                    let at = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    for f in 0..6u8 {
                        for u in 0..6u8 {
                            if u == f || u == f ^ 1 {
                                continue;
                            }
                            if self.portal_shape_at(at, DIRS[f as usize], DIRS[u as usize]) {
                                return Some(at);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// `BlockPattern.matches` (one aisle deep): row `y` goes down `up`, column `x` along
    /// `forwards x up`.
    fn portal_shape_at(&self, origin: P, f: [i32; 3], u: [i32; 3]) -> bool {
        let right = [f[1] * u[2] - f[2] * u[1], f[2] * u[0] - f[0] * u[2], f[0] * u[1] - f[1] * u[0]];
        for x in 0..5 {
            for (y, row) in PORTAL_SHAPE.iter().enumerate() {
                let facing = match row[x as usize] {
                    b'v' => 2,
                    b'^' => 3,
                    b'>' => 4,
                    b'<' => 5,
                    _ => continue,
                };
                let y = y as i32;
                let p = [origin[0] - u[0] * y + right[0] * x, origin[1] - u[1] * y + right[1] * x, origin[2] - u[2] * y + right[2] * x];
                let s = self.world.get_block(p[0], p[1], p[2]);
                if registry().block_of(s).name != "end_portal_frame" || !kind::get_bool(s, "eye") || kind::get_dir(s, "facing") != Some(facing) {
                    return false;
                }
            }
        }
        true
    }
}
