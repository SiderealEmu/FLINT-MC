//! Brushing (vanilla `BrushItem`, `BrushableBlock` and `BrushableBlockEntity`): a brush
//! held on a block sweeps over it every ten ticks. Suspicious sand and gravel count the
//! strokes: the block shows more of what it hides after the first, third and sixth, and
//! the tenth turns it into plain sand or gravel and drops the find. A block left alone for
//! two seconds covers itself up again, two strokes every four ticks.
//!
//! Java clients keep the use button down and the server follows the player's view, as in
//! vanilla. Bedrock clients send the click again and again while the button is down:
//! Mojang's Bedrock server (1.26.71, recorded with tools/bedrock_diff) takes every click as
//! one try at a stroke, which the block's own ten-tick pause thins out, and plays the
//! brushing sound at most every nine ticks.
//!
//! What is saved of a suspicious block is its loot table or its item (the world's block
//! entity); how far it is brushed is never saved and lives in `interact::State`. The
//! block's pauses run on the level's game time, a player's use of the brush on server ticks.

use super::projectile::clip_blocks_for;
use super::update::{fl, rel, P};
use super::*;
use crate::game::blockfx::Fx;
use crate::game::collide::Who;
use crate::game::physics::Aabb;
use crate::nbt::{Compound, Tag};

/// `BrushItem.getUseDuration`.
const USE_TICKS: u64 = 200;
/// A stroke ends on the fifth tick of every ten (`timeElapsed % 10 == 5`).
const SWEEP: u64 = 10;
const STROKE_AT: u64 = 5;
/// `BrushableBlockEntity.BRUSH_COOLDOWN_TICKS`, `BRUSH_RESET_TICKS` and
/// `REQUIRED_BRUSHES_TO_BREAK`; a block covering itself up loses two strokes every four ticks.
const COOLDOWN: u64 = 10;
const RESET_AFTER: u64 = 40;
const RESET_EVERY: u64 = 4;
const BRUSHES: u8 = 10;
/// `BrushableBlock.TICK_DELAY`.
const TICK_DELAY: u32 = 2;
/// The least ticks between two brushing sounds of a Bedrock player (Mojang's server).
const BEDROCK_SOUND_EVERY: u64 = 9;
/// `Brushed::dir` of a block that covered itself up again (vanilla's null `hitDirection`).
const NO_FACE: u8 = 6;

/// How far a suspicious block is brushed: the part of its block entity that is not saved.
/// A block that covered itself up again stays listed with no strokes and no face until the
/// next stroke anywhere, so the block data that goes out with its last change still says
/// that its loot table is used up (Mojang's Bedrock server leaves the table out then).
#[derive(Clone, Copy, Debug)]
pub(super) struct Brushed {
    pub count: u8,
    resets_at: u64,
    cool_until: u64,
    /// The face the first stroke came from (`hitDirection`): the find leaves that way.
    pub dir: u8,
}

/// `getCompletionState`: the block's `dusted` state for a number of strokes.
fn dusted(count: u8) -> i32 {
    match count {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        _ => 3,
    }
}

/// What a suspicious block turns into and its brushing sound. (The sound of the last stroke
/// is the clients' own: Java plays it on level event 3008, Bedrock is sent `brush_completed`.)
fn brushable(state: u16) -> Option<(&'static str, &'static str)> {
    match registry().block_of(state).name {
        "suspicious_sand" => Some(("sand", "item.brush.brushing.sand")),
        "suspicious_gravel" => Some(("gravel", "item.brush.brushing.gravel")),
        _ => None,
    }
}

/// Whether a segment passes through a box.
fn crosses(b: &Aabb, from: [f64; 3], to: [f64; 3]) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for a in 0..3 {
        let d = to[a] - from[a];
        if d.abs() < 1e-12 {
            if from[a] < b.min[a] || from[a] > b.max[a] {
                return false;
            }
            continue;
        }
        let (near, far) = ((b.min[a] - from[a]) / d, (b.max[a] - from[a]) / d);
        t0 = t0.max(near.min(far));
        t1 = t1.min(near.max(far));
        if t0 > t1 {
            return false;
        }
    }
    true
}

