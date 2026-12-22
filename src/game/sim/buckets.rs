//! Buckets (vanilla `BucketItem`, `BucketPickup`, the fill and empty bucket dispense
//! behaviours): picking up water, lava and powder snow, emptying water and lava into the
//! world, and waterlogging blocks.

use super::update::*;
use super::*;
use crate::data::behavior::{self, LAVA, WATER};
use crate::data::blocks::registry;
use crate::game::fluid::{self, FluidState};

/// What a bucket item holds: `Some(fluid kind)` for water and lava buckets, `Some(0)` for an
/// empty bucket, None for other items (milk and powder snow buckets work otherwise, those
/// with a mob in them are `mob_bucket`).
pub(super) fn bucket_content(name: &str) -> Option<u8> {
    match name {
        "bucket" => Some(0),
        "water_bucket" => Some(WATER),
        "lava_bucket" => Some(LAVA),
        _ => None,
    }
}

/// Whether `use_bucket` is what a click with this item does (`BucketItem` and `MobBucketItem`).
pub(super) fn is_bucket(name: &str) -> bool {
    bucket_content(name).is_some() || mob_bucket(name).is_some()
}

/// A bucket with a mob in it (vanilla `MobBucketItem`).
#[derive(Clone, Copy)]
pub(super) struct MobBucket {
    /// The mob's type.
    pub mob: &'static str,
    /// What is poured out with it: water, or nothing (0) for a sulfur cube.
    pub fluid: u8,
    /// The sound of emptying it (Java, Bedrock).
    sound: (&'static str, &'static str),
}

pub(super) fn mob_bucket(item: &str) -> Option<MobBucket> {
    let (mob, fluid, sound) = match item.strip_suffix("_bucket")? {
        "cod" => ("cod", WATER, FISH_SOUND),
        "salmon" => ("salmon", WATER, FISH_SOUND),
        "pufferfish" => ("pufferfish", WATER, FISH_SOUND),
        "tropical_fish" => ("tropical_fish", WATER, FISH_SOUND),
        "axolotl" => ("axolotl", WATER, ("item.bucket.empty_axolotl", "bucket.empty.fish")),
        "tadpole" => ("tadpole", WATER, ("item.bucket.empty_tadpole", "bucket.empty.fish")),
        "sulfur_cube" => ("sulfur_cube", 0, ("item.bucket.empty_sulfur_cube", "bucket.empty.land_animal")),
        _ => return None,
    };
    Some(MobBucket { mob, fluid, sound })
}

const FISH_SOUND: (&str, &str) = ("item.bucket.empty_fish", "bucket.empty.fish");

/// Vanilla `Player.calculateViewVector`.
fn view_vector(yaw: f32, pitch: f32) -> [f64; 3] {
    let (f, g) = (pitch.to_radians(), (-yaw).to_radians());
    let (h, i, j, k) = (g.cos(), g.sin(), f.cos(), f.sin());
    [(i * j) as f64, -k as f64, (h * j) as f64]
}

