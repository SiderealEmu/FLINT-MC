//! The rarer plants of vanilla 26.4.1: pitcher crops, small and big dripleaf, glow lichen,
//! pale moss carpet tops, shelf mushrooms, eyeblossoms (open at night, potted ones too) and
//! chorus flowers and plants. Their random ticks, scheduled ticks, shape updates and bone
//! meal.

use super::update::*;
use super::*;
use crate::data::blocks::{flag, registry};
use crate::world::worldgen::feature::level::{self as wl, Dir};

#[inline]
fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

#[inline]
fn name_of(state: u16) -> &'static str {
    registry().block_of(state).name
}

#[inline]
fn class_of(state: u16) -> &'static str {
    crate::data::items::block_extra(kind::block(state)).class
}

#[inline]
fn is_air(state: u16) -> bool {
    registry().info(state).has(flag::AIR)
}

#[inline]
fn in_tag(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(kind::block(state)))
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
fn water_source(state: u16) -> bool {
    let f = crate::game::fluid::of(state);
    f.kind == crate::data::behavior::WATER && f.source
}

/// Whether bone meal on this block is handled here.
pub(super) fn handles(state: u16) -> bool {
    matches!(
        class_of(state),
        "PitcherCropBlock" | "SmallDripleafBlock" | "BigDripleafBlock" | "BigDripleafStemBlock" | "GlowLichenBlock" | "MossyCarpetBlock" | "ShelfMushroomBlock"
    )
}

/// A big dripleaf's head (the leaf).
pub(super) fn is_big_dripleaf(state: u16) -> bool {
    static LEAF: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    kind::block(state) == *LEAF.get_or_init(|| kind::block(def("big_dripleaf")))
}

impl Sim {
    // ---------- pitcher crop ----------

    /// `PitcherCropBlock.randomTick` (lower half, not fully grown).
    pub(super) fn pitcher_random_tick(&mut self, state: u16, p: P) {
        let speed = self.growth_speed(state, p);
        if fastrand::i32(0..(25.0 / speed) as i32 + 1) == 0 {
            self.pitcher_grow(state, p, 1);
        }
    }

    fn pitcher_grow(&mut self, lower: u16, p: P, inc: i32) {
        let age = (int(lower, "age") + inc).min(4);
        if self.pitcher_can_grow(lower, p, age) {
            let new = set_int(lower, "age", age);
            self.set_block_flags(p, new, fl::CLIENTS);
            if age >= 3 {
                self.set_and_update(rel(p, UP), kind::set_str(new, "half", "upper"));
            }
        }
    }

    fn pitcher_can_grow(&self, lower: u16, p: P, age: i32) -> bool {
        let up = rel(p, UP);
        int(lower, "age") < 4
            && self.raw_brightness(p) >= 8
            && self.in_height(up[1])
            && (age < 3 || {
                let a = self.bs(up);
                is_air(a) || name_of(a) == "pitcher_crop"
            })
    }

    /// `PitcherCropBlock.getLowerHalf`.
    fn pitcher_lower(&self, state: u16, p: P) -> Option<(u16, P)> {
        let lower = |s: u16| name_of(s) == "pitcher_crop" && kind::value(s, "half") == Some("lower");
        if lower(state) {
            return Some((state, p));
        }
        let b = rel(p, DOWN);
        let bs = self.bs(b);
        lower(bs).then_some((bs, b))
    }

    // ---------- eyeblossoms ----------