impl Sim {
    /// `BrushItem.useOn`: a player in survival or creative right-clicked a block with a
    /// brush.
    pub(super) fn brush_use_on(&mut self, id: i32, hand: u8, pos: P, face: u8) {
        let Some(p) = self.players.get(&id) else { return };
        let item = (if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }).id;
        if p.snap.edition == Edition::Bedrock {
            self.brush_click(id, hand, item, pos, face);
            return;
        }
        // `ItemStack.useOn`: the click counts as a use of the item whatever comes of it.
        self.award_item_stat(id, crate::game::stats::USED, item, 1);
        if self.brush_target(id).is_some() {
            let Some(p) = self.players.get_mut(&id) else { return };
            p.using = Some(Using { hand, start: self.tick, item });
            self.broadcast(Event::Using { id, hand: Some(hand) });
        }
    }

    /// `BrushItem.onUseTick`: a player keeps the brush in use. The use ends by itself after
    /// ten seconds, or when the player no longer looks at a block.
    pub(super) fn brush_use_tick(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let Some(u) = p.using.as_ref() else { return };
        let (used, hand, bedrock) = (self.tick.saturating_sub(u.start), u.hand, p.snap.edition == Edition::Bedrock);
        // Every stroke of a Bedrock player comes with a click of its own.
        if !bedrock {
            let Some((pos, face)) = self.brush_target(id) else {
                self.stop_using(id);
                return;
            };
            if used % SWEEP == STROKE_AT {
                self.brush_stroke(id, hand, pos, face, true);
            }
        }
        if used >= USE_TICKS {
            if bedrock {
                let Some(p) = self.players.get(&id) else { return };
                let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
                p.send(Event::Fx(Fx::UseRanOut { stack: Box::new(stack.clone()) }));
            }
            self.stop_using(id);
        }
    }

    /// A click of a Bedrock player with a brush: the arm goes up for the others to see, and
    /// the click is a try at a stroke.
    fn brush_click(&mut self, id: i32, hand: u8, item: u16, pos: P, face: u8) {
        let now = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.using.is_none() {
            p.using = Some(Using { hand, start: now, item });
            self.broadcast(Event::Using { id, hand: Some(hand) });
            self.award_item_stat(id, crate::game::stats::USED, item, 1);
        }
        let last = self.bx.brush_sound_of.iter().find(|e| e.0 == id).map(|e| e.1);
        let sound = last.is_none_or(|t| now >= t + BEDROCK_SOUND_EVERY);
        if sound {
            self.bx.brush_sound_of.retain(|e| e.0 != id);
            self.bx.brush_sound_of.push((id, now));
        }
        self.brush_stroke(id, hand, pos, face, sound);
    }

    /// Whether a click with this hand is a Bedrock player's brush at work. Mojang's Bedrock
    /// server does not send the tapped block again after such a click (the game sends one
    /// for as long as the button is down).
    pub(super) fn brush_keeps_blocks(&self, id: i32, hand: u8) -> bool {
        self.players.get(&id).is_some_and(|p| {
            let item = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
            p.snap.edition == Edition::Bedrock && item.info().name == "brush"
        })
    }

    /// `BrushItem.calculateHitResult`: the block the player looks at within reach, and the
    /// face the view meets. None when nothing is in reach or an entity is in the way.
    fn brush_target(&self, id: i32) -> Option<(P, u8)> {
        let p = self.players.get(&id)?;
        let range = p.attr(mob::types_gen::attr::BLOCK_INTERACTION_RANGE) + if p.gamemode == 1 { 0.5 } else { 0.0 };
        let from = p.eye();
        let v = mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let to = [from[0] + v[0] * range, from[1] + v[1] * range, from[2] + v[2] * range];
        let hit = clip_blocks_for(&self.world, &Who::player(p), from, to)?;
        // `EntitySelector.CAN_BE_PICKED`: a living thing, a vehicle or something hanging on
        // a wall between the eye and the block takes the brush's aim.
        let area = Aabb { min: std::array::from_fn(|a| from[a].min(hit.pos[a]) - 1.0), max: std::array::from_fn(|a| from[a].max(hit.pos[a]) + 1.0) };
        let other = self.players.values().any(|o| o.snap.id != id && !o.dead && o.gamemode != 3 && crosses(&Aabb::at([o.snap.pos.x, o.snap.pos.y, o.snap.pos.z], 0.6, 1.8), from, hit.pos));
        if other {
            return None;
        }
        let mob = self.mobs.list.values().any(|m| {
            let pickable = !m.removed && (m.t.has(mob::MobType::LIVING) && m.alive() || m.pickable_object());
            pickable && {
                let bb = m.bb();
                bb.intersects(&area) && crosses(&bb, from, hit.pos)
            }
        });
        (!mob).then_some((hit.block, hit.face))
    }

    /// One stroke of a brush on a block: the sound of the bristles, and a suspicious block
    /// is brushed. The brush wears when it uncovers a find.
    fn brush_stroke(&mut self, id: i32, hand: u8, pos: P, face: u8, sound: bool) {
        let state = self.bs(pos);
        let kind = brushable(state);
        if sound {
            let at = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
            let java = kind.map_or("item.brush.brushing.generic", |k| k.1);
            // The brusher's own Java client plays it (`Level.playSound(player, ...)`).
            self.broadcast_near_except(Some(id), at, 16.0, Event::Sound { java, bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
            // Mojang's Bedrock server names the block in its plain state, however far it is brushed.
            let plain = registry().block_of(state).default;
            self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "brush", extra: 0, state: plain, entity: "" });
        }
        if kind.is_some() && self.brush_block(id, hand, pos, state, face) {
            let Some(p) = self.players.get_mut(&id) else { return };
            if p.gamemode != 1 {
                let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
                super::damage_item(p, slot, 1);
            }
        }
    }

    /// `BrushableBlockEntity.brush`: a stroke on a suspicious block. True when it was the
    /// last one: the block is gone and its find lies in front of it.
    fn brush_block(&mut self, id: i32, hand: u8, pos: P, state: u16, face: u8) -> bool {
        let now = self.world.game_time();
        // Blocks that covered themselves up are forgotten now (whatever the order: all go).
        self.bx.brushed.retain(|p, e| e.count != 0 || *p == pos);
        let e = self.bx.brushed.entry(pos).or_insert(Brushed { count: 0, resets_at: 0, cool_until: 0, dir: face });
        if e.dir == NO_FACE {
            e.dir = face;
        }
        e.resets_at = now + RESET_AFTER;
        if now < e.cool_until {
            return false;
        }
        e.cool_until = now + COOLDOWN;
        let before = dusted(e.count);
        e.count += 1;
        let (count, dir) = (e.count, e.dir);
        self.brush_unpack(id, hand, pos);
        if count >= BRUSHES {
            self.brush_completed(pos, state, dir);
            return true;
        }
        self.schedule_block(pos, kind::block(state), TICK_DELAY, 0);
        if dusted(count) != before {
            self.set_block_flags(pos, kind::set_int(state, "dusted", dusted(count)), fl::ALL);
        }
        false
    }

    /// `unpackLootTable`: the first stroke decides what the block hides (the loot table
    /// knows the brush and the brusher's luck). At most one stack.
    fn brush_unpack(&mut self, id: i32, hand: u8, pos: P) {
        let [x, y, z] = pos;
        let Some(mut be) = self.world.block_entity(x, y, z) else { return };
        let Some(table) = be.str("LootTable").map(str::to_string) else { return };
        let seed = be.get("LootTableSeed").and_then(Tag::as_i64).unwrap_or(0);
        be.remove("LootTable");
        be.remove("LootTableSeed");
        let brusher = self.players.get(&id).map(|p| ((if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }).clone(), p.attr(crate::game::attribute::LUCK) as f32));
        let (tool, luck) = brusher.unwrap_or((ItemStack::EMPTY, 0.0));
        let ctx = super::loot::Ctx { origin: Some([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5]), tool: Some(&tool), luck, random: super::loot::Rand::seeded(seed), ..Default::default() };
        if let Some(item) = super::loot::roll(&table, &ctx).into_iter().find(|s| !s.is_empty()) {
            be.insert("item", Tag::Compound(item.to_nbt()));
        }
        self.world.set_block_entity(x, y, z, "brushable_block", be);
        self.adv_container_loot(id, &table);
    }

    /// `brushingCompleted`: the find drops out of the face the brushing began on, the block
    /// crumbles for everyone to see and hear, and plain sand or gravel is left.
    fn brush_completed(&mut self, pos: P, state: u16, dir: u8) {
        let [x, y, z] = pos;
        let item = self.world.block_entity(x, y, z).and_then(|be| be.compound("item").map(ItemStack::from_nbt)).filter(|s| !s.is_empty());
        if let Some(item) = item {
            // `dropContent`: ten to thirty of the stack, lying still in the middle of the
            // block in front.
            let n = (fastrand::u8(0..21) + 10).min(item.count);
            let at = rel(pos, dir);
            self.spawn_entity([at[0] as f64 + 0.5, at[1] as f64 + 0.625, at[2] as f64 + 0.5], [0.0; 3], Body::Item { stack: item.with_count(n), pickup_delay: 0 });
        }
        self.bx.brushed.remove(&pos);
        let at = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
        self.broadcast_near(at, 64.0, Event::Fx(Fx::Brushed { pos, state }));
        let into = brushable(state).map_or("air", |k| k.0);
        self.set_block_flags(pos, registry().block(into).map_or(0, |b| b.default), fl::ALL);
    }

    /// `BrushableBlockEntity.checkReset`, on the block's scheduled tick: a block nobody
    /// brushed for a while loses strokes until it looks untouched again.
    pub(super) fn brush_reset_tick(&mut self, state: u16, pos: P) {
        let now = self.world.game_time();
        let Some(e) = self.bx.brushed.get_mut(&pos) else { return };
        let mut shown = None;
        if e.count != 0 && now >= e.resets_at {
            let before = dusted(e.count);
            e.count = e.count.saturating_sub(2);
            if dusted(e.count) != before {
                shown = Some(kind::set_int(state, "dusted", dusted(e.count)));
            }
            e.resets_at = now + RESET_EVERY;
        }
        let left = e.count;
        if left == 0 {
            (e.dir, e.resets_at, e.cool_until) = (NO_FACE, 0, 0);
        }
        if let Some(s) = shown {
            self.set_block_flags(pos, s, fl::ALL);
        }
        if left != 0 {
            self.schedule_block(pos, kind::block(state), TICK_DELAY, 0);
        }
    }

    /// What clients are told about a suspicious block (vanilla `getUpdateTag` plus the
    /// stroke count Bedrock shows): the find, the face it is brushed from and how far.
    pub(super) fn brush_shown(&self, pos: P) -> Compound {
        let mut c = self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default();
        if let Some(e) = self.bx.brushed.get(&pos) {
            if e.dir != NO_FACE {
                c.insert("hit_direction", Tag::Byte(e.dir as i8));
            }
            c.insert("brush_count", Tag::Int(e.count as i32));
        }
        c
    }

    /// A suspicious block was replaced by another block: its strokes go with it.
    #[inline]
    pub(super) fn brush_replaced(&mut self, pos: P) {
        if !self.bx.brushed.is_empty() {
            self.bx.brushed.remove(&pos);
        }
    }

    /// A player left: the note of its last brushing sound goes too.
    #[inline]
    pub(super) fn brush_player_left(&mut self, id: i32) {
        self.bx.brush_sound_of.retain(|&(who, _)| who != id);
    }
}
