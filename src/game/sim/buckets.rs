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

/// The same for a stack: a bucket can hold a plugin's liquid, too.
pub(super) fn content_of(s: &ItemStack) -> Option<u8> {
    bucket_content(s.info().name).or_else(|| fluid::kind_of(&crate::plugin::content::get()?.of(s)?.id))
}

/// Whether `use_bucket` is what a click with this item does (`BucketItem` and `MobBucketItem`).
pub(super) fn is_bucket(s: &ItemStack) -> bool {
    content_of(s).is_some() || mob_bucket(s.info().name).is_some()
}

/// The bucket of this name, as `pickup_block` has it: a plugin's has the id of its liquid.
pub(super) fn bucket_named(name: &str) -> ItemStack {
    match crate::plugin::content::get().filter(|_| name.contains(':')).and_then(|c| Some(c.stack(c.item(name)?, 1))) {
        Some(own) => own,
        None => ItemStack::new(crate::data::items::item_id(name).unwrap_or(0), 1),
    }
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

/// Which fluids stop a look (`ClipContext.Fluid`).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Fluids {
    None,
    Sources,
    Any,
}

/// What a player looks at (`BlockHitResult`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    pub pos: P,
    pub face: u8,
    pub at: [f64; 3],
}

/// A player who empties a bucket.
#[derive(Clone, Copy)]
pub(super) struct Pourer {
    pub id: i32,
    /// They sneak: it goes beside the block, not into it.
    pub beside: bool,
    pub creative: bool,
    /// Where the bucket is, and the side of the block they clicked.
    pub slot: usize,
    pub face: u8,
}

/// `Direction.getApproximateNearest`.
fn nearest(d: [f64; 3]) -> u8 {
    let d = d.map(|v| v as f32);
    let (mut best, mut face) = (f32::NEG_INFINITY, NORTH);
    for (f, dot) in [(DOWN, -d[1]), (UP, d[1]), (NORTH, -d[2]), (SOUTH, d[2]), (WEST, -d[0]), (EAST, d[0])] {
        if dot > best {
            (best, face) = (dot, f);
        }
    }
    face
}

/// `VoxelShape.clip` for the boxes of a shape: how far along `d` it is hit, and on which face.
/// Eyes within the shape hit it at once, on the side they look from.
fn clip_boxes(boxes: impl Iterator<Item = [f64; 6]>, c: P, from: [f64; 3], d: [f64; 3]) -> Option<(f64, u8)> {
    if d.iter().map(|v| v * v).sum::<f64>() < 1.0e-7 {
        return None;
    }
    let low = c.map(|v| v as f64);
    let within: [f64; 3] = std::array::from_fn(|a| from[a] + d[a] * 0.001 - low[a]);
    // (Of each axis the face it is entered by going up, and going down.)
    const SIDES: [(u8, u8); 3] = [(WEST, EAST), (DOWN, UP), (NORTH, SOUTH)];
    let (mut best, mut face) = (1.0, None);
    for b in boxes {
        if (0..3).all(|a| b[a] <= within[a] && within[a] < b[a + 3]) {
            return Some((0.001, nearest(d.map(|v| -v))));
        }
        for a in 0..3 {
            let (side, plane) = if d[a] > 1.0e-7 {
                (SIDES[a].0, b[a])
            } else if d[a] < -1.0e-7 {
                (SIDES[a].1, b[a + 3])
            } else {
                continue;
            };
            let s = (plane + low[a] - from[a]) / d[a];
            let hits = |o: usize| {
                let p = from[o] + s * d[o];
                b[o] + low[o] - 1.0e-7 < p && p < b[o + 3] + low[o] + 1.0e-7
            };
            if 0.0 < s && s < best && hits((a + 1) % 3) && hits((a + 2) % 3) {
                (best, face) = (s, Some(side));
            }
        }
    }
    face.map(|f| (best, f))
}