    /// `EyeblossomBlock.tryChangingState`: opens at night and closes by day, and has the
    /// same flowers around it follow over the next ticks.
    pub(super) fn eyeblossom_change(&mut self, state: u16, p: P, long: bool) -> bool {
        let open = name_of(state) == "open_eyeblossom";
        if self.eyeblossom_opens(p, open) == open {
            return false;
        }
        self.set_and_update(p, def(if open { "closed_eyeblossom" } else { "open_eyeblossom" }));
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::block(state));
        self.eyeblossom_trail(p, !open);
        for x in -3..=3 {
            for y in -2..=2 {
                for z in -3..=3 {
                    let q = [p[0] + x, p[1] + y, p[2] + z];
                    if self.bs(q) == state {
                        let d = ((x * x + y * y + z * z) as f64).sqrt();
                        let (lo, hi) = ((d * 5.0) as i32, (d * 10.0) as i32);
                        let delay = lo + fastrand::i32(0..=(hi - lo).max(0));
                        self.schedule_block(q, kind::block(state), delay.max(1) as u32, 0);
                    }
                }
            }
        }
        self.eyeblossom_sound(p, !open, long);
        true
    }

    /// `FlowerPotBlock.randomTick` for potted eyeblossoms.
    pub(super) fn potted_eyeblossom_random_tick(&mut self, state: u16, p: P) {
        let open = name_of(state) == "potted_open_eyeblossom";
        if self.eyeblossom_opens(p, open) != open {
            self.set_and_update(p, def(if open { "potted_closed_eyeblossom" } else { "potted_open_eyeblossom" }));
            self.eyeblossom_trail(p, !open);
            self.eyeblossom_sound(p, !open, true);
        }
    }

    /// The environment attribute `gameplay/eyeblossom_open`: whether one that is `open` should be.
    fn eyeblossom_opens(&self, p: P, open: bool) -> bool {
        match self.env(Attr::EYEBLOSSOM_OPEN, p).word() {
            "default" => open,
            word => word == "true",
        }
    }

    fn eyeblossom_sound(&self, p: P, opening: bool, long: bool) {
        // (Mojang's Bedrock server plays the short ones either way.)
        let (java, bedrock) = match (opening, long) {
            (true, true) => ("block.eyeblossom.open_long", "open"),
            (true, false) => ("block.eyeblossom.open", "open"),
            (false, true) => ("block.eyeblossom.close_long", "close"),
            (false, false) => ("block.eyeblossom.close", "close"),
        };
        self.play_block(p, java, bedrock, self.bs(p), 1.0, 1.0);
    }

    /// `Type.spawnTransformParticle`: a bit of the flower's new colour rises from it. Bedrock has a
    /// level event whose data is the kind of particle.
    fn eyeblossom_trail(&self, p: P, open: bool) {
        let seconds = 0.5 + fastrand::f64();
        let speed = [fastrand::f64() - 0.5, fastrand::f64() + 1.0, fastrand::f64() - 0.5];
        let from = pos_f(p);
        let to: [f64; 3] = std::array::from_fn(|a| from[a] + speed[a] * seconds);
        self.trail(from, to, if open { creaking_heart::ORANGE } else { creaking_heart::GRAY }, (20.0 * seconds) as i32, false);
        self.broadcast_near(from, 64.0, Event::BedrockLevelEvent { pos: from.map(|v| v as f32), id: 2009, data: if open { 96 } else { 97 } });
    }

    // ---------- chorus ----------

    /// `ChorusFlowerBlock.randomTick`: grows up or branches, and dies when it cannot.
    pub(super) fn chorus_random_tick(&mut self, state: u16, p: P) {
        let above = rel(p, UP);
        if !is_air(self.bs(above)) || above[1] >= self.dim().max_y() {
            return;
        }
        let age = int(state, "age");
        if age >= 5 {
            return;
        }
        let plant = kind::block(def("chorus_plant"));
        let mut up = false;
        let mut pillar_on_support = false;
        let below = self.bs(rel(p, DOWN));
        if in_tag("supports_chorus_flower", below) {
            up = true;
        } else if kind::block(below) == plant {
            let mut height = 1;
            for _ in 0..4 {
                let t = self.bs([p[0], p[1] - height - 1, p[2]]);
                if kind::block(t) != plant {
                    if in_tag("supports_chorus_flower", t) {
                        pillar_on_support = true;
                    }
                    break;
                }
                height += 1;
            }
            if height < 2 || height <= fastrand::i32(0..if pillar_on_support { 5 } else { 4 }) {
                up = true;
            }
        } else if is_air(below) {
            up = true;
        }
        if up && self.chorus_neighbors_empty(above, None) && is_air(self.bs([p[0], p[1] + 2, p[2]])) {
            let s = self.chorus_connections(p, def("chorus_plant"));
            self.set_block_flags(p, s, fl::CLIENTS);
            self.chorus_place_grown(state, above, age);
        } else if age < 4 {
            let mut attempts = fastrand::i32(0..4);
            if pillar_on_support {
                attempts += 1;
            }
            let mut branched = false;
            for _ in 0..attempts {
                let d = HORIZONTAL[fastrand::usize(0..4)];
                let t = rel(p, d);
                if is_air(self.bs(t)) && is_air(self.bs(rel(t, DOWN))) && self.chorus_neighbors_empty(t, Some(opposite(d))) {
                    self.chorus_place_grown(state, t, age + 1);
                    branched = true;
                }
            }
            if branched {
                let s = self.chorus_connections(p, def("chorus_plant"));
                self.set_block_flags(p, s, fl::CLIENTS);
            } else {
                self.chorus_place_dead(state, p);
            }
        } else {
            self.chorus_place_dead(state, p);
        }
    }

    fn chorus_place_grown(&mut self, flower: u16, p: P, age: i32) {
        self.set_block_flags(p, set_int(flower, "age", age), fl::CLIENTS);
        let [x, y, z] = p;
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 1033, bedrock: 0, data: 0 });
        self.sound_at(pos_f(p), "", "chorusgrow", 1.0, 1.0);
    }

    fn chorus_place_dead(&mut self, flower: u16, p: P) {
        self.set_block_flags(p, set_int(flower, "age", 5), fl::CLIENTS);
        let [x, y, z] = p;
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 1034, bedrock: 0, data: 0 });
        self.sound_at(pos_f(p), "", "chorusdeath", 1.0, 1.0);
    }

    fn chorus_neighbors_empty(&self, p: P, ignore: Option<u8>) -> bool {
        HORIZONTAL.iter().all(|&d| Some(d) == ignore || is_air(self.bs(rel(p, d))))
    }

    /// `ChorusPlantBlock.getStateWithConnections`.
    fn chorus_connections(&self, p: P, plant: u16) -> u16 {
        let b = kind::block(plant);
        let flower = kind::block(def("chorus_flower"));
        let mut s = plant;
        for d in ALL_DIRS {
            let n = self.bs(rel(p, d));
            let c = kind::block(n) == b || kind::block(n) == flower || (d == DOWN && in_tag("supports_chorus_plant", n));
            s = kind::set_bool(s, crate::game::place::DIR_NAMES[d as usize], c);
        }
        s
    }

    /// `ChorusFlowerBlock.canSurvive`.
    fn chorus_flower_survives(&self, p: P) -> bool {
        let plant = kind::block(def("chorus_plant"));
        let below = self.bs(rel(p, DOWN));
        if kind::block(below) == plant || in_tag("supports_chorus_flower", below) {
            return true;
        }
        if !is_air(below) {
            return false;
        }
        let mut one = false;
        for d in HORIZONTAL {
            let n = self.bs(rel(p, d));
            if kind::block(n) == plant {
                if one {
                    return false;
                }
                one = true;
            } else if !is_air(n) {
                return false;
            }
        }
        one
    }

    /// `PathBlock.canSurvive`: nothing solid on it but a fence gate.
    fn path_survives(&self, p: P) -> bool {
        let above = self.bs(rel(p, UP));
        !crate::data::behavior::solid(above) || class_of(above) == "FenceGateBlock"
    }

    /// `ChorusPlantBlock.canSurvive`.
    fn chorus_plant_survives(&self, p: P) -> bool {
        let plant = kind::block(def("chorus_plant"));
        let below = self.bs(rel(p, DOWN));
        let above_or_below = !is_air(self.bs(rel(p, UP))) && !is_air(below);
        for d in HORIZONTAL {
            let q = rel(p, d);
            if kind::block(self.bs(q)) == plant {
                if above_or_below {
                    return false;
                }
                let nb = self.bs(rel(q, DOWN));
                if kind::block(nb) == plant || in_tag("supports_chorus_plant", nb) {
                    return true;
                }
            }
        }
        kind::block(below) == plant || in_tag("supports_chorus_plant", below)
    }

    // ---------- shape updates and scheduled ticks ----------

    /// Shape updates of the blocks here (None: not one of them).
    pub(super) fn flora_update_shape(&mut self, state: u16, p: P, dir: u8, nstate: u16) -> Option<u16> {
        let waterlogged_tick = |s: &Self| {
            if kind::get_bool(state, "waterlogged") {
                s.schedule_fluid(p, crate::data::behavior::WATER, 5);
            }
        };
        Some(match class_of(state) {
            "PitcherCropBlock" if int(state, "age") < 3 => {
                if crate::game::place::can_survive(&self.world, p[0], p[1], p[2], state) { state } else { crate::data::generated::AIR }
            }
            "ChorusFlowerBlock" => {
                if dir != UP && !self.chorus_flower_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                state
            }
            "ChorusPlantBlock" => {
                if !self.chorus_plant_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                    return Some(state);
                }
                let b = kind::block(state);
                let c = kind::block(nstate) == b || name_of(nstate) == "chorus_flower" || (dir == DOWN && in_tag("supports_chorus_plant", nstate));
                kind::set_bool(state, crate::game::place::DIR_NAMES[dir as usize], c)
            }
            "HangingMossBlock" => {
                if !crate::game::place::can_survive(&self.world, p[0], p[1], p[2], state) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                kind::set_bool(state, "tip", kind::block(self.bs(rel(p, DOWN))) != kind::block(state))
            }
            "PathBlock" => {
                if dir == UP && !self.path_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                state
            }
            "BigDripleafBlock" => {
                if dir == DOWN && !self.big_dripleaf_survives(p) {
                    return Some(crate::data::generated::AIR);
                }
                waterlogged_tick(self);
                if dir == UP && name_of(nstate) == "big_dripleaf" {
                    let stem = def("big_dripleaf_stem");
                    kind::set_str(kind::set_str(stem, "facing", kind::value(state, "facing").unwrap_or("north")), "waterlogged", kind::value(state, "waterlogged").unwrap_or("false"))
                } else {
                    state
                }
            }
            "BigDripleafStemBlock" => {
                if (dir == DOWN || dir == UP) && !self.dripleaf_stem_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                waterlogged_tick(self);
                state
            }
            _ => return None,
        })
    }

    /// Scheduled ticks of the blocks here; false if not one of them.
    pub(super) fn flora_tick(&mut self, state: u16, p: P) -> bool {
        match class_of(state) {
            "EyeblossomBlock" => {
                self.eyeblossom_change(state, p, false);
            }
            "PathBlock" => self.turn_to_dirt(p),
            "HangingMossBlock" => {
                if !crate::game::place::can_survive(&self.world, p[0], p[1], p[2], state) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            "ChorusFlowerBlock" => {
                if !self.chorus_flower_survives(p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            "ChorusPlantBlock" => {
                if !self.chorus_plant_survives(p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            "BigDripleafStemBlock" => {
                if !self.dripleaf_stem_survives(p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            "BigDripleafBlock" => self.dripleaf_tilt_tick(state, p),
            _ => return false,
        }
        true
    }

    // ---------- big dripleaf tilting ----------

    /// `BigDripleafBlock.setTiltAndScheduleTick`: tilt, maybe with a sound, and come back to
    /// it later (10 ticks unstable, 10 partial, 100 full).
    pub(super) fn dripleaf_tilt(&mut self, state: u16, p: P, tilt: &str, sound: bool) {
        self.set_block_flags(p, kind::set_str(state, "tilt", tilt), fl::CLIENTS);
        // (`Tilt.causesVibration`.)
        if tilt != "unstable" && kind::value(state, "tilt") != Some(tilt) {
            self.game_event_at(GameEvent::BlockChange, p, GameCtx::NONE);
        }
        if sound {
            self.dripleaf_tilt_sound(p, true);
        }
        let delay = match tilt {
            "unstable" | "partial" => 10,
            "full" => 100,
            _ => return,
        };
        self.schedule_block(p, kind::block(state), delay, 0);
    }

    fn dripleaf_tilt_sound(&self, p: P, down: bool) {
        let pitch = 0.8 + fastrand::f32() * 0.4;
        let (java, bedrock) = if down { ("block.big_dripleaf.tilt_down", "tilt_down.big_dripleaf") } else { ("block.big_dripleaf.tilt_up", "tilt_up.big_dripleaf") };
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        self.broadcast_near(at, 16.0, Event::Sound { java, bedrock, pos: at, volume: 1.0, pitch });
    }

    /// `BigDripleafBlock.resetTilt`.
    fn dripleaf_reset_tilt(&mut self, state: u16, p: P) {
        self.set_block_flags(p, kind::set_str(state, "tilt", "none"), fl::CLIENTS);
        if kind::value(state, "tilt") != Some("none") {
            self.game_event_at(GameEvent::BlockChange, p, GameCtx::NONE);
            self.dripleaf_tilt_sound(p, false);
        }
    }

    /// `BigDripleafBlock.tick`: unstable, partial, full, then back up (at once when powered).
    fn dripleaf_tilt_tick(&mut self, state: u16, p: P) {
        if self.has_neighbor_signal(p) {
            self.dripleaf_reset_tilt(state, p);
            return;
        }
        match kind::value(state, "tilt") {
            Some("unstable") => self.dripleaf_tilt(state, p, "partial", true),
            Some("partial") => self.dripleaf_tilt(state, p, "full", true),
            Some("full") => self.dripleaf_reset_tilt(state, p),
            _ => {}
        }
    }

    /// `BigDripleafBlock.neighborChanged`: power puts the leaf back up.
    pub(super) fn flora_neighbor_changed(&mut self, state: u16, p: P) {
        if is_big_dripleaf(state) && self.has_neighbor_signal(p) {
            self.dripleaf_reset_tilt(state, p);
        }
    }

    /// `BigDripleafBlock.entityInside`: an entity standing on the leaf starts tipping it.
    pub(super) fn dripleaf_stood_on(&mut self, p: P, entity_y: f64, on_ground: bool) {
        let state = self.bs(p);
        if is_big_dripleaf(state)
            && kind::value(state, "tilt") == Some("none")
            && on_ground
            && entity_y > p[1] as f64 + 0.6875_f32 as f64
            && !self.has_neighbor_signal(p)
        {
            self.dripleaf_tilt(state, p, "unstable", false);
        }
    }

    fn big_dripleaf_survives(&self, p: P) -> bool {
        let below = self.bs(rel(p, DOWN));
        matches!(name_of(below), "big_dripleaf" | "big_dripleaf_stem") || in_tag("supports_big_dripleaf", below)
    }

    fn dripleaf_stem_survives(&self, p: P) -> bool {
        let below = self.bs(rel(p, DOWN));
        let above = self.bs(rel(p, UP));
        (name_of(below) == "big_dripleaf_stem" || in_tag("supports_big_dripleaf", below)) && matches!(name_of(above), "big_dripleaf_stem" | "big_dripleaf")
    }

    // ---------- bone meal ----------

    /// `isValidBonemealTarget` of the blocks here (None: not one of them).
    pub(super) fn flora_bonemeal_valid(&mut self, state: u16, p: P) -> Option<bool> {
        Some(match class_of(state) {
            "PitcherCropBlock" => match self.pitcher_lower(state, p) {
                Some((s, q)) => self.pitcher_can_grow(s, q, int(s, "age") + 1),
                None => false,
            },
            "SmallDripleafBlock" => self.small_dripleaf_other_half(state, p),
            "BigDripleafBlock" => self.dripleaf_can_grow_into(rel(p, UP)),
            "BigDripleafStemBlock" => self.dripleaf_head(p).is_some_and(|h| self.dripleaf_can_grow_into(rel(h, UP))),
            "GlowLichenBlock" => {
                let mut valid = false;
                self.in_region(p, |l, _| {
                    let m = lichen();
                    let o = wl::P { x: p[0], y: p[1], z: p[2] };
                    valid = Dir::ALL.iter().any(|&face| Dir::ALL.iter().any(|&toward| m.spread_target(l, state, o, face.opposite(), toward).is_some()));
                    false
                });
                valid
            }
            "MossyCarpetBlock" => {
                let mut valid = false;
                if kind::get_bool(state, "bottom") {
                    self.in_region(p, |l, _| {
                        valid = !wl::is_air(crate::world::worldgen::feature::basic::carpet_topper(l, wl::P { x: p[0], y: p[1], z: p[2] }, || true));
                        false
                    });
                }
                valid
            }
            "ShelfMushroomBlock" => int(state, "age") < 1,
            _ => return None,
        })
    }

    /// `performBonemeal` of the blocks here.
    pub(super) fn flora_perform_bonemeal(&mut self, state: u16, p: P) {
        match class_of(state) {
            "PitcherCropBlock" => {
                if let Some((s, q)) = self.pitcher_lower(state, p) {
                    self.pitcher_grow(s, q, 1);
                }
            }
            "SmallDripleafBlock" => {
                if !self.small_dripleaf_other_half(state, p) {
                    return;
                }
                if kind::value(state, "half") == Some("lower") {
                    self.big_dripleaf_with_random_height(p, kind::value(state, "facing").unwrap_or("north"));
                } else {
                    let b = rel(p, DOWN);
                    let bs = self.bs(b);
                    self.flora_perform_bonemeal(bs, b);
                }
            }
            "BigDripleafBlock" => {
                let up = rel(p, UP);
                if self.dripleaf_can_grow_into(up) {
                    let facing = kind::value(state, "facing").unwrap_or("north");
                    self.place_dripleaf("big_dripleaf_stem", p, water_source(state), facing);
                    let wa = water_source(self.bs(up));
                    self.place_dripleaf("big_dripleaf", up, wa, facing);
                }
            }
            "BigDripleafStemBlock" => {
                if let Some(h) = self.dripleaf_head(p) {
                    let facing = kind::value(state, "facing").unwrap_or("north");
                    let w = water_source(self.bs(h));
                    self.place_dripleaf("big_dripleaf_stem", h, w, facing);
                    let up = rel(h, UP);
                    let wa = water_source(self.bs(up));
                    self.place_dripleaf("big_dripleaf", up, wa, facing);
                }
            }
            "GlowLichenBlock" => {
                let mut grown = None;
                self.in_region(p, |l, r| {
                    let m = lichen();
                    let o = wl::P { x: p[0], y: p[1], z: p[2] };
                    let mut faces = Dir::ALL;
                    wl::shuffle(&mut faces, r);
                    for from in faces.into_iter().filter(|&f| crate::world::worldgen::feature::cave::has_face(state, f)) {
                        let mut ways = Dir::ALL;
                        wl::shuffle(&mut ways, r);
                        grown = ways.into_iter().find_map(|toward| {
                            let (q, face) = m.spread_target(l, state, o, from, toward)?;
                            Some(([q.x, q.y, q.z], m.state_for_placement(l, l.get(q), q, face)?))
                        });
                        if grown.is_some() {
                            break;
                        }
                    }
                    false
                });
                // (Its other faces are not asked whether they still hold on to something.)
                if let Some((q, s)) = grown {
                    self.set_block_flags(q, s, fl::CLIENTS);
                }
            }
            "MossyCarpetBlock" => {
                let mut top = None;
                self.in_region(p, |l, _| {
                    top = Some(crate::world::worldgen::feature::basic::carpet_topper(l, wl::P { x: p[0], y: p[1], z: p[2] }, || true));
                    false
                });
                if let Some(t) = top.filter(|&t| !wl::is_air(t)) {
                    self.set_and_update(rel(p, UP), t);
                }
            }
            "ShelfMushroomBlock" => {
                let s = set_int(state, "age", int(state, "age") + 1);
                self.set_block_flags(p, s, fl::CLIENTS);
            }
            _ => {}
        }
    }

    fn small_dripleaf_other_half(&self, state: u16, p: P) -> bool {
        let lower = kind::value(state, "half") == Some("lower");
        let o = self.bs(rel(p, if lower { UP } else { DOWN }));
        kind::block(o) == kind::block(state) && kind::value(o, "half") == Some(if lower { "upper" } else { "lower" })
    }

    /// `BigDripleafBlock.canGrowInto`.
    fn dripleaf_can_grow_into(&self, p: P) -> bool {
        let s = self.bs(p);
        self.in_height(p[1]) && (is_air(s) || name_of(s) == "water" || name_of(s) == "small_dripleaf")
    }

    /// `BlockUtil.getTopConnectedBlock` up a stem to its leaf.
    fn dripleaf_head(&self, p: P) -> Option<P> {
        let mut q = rel(p, UP);
        while name_of(self.bs(q)) == "big_dripleaf_stem" {
            q = rel(q, UP);
        }
        (name_of(self.bs(q)) == "big_dripleaf").then_some(q)
    }

    fn place_dripleaf(&mut self, block: &str, p: P, water: bool, facing: &str) {
        let s = kind::set_str(kind::set_bool(def(block), "waterlogged", water), "facing", facing);
        self.set_and_update(p, s);
    }

    /// `BigDripleafBlock.placeWithRandomHeight`.
    fn big_dripleaf_with_random_height(&mut self, bottom: P, facing: &str) {
        let desired = 2 + fastrand::i32(0..4);
        let mut height = 0;
        let mut q = bottom;
        while height < desired && self.dripleaf_can_grow_into(q) {
            height += 1;
            q = rel(q, UP);
        }
        let leaf_y = bottom[1] + height - 1;
        let mut y = bottom[1];
        while y < leaf_y {
            let at = [bottom[0], y, bottom[2]];
            let w = water_source(self.bs(at));
            self.place_dripleaf("big_dripleaf_stem", at, w, facing);
            y += 1;
        }
        let at = [bottom[0], y, bottom[2]];
        let w = water_source(self.bs(at));
        self.place_dripleaf("big_dripleaf", at, w, facing);
    }
}

fn lichen() -> crate::world::worldgen::feature::cave::Multiface {
    crate::world::worldgen::feature::cave::Multiface { block: wl::block_index("glow_lichen"), sculk: false }
}
