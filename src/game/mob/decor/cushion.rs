//! Cushions (vanilla 26.x `Cushion` and `CushionItem`): a soft seat set down on top of a
//! block, in the sixteen dye colours.
//!
//! A cushion is block-attached like a frame: it belongs to the block space its position is
//! in, does no physics, and any hit, push or move breaks it into its item. Its tick only
//! counts to the next look at what holds it up (every 101st tick): then lava or fire in
//! its space burns it, and without something under it (or buried in suffocating blocks)
//! it pops off. A click sits the player on it; sneaking passes the click on.
//!
//! Unlike a frame its position is wherever it was put (the height of the clicked surface,
//! the middle of the block sideways), and its box is the type's 1 x 0.25 box there.

use super::super::data::Value;
use super::super::kinds::{Behavior, Interact, Kind};
use super::super::scene::Ent;
use super::super::types_gen::meta;
use super::super::view::BlockView;
use super::super::{Action, Cx, Damage, Mob, fluid, motion};
use super::{Hang, Note, attached_hurt, hang, hang_mut};
use crate::data::blocks::{flag, registry};
use crate::game::banner::{DYES, dye_id};
use crate::game::physics::Aabb;
use crate::game::{DamageKind, ItemStack};
use crate::nbt::{Compound, Tag};

/// The type's size (`EntityType.sized(1.0F, 0.25F)`).
pub const WIDTH: f64 = 1.0;
pub const HEIGHT: f64 = 0.25;

/// What a vanilla `BlockAttachedEntity` checks every this many ticks (plus one).
const CHECK_INTERVAL: i32 = 100;

pub fn color(m: &Mob) -> u8 {
    m.data.int(meta::CUSHION_COLOR) as u8 & 15
}

pub fn set_color(m: &mut Mob, c: u8) {
    m.data.set_int(meta::CUSHION_COLOR, (c & 15) as i32);
}

/// The item of a colour (`Items.CUSHION.pick(color)`).
pub fn item_name(c: u8) -> String {
    format!("{}_cushion", DYES[(c & 15) as usize])
}

/// The colour a cushion item gives (its `cushion/color` component, by default the one its
/// name says).
pub fn color_of_item(stack: &ItemStack) -> Option<u8> {
    let own = stack.info().name.strip_suffix("_cushion").and_then(dye_id)?;
    let set = match stack.component("cushion/color") {
        Some(Tag::String(s)) => dye_id(s.strip_prefix("minecraft:").unwrap_or(s)),
        _ => None,
    };
    Some(set.unwrap_or(own))
}

/// `EntityType.getSpawnAABB` and `makeBoundingBox`: the box of a cushion at a position.
pub fn box_at(pos: [f64; 3]) -> Aabb {
    Aabb::at(pos, WIDTH, HEIGHT)
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

/// `Math.nextDown` and `Math.nextUp` for the finite values a box holds.
fn next_down(v: f64) -> f64 {
    if v == 0.0 {
        -f64::from_bits(1)
    } else if v > 0.0 {
        f64::from_bits(v.to_bits() - 1)
    } else {
        f64::from_bits(v.to_bits() + 1)
    }
}

fn next_up(v: f64) -> f64 {
    -next_down(-v)
}

/// `AABB.nextDeflated`.
fn deflated(b: &Aabb) -> Aabb {
    Aabb { min: [next_up(b.min[0]), next_up(b.min[1]), next_up(b.min[2])], max: [next_down(b.max[0]), next_down(b.max[1]), next_down(b.max[2])] }
}

/// Every block from the one holding the box's low corner to the one holding its high one
/// (`findBlocksIn(AABB)`, `BlockPos.betweenClosed(AABB)`).
fn blocks_in(b: &Aabb, mut f: impl FnMut([i32; 3]) -> bool) -> bool {
    let (lo, hi) = (block_of(b.min), block_of(b.max));
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                if f([x, y, z]) {
                    return true;
                }
            }
        }
    }
    false
}