/// `getInteractionShape`: the hollows whose inside counts as the block's top (or side), so that
/// a click into a cauldron is one on top of it.
fn hollow(state: u16) -> Vec<[f64; 6]> {
    let px = |b: [f64; 6]| b.map(|v| v / 16.0);
    let r = registry();
    match r.block_of(state).name {
        n if n.ends_with("cauldron") => vec![px([2.0, 4.0, 2.0, 14.0, 16.0, 14.0])],
        "composter" | "scaffolding" => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
        "hopper" => {
            let mut out = vec![px([2.0, 11.0, 2.0, 14.0, 16.0, 14.0])];
            match r.prop(state, "facing") {
                Some("north") => out.push(px([6.0, 8.0, 0.0, 10.0, 10.0, 4.0])),
                Some("south") => out.push(px([6.0, 8.0, 12.0, 10.0, 10.0, 16.0])),
                Some("west") => out.push(px([0.0, 8.0, 6.0, 4.0, 10.0, 10.0])),
                Some("east") => out.push(px([12.0, 8.0, 6.0, 16.0, 10.0, 10.0])),
                _ => {}
            }
            out
        }
        _ => Vec::new(),
    }
}

impl Sim {
    /// `Item.getPlayerPOVHitResult`: the first block outline or fluid a player looks at, as far as
    /// blocks are in reach. (A Bedrock player's own game says what it clicked.)
    pub(super) fn player_sees(&self, p: &Player, fluids: Fluids) -> Option<Seen> {
        self.clip_view(p.eye(), p.snap.pos.yaw, p.snap.pos.pitch, p.use_reach(), fluids)
    }