/// Where a segment enters a box (vanilla `AABB.clip`): the distance fraction and the face.
fn clip_box(b: [f64; 6], from: [f64; 3], d: [f64; 3]) -> Option<(f64, u8)> {
    let mut t_in = 0.0f64;
    let mut t_out = 1.0f64;
    let mut face = None;
    // Faces by axis: x (west/east), y (down/up), z (north/south).
    let faces = [(WEST, EAST), (DOWN, UP), (NORTH, SOUTH)];
    for a in 0..3 {
        if d[a].abs() < 1e-12 {
            if from[a] < b[a] || from[a] > b[a + 3] {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((b[a] - from[a]) / d[a], (b[a + 3] - from[a]) / d[a]);
        let (near, far, f) = if t0 < t1 { (t0, t1, faces[a].0) } else { (t1, t0, faces[a].1) };
        if near > t_in {
            t_in = near;
            face = Some(f);
        }
        t_out = t_out.min(far);
        if t_in > t_out {
            return None;
        }
    }
    // A segment starting inside the box enters through no face.
    face.map(|f| (t_in, f))
}

impl Sim {
    /// Vanilla `Level.clip` for a player's view (`ClipContext.Block.OUTLINE`; with
    /// `sources`, source fluids are hit too). Outlines come from collision boxes; blocks
    /// with none (plants, torches) count as full blocks.
    pub(super) fn clip_view(&self, eye: [f64; 3], yaw: f32, pitch: f32, range: f64, sources: bool) -> Option<(P, u8)> {
        let v = view_vector(yaw, pitch);
        let d = [v[0] * range, v[1] * range, v[2] * range];
        let mut cell = [eye[0].floor() as i32, eye[1].floor() as i32, eye[2].floor() as i32];
        let step: [i32; 3] = std::array::from_fn(|a| if d[a] > 0.0 { 1 } else if d[a] < 0.0 { -1 } else { 0 });
        let delta: [f64; 3] = std::array::from_fn(|a| if d[a] != 0.0 { (1.0 / d[a]).abs() } else { f64::INFINITY });
        let mut t_max: [f64; 3] = std::array::from_fn(|a| {
            if d[a] > 0.0 {
                (cell[a] as f64 + 1.0 - eye[a]) / d[a]
            } else if d[a] < 0.0 {
                (cell[a] as f64 - eye[a]) / d[a]
            } else {
                f64::INFINITY
            }
        });
        for _ in 0..64 {
            if let Some(face) = self.clip_cell(cell, eye, d, sources) {
                return Some((cell, face));
            }
            let a = if t_max[0] < t_max[1] { if t_max[0] < t_max[2] { 0 } else { 2 } } else if t_max[1] < t_max[2] { 1 } else { 2 };
            if t_max[a] > 1.0 {
                return None;
            }
            cell[a] += step[a];
            t_max[a] += delta[a];
        }
        None
    }

    fn clip_cell(&self, c: P, from: [f64; 3], d: [f64; 3], sources: bool) -> Option<u8> {
        if !self.in_height(c[1]) {
            return None;
        }
        let state = self.bs(c);
        let r = registry();
        let off = |b: [f64; 6]| [b[0] + c[0] as f64, b[1] + c[1] as f64, b[2] + c[2] as f64, b[3] + c[0] as f64, b[4] + c[1] as f64, b[5] + c[2] as f64];
        let mut best: Option<(f64, u8)> = None;
        let mut try_box = |b: [f64; 6]| {
            if let Some(h) = clip_box(off(b), from, d) {
                if best.is_none_or(|x| h.0 < x.0) {
                    best = Some(h);
                }
            }
        };
        let boxes = &r.shapes[r.info(state).shape as usize];
        if !boxes.is_empty() {
            for b in boxes {
                try_box(b.map(|v| v as f64));
            }
        } else if !behavior::air(state) && !matches!(kind::of(state), Kind::Liquid | Kind::BubbleColumn) {
            try_box([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        }
        let f = fluid::of(state);
        if sources && f.source {
            let h = if fluid::of(self.bs(rel(c, UP))).kind == f.kind { 1.0 } else { f.own_height() as f64 };
            try_box([0.0, 0.0, 0.0, 1.0, h, 1.0]);
        }
        best.map(|b| b.1)
    }

    /// A bucket sound at a block: Java players other than `user` (whose client played it
    /// already) and every Bedrock player nearby.
    pub(super) fn bucket_sound(&self, user: Option<i32>, at: [f64; 3], java: &'static str, bedrock: &'static str) {
        let ev_j = std::sync::Arc::new(Event::Sound { java, bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
        let ev_b = std::sync::Arc::new(Event::Sound { java: "", bedrock, pos: at, volume: 1.0, pitch: 1.0 });
        for p in self.players.values() {
            let (dx, dy, dz) = (p.snap.pos.x - at[0], p.snap.pos.y - at[1], p.snap.pos.z - at[2]);
            if dx * dx + dy * dy + dz * dz > 256.0 {
                continue;
            }
            if p.snap.edition == Edition::Bedrock {
                let _ = p.tx.send(ev_b.clone());
            } else if Some(p.snap.id) != user {
                let _ = p.tx.send(ev_j.clone());
            }
        }
    }

    /// Vanilla `BucketPickup.pickupBlock`: take a water or lava source, a waterlogged
    /// block's water, a bubble column or powder snow. The filled bucket's name and the
    /// pickup sounds (Java, Bedrock), or None. Only a player `in_creative` takes a barrier's water.
    pub(super) fn pickup_block(&mut self, p: P, state: u16, in_creative: bool) -> Option<(&'static str, &'static str, &'static str)> {
        let r = registry();
        let name = r.block_of(state).name;
        match kind::of(state) {
            Kind::Liquid => {
                if kind::get_int(state, "level") != 0 {
                    return None;
                }
                self.set_block_flags(p, crate::data::generated::AIR, fl::ALL_IMMEDIATE);
                Some(if fluid::of(state).kind == LAVA {
                    ("lava_bucket", "item.bucket.fill_lava", "bucket.fill.lava")
                } else {
                    ("water_bucket", "item.bucket.fill", "bucket.fill.water")
                })
            }
            Kind::BubbleColumn => {
                self.set_block_flags(p, crate::data::generated::AIR, fl::ALL_IMMEDIATE);
                Some(("water_bucket", "item.bucket.fill", "bucket.fill.water"))
            }
            _ if name == "powder_snow" => {
                self.set_block_flags(p, crate::data::generated::AIR, fl::ALL_IMMEDIATE);
                self.broadcast(Event::BlockBroken { by: 0, x: p[0], y: p[1], z: p[2], state });
                Some(("powder_snow_bucket", "item.bucket.fill_powder_snow", "bucket.fill.powder_snow"))
            }
            _ if r.prop(state, "waterlogged") == Some("true") && (in_creative || name != "barrier") => {
                self.set_and_update(p, kind::set_bool(state, "waterlogged", false));
                // (Coral, a sign or a ladder that hung on only as long as nobody touched it.)
                if !self.block_can_survive(state, p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
                Some(("water_bucket", "item.bucket.fill", "bucket.fill.water"))
            }
            _ => None,
        }
    }

    /// Vanilla `SolidBucketItem.emptyContents`: powder snow from a dispenser's bucket.
    pub(super) fn empty_powder_snow(&mut self, p: P) -> bool {
        if !self.in_height(p[1]) || !behavior::air(self.bs(p)) {
            return false;
        }
        self.set_and_update(p, kind::default_state("powder_snow"));
        self.game_event_at(GameEvent::FluidPlace, p, GameCtx::default());
        self.powder_snow_sound(None, p);
        true
    }

    pub(super) fn powder_snow_sound(&self, by: Option<i32>, p: P) {
        self.bucket_sound(by, pos_f(p), "item.bucket.empty_powder_snow", "bucket.empty.powder_snow");
    }

    /// Vanilla `BucketItem.emptyContents`: pour a water or lava source at `p` (waterlogging a
    /// block, washing away a replaceable one), or failing that next to the clicked face.
    /// `mob`: the bucket has a mob in it, which has a sound of its own.
    pub(super) fn empty_contents(&mut self, user: Option<(i32, bool, bool)>, kind_: u8, mob: Option<MobBucket>, p: P, hit: Option<(P, u8)>) -> bool {
        if let Some(b) = mob.filter(|b| b.fluid == 0) {
            self.bucket_sound(user.map(|u| u.0), pos_f(p), b.sound.0, b.sound.1);
            return true;
        }
        if !self.in_height(p[1]) {
            return false;
        }
        let state = self.bs(p);
        let name = registry().block_of(state).name;
        let src = FluidState::source_of(kind_);
        let (user_id, sneaking, creative) = match user {
            Some((id, s, c)) => (Some(id), s, c),
            None => (None, false, false),
        };
        let may_replace = (behavior::replaceable(state) || !behavior::solid(state)) && name != "end_portal" && name != "end_gateway";
        let container = behavior::liquid_container(kind::block(state));
        let place = may_replace || (container && super::fluids::can_place_liquid(state, src, creative));
        let inside = behavior::air(state) || (place && (!sneaking || hit.is_none()));
        if !inside {
            return match hit {
                Some((hp, face)) => self.empty_contents(user, kind_, mob, rel(hp, face), None),
                None => false,
            };
        }
        if kind_ == WATER && self.water_evaporates(p) {
            // In the Nether water boils away.
            let pos = pos_f(p);
            let pitch = 2.6 + (fastrand::f32() - fastrand::f32()) * 0.8;
            self.broadcast_near_except(user_id, pos, 16.0, Event::Sound { java: "block.fire.extinguish", bedrock: "", pos, volume: 0.5, pitch });
            self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "fizz", extra: -1, state: 0, entity: "" });
            self.boil_smoke(p);
            return true;
        }
        if container && kind_ == WATER {
            self.place_liquid(p, state, src);
        } else {
            if may_replace && !behavior::liquid(state) {
                self.destroy_block_world(p, true, UPDATE_LIMIT);
            }
            if !self.set_block_flags(p, src.legacy_block(), fl::ALL_IMMEDIATE) && !fluid::of(state).source {
                return false;
            }
        }
        let (j, b) = if let Some(m) = mob {
            m.sound
        } else if kind_ == LAVA { ("item.bucket.empty_lava", "bucket.empty.lava") } else { ("item.bucket.empty", "bucket.empty.water") };
        self.bucket_sound(user_id, pos_f(p), j, b);
        self.game_event_at(GameEvent::FluidPlace, p, GameCtx::maybe(user_id));
        true
    }

    /// A player uses a bucket (vanilla `BucketItem.use`). `hit` is the block a Bedrock client
    /// clicked; Java clients send no block, so the server traces the player's view.
    pub(super) fn use_bucket(&mut self, id: i32, hand: u8, hit: Option<(P, u8)>) {
        let Some(pl) = self.players.get(&id) else { return };
        let slot = if hand == 0 { pl.inv.selected } else { crate::game::inventory::OFFHAND };
        let mut stack = pl.inv.slots[slot].clone();
        let mob = mob_bucket(stack.info().name);
        let Some(content) = mob.map(|m| m.fluid).or_else(|| bucket_content(stack.info().name)) else { return };
        let creative = pl.gamemode == 1;
        let (feet, eye, yaw, pitch) = (pl.feet(), pl.eye(), pl.snap.pos.yaw, pl.snap.pos.pitch);
        if pl.gamemode == 3 {
            return;
        }
        let range = if creative { 5.0 } else { 4.5 };
        let Some((pos, face)) = hit.or_else(|| self.clip_view(eye, yaw, pitch, range, content == 0 && mob.is_none())) else { return };
        // `level.mayInteract`: spawn protection and the world border.
        if !self.may_interact(id, pos) || !self.may_use_on(id, &stack, pos) {
            return;
        }
        let off = rel(pos, face);
        if !self.in_height(off[1]) {
            return;
        }
        let result = if content != 0 || mob.is_some() {
            let clicked = self.bs(pos);
            let place_at = if behavior::liquid_container(kind::block(clicked)) && content == WATER { pos } else { off };
            if !self.empty_contents(Some((id, false, creative)), content, mob, place_at, Some((pos, face))) {
                return;
            }
            if let Some(m) = mob {
                self.pour_out_mob(m.mob, &stack, place_at, Some(id));
            }
            if content != 0 {
                self.adv_block_used(id, super::commands::triggers::kind::PLACED_BLOCK, place_at, &stack);
            }
            let empty = if creative { stack.clone() } else { ItemStack::new(crate::data::items::item_id("bucket").unwrap(), 1) };
            self.filled_result(id, slot, stack, empty)
        } else {
            let st = self.bs(pos);
            if !behavior::bucket_pickup(kind::block(st)) {
                return;
            }
            let Some((item, java, bedrock)) = self.pickup_block(pos, st, creative) else { return };
            let at = feet;
            self.bucket_sound(Some(id), at, java, bedrock);
            self.game_event_at(GameEvent::FluidPickup, pos, GameCtx::by(id));
            let taken = ItemStack::new(crate::data::items::item_id(item).unwrap(), 1);
            let result = self.filled_result(id, slot, stack.clone(), taken.clone());
            // The bucket is gone from the hand by now, and the full one not there yet.
            let held = |s: &mut Sim, with: ItemStack| s.players.get_mut(&id).map(|p| std::mem::replace(&mut p.inv.slots[slot], with));
            if !creative {
                stack.shrink(1);
            }
            let was = held(self, stack);
            self.adv_item(id, super::commands::triggers::kind::FILLED_BUCKET, &taken);
            if let Some(was) = was {
                held(self, was);
            }
            result
        };
        if let Some(p) = self.players.get_mut(&id) {
            p.inv.set(slot, result);
        }
    }

    /// Vanilla `ItemUtils.createFilledResult`: creative players keep their item (and get the
    /// new one if they have none); others use one up and get the new item.
    pub(super) fn filled_result(&mut self, id: i32, slot: usize, mut stack: ItemStack, new: ItemStack) -> ItemStack {
        // Every way here is a bucket or a bottle put to use (`BucketItem.use`, `BottleItem`).
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        let Some(p) = self.players.get_mut(&id) else { return stack };
        if p.gamemode == 1 {
            if !p.inv.slots.iter().any(|s| s.stacks_with(&new) && !s.is_empty()) {
                let _ = p.inv.add(new);
            }
            return stack;
        }
        stack.shrink(1);
        if stack.is_empty() {
            return new;
        }
        p.inv.set(slot, stack.clone());
        let Some(p) = self.players.get_mut(&id) else { return stack };
        let rest = p.inv.add(new);
        if !rest.is_empty() {
            self.throw_from(id, rest, false);
        }
        stack
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_and_box_clip() {
        let v = view_vector(0.0, 90.0);
        assert!(v[1] < -0.99, "looking straight down");
        let v = view_vector(-90.0, 0.0);
        assert!(v[0] > 0.99, "yaw -90 looks east");
        // From above, a segment going down enters a unit box through its top.
        let hit = clip_box([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [0.5, 2.0, 0.5], [0.0, -3.0, 0.0]).unwrap();
        assert_eq!(hit.1, UP);
        assert!((hit.0 - 1.0 / 3.0).abs() < 1e-9);
        assert!(clip_box([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [0.5, 0.5, 0.5], [0.0, -3.0, 0.0]).is_none());
    }
}