/// The bounds of a block's outline (`getShape(...).bounds()`). Flint keeps collision
/// shapes only: their bounds stand in, and a block with no collision that is not air or a
/// fluid (plants, a thin snow layer) counts as a full block, as the player's own aim does.
/// The two differ only above fences and walls, whose collision stands half a block above
/// their outline.
fn outline_bounds(state: u16) -> Option<[f64; 6]> {
    let reg = registry();
    let info = reg.info(state);
    let boxes = &reg.shapes[info.shape as usize];
    if boxes.is_empty() {
        let fluid_only = info.has(flag::LIQUID) || crate::game::kind::of(state) == crate::game::kind::Kind::BubbleColumn;
        return if info.has(flag::AIR) || fluid_only { None } else { Some([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]) };
    }
    let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for s in boxes {
        for a in 0..3 {
            b[a] = b[a].min(s[a] as f64);
            b[a + 3] = b[a + 3].max(s[a + 3] as f64);
        }
    }
    Some(b)
}

/// `hasAnchorBelow`: something within an eighth of a block under the box's floor whose
/// outline reaches up to that floor.
fn has_anchor_below(v: &dyn BlockView, b: &Aabb) -> bool {
    let anchor = Aabb { min: [b.min[0], b.min[1] - 0.015625, b.min[2]], max: [next_down(b.max[0]), b.min[1], next_down(b.max[2])] };
    let search = Aabb { min: [anchor.min[0], anchor.min[1] - 0.125, anchor.min[2]], max: anchor.max };
    blocks_in(&search, |p| {
        outline_bounds(v.block(p[0], p[1], p[2])).is_some_and(|o| {
            let o =
                Aabb { min: [p[0] as f64 + o[0], p[1] as f64 + o[1], p[2] as f64 + o[2]], max: [p[0] as f64 + o[3], p[1] as f64 + o[4], p[2] as f64 + o[5]] };
            o.intersects(&anchor)
        })
    })
}

/// `isAnchorBuried`: collision boxes cover the whole thin slice the cushion would rest
/// in.
fn is_anchor_buried(v: &dyn BlockView, b: &Aabb) -> bool {
    let slice = deflated(&Aabb { min: b.min, max: [b.max[0], b.min[1] + 0.015625, b.max[2]] });
    let reg = registry();
    let mut boxes: Vec<Aabb> = Vec::new();
    blocks_in(&slice, |p| {
        for s in &reg.shapes[reg.info(v.block(p[0], p[1], p[2])).shape as usize] {
            let o = Aabb {
                min: [p[0] as f64 + s[0] as f64, p[1] as f64 + s[1] as f64, p[2] as f64 + s[2] as f64],
                max: [p[0] as f64 + s[3] as f64, p[1] as f64 + s[4] as f64, p[2] as f64 + s[5] as f64],
            };
            if o.intersects(&slice) {
                boxes.push(o);
            }
        }
        false
    });
    covers(&boxes, &slice)
}

/// Whether boxes leave nothing of `area` uncovered: the area is cut at every box edge
/// inside it, and each piece must lie in some box.
fn covers(boxes: &[Aabb], area: &Aabb) -> bool {
    if boxes.is_empty() {
        return false;
    }
    let cuts = |a: usize| {
        let mut c = vec![area.min[a], area.max[a]];
        for b in boxes {
            for v in [b.min[a], b.max[a]] {
                if v > area.min[a] && v < area.max[a] {
                    c.push(v);
                }
            }
        }
        c.sort_by(f64::total_cmp);
        c.dedup();
        c
    };
    let (xs, ys, zs) = (cuts(0), cuts(1), cuts(2));
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            for z in zs.windows(2) {
                let mid = [(x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0, (z[0] + z[1]) / 2.0];
                let inside = boxes.iter().any(|b| (0..3).all(|a| b.min[a] <= mid[a] && mid[a] <= b.max[a]));
                if !inside {
                    return false;
                }
            }
        }
    }
    true
}

/// `BlockState.isSuffocating`, as Flint's mobs judge it (a full solid block).
fn suffocates(state: u16) -> bool {
    let info = registry().info(state);
    !info.has(flag::AIR) && info.has(flag::CONDUCTOR)
}

/// `isCoveredBySuffocatingBlocks`: every block the box reaches into suffocates.
fn covered_by_suffocating_blocks(v: &dyn BlockView, b: &Aabb) -> bool {
    !blocks_in(&deflated(b), |p| !suffocates(v.block(p[0], p[1], p[2])))
}