    /// What an item finds that looks for its own place when it is used in the air: buckets, boats,
    /// glass bottles, lily pads, and spawn eggs on water.
    pub(super) fn item_aims_at(&self, id: i32, hand: u8) -> Option<Seen> {
        let p = self.players.get(&id)?;
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[crate::game::inventory::OFFHAND] };
        let info = stack.info();
        let wet = |s: &Seen| behavior::liquid(self.bs(s.pos));
        if is_bucket(stack) {
            let empty = mob_bucket(info.name).is_none() && content_of(stack) == Some(0);
            self.player_sees(p, if empty { Fluids::Sources } else { Fluids::None })
        } else if Self::boat_of_item(info.name).is_some() {
            self.player_sees(p, Fluids::Any)
        } else if info.class == "PlaceOnFluidBlockItem" {
            self.player_sees(p, Fluids::Sources)
        } else if info.name == "glass_bottle" || mob::own::hatched_by(stack).is_some() {
            self.player_sees(p, Fluids::Sources).filter(wet)
        } else {
            None
        }
    }

    /// `Level.clip` with `ClipContext.Block.OUTLINE`, along a view.
    pub(super) fn clip_view(&self, eye: [f64; 3], yaw: f32, pitch: f32, range: f64, fluids: Fluids) -> Option<Seen> {
        let to: [f64; 3] = std::array::from_fn(|a| eye[a] + mob::motion::view_vector(pitch, yaw)[a] * range);
        // `BlockGetter.traverseBlocks`: from a hair before the start to a hair past the end.
        let past = |a: f64, b: f64| a + -1.0e-7 * (b - a);
        let start: [f64; 3] = std::array::from_fn(|a| past(eye[a], to[a]));
        let way: [f64; 3] = std::array::from_fn(|a| past(to[a], eye[a]) - start[a]);
        let mut cell = start.map(|v| v.floor() as i32);
        let step = way.map(|v| if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 });
        let delta: [f64; 3] = std::array::from_fn(|a| if step[a] == 0 { f64::MAX } else { step[a] as f64 / way[a] });
        let mut t: [f64; 3] = std::array::from_fn(|a| {
            let part = start[a] - start[a].floor();
            delta[a] * if step[a] > 0 { 1.0 - part } else { part }
        });
        loop {
            if let Some(seen) = self.clip_cell(cell, eye, to, fluids) {
                return Some(seen);
            }
            if t.iter().all(|&t| t > 1.0) {
                return None;
            }
            let a = if t[0] < t[1] { if t[0] < t[2] { 0 } else { 2 } } else if t[1] < t[2] { 1 } else { 2 };
            cell[a] += step[a];
            t[a] += delta[a];
        }
    }

    fn clip_cell(&self, c: P, from: [f64; 3], to: [f64; 3], fluids: Fluids) -> Option<Seen> {
        if !self.in_height(c[1]) {
            return None;
        }
        let state = self.bs(c);
        let d: [f64; 3] = std::array::from_fn(|a| to[a] - from[a]);
        let mut block = clip_boxes(crate::data::outlines::boxes(state, c), c, from, d);
        if let Some(b) = &mut block {
            if let Some(h) = clip_boxes(hollow(state).into_iter(), c, from, d).filter(|h| h.0 < b.0) {
                b.1 = h.1;
            }
        }
        let f = fluid::of(state);
        let liquid = if f.is_empty() || fluids == Fluids::None || fluids == Fluids::Sources && !f.source {
            None
        } else {
            let h = if f.source && fluid::of(self.bs(rel(c, UP))).kind == f.kind { 1.0 } else { f.own_height() as f64 };
            clip_boxes([[0.0, 0.0, 0.0, 1.0, h, 1.0]].into_iter(), c, from, d)
        };
        let (s, face) = match (block, liquid) {
            (Some(b), Some(l)) => if b.0 <= l.0 { b } else { l },
            (b, l) => b.or(l)?,
        };
        Some(Seen { pos: c, face, at: std::array::from_fn(|a| from[a] + d[a] * s) })
    }

    /// A bucket sound at a block: Java players other than `user` (whose client played it
    /// already) and every Bedrock player nearby, who hears it from the user (as from BDS).
    pub(super) fn bucket_sound(&self, user: Option<i32>, at: [f64; 3], java: &'static str, bedrock: &'static str) {
        let ev_j = std::sync::Arc::new(Event::Sound { java, bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
        let from = user.and_then(|u| self.players.get(&u)).map_or(at, |p| p.feet());
        let ev_b = std::sync::Arc::new(Event::Sound { java: "", bedrock, pos: from, volume: 1.0, pitch: 1.0 });
        self.players.overhear(&ev_j);
        self.players.overhear(&ev_b);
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

    /// What was in `state` is taken out of it; false if a plugin kept it there. (A rail up a slope may be gone
    /// by the time it is dry, and its water was taken all the same.)
    fn takes_out(&mut self, p: P, state: u16, rest: u16, flags: u32) -> bool {
        self.set_block_flags(p, rest, flags) || self.bs(p) != state
    }

    /// Vanilla `BucketPickup.pickupBlock`: take a water or lava source, a waterlogged
    /// block's water, a bubble column or powder snow. The filled bucket's name and the
    /// pickup sounds (Java, Bedrock), or None (also when a plugin keeps it there). Only a player
    /// `in_creative` takes a barrier's water.
    pub(super) fn pickup_block(&mut self, p: P, state: u16, in_creative: bool) -> Option<(&'static str, &'static str, &'static str)> {
        let r = registry();
        let name = r.block_of(state).name;
        match kind::of(state) {
            Kind::Liquid => {
                let f = fluid::of(state);
                if !f.source || !self.takes_out(p, state, crate::data::generated::AIR, fl::ALL_IMMEDIATE) {
                    return None;
                }
                Some(match fluid::own(f.kind) {
                    Some(own) => (own.id, "item.bucket.fill", "bucket.fill.water"),
                    None if f.kind == LAVA => ("lava_bucket", "item.bucket.fill_lava", "bucket.fill.lava"),
                    None => ("water_bucket", "item.bucket.fill", "bucket.fill.water"),
                })
            }
            Kind::BubbleColumn => {
                if !self.takes_out(p, state, crate::data::generated::AIR, fl::ALL_IMMEDIATE) {
                    return None;
                }
                Some(("water_bucket", "item.bucket.fill", "bucket.fill.water"))
            }
            _ if name == "powder_snow" => {
                if !self.takes_out(p, state, crate::data::generated::AIR, fl::ALL_IMMEDIATE) {
                    return None;
                }
                // (Java shows it break, Bedrock does not.)
                self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 2001, bedrock: 0, data: state as i32 });
                Some(("powder_snow_bucket", "item.bucket.fill_powder_snow", "bucket.fill.powder_snow"))
            }
            _ if r.prop(state, "waterlogged") == Some("true") && (in_creative || name != "barrier") => {
                if !self.takes_out(p, state, kind::set_bool(state, "waterlogged", false), fl::ALL) {
                    return None;
                }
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
        self.bucket_sound(by, pos_f(p), "item.bucket.empty_powder_snow", if by.is_some() { "bucket.empty.powder_snow" } else { "" });
    }

    /// Vanilla `BucketItem.emptyContents`: pour a water or lava source at `p` (waterlogging a
    /// block, washing away a replaceable one), or failing that next to the clicked face.
    /// `mob`: the bucket has a mob in it, which has a sound of its own.
    pub(super) fn empty_contents(&mut self, user: Option<Pourer>, kind_: u8, mob: Option<MobBucket>, p: P, hit: Option<(P, u8)>) -> bool {
        if let Some(b) = mob.filter(|b| b.fluid == 0) {
            self.bucket_sound(user.map(|u| u.id), pos_f(p), b.sound.0, if user.is_some() { b.sound.1 } else { "" });
            return true;
        }
        if !self.in_height(p[1]) {
            return false;
        }
        let state = self.bs(p);
        let name = registry().block_of(state).name;
        let src = FluidState::source_of(kind_);
        let (user_id, sneaking, creative) = match user {
            Some(u) => (Some(u.id), u.beside, u.creative),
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
            // (The fish is heard on Bedrock all the same.)
            if let Some(m) = mob {
                self.bucket_sound(user_id, pos, "", if user_id.is_some() { m.sound.1 } else { "" });
            }
            return true;
        }
        // To plugins it is a block that a player places.
        if let Some(u) = user
            && !self.plugin_block_place(u.id, p, src.legacy_block(), u.face, u.slot)
        {
            return false;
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
        // (Mojang's Bedrock dispensers only click.)
        self.bucket_sound(user_id, pos_f(p), j, if user_id.is_some() { b } else { "" });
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
        let Some(content) = mob.map(|m| m.fluid).or_else(|| content_of(&stack)) else { return };
        let creative = pl.gamemode == 1;
        let feet = pl.feet();
        if pl.gamemode == 3 {
            return;
        }
        // Somebody who sneaks pours beside the block, not into it. (Only Java's own way of using
        // a bucket: a Bedrock client says which block it means.)
        let beside = hit.is_none() && pl.env.sneaking;
        let fluids = if content == 0 && mob.is_none() { Fluids::Sources } else { Fluids::None };
        let sees = || self.player_sees(pl, fluids);
        // (To a Bedrock client a plugin's liquid is a block one looks through: it says what is
        // behind it.)
        let own = |s: &Seen| fluid::of(self.bs(s.pos)).kind >= behavior::FIRST_OWN;
        let first = if hit.is_some() && fluids == Fluids::Sources { sees().filter(own) } else { None };
        let Some((pos, face)) = first.map(|s| (s.pos, s.face)).or(hit).or_else(|| sees().map(|s| (s.pos, s.face))) else { return };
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
            let by = Pourer { id, beside, creative, slot, face };
            if !self.empty_contents(Some(by), content, mob, place_at, Some((pos, face))) {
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
            let Some((item, java, bedrock)) = self.pickup_block(pos, st, creative) else {
                if self.plugins.wants(crate::plugin::Ev::BlockChange) {
                    // (Their game has filled the bucket already.)
                    self.resync(id);
                }
                return;
            };
            let at = feet;
            self.bucket_sound(Some(id), at, java, bedrock);
            self.game_event_at(GameEvent::FluidPickup, pos, GameCtx::by(id));
            let taken = bucket_named(item);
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
        self.swing(id);
    }

    /// Vanilla `ItemUtils.createFilledResult`: creative players keep their item (and get the
    /// new one if they have none); others use one up and get the new item.
    pub(super) fn filled_result(&mut self, id: i32, slot: usize, stack: ItemStack, new: ItemStack) -> ItemStack {
        let item = stack.id;
        self.filled_as(id, slot, stack, new, item)
    }

    /// The same where the use counts for another item (`Stats.ITEM_USED`).
    pub(super) fn filled_as(&mut self, id: i32, slot: usize, mut stack: ItemStack, new: ItemStack, counts_for: u16) -> ItemStack {
        // Every way here is a bucket or a bottle put to use (`BucketItem.use`, `BottleItem`).
        self.award_item_stat(id, crate::game::stats::USED, counts_for, 1);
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
            self.lets_go(id, rest, false);
        }
        stack
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_enter_shapes_by_a_face() {
        let cube = || [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]].into_iter();
        // From above, a look down enters a block through its top.
        let hit = clip_boxes(cube(), [0; 3], [0.5, 2.0, 0.5], [0.0, -3.0, 0.0]).unwrap();
        assert_eq!(hit.1, UP);
        assert!((hit.0 - 1.0 / 3.0).abs() < 1e-9);
        // Eyes inside hit it at once, on the side they look from.
        assert_eq!(clip_boxes(cube(), [0; 3], [0.5, 0.5, 0.5], [0.0, -3.0, 1.0]), Some((0.001, UP)));
        assert_eq!(clip_boxes(cube(), [0; 3], [0.5, 2.0, 0.5], [3.0, 0.0, 0.0]), None);
    }
}