/// `wouldSurviveAt` (and `survives`).
pub fn would_survive_at(v: &dyn BlockView, b: &Aabb) -> bool {
    has_anchor_below(v, b) && !covered_by_suffocating_blocks(v, b)
}

/// `canBePlacedAt`: it would stay, and its floor is not inside blocks.
pub fn can_be_placed_at(v: &dyn BlockView, b: &Aabb) -> bool {
    would_survive_at(v, b) && !is_anchor_buried(v, b)
}

/// `destroyIfInFire`'s search: a fire block anywhere in the box.
fn in_fire(v: &dyn BlockView, b: &Aabb) -> bool {
    blocks_in(&deflated(b), |p| matches!(registry().block_of(v.block(p[0], p[1], p[2])).name, "fire" | "soul_fire"))
}

/// `destroyIfInFire`: a fire block in its space burns it.
pub fn destroy_if_in_fire(m: &mut Mob, cx: &mut Cx) {
    if !m.removed && in_fire(cx.view, &box_at(m.pos)) {
        burn(m, cx, DamageKind::InFire);
    }
}

/// `VoxelShape.clip` against a block's collision boxes: where a line from outside first
/// meets them, and the face it meets (vanilla's direction numbers).
pub fn clip_collision(state: u16, pos: [i32; 3], from: [f64; 3], to: [f64; 3]) -> Option<([f64; 3], u8)> {
    let reg = registry();
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 1.0e-7 {
        return None;
    }
    let mut best: Option<(f64, u8)> = None;
    for s in &reg.shapes[reg.info(state).shape as usize] {
        let min = [pos[0] as f64 + s[0] as f64, pos[1] as f64 + s[1] as f64, pos[2] as f64 + s[2] as f64];
        let max = [pos[0] as f64 + s[3] as f64, pos[1] as f64 + s[4] as f64, pos[2] as f64 + s[5] as f64];
        // AABB.clip: the nearest face plane the line crosses inside the box's other bounds.
        for a in 0..3 {
            if d[a] == 0.0 {
                continue;
            }
            let plane = if d[a] > 0.0 { min[a] } else { max[a] };
            let t = (plane - from[a]) / d[a];
            if !(0.0..1.0).contains(&t) || best.is_some_and(|(bt, _)| bt <= t) {
                continue;
            }
            let hit = |b: usize| from[b] + d[b] * t;
            let inside = (0..3).filter(|&b| b != a).all(|b| hit(b) >= min[b] - 1.0e-7 && hit(b) <= max[b] + 1.0e-7);
            if inside {
                // Faces: down 0, up 1, north 2, south 3, west 4, east 5; the face met looks
                // back along the line.
                let face = match (a, d[a] > 0.0) {
                    (0, true) => super::WEST,
                    (0, false) => super::EAST,
                    (1, true) => super::DOWN,
                    (1, false) => super::UP,
                    (_, true) => super::NORTH,
                    (_, false) => super::SOUTH,
                };
                best = Some((t, face));
            }
        }
    }
    best.map(|(t, face)| ([from[0] + d[0] * t, from[1] + d[1] * t, from[2] + d[2] * t], face))
}

/// `collidedWithFluid` for lava in the cushion's own block: its floor is under the
/// surface.
fn in_lava(m: &Mob, v: &dyn BlockView) -> bool {
    let p = block_of(m.pos);
    let f = fluid::of(v.block(p[0], p[1], p[2]));
    if !f.is_lava() {
        return false;
    }
    let h = motion::fluid_height(v, f, p[0], p[1], p[2]) as f64;
    // The box's middle inside the fluid box grown by half the box (less 1e-7).
    let mid = m.pos[1] + HEIGHT / 2.0;
    mid >= p[1] as f64 - (HEIGHT / 2.0 - 1.0e-7) && mid < p[1] as f64 + h + (HEIGHT / 2.0 - 1.0e-7)
}

/// The entity's item, with its name (`getCushionItemStackWithData`).
fn own_item(m: &Mob) -> ItemStack {
    let Some(i) = crate::data::items::item_id(&item_name(color(m))) else { return ItemStack::EMPTY };
    let mut stack = ItemStack::new(i, 1);
    if let Some(name) = &m.custom_name {
        stack.set_component("custom_name", (**name).clone());
    }
    stack
}

/// `dropItem`: the break sound and a puff of its wool, then the item unless a creative
/// player broke it or entity drops are off.
pub fn drop_item(m: &mut Mob, cx: &mut Cx, by: Option<i32>) {
    drop(m, cx, by, false);
}

/// `dropItem`; `struck` by lightning, the item cannot be hurt for its first 20 ticks, so the
/// same bolt does not burn it.
fn drop(m: &mut Mob, cx: &mut Cx, by: Option<i32>, struck: bool) {
    play(m, cx, "entity.cushion.break");
    cx.push(Action::Decor(Note::Splinters {
        pos: [m.pos[0], m.pos[1] + HEIGHT * 0.6666666666666666, m.pos[2]],
        spread: [(WIDTH / 4.0) as f32, (HEIGHT / 4.0) as f32, (WIDTH / 4.0) as f32],
        block: wool(color(m)),
        bedrock: Some([m.pos[0], m.pos[1] + BEDROCK_HEIGHT / 2.0, m.pos[2]]),
    }));
    if !cx.entity_drops {
        return;
    }
    let creative = by.and_then(|a| cx.scene.get(a)).is_some_and(|e| e.player && e.has(Ent::CREATIVE));
    if !creative {
        let stack = own_item(m);
        if !stack.is_empty() && struck {
            cx.push(Action::Decor(Note::Drop { pos: m.pos, stack, invulnerable_time: 20 }));
        } else if !stack.is_empty() {
            cx.push(Action::DropItem { pos: m.pos, stack, vel: None });
        }
    }
}

/// The wool block of a colour, for the break particles.
fn wool(c: u8) -> &'static str {
    const WOOL: [&str; 16] = [
        "minecraft:white_wool",
        "minecraft:orange_wool",
        "minecraft:magenta_wool",
        "minecraft:light_blue_wool",
        "minecraft:yellow_wool",
        "minecraft:lime_wool",
        "minecraft:pink_wool",
        "minecraft:gray_wool",
        "minecraft:light_gray_wool",
        "minecraft:cyan_wool",
        "minecraft:purple_wool",
        "minecraft:blue_wool",
        "minecraft:brown_wool",
        "minecraft:green_wool",
        "minecraft:red_wool",
        "minecraft:black_wool",
    ];
    WOOL[(c & 15) as usize]
}

/// `Entity.playSound`: at the cushion, among the neutral sounds, unless it is silent.
fn play(m: &Mob, cx: &mut Cx, java: &'static str) {
    if m.silent {
        return;
    }
    cx.push(Action::Decor(Note::Sound { cushion: m.id, pos: m.pos, java }));
}

/// The height of a cushion on Bedrock (BDS 1.26.71's box).
pub const BEDROCK_HEIGHT: f64 = 0.249;

/// The Bedrock sound a cushion sound is (BDS 1.26.71: level sound events of the cushion
/// actor). BDS plays nothing when someone gets up.
pub fn bedrock_sound(java: &str) -> &'static str {
    match java {
        "entity.cushion.break" => "death",
        "entity.cushion.place" => "spawn",
        "entity.cushion.sit" => "mount",
        _ => "",
    }
}

/// `isBreakingDeniedFor`: a player who may not build (adventure mode) cannot break it.
fn breaking_denied(cx: &Cx, d: &Damage) -> bool {
    d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|e| e.player && e.has(Ent::NO_BUILD))
}

/// `hurtServer` with a damage of the cushion's own making (lava, fire).
fn burn(m: &mut Mob, cx: &mut Cx, kind: DamageKind) -> bool {
    Cushion.hurt_non_living(m, cx, Damage::of(kind), 1.0)
}

pub struct Cushion;
pub static CUSHION: Cushion = Cushion;

impl Behavior for Cushion {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Hanging(Hang { pos: block_of(m.pos), since_check: 0, drop_chance: 1.0, fixed: false, indexed: None });
        m.solid = false;
        // Vanilla sends only values that differ from the defaults: the air it never uses
        // is not one of them.
        m.data.define(meta::ENTITY_AIR_SUPPLY, Value::Int(300));
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    /// `BlockAttachedEntity.tick`: falling out of the world aside, every 101st tick it
    /// burns in lava or fire, and pops off without anything under it.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.pos[1] < (cx.dim.min_y - 64) as f64 {
            m.removed = true;
            return;
        }
        let Some(h) = hang_mut(m) else { return };
        let t = h.since_check;
        h.since_check += 1;
        if t < CHECK_INTERVAL {
            return;
        }
        h.since_check = 0;
        // tickAtCheckInterval: the fluid in its block (only lava does anything to it).
        if in_lava(m, cx.view) && burn(m, cx, DamageKind::Lava) && !m.silent {
            // Entity.lavaHurt
            let pitch = 2.0 + m.rng.float() * 0.4;
            cx.push(Action::Sound { java: "entity.generic.burn", bedrock: "random.fizz", pos: m.pos, volume: 0.4, pitch, source: 6, mob: None, block: 0 });
        }
        destroy_if_in_fire(m, cx);
        if !m.removed && !would_survive_at(cx.view, &box_at(m.pos)) {
            super::fall(m, cx);
        }
    }

    /// `Cushion.hurtServer`: not by a player who may not build; otherwise any damage
    /// breaks it.
    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> bool {
        if breaking_denied(cx, &d) {
            return false;
        }
        attached_hurt(m, cx, &d)
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        super::kill(m, cx);
        true
    }

    /// `Cushion.thunderHit`: struck, it breaks and drops its item.
    fn thunder_hit(&self, m: &mut Mob, cx: &mut Cx, bolt: i32) -> bool {
        if !m.removed {
            super::kill(m, cx);
            drop(m, cx, Some(bolt), true);
        }
        true
    }

    /// `Cushion.interact`: a click sits the player down, unless they sneak or someone sits
    /// there already.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, _held: &ItemStack) -> Interact {
        if player.has(Ent::CROUCHING) || !m.passengers.is_empty() {
            return Interact::Pass;
        }
        cx.push(Action::Decor(Note::Sit { cushion: m.id, player: player.id }));
        Interact::Success
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(h) = hang(m) else { return };
        c.insert("block_pos", Tag::IntArray(h.pos.to_vec()));
        c.insert("color", Tag::String(DYES[color(m) as usize].into()));
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        // BlockAttachedEntity: the saved block, unless it is nowhere near the position.
        let at = block_of(m.pos);
        let stored = match c.get("block_pos") {
            Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]),
            _ => None,
        };
        let near = |p: [i32; 3]| (0..3).map(|a| ((p[a] - at[a]) as f64).powi(2)).sum::<f64>() < 256.0;
        let pos = stored.filter(|p| near(*p)).unwrap_or(at);
        if let Some(h) = hang_mut(m) {
            h.pos = pos;
        }
        let c = c.str("color").map(|s| s.strip_prefix("minecraft:").unwrap_or(s)).and_then(dye_id).unwrap_or(0);
        set_color(m, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_from_the_item() {
        let id = crate::data::items::item_id("red_cushion").unwrap();
        assert_eq!(color_of_item(&ItemStack::new(id, 1)), Some(14));
        assert_eq!(item_name(14), "red_cushion");
        let stone = crate::data::items::item_id("stone").unwrap();
        assert_eq!(color_of_item(&ItemStack::new(stone, 1)), None);
    }

    #[test]
    fn covering_needs_every_piece() {
        let area = Aabb { min: [0.0, 0.0, 0.0], max: [1.0, 0.1, 1.0] };
        let half = |x0: f64, x1: f64| Aabb { min: [x0, -1.0, -1.0], max: [x1, 1.0, 2.0] };
        assert!(!covers(&[half(0.0, 0.5)], &area));
        assert!(covers(&[half(0.0, 0.5), half(0.5, 1.0)], &area));
        assert!(!covers(&[], &area));
    }

    #[test]
    fn next_float_steps() {
        assert!(next_down(1.0) < 1.0 && next_up(1.0) > 1.0);
        assert_eq!(next_up(next_down(-61.0)), -61.0);
        assert!(next_down(0.0) < 0.0);
    }
}
