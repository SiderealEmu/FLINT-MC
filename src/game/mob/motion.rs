//! Movement physics for mobs: a port of vanilla `Entity.move` (block collision with step
//! up, bounces), `LivingEntity.travel` (walking, swimming, lava, gliding), fluid contact
//! and currents (`EntityFluidInteraction`), the effects of blocks mobs touch, stand on and
//! fall on, and the per-tick base logic (`Entity.baseTick`, `LivingEntity.baseTick`,
//! `LivingEntity.aiStep`) that drives them.

use super::blocks::{self, Special};
use super::fluid::{self, Fluid};
use super::kinds::steps;
use super::types_gen::{attr, base};
use super::view::{self, BlockView, Worth};
use super::way::{self, Deed, Effects, Kind as EffectKind, Met, Move};
use super::{Cx, DEG, Damage, FluidContact, Mob, combat, cos, sin};
use crate::data::blocks::{flag as bflag, registry};
use crate::data::items::block_extra;
use crate::data::reloaded::BlockTag;
use crate::game::DamageKind;
use crate::game::collide::{self, Who};
use crate::game::gameevent::GameEvent;
use crate::game::effect;
use crate::game::envattr::Attr;
use crate::game::physics::{Aabb, Whole};
use crate::game::player::PortalKind;
use crate::game::sim::plugin_fights::Lit;
use crate::plugin::FireCause;
use std::sync::atomic::{AtomicU64, Ordering};

/// Vanilla `Shapes.collide` epsilon.
const EPS: f64 = 1e-7;

// ----- small vector and box helpers -----

#[inline]
pub fn len2(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}
#[inline]
fn hlen2(v: [f64; 3]) -> f64 {
    v[0] * v[0] + v[2] * v[2]
}
#[inline]
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = len2(v).sqrt();
    if l < 1.0e-5 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
}
#[inline]
pub fn moved(b: &Aabb, d: [f64; 3]) -> Aabb {
    Aabb { min: add(b.min, d), max: add(b.max, d) }
}
pub fn expand_towards(b: &Aabb, d: [f64; 3]) -> Aabb {
    let mut r = *b;
    for a in 0..3 {
        if d[a] < 0.0 {
            r.min[a] += d[a];
        } else {
            r.max[a] += d[a];
        }
    }
    r
}
/// `AABB.deflate`. (What is smaller than that is turned inside out, and a box looks the same
/// from there: a bolt of lightning, which has no size, touches the block above and below.)
pub fn deflate(b: &Aabb, e: f64) -> Aabb {
    let b = b.inflate(-e, -e, -e);
    Aabb { min: std::array::from_fn(|i| b.min[i].min(b.max[i])), max: std::array::from_fn(|i| b.min[i].max(b.max[i])) }
}
/// `Mth.equal` for doubles.
#[inline]
pub fn mth_equal(a: f64, b: f64) -> bool {
    (b - a).abs() < 1.0e-5
}
#[inline]
fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

/// Vanilla `LivingEntity.computeModifiedFriction`.
#[inline]
pub fn modified_friction(friction: f32, modifier: f32) -> f32 {
    (1.0 - (1.0 - friction) * modifier).clamp(0.0, 1.0)
}

fn extra(state: u16) -> &'static crate::data::items::BlockExtra {
    block_extra(registry().block_index(state))
}

/// `Block.getFriction`: how slippery a block is to what stands on it.
pub fn block_friction(state: u16) -> f32 {
    extra(state).friction
}

/// `Block.getSpeedFactor` (soul sand and honey 0.4).
pub fn speed_factor(state: u16) -> f32 {
    extra(state).speed_factor
}

/// `Block.getBounceRestitution`: slime blocks give back all of a fall, beds and shelf
/// mushrooms three quarters.
pub fn bounce_restitution(state: u16) -> f32 {
    match blocks::special(state) {
        Special::Slime => 1.0,
        Special::Bed => 0.75,
        _ if block_name(state) == "shelf_mushroom" => 0.75,
        _ => 0.0,
    }
}

/// The block tag `suppresses_bounce`.
pub fn suppresses_bounce(state: u16) -> bool {
    static STOPS: BlockTag = BlockTag::new("suppresses_bounce");
    STOPS.has(registry().block_index(state))
}

fn block_name(state: u16) -> &'static str {
    registry().block_of(state).name
}

/// Block tags mobs check every tick, looked up once.
pub fn tag_has(tag: &'static str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

// ----- collision -----

/// How far `b` can move along `axis` by `d` before hitting the box `o` (vanilla
/// `VoxelShape.collide` for one box).
fn box_collide(axis: usize, b: &Aabb, o: &Aabb, d: f64) -> f64 {
    let (a1, a2) = ((axis + 1) % 3, (axis + 2) % 3);
    if !(b.min[a1] + EPS < o.max[a1] && b.max[a1] - EPS >= o.min[a1] && b.min[a2] + EPS < o.max[a2] && b.max[a2] - EPS >= o.min[a2]) {
        return d;
    }
    if d > 0.0 {
        if o.min[axis] > b.max[axis] - EPS {
            let n = o.min[axis] - b.max[axis];
            if n >= -EPS {
                return d.min(n);
            }
        }
    } else if d < 0.0 && o.max[axis] < b.min[axis] + EPS {
        let n = o.max[axis] - b.min[axis];
        if n <= EPS {
            return d.max(n);
        }
    }
    d
}

/// `Shapes.collide`.
fn shapes_collide(axis: usize, b: &Aabb, boxes: &[Aabb], mut d: f64) -> f64 {
    for o in boxes {
        if d.abs() < EPS {
            return 0.0;
        }
        d = box_collide(axis, b, o, d);
    }
    d
}

/// `Entity.collideWithShapes`: Y first, then the larger horizontal axis last.
pub fn collide_with(mv: [f64; 3], b: &Aabb, boxes: &[Aabb]) -> [f64; 3] {
    if boxes.is_empty() {
        return mv;
    }
    let mut r = [0.0; 3];
    let order = if mv[0].abs() < mv[2].abs() { [1, 2, 0] } else { [1, 0, 2] };
    for axis in order {
        if mv[axis] != 0.0 {
            r[axis] = shapes_collide(axis, &moved(b, r), boxes, mv[axis]);
        }
    }
    r
}

/// Collision boxes for a moving mob: blocks, plus the entities it collides with
/// (`getEntityCollisions`): solid ones (boats, shulkers) for every mover, and for a boat or
/// a minecart everything pushable too (`AbstractBoat.canVehicleCollide`). The scene keeps a
/// short list of the solid entities, so movers that are not vehicles pay nothing in a world
/// without boats.
fn colliders(m: &Mob, v: &dyn BlockView, scene: Option<&super::Scene>, area: &Aabb, out: &mut Vec<Aabb>) {
    out.clear();
    let who = Who::mob(m);
    out.extend(who.walls(v.border(), area));
    view::boxes_in_way(v, &who, &m.bb(), area, out);
    // MinecartCollisionContext: an experiment cart on rails passes through the block under
    // its rail and the one its slope climbs into (a block's boxes start inside its cell).
    if let super::kinds::Kind::Minecart(c) = &m.kind
        && c.experimental
    {
        let skips = super::vehicle::cart_track::collision_skips(m, v);
        if skips.iter().any(Option::is_some) {
            out.retain(|b| {
                let cell = Some([b.min[0].below(), b.min[1].below(), b.min[2].below()]);
                !skips.contains(&cell)
            });
        }
    }
    if m.b.stands_on_lava(m) {
        lava_surface_boxes(m, v, area, out);
    }
    if let Some(scene) = scene {
        solid_entities(m, scene, area, out);
    }
}

/// `level.noCollision(m, area)`: neither a block nor an entity it cannot go through is there
/// (one that only touches `area` counts too).
pub fn no_collision(m: &Mob, cx: &Cx, area: &Aabb) -> bool {
    let mut solid = Vec::new();
    solid_entities(m, cx.scene, area, &mut solid);
    solid.is_empty() && !view::has_collision_for(cx.view, &Who::mob(m), area)
}

/// `getEntityCollisions`: the entities in `area` that `m` cannot go through.
fn solid_entities(m: &Mob, scene: &super::Scene, area: &Aabb, out: &mut Vec<Aabb>) {
    scene.ships_in(area).iter().for_each(|s| s.boxes(area, out));
    let vehicle = m.t.is_a(base::VEHICLEENTITY);
    let happy = m.ty == super::types_gen::id::HAPPY_GHAST;
    if !vehicle && !happy && scene.solids().len() == 0 {
        return;
    }
    let test = area.inflate(1.0e-7, 1.0e-7, 1.0e-7);
    let root = scene.root(m.id, m.vehicle);
    let mut add = |e: &super::scene::Ent, bb: Aabb| {
        if e.id == m.id || !bb.intersects(&test) || e.has(super::scene::Ent::SPECTATOR) || !e.alive() {
            return;
        }
        // isPassengerOfSameVehicle
        if scene.root(e.id, e.vehicle) == root {
            return;
        }
        out.push(bb);
    };
    if vehicle {
        for e in scene.bumped(&test, m.id) {
            if e.has(super::scene::Ent::SOLID) || e.has(super::scene::Ent::PUSHABLE) {
                add(e, e.bb);
            }
        }
    } else {
        for e in scene.solids() {
            add(e, e.bb);
        }
        if happy {
            // HappyGhast.canBeCollidedWith: ridden ones are solid to each other.
            for e in scene.bumped(&test, m.id) {
                if e.ty == m.ty && e.has(super::scene::Ent::RIDDEN) && !e.has(super::scene::Ent::BABY) && !e.has(super::scene::Ent::SOLID) {
                    add(e, e.bb);
                }
            }
        }
    }
}

/// `LiquidBlock.getCollisionShape` for a mob that stands on lava (striders): the lower half
/// of a lava source is solid to it while it is above that half and no lava lies on top.
fn lava_surface_boxes(m: &Mob, v: &dyn BlockView, area: &Aabb, out: &mut Vec<Aabb>) {
    let bottom = m.pos[1];
    let (x0, x1) = (area.min[0].below(), area.max[0].above());
    let (y0, y1) = ((area.min[1].below()).saturating_sub(1), area.max[1].above());
    let (z0, z1) = (area.min[2].below(), area.max[2].above());
    if view::is_vast([x0, y0, z0], [x1, y1, z1]) {
        return;
    }
    for x in x0..x1 {
        for z in z0..z1 {
            for y in y0..y1 {
                // `CollisionContext.isAbove(SHAPE_STABLE, pos, true)`.
                if !(bottom > y as f64 + 0.5 - 1.0e-5_f32 as f64) {
                    continue;
                }
                let f = fluid::of(v.block(x, y, z));
                if !f.is_lava() || !f.is_source() || fluid::of(v.block(x, y + 1, z)).is_lava() {
                    continue;
                }
                let bb = Aabb { min: [x as f64, y as f64, z as f64], max: [x as f64 + 1.0, y as f64 + 0.5, z as f64 + 1.0] };
                if bb.intersects(area) {
                    out.push(bb);
                }
            }
        }
    }
}

/// What a mob collides with in a box: block shapes and the entities it does not pass
/// through (`getCollisions`).
pub fn colliders_at(m: &Mob, v: &dyn BlockView, scene: &super::Scene, area: &Aabb) -> Vec<Aabb> {
    let mut out = Vec::new();
    colliders(m, v, Some(scene), area, &mut out);
    out
}

/// `isEntityCollidingWithAnythingNew`: whether a mob with the box `now` touches something that
/// it did not touch with the box `before`.
pub fn enters(m: &Mob, v: &dyn BlockView, scene: &super::Scene, before: &Aabb, now: &Aabb) -> bool {
    let e = 1.0e-5_f32 as f64;
    let who = Who { feet: before.min[1], ..Who::mob(m) };
    let (before, now) = (deflate(before, e), deflate(now, e));
    let mut near = Vec::new();
    solid_entities(m, scene, &now, &mut near);
    near.iter().any(|b| !b.intersects(&before)) || enters_blocks(v, &who, &before, &now)
}

/// The same for blocks alone, given boxes that may not touch any more. Scaffolding and powder
/// snow are never in the way then.
pub fn enters_blocks<V: BlockView + ?Sized>(v: &V, who: &Who, before: &Aabb, now: &Aabb) -> bool {
    let who = Who { placing: true, ..*who };
    let mut found = false;
    view::shapes_for(v, &who, now, &mut |shape: &[Aabb]| found |= shape.iter().any(|b| b.intersects(now)) && !shape.iter().any(|b| b.intersects(before)));
    found
}

/// `Entity.collide`: the movement left after blocks stop it, stepping up ledges no higher
/// than the step height.
pub fn collide(m: &Mob, v: &dyn BlockView, mv: [f64; 3]) -> [f64; 3] {
    collide_in(m, v, None, mv)
}

/// `collide` that also stops at entities others collide with (boats, shulkers).
pub fn collide_in(m: &Mob, v: &dyn BlockView, scene: Option<&super::Scene>, mv: [f64; 3]) -> [f64; 3] {
    // Entity.maxUpStep: only living entities step up (their step_height attribute).
    let step = if m.attrs.has(attr::STEP_HEIGHT) { m.b.max_up_step(m) } else { 0.0 };
    // LivingEntity.maxUpStep: a mount climbs whole blocks for the player who steers it.
    let step = if m.steer.is_some() { step.max(1.0) } else { step };
    collide_stepping(&m.bb(), mv, step, m.on_ground, |area, out| colliders(m, v, scene, area, out))
}

/// `Entity.collide` for a box: how much of `mv` is left where `colliders` puts what is in the
/// way in an area, climbing ledges no higher than `step`.
pub fn collide_stepping(bb: &Aabb, mv: [f64; 3], step: f32, on_ground: bool, colliders: impl Fn(&Aabb, &mut Vec<Aabb>)) -> [f64; 3] {
    let mut boxes = Vec::new();
    let ms = if len2(mv) == 0.0 {
        mv
    } else {
        colliders(&expand_towards(bb, mv), &mut boxes);
        collide_with(mv, bb, &boxes)
    };
    let (xc, yc, zc) = (mv[0] != ms[0], mv[1] != ms[1], mv[2] != ms[2]);
    let grounded_after = yc && mv[1] < 0.0;
    if step > 0.0 && (grounded_after || on_ground) && (xc || zc) {
        let grounded = if grounded_after { moved(bb, [0.0, ms[1], 0.0]) } else { *bb };
        let mut up = expand_towards(&grounded, [mv[0], step as f64, mv[2]]);
        if !grounded_after {
            up = expand_towards(&up, [0.0, -1.0e-5_f32 as f64, 0.0]);
        }
        colliders(&up, &mut boxes);
        let skip = ms[1] as f32;
        let mut cands: Vec<f32> = Vec::with_capacity(4);
        for o in &boxes {
            for c in [o.min[1], o.max[1]] {
                let rel = (c - grounded.min[1]) as f32;
                if rel < 0.0 || rel == skip {
                    continue;
                }
                if rel > step {
                    break;
                }
                if !cands.contains(&rel) {
                    cands.push(rel);
                }
            }
        }
        cands.sort_by(f32::total_cmp);
        for c in cands {
            let s = collide_with([mv[0], c as f64, mv[2]], &grounded, &boxes);
            if hlen2(s) > hlen2(ms) {
                let d = bb.min[1] - grounded.min[1];
                return [s[0], s[1] - d, s[2]];
            }
        }
    }
    ms
}

/// Whether a box is clear of blocks and liquids (vanilla `Entity.isFree`).
pub fn is_free(m: &Mob, v: &dyn BlockView, b: &Aabb) -> bool {
    !view::has_collision_for(v, &Who::mob(m), b) && !contains_liquid(v, b)
}

/// `Level.containsAnyLiquid`.
pub fn contains_liquid(v: &dyn BlockView, b: &Aabb) -> bool {
    let (x0, x1) = (b.min[0].below(), b.max[0].above());
    let (y0, y1) = (b.min[1].below(), b.max[1].above());
    let (z0, z1) = (b.min[2].below(), b.max[2].above());
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                if !fluid::of(v.block(x, y, z)).is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

// ----- support and the block under a mob -----

/// `CollisionGetter.findSupportingBlock`: the block whose collision box meets `area`
/// closest to the entity `who` at `pos`.
pub fn find_support(v: &dyn BlockView, who: &Who, pos: [f64; 3], area: &Aabb) -> Option<[i32; 3]> {
    find_support_but(v, who, pos, area, [None; 2])
}

/// `find_support` for one that passes through the blocks `skips`.
fn find_support_but(v: &dyn BlockView, who: &Who, pos: [f64; 3], area: &Aabb, skips: [Option<[i32; 3]>; 2]) -> Option<[i32; 3]> {
    let (lo, hi) = view::cells_of(area);
    let mut best: Option<([i32; 3], f64)> = None;
    let mut closer = |[x, y, z]: [i32; 3]| {
        let d = (x as f64 + 0.5 - pos[0]).powi(2) + (y as f64 + 0.5 - pos[1]).powi(2) + (z as f64 + 0.5 - pos[2]).powi(2);
        if best.is_none_or(|(p, bd)| d < bd || (d == bd && (p[1], p[2], p[0]) < (y, z, x))) {
            best = Some(([x, y, z], d));
        }
    };
    view::in_parts(v, lo, hi, |lo, hi| {
        for x in lo[0]..hi[0] {
            for y in lo[1]..hi[1] {
                for z in lo[2]..hi[2] {
                    let hit = collide::boxes(v.block(x, y, z), [x, y, z], who).iter().any(|b| {
                        let bb = Aabb {
                            min: [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64],
                            max: [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64],
                        };
                        bb.intersects(area)
                    });
                    if !hit || skips.contains(&Some([x, y, z])) {
                        continue;
                    }
                    closer([x, y, z]);
                }
            }
        }
        true
    });
    v.movers(area, &mut |p, b| {
        if b.intersects(area) {
            closer(p);
        }
    });
    best.map(|(p, _)| p)
}

/// `Entity.checkSupportingBlock`.
fn check_support(m: &mut Mob, v: &dyn BlockView, mv: Option<[f64; 3]>) {
    if m.on_ground {
        let bb = m.bb();
        let test = Aabb { min: [bb.min[0], bb.min[1] - 1.0e-6, bb.min[2]], max: [bb.max[0], bb.min[1], bb.max[2]] };
        // (An experiment cart passes through the block under its rail: another one holds it.)
        let skips = match &m.kind {
            super::kinds::Kind::Minecart(c) if c.experimental => super::vehicle::cart_track::collision_skips(m, v),
            _ => [None; 2],
        };
        let mut s = find_support_but(v, &Who::mob(m), m.pos, &test, skips);
        if s.is_some() || m.on_ground_no_blocks {
            m.support = s;
        } else if let Some(mv) = mv {
            s = find_support_but(v, &Who::mob(m), m.pos, &moved(&test, [-mv[0], 0.0, -mv[2]]), skips);
            m.support = s;
        }
        m.on_ground_no_blocks = s.is_none();
    } else {
        m.on_ground_no_blocks = false;
        m.support = None;
    }
}

/// `Entity.setOnGround(true)`, without a move: it stands on what is there.
pub fn stands(m: &mut Mob, v: &dyn BlockView) {
    m.on_ground = true;
    check_support(m, v, None);
}

/// `Entity.getOnPos(offset)`.
pub fn on_pos(m: &Mob, v: &dyn BlockView, off: f32) -> [i32; 3] {
    if let Some(s) = m.support {
        if off <= 1.0e-5 {
            return s;
        }
        let sp = blocks::special(v.block(s[0], s[1], s[2]));
        if (off <= 0.5 && sp == Special::Fence) || sp == Special::Wall || sp == Special::FenceGate {
            s
        } else {
            [s[0], (m.pos[1] - off as f64).below(), s[2]]
        }
    } else {
        [m.pos[0].below(), (m.pos[1] - off as f64).below(), m.pos[2].below()]
    }
}

/// `getOnPosLegacy`: the block whose step, bounce and fall effects apply.
pub fn on_pos_legacy(m: &Mob, v: &dyn BlockView) -> [i32; 3] {
    on_pos(m, v, 0.2)
}

/// `getBlockPosBelowThatAffectsMyMovement`: the block whose friction and speed apply.
pub fn pos_below(m: &Mob, v: &dyn BlockView) -> [i32; 3] {
    on_pos(m, v, 0.500001)
}

fn state_at(v: &dyn BlockView, p: [i32; 3]) -> u16 {
    v.block(p[0], p[1], p[2])
}

/// `getBlockSpeedFactor` with the `movement_efficiency` lerp of living entities.
pub fn block_speed_factor(m: &Mob, v: &dyn BlockView) -> f32 {
    let bp = m.block_pos();
    let here_state = state_at(v, bp);
    // AbstractMinecart.getBlockSpeedFactor: nothing under the rails slows a cart on them.
    if m.t.is_a(base::ABSTRACTMINECART) && super::vehicle::minecart::rail(here_state).is_some() {
        return 1.0;
    }
    let here = extra(here_state).speed_factor;
    let name = block_name(here_state);
    let base = if name == "water" || name == "bubble_column" {
        here
    } else if here == 1.0 {
        extra(state_at(v, pos_below(m, v))).speed_factor
    } else {
        here
    };
    lerp(m.attr(attr::MOVEMENT_EFFICIENCY), base as f64, 1.0) as f32
}

/// `getBlockJumpFactor`.
fn block_jump_factor(m: &Mob, v: &dyn BlockView) -> f32 {
    let here = extra(state_at(v, m.block_pos())).jump_factor;
    if here == 1.0 { extra(state_at(v, pos_below(m, v))).jump_factor } else { here }
}

// ----- gravity, friction -----

/// `getGravity`: the `gravity` attribute of what lives; the rest have their own.
pub fn gravity(m: &Mob) -> f64 {
    use super::types_gen::id as ty;
    use super::vehicle::{boat, minecart};
    match m.ty {
        _ if m.no_gravity => 0.0,
        ty::SQUID | ty::GLOW_SQUID => 0.08,
        _ if m.t.has(super::MobType::LIVING) => m.attr(attr::GRAVITY),
        t if boat::is_boat(t) => boat::GRAVITY,
        t if minecart::is_minecart(t) => minecart::gravity(m),
        ty::FISHING_BOBBER => 0.03_f32 as f64,
        ty::SHULKER_BULLET => 0.04,
        _ => 0.0,
    }
}

/// `getEffectiveGravity`: slow falling caps gravity while falling.
pub fn effective_gravity(m: &Mob) -> f64 {
    let g = gravity(m);
    if m.vel[1] <= 0.0 && m.has_effect(effect::SLOW_FALLING) { g.min(0.01) } else { g }
}

/// `getAirDrag`.
pub fn air_drag(m: &Mob) -> f32 {
    use super::vehicle::{boat, minecart};
    if !m.t.has(super::MobType::LIVING) {
        return match m.ty {
            t if boat::is_boat(t) => 1.0,
            t if minecart::is_minecart(t) => 0.95,
            _ => 0.98,
        };
    }
    let base = if m.b.omnidirectional_air_mover(m) { 0.91 } else { 0.98 };
    modified_friction(base, m.attr(attr::AIR_DRAG_MODIFIER) as f32)
}

/// `Entity.restituteMovementAfterCollisions`: bounce off walls (the `bounciness`
/// attribute) and off slime blocks and beds.
fn restitute(m: &mut Mob, cx: &mut Cx, effect_state: u16, xc: bool, zc: bool, mv: [f64; 3]) {
    let suppress = m.crouching;
    let mut rest = if suppress { 0.0 } else { m.attr(attr::BOUNCINESS) };
    let cur = m.vel;
    let mut after = cur;
    if xc {
        after[0] = -cur[0] * rest;
    }
    if zc {
        after[2] = -cur[2] * rest;
    }
    let mut bounced = rest > 0.0 && (xc || zc);
    if m.v_collision {
        if m.v_collision_below {
            // `getBlockBounciness`: what is not living gets 80% of the block's bounce.
            let mut block_rest = bounce_restitution(effect_state);
            if !m.t.has(super::MobType::LIVING) {
                block_rest *= 0.8;
            }
            let block_rest = block_rest as f64;
            rest = if !(-cur[1] <= effective_gravity(m)) && !suppress && !tag_has("suppresses_bounce", effect_state) { rest.max(block_rest) } else { 0.0 };
        }
        let (comp, drag) = if rest > 0.0 {
            let portion = mv[1] / cur[1];
            bounced = true;
            (portion * effective_gravity(m), lerp(portion, 1.0, air_drag(m) as f64))
        } else {
            (0.0, 1.0)
        };
        after[1] = (comp - cur[1]) * drag * rest;
    }
    if bounced {
        if registry().block_of(effect_state).name == "shelf_mushroom" {
            let p = pos_below(m, cx.view);
            cx.sound("block.shelf_mushroom.bounce", "", [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5], 1.0, 1.0);
        }
        // Mojang's Bedrock server has a sound for whatever comes off slime, a bed or a shelf
        // mushroom, from the middle of it.
        if m.v_collision_below && bounce_restitution(effect_state) > 0.0 {
            let pos = [m.pos[0], m.pos[1] + m.height() / 2.0, m.pos[2]];
            cx.push(super::Action::Sound { java: "", bedrock: "bounce", pos, volume: 1.0, pitch: 1.0, source: 5, mob: Some((m.ty, m.is_baby())), block: 0 });
        }
        cx.push(super::Action::GameEvent { event: GameEvent::Bounce, pos: m.pos, by: Some(m.id), state: None });
        m.tracker.bounced = true;
    }
    m.vel = after;
}

/// `Entity.isStateClimbable`.
pub fn climbable_state(state: u16) -> bool {
    blocks::climbable(state) || block_name(state) == "powder_snow"
}

/// `Entity.applyMovementEmissionAndPlaySound`: step sounds while walking, wing flaps in the
/// air.
fn movement_emission(m: &mut Mob, cx: &mut Cx, mv: [f64; 3], effect_pos: [i32; 3], effect_state: u16) {
    let moved = (len2(mv).sqrt() * 0.6) as f32;
    let h_moved = (hlen2(mv).sqrt() * 0.6) as f32;
    let sp = on_pos(m, cx.view, 1.0e-5);
    let ss = state_at(cx.view, sp);
    let air = registry().info(ss).has(bflag::AIR);
    m.move_dist += if climbable_state(ss) { moved } else { h_moved };
    m.fly_dist += moved;
    if m.move_dist > m.next_step && !air {
        let only_effect = sp == effect_pos;
        let events = steps::emits_events(m.ty);
        let mut effects = step_effects(m, cx, effect_pos, effect_state, true, only_effect, mv);
        if !only_effect {
            effects |= step_effects(m, cx, sp, ss, false, events, mv);
        }
        if effects {
            m.next_step = steps::next_step(m);
        } else if m.in_water() {
            m.next_step = steps::next_step(m);
            if steps::emits_sounds(m.ty) && !m.silent {
                steps::swim_sound(m, cx);
            }
            if events {
                cx.push(super::Action::GameEvent { event: GameEvent::Swim, pos: m.pos, by: Some(m.id), state: None });
            }
        }
    } else if air && m.b.is_flapping(m) {
        let b = m.b;
        b.on_flap(m, cx);
        if steps::emits_events(m.ty) {
            cx.push(super::Action::GameEvent { event: GameEvent::Flap, pos: m.pos, by: Some(m.id), state: None });
        }
    }
}

/// `vibrationAndSoundEffectsFromBlock`: a step on a block that makes one.
fn step_effects(m: &mut Mob, cx: &mut Cx, pos: [i32; 3], state: u16, sound: bool, vibrate: bool, mv: [f64; 3]) -> bool {
    if registry().info(state).has(bflag::AIR) {
        return false;
    }
    if (m.on_ground || climbable_state(state) || (m.crouching && mv[1] == 0.0)) && !m.swimming {
        // `walkingStepSound`.
        if sound && !m.silent && steps::emits_sounds(m.ty) {
            let b = m.b;
            b.step_sound(m, cx, pos, state);
            steps::amethyst_chime(m, cx, state);
        }
        if vibrate {
            cx.push(super::Action::GameEvent { event: GameEvent::Step, pos: m.pos, by: Some(m.id), state: Some(state) });
        }
        return true;
    }
    false
}

/// Vanilla `Entity.move(MoverType.SELF, delta)`.
pub fn do_move(m: &mut Mob, cx: &mut Cx, d: [f64; 3]) {
    move_by(m, cx, d, By::Itself);
}

/// `move(MoverType.PLAYER, delta)`: a move that the steering player's client made.
pub fn client_move(m: &mut Mob, cx: &mut Cx, d: [f64; 3]) {
    move_by(m, cx, d, By::Client);
}

/// Who moves an entity.
#[derive(Clone, Copy, PartialEq)]
enum By {
    Itself,
    Piston,
    Client,
}

/// `PistonMovingBlockEntity.moveEntityByPiston`: the move (none if it has gone as far as pistons
/// may take it this tick), `after` for a type with a `move` of its own, and what the blocks on
/// the way do.
pub fn piston_move(m: &mut Mob, cx: &mut Cx, d: Option<[f64; 3]>, after: impl FnOnce(&mut Mob)) {
    let from = m.pos;
    if let Some(d) = d {
        piston_step(m, cx, d);
        super::kinds::shulker::settle(m);
    }
    super::vehicle::minecart::piston_moved(m, cx, m.pos[1] - from[1]);
    after(m);
    moved_by_piston(m, cx, from);
}

/// `Entity.move` by a piston.
pub fn piston_step(m: &mut Mob, cx: &mut Cx, d: [f64; 3]) {
    move_by(m, cx, d, By::Piston);
}

/// What the blocks do between where a piston found it and where it is now.
pub fn moved_by_piston(m: &mut Mob, cx: &mut Cx, from: [f64; 3]) {
    let to = m.pos;
    m.tracker.steps.shoved(std::array::from_fn(|k| to[k] - from[k]));
    block_effects_with(m, cx, Some(&[Move::straight(from, to)]), true);
    m.moves.pop();
}

fn move_by(m: &mut Mob, cx: &mut Cx, mut d: [f64; 3], by: By) {
    if m.no_physics {
        m.pos = add(m.pos, d);
        m.h_collision = false;
        m.v_collision = false;
        m.v_collision_below = false;
        m.minor_h_collision = false;
        return;
    }
    if len2(m.stuck) > 1.0e-7 {
        if by != By::Piston {
            d = [d[0] * m.stuck[0], d[1] * m.stuck[1], d[2] * m.stuck[2]];
        }
        m.stuck = [0.0; 3];
        m.vel = [0.0; 3];
    }
    let mv = collide_in(m, cx.view, Some(cx.scene), d);
    let l = len2(mv);
    if l > 1.0e-7 || len2(d) - l < 1.0e-7 {
        let from = m.pos;
        m.pos = add(m.pos, mv);
        way::record(&mut m.moves, Move { from, to: m.pos, asked: Some(d) });
    }
    let xc = !mth_equal(d[0], mv[0]);
    let zc = !mth_equal(d[2], mv[2]);
    m.h_collision = xc || zc;
    // What the server moves itself is checked for ground on every move, what a client moves
    // only when it goes up or down (`isLocalInstanceAuthoritative`).
    if by != By::Client || d[1] != 0.0 {
        m.v_collision = d[1] != mv[1];
        m.v_collision_below = m.v_collision && d[1] < 0.0;
        m.on_ground = m.v_collision_below;
        check_support(m, cx.view, Some(mv));
    }
    m.minor_h_collision = false;
    let ep = on_pos_legacy(m, cx.view);
    let es = state_at(cx.view, ep);
    if by != By::Client && ((d[1].abs() > 0.0 && m.v_collision) || m.h_collision) {
        restitute(m, cx, es, xc, zc, mv);
    }
    if m.vehicle.is_none() && steps::emits_anything(m.ty) {
        movement_emission(m, cx, mv, ep, es);
    }
    let f = block_speed_factor(m, cx.view) as f64;
    m.vel[0] *= f;
    m.vel[2] *= f;
}

/// `Entity.getInputVector` added to the velocity (`moveRelative`).
pub fn move_relative(m: &mut Mob, speed: f32, input: [f64; 3]) {
    let l = len2(input);
    if l < 1.0e-7 {
        return;
    }
    let mv = scale(if l > 1.0 { normalize(input) } else { input }, speed as f64);
    let (s, c) = (sin(m.yaw * DEG) as f64, cos(m.yaw * DEG) as f64);
    m.vel[0] += mv[0] * c - mv[2] * s;
    m.vel[1] += mv[1];
    m.vel[2] += mv[2] * c + mv[0] * s;
}

// ----- climbing -----

/// `LivingEntity.onClimbable` (no `lastClimbablePos` bookkeeping: it only feeds death
/// messages).
pub fn on_climbable(m: &Mob, v: &dyn BlockView) -> bool {
    m.b.climbing(m).unwrap_or_else(|| climbs_at(v, m.block_pos(), false))
}

/// Whether one can climb with the feet in this block (not while gliding through blocks
/// that let gliders pass).
pub fn climbs_at(v: &dyn BlockView, p: [i32; 3], gliding: bool) -> bool {
    static GLIDE_THROUGH: BlockTag = BlockTag::new("can_glide_through");
    let s = state_at(v, p);
    let reg = registry();
    if gliding && GLIDE_THROUGH.has(reg.block_index(s)) {
        return false;
    }
    if blocks::climbable(s) {
        return true;
    }
    // An open trapdoor above a ladder with the same facing.
    if reg.acts_as(s).ends_with("_trapdoor") && reg.prop(s, "open") == Some("true") {
        let below = state_at(v, [p[0], p[1] - 1, p[2]]);
        return blocks::special(below) == Special::Ladder && reg.prop(below, "facing") == reg.prop(s, "facing");
    }
    false
}

fn handle_on_climbable(m: &mut Mob, v: &dyn BlockView, d: [f64; 3]) -> [f64; 3] {
    if on_climbable(m, v) {
        m.fall_distance = 0.0;
        let max = 0.15_f32 as f64;
        [d[0].clamp(-max, max), d[1].max(-max), d[2].clamp(-max, max)]
    } else {
        d
    }
}

// ----- travel -----

/// `LivingEntity.travel`.
pub fn travel(m: &mut Mob, cx: &mut Cx, input: [f64; 3]) {
    if !m.b.travel(m, cx, input) {
        travel_usual(m, cx, input);
    }
}

/// The same without the type's own way (what an override's `super.travel` does).
pub fn travel_usual(m: &mut Mob, cx: &mut Cx, input: [f64; 3]) {
    let here = fluid::of(state_at(cx.view, m.block_pos()));
    if m.in_liquid() && m.b.affected_by_fluids(m) && !m.b.stands_on_fluid(m, here) {
        travel_in_fluid(m, cx, input);
        let b = m.b;
        b.travelled_in_fluid(m);
    } else if m.data.flag(super::types_gen::meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING) {
        travel_fall_flying(m, cx, input);
    } else {
        travel_in_air(m, cx, input);
    }
}

/// `travelFlying` (flying mobs: bats, bees, parrots, allays...).
pub fn travel_flying(m: &mut Mob, cx: &mut Cx, input: [f64; 3], fluid_speed: f32, air_speed: f32) {
    let drag = fluid_drag(m);
    move_relative(m, if drag.is_some() { fluid_speed } else { air_speed }, input);
    let v = m.vel;
    do_move(m, cx, v);
    m.vel = scale(m.vel, drag.unwrap_or(0.91_f32 as f64));
}

/// `EntityFluidInteraction.getDrag`: the lowest drag of the fluids the mob is in.
pub fn fluid_drag(m: &Mob) -> Option<f64> {
    let mut d: Option<f64> = None;
    if m.water.height > 0.0 {
        d = Some(0.8_f32 as f64);
    }
    if m.lava.height > 0.0 {
        let l = 0.5_f32 as f64;
        d = Some(d.map_or(l, |x| x.min(l)));
    }
    d
}

fn travel_in_air(m: &mut Mob, cx: &mut Cx, input: [f64; 3]) {
    let below = pos_below(m, cx.view);
    let bf = if m.on_ground { modified_friction(extra(state_at(cx.view, below)).friction, m.attr(attr::FRICTION_MODIFIER) as f32) } else { 1.0 };
    let speed = if m.on_ground { if bf > 0.6 { m.speed * (0.21600002 / (bf * bf * bf)) } else { m.speed } } else { m.b.flying_speed(m) };
    move_relative(m, speed, input);
    m.vel = handle_on_climbable(m, cx.view, m.vel);
    let v = m.vel;
    do_move(m, cx, v);
    let mut mv = m.vel;
    if (m.h_collision || m.jumping) && (on_climbable(m, cx.view) || (m.was_in_powder_snow && can_walk_on_powder_snow(m))) {
        mv[1] = 0.2;
    }
    let mut my = mv[1];
    if let Some(lev) = m.effect(effect::LEVITATION) {
        my += (0.05 * (lev.amplifier as f64 + 1.0) - mv[1]) * 0.2;
    } else if cx.view.loaded(below[0], below[2]) {
        my -= effective_gravity(m);
    } else if m.pos[1] > cx.dim.min_y as f64 {
        my = -0.1;
    } else {
        my = 0.0;
    }
    if m.b.discard_friction(m) {
        m.vel = [mv[0], my, mv[2]];
    } else {
        let adm = m.attr(attr::AIR_DRAG_MODIFIER) as f32;
        let drag = modified_friction(0.91, adm);
        let f = (bf * drag) as f64;
        let vf = if m.b.omnidirectional_air_mover(m) { drag } else { modified_friction(0.98, adm) } as f64;
        m.vel = [mv[0] * f, my * vf, mv[2] * f];
    }
}

fn travel_in_fluid(m: &mut Mob, cx: &mut Cx, input: [f64; 3]) {
    let falling = m.vel[1] <= 0.0;
    let old_y = m.pos[1];
    let g = effective_gravity(m);
    if m.in_water() {
        let mut slow = if m.sprinting { 0.9 } else { m.b.water_slow_down(m) };
        let mut speed = 0.02_f32;
        let mut ww = m.attr(attr::WATER_MOVEMENT_EFFICIENCY) as f32;
        if !m.on_ground {
            ww *= 0.5;
        }
        if ww > 0.0 {
            slow += (0.54600006 - slow) * ww;
            speed += (m.speed - speed) * ww;
        }
        if m.has_effect(effect::DOLPHINS_GRACE) {
            slow = 0.96;
        }
        move_relative(m, speed, input);
        let v = m.vel;
        do_move(m, cx, v);
        let mut mv = m.vel;
        if m.h_collision && on_climbable(m, cx.view) {
            mv[1] = 0.2;
        }
        mv = [mv[0] * slow as f64, mv[1] * 0.8_f32 as f64, mv[2] * slow as f64];
        m.vel = fluid_falling_adjusted(m, g, falling, mv);
        jump_out_of_fluid(m, cx, old_y);
    } else {
        move_relative(m, 0.02, input);
        let v = m.vel;
        do_move(m, cx, v);
        let lava_drag = 0.5_f32 as f64;
        if m.lava.height > m.fluid_jump_threshold() {
            m.vel = scale(m.vel, lava_drag);
        } else {
            m.vel = [m.vel[0] * lava_drag, m.vel[1] * 0.8_f32 as f64, m.vel[2] * lava_drag];
            m.vel = fluid_falling_adjusted(m, g, falling, m.vel);
        }
        if g != 0.0 {
            m.vel[1] -= g / 4.0;
        }
        jump_out_of_fluid(m, cx, old_y);
    }
    // floatInLiquidWhileRidden
    if !m.passengers.is_empty() && m.tagged("can_float_while_ridden") && m.floats() {
        m.vel[1] += 0.04_f32 as f64;
    }
}

/// `getFluidFallingAdjustedMovement`.
pub fn fluid_falling_adjusted(m: &Mob, g: f64, falling: bool, mv: [f64; 3]) -> [f64; 3] {
    if m.sprinting { mv } else { fluid_falling(g, falling, mv) }
}

/// `getFluidFallingAdjustedMovement` for one who does not sprint.
pub fn fluid_falling(g: f64, falling: bool, mv: [f64; 3]) -> [f64; 3] {
    if g == 0.0 {
        return mv;
    }
    let yd = if falling && (mv[1] - 0.005).abs() >= 0.003 && (mv[1] - g / 16.0).abs() < 0.003 { -0.003 } else { mv[1] - g / 16.0 };
    [mv[0], yd, mv[2]]
}

fn jump_out_of_fluid(m: &mut Mob, cx: &mut Cx, old_y: f64) {
    if m.jumping || m.swimming {
        let v = m.vel;
        if m.h_collision && is_free(m, cx.view, &moved(&m.bb(), [v[0], v[1] + 0.6_f32 as f64 - m.pos[1] + old_y, v[2]])) {
            m.vel[1] = 0.3_f32 as f64;
        }
    }
}

fn travel_fall_flying(m: &mut Mob, cx: &mut Cx, input: [f64; 3]) {
    if on_climbable(m, cx.view) {
        travel_in_air(m, cx, input);
        m.set_shared_flag(super::data::flag::FALL_FLYING, false);
        return;
    }
    let last = m.vel;
    let last_speed = hlen2(last).sqrt();
    m.vel = glide(last, m.pitch, m.yaw, effective_gravity(m));
    let v = m.vel;
    do_move(m, cx, v);
    if m.h_collision {
        let dmg = ((last_speed - hlen2(m.vel).sqrt()) * 10.0 - 3.0) as f32;
        if dmg > 0.0 {
            combat::hurt(m, cx, Damage::of(DamageKind::FlyIntoWall), dmg);
        }
    }
}

/// `LivingEntity.updateFallFlyingMovement`: a tick of gliding at speed `v`, looking this way.
pub fn glide(v: [f64; 3], pitch: f32, yaw: f32, g: f64) -> [f64; 3] {
    let look = view_vector(pitch, yaw);
    let lean = pitch * DEG;
    let look_h = (look[0] * look[0] + look[2] * look[2]).sqrt();
    let move_h = hlen2(v).sqrt();
    let lift = (lean as f64).cos().powi(2);
    let mut mv = add(v, [0.0, g * (-1.0 + lift * 0.75), 0.0]);
    if mv[1] < 0.0 && look_h > 0.0 {
        let c = mv[1] * -0.1 * lift;
        mv = add(mv, [look[0] * c / look_h, c, look[2] * c / look_h]);
    }
    if lean < 0.0 && look_h > 0.0 {
        let c = move_h * -(sin(lean) as f64) * 0.04;
        mv = add(mv, [-look[0] * c / look_h, c * 3.2, -look[2] * c / look_h]);
    }
    if look_h > 0.0 {
        mv = add(mv, [(look[0] / look_h * move_h - mv[0]) * 0.1, 0.0, (look[2] / look_h * move_h - mv[2]) * 0.1]);
    }
    [mv[0] * 0.99_f32 as f64, mv[1] * 0.98_f32 as f64, mv[2] * 0.99_f32 as f64]
}

/// `Entity.calculateViewVector(xRot, yRot)`.
pub fn view_vector(pitch: f32, yaw: f32) -> [f64; 3] {
    let xr = pitch * DEG;
    let yr = -yaw * DEG;
    let (yc, ys) = (cos(yr), sin(yr));
    let (xc, xs) = (cos(xr), sin(xr));
    [(ys * xc) as f64, -xs as f64, (yc * xc) as f64]
}

/// `PowderSnowBlock.canEntityWalkOnPowderSnow`: leather boots or the tag.
pub fn can_walk_on_powder_snow(m: &Mob) -> bool {
    m.tagged("powder_snow_walkable_mobs") || m.equipment[super::slot::FEET].info().name == "leather_boots"
}

// ----- jumping -----

/// `LivingEntity.jumpFromGround`.
pub fn jump_from_ground(m: &mut Mob, cx: &mut Cx) {
    let b = m.b;
    if b.jump_from_ground(m, cx) {
        return;
    }
    let power = jump_power(m, cx);
    jump_with(m, power);
}

/// The rest of `LivingEntity.jumpFromGround` once `getJumpPower` is known.
pub fn jump_with(m: &mut Mob, power: f32) {
    if power <= 1.0e-5 {
        return;
    }
    m.vel[1] = (power as f64).max(m.vel[1]);
    if m.sprinting {
        let a = m.yaw * DEG;
        m.vel[0] += -(sin(a) as f64) * 0.2;
        m.vel[2] += cos(a) as f64 * 0.2;
    }
    m.mark_moved();
}

/// `getJumpPower`: jump strength on the block underfoot, plus jump boost.
pub fn jump_power(m: &Mob, cx: &Cx) -> f32 {
    jump_power_of(m, cx, 1.0)
}

/// `getJumpPower(multiplier)`.
pub fn jump_power_of(m: &Mob, cx: &Cx, multiplier: f32) -> f32 {
    let jb = m.effect(effect::JUMP_BOOST).map_or(0.0, |e| 0.1 * (e.amplifier as f32 + 1.0));
    m.attr(attr::JUMP_STRENGTH) as f32 * multiplier * block_jump_factor(m, cx.view) + jb
}

// ----- fluids -----

/// `FluidState.getHeight`: a full block when the same fluid is above.
pub fn fluid_height<V: BlockView + ?Sized>(v: &V, f: Fluid, x: i32, y: i32, z: i32) -> f32 {
    if f.is_empty() {
        return 0.0;
    }
    if fluid::of(v.block(x, y + 1, z)).kind == f.kind { 1.0 } else { f.own_height() }
}

/// `FluidState.getHeightForCamera`: up to where eyes are in the fluid. Under a sturdy block a
/// source fills its whole block; `top` is its surface.
pub fn camera_top(v: &dyn BlockView, source: bool, y: i32, top: f64, [x, z]: [i32; 2]) -> f64 {
    use crate::data::behavior::{Support, sturdy};
    if source && sturdy(v.block(x, y + 1, z), 0, Support::Full) { y as f64 + 1.0 } else { top }
}

static STOPS_FLOW: BlockTag = BlockTag::new("blocks_fluid_flow");

/// `FlowingFluid.getFlow`: which way a fluid block pushes (unit vector, or zero).
pub fn flow(v: &dyn BlockView, f: Fluid, x: i32, y: i32, z: i32) -> [f64; 3] {
    // Direction.Plane.HORIZONTAL: north, east, south, west.
    const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
    // Each way as a block side.
    const SIDES: [u8; 4] = [2, 5, 3, 4];
    let same = |n: Fluid| n.is_empty() || n.kind == f.kind;
    let own = f.own_height();
    let (mut fx, mut fz) = (0.0f64, 0.0f64);
    for (dx, dz) in DIRS {
        let ns = v.block(x + dx, y, z + dz);
        let n = fluid::of(ns);
        if !same(n) {
            continue;
        }
        let mut nh = n.own_height();
        let mut dist = 0.0f32;
        if nh == 0.0 {
            if !STOPS_FLOW.has(registry().block_index(ns)) {
                let b = fluid::of(v.block(x + dx, y - 1, z + dz));
                if same(b) {
                    nh = b.own_height();
                    if nh > 0.0 {
                        dist = own - (nh - 0.8888889);
                    }
                }
            }
        } else if nh > 0.0 {
            dist = own - nh;
        }
        if dist != 0.0 {
            fx += dx as f64 * dist as f64;
            fz += dz as f64 * dist as f64;
        }
    }
    let mut fl = [fx, 0.0, fz];
    if f.falling {
        for ((dx, dz), side) in DIRS.into_iter().zip(SIDES) {
            let solid = |yy: i32| {
                let s = v.block(x + dx, yy, z + dz);
                let sf = fluid::of(s);
                if sf.kind == f.kind {
                    false
                } else if matches!(registry().block_of(s).name, "ice" | "frosted_ice" | "brittle_ice") {
                    false
                } else {
                    // `isSolidFace`: the neighbour's far side.
                    crate::data::behavior::sturdy(s, side, crate::data::behavior::Support::Full)
                }
            };
            if solid(y) || solid(y + 1) {
                fl = add(normalize(fl), [0.0, -6.0, 0.0]);
                break;
            }
        }
    }
    normalize(fl)
}

fn update_fluids(m: &mut Mob, cx: &mut Cx, first_tick: bool) {
    let (v, fast_lava, pushed) = (cx.view, cx.fast_lava, m.b.pushed_by_fluid(m));
    fluid_contact(m, v, fast_lava, pushed, &mut |m| {
        if !first_tick {
            water_splash(m, cx);
        }
    });
}

/// `Entity.updateFluidInteraction`: `EntityFluidInteraction.update`, `splash` for who comes
/// into water, then `applyCurrentsTo` for who is `pushed`.
pub fn fluid_contact(m: &mut Mob, v: &dyn BlockView, fast_lava: bool, pushed: bool, splash: &mut dyn FnMut(&mut Mob)) {
    let reset = |c: &mut FluidContact| {
        c.was_in = c.height > 0.0 || c.eyes;
        c.height = 0.0;
        c.eyes = false;
        c.touched = false;
        c.near = false;
        c.pos = None;
    };
    reset(&mut m.water);
    reset(&mut m.lava);
    // `getFluidInteractionBox`
    let mut bb = m.bb();
    let entity_y = bb.min[1];
    bb = deflate(&bb, 0.001);
    if let Some(top) = m.dry_below.filter(|_| m.vehicle.is_some()) {
        if top >= bb.max[1] {
            return;
        }
        bb.min[1] = bb.min[1].max(top);
    }
    let (x0, y0, z0) = (bb.min[0].below(), bb.min[1].below(), bb.min[2].below());
    let (x1, y1, z1) = (bb.max[0].above() - 1, bb.max[1].above() - 1, bb.max[2].above() - 1);
    if !v.loaded(x0 - 1, z0 - 1) || !v.loaded(x1 + 1, z1 + 1) {
        return;
    }
    let (ex, ez) = (m.pos[0].below(), m.pos[2].below());
    let eye_y = m.pos[1] + m.eye_height();
    // (height, flow sum, count) per fluid for currents.
    let mut cur = [(0.0f64, [0.0f64; 3], 0u32); 2];
    let worth = Worth::of(v, [x0, y0, z0], [x1, y1, z1], &|b| !fluid::of(b).is_empty());
    for x in x0..=x1 {
        for y in y0..=y1 {
            let mut next = z0;
            while next <= z1 {
                let z = next;
                let idle = worth.as_ref().map_or(0, |w| w.idle([x, y, z], 2, true));
                next += idle.max(1);
                if idle > 0 {
                    continue;
                }
                let f = fluid::of(v.block(x, y, z));
                if f.is_empty() {
                    continue;
                }
                let bottom = y as f64;
                let top = bottom + fluid_height(v, f, x, y, z) as f64;
                if top < bb.min[1] {
                    continue;
                }
                let (c, ci) = if f.is_water() { (&mut m.water, 0) } else { (&mut m.lava, 1) };
                c.pos = Some([x, y, z]);
                if x == ex && z == ez && eye_y >= bottom && eye_y <= camera_top(v, f.is_source(), y, top, [x, z]) {
                    c.eyes = true;
                }
                c.height = c.height.max(top - entity_y);
                if pushed {
                    let mut fl = flow(v, f, x, y, z);
                    let acc = &mut cur[ci];
                    acc.0 = acc.0.max(c.height);
                    if acc.0 < 0.4 {
                        fl = scale(fl, acc.0);
                    }
                    acc.1 = add(acc.1, fl);
                    acc.2 += 1;
                }
            }
        }
    }
    m.water.near = super::felt::by_the_edge(m, &bb, v);
    if !m.water.was_in && m.water.height > 0.0 {
        splash(m);
    }
    if pushed {
        let mut impulse = [0.0; 3];
        for (i, acc) in cur.iter().enumerate() {
            if acc.2 != 0 && len2(acc.1) >= 1.0e-5_f32 as f64 {
                let s = if i == 0 {
                    0.014
                } else if fast_lava {
                    0.007
                } else {
                    0.0023333333333333335
                };
                impulse = add(impulse, scale(normalize(acc.1), s));
            }
        }
        m.vel = with_current(m.vel, impulse);
    }
}

/// The end of `applyCurrentsTo`: something at speed `vel` that the currents push by `impulse`,
/// which is never too little to move it.
pub fn with_current(vel: [f64; 3], mut impulse: [f64; 3]) -> [f64; 3] {
    let len = len2(impulse).sqrt();
    if len == 0.0 {
        return vel;
    }
    let (nx, nz) = (vel[0] + impulse[0], vel[2] + impulse[2]);
    if nx * nx + nz * nz < 9.0e-6 && len > 1.0e-5_f32 as f64 && len < 0.0045000000000000005 {
        impulse = scale(normalize(impulse), 0.0045000000000000005);
    }
    add(vel, impulse)
}

fn water_splash(m: &mut Mob, cx: &mut Cx) {
    let v = m.vel;
    let speed = (((v[0] * v[0] * 0.2_f32 as f64 + v[1] * v[1] + v[2] * v[2] * 0.2_f32 as f64).sqrt() as f32) * 0.2).min(1.0);
    let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.4;
    let (java, bedrock) = if speed < 0.25 { m.b.splash_sound(m) } else { m.b.splash_sound_fast(m) };
    combat::mob_sound(m, cx, java, bedrock, speed, pitch);
    cx.push(super::Action::GameEvent { event: GameEvent::Splash, pos: m.pos, by: Some(m.id), state: None });
}

/// `updateSwimming`.
fn update_swimming(m: &mut Mob, cx: &Cx) {
    let b = m.b;
    if b.update_swimming(m, cx) {
        return;
    }
    let tag = &fluid::SWIMMABLE;
    let swim = m.sprinting
        && if m.swimming {
            m.in_fluid(tag)
        } else {
            ((m.water.eyes && tag.has(crate::data::behavior::WATER)) || (m.lava.eyes && tag.has(crate::data::behavior::LAVA)))
                && fluid::of(state_at(cx.view, m.block_pos())).is_in(tag)
        };
    if swim != m.swimming {
        m.swimming = swim;
        m.set_shared_flag(super::data::flag::SWIMMING, swim);
    }
}

/// `Entity.isInRain`: rain falls where the mob stands (or at its head).
pub fn in_rain(m: &Mob, cx: &Cx) -> bool {
    if !cx.raining {
        return false;
    }
    let p = m.block_pos();
    let rains = |y: i32| cx.view.height(view::HM_MOTION_BLOCKING, p[0], p[2]) <= y && cx.precipitation(p[0], y, p[2]) == super::Precipitation::Rain;
    rains(p[1]) || rains((m.pos[1] + m.height()).below())
}

pub fn in_water_or_rain(m: &Mob, cx: &Cx) -> bool {
    m.in_water() || in_rain(m, cx)
}

// ----- block effects -----

/// `applyAndClear`: what the blocks on the way do to who is still alive.
/// Whether being inside a block does anything to a mob, or the mob to the block.
#[cfg(test)]
pub fn feels(m: &mut Mob, cx: &mut Cx, state: u16) -> bool {
    let met = Met { pos: m.block_pos(), state, special: blocks::special(state), block: true, fluid: None, precise: true, breaks_fall: false, step: 0 };
    let look = |m: &Mob, cx: &Cx| (m.vel, m.stuck, m.fall_distance.to_bits(), m.health.to_bits(), m.portal.inside.is_some(), [m.fire_ticks, m.frozen_ticks], m.has_effect(effect::POISON), cx.out.len());
    let before = look(m, cx);
    entity_inside(m, cx, &met);
    let mut effects = Effects::default();
    effects.meet_block(&met);
    look(m, cx) != before || !effects.take().is_empty()
}

fn apply_effects(m: &mut Mob, cx: &mut Cx, effects: Effects) {
    for deed in effects.take() {
        if !m.alive() {
            return;
        }
        match deed {
            Deed::Is(EffectKind::Freeze) => {
                m.in_powder_snow = true;
                freeze_for(m, 1);
            }
            Deed::Is(EffectKind::ClearFreeze) => set_frozen(m, 0),
            // `BaseFireBlock.fireIgnite`.
            Deed::Is(EffectKind::FireIgnite) if !m.fire_immune() => {
                if m.fire_ticks < 0 {
                    m.fire_ticks += 1;
                }
                if m.fire_ticks >= 0 {
                    ignite_for_ticks(m, 160, Some(FireCause::Fire.into()));
                }
            }
            Deed::Is(EffectKind::LavaIgnite) if !m.fire_immune() => ignite_for_ticks(m, 300, Some(FireCause::Lava.into())),
            Deed::Is(EffectKind::Extinguish) => m.fire_ticks = m.fire_ticks.min(0),
            Deed::Is(_) => {}
            Deed::Burn(amount) => {
                combat::hurt(m, cx, Damage::of(DamageKind::InFire), amount);
            }
            Deed::LavaHurt => {
                if !m.fire_immune() && combat::hurt(m, cx, Damage::of(DamageKind::Lava), 4.0) && !m.silent {
                    let p = 2.0 + m.rng.float() * 0.4;
                    combat::mob_sound(m, cx, "entity.generic.burn", "", 0.4, p);
                }
            }
            Deed::MeltPowderSnow(p) => {
                if m.on_fire() && cx.mob_griefing {
                    cx.push(super::Action::DestroyBlock { pos: p, drop: false, by: m.id });
                }
            }
            Deed::LowerCauldron(p) => {
                if m.on_fire() {
                    cx.push(super::Action::LowerCauldron { pos: p });
                }
            }
        }
    }
}

/// How often a mob anywhere, or one that is only thought of ahead, caught fire so that plugins may be
/// asked (it only ever grows).
static LIT: AtomicU64 = AtomicU64::new(0);

pub fn lit_so_far() -> u64 {
    LIT.load(Ordering::Relaxed)
}

/// `Entity.igniteForTicks`; for the living the burning time says how long. `lit`: what does it,
/// where plugins may be asked.
pub fn ignite_for_ticks(m: &mut Mob, ticks: i32, lit: Option<Lit>) {
    let ticks = if m.t.has(super::MobType::LIVING) { (ticks as f64 * m.attr(super::types_gen::attr::BURNING_TIME)).above() } else { ticks };
    if m.fire_ticks < ticks {
        if m.fire_ticks <= 0 && m.t.has(super::MobType::LIVING) && !m.fire_immune() {
            if lit.is_some() || m.lit.is_some() {
                m.lit = lit;
                LIT.fetch_add(1, Ordering::Relaxed);
            }
        }
        m.fire_ticks = ticks;
    }
    set_frozen(m, 0);
}

/// `Entity.canFreeze` (living: no freeze-immune armour).
pub fn can_freeze(m: &Mob) -> bool {
    if m.tagged("immune_to_freezing") || m.on_fire() || !m.b.freezes(m) {
        return false;
    }
    let tags = crate::data::items::tags();
    let Some(t) = tags.item("freeze_immune_wearables") else {
        return true;
    };
    ![super::slot::FEET, super::slot::LEGS, super::slot::CHEST, super::slot::HEAD].iter().any(|&s| !m.equipment[s].is_empty() && t.contains(m.equipment[s].acts_as()))
}

pub const TICKS_TO_FREEZE: i32 = 140;

pub fn set_frozen(m: &mut Mob, t: i32) {
    m.frozen_ticks = t;
    m.data.set_int(super::types_gen::meta::ENTITY_TICKS_FROZEN, t);
}

pub fn freeze_for(m: &mut Mob, t: i32) {
    if can_freeze(m) {
        set_frozen(m, TICKS_TO_FREEZE.min(m.frozen_ticks + t));
    }
}

/// `Entity.makeStuckInBlock`.
pub fn stuck_in(m: &mut Mob, mult: [f64; 3]) {
    if !m.b.gets_stuck(m) {
        return;
    }
    m.fall_distance = 0.0;
    m.stuck = mult;
}

/// The box of an inside-effect shape for blocks that do not use the full block.
pub fn inside_shape(state: u16, sp: Special) -> Option<[f64; 6]> {
    match sp {
        // Lava cauldron interior; water cauldrons up to their content.
        Special::LavaCauldron => Some([2.0 / 16.0, 4.0 / 16.0, 2.0 / 16.0, 14.0 / 16.0, 15.0 / 16.0, 14.0 / 16.0]),
        Special::WaterCauldron => {
            let level = registry().prop(state, "level").and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0);
            Some([2.0 / 16.0, 4.0 / 16.0, 2.0 / 16.0, 14.0 / 16.0, (6.0 + level * 3.0) / 16.0, 14.0 / 16.0])
        }
        Special::EndPortal => Some([0.0, 6.0 / 16.0, 0.0, 1.0, 12.0 / 16.0, 1.0]),
        // `TripWireBlock.getShape`: low when attached.
        Special::Tripwire if registry().prop(state, "attached") == Some("true") => Some([0.0, 1.0 / 16.0, 0.0, 1.0, 2.5 / 16.0, 1.0]),
        Special::Tripwire => Some([0.0, 0.0, 0.0, 1.0, 0.5, 1.0]),
        _ => None,
    }
}

/// `getEntityInsideCollisionShape`: what fell more than 2.5 blocks lands on powder snow, a
/// little lower than its top, and is not in it yet.
pub fn inside_shape_for(state: u16, sp: Special, fallen: f64) -> Option<[f64; 6]> {
    if sp == Special::PowderSnow && fallen > 2.5 { Some([0.0, 0.0, 0.0, 1.0, 0.9_f32 as f64, 1.0]) } else { inside_shape(state, sp) }
}

/// `Entity.checkInsideBlocks` and `applyEffectsFromBlocks`.
pub fn block_effects(m: &mut Mob, cx: &mut Cx) {
    block_effects_with(m, cx, None, true);
}

/// `applyEffectsFromBlocks(movements, accumulateFallDistance)`: the block effects along
/// `moves` (None: the moves recorded this tick), counting the way down as a fall or not.
pub fn block_effects_with(m: &mut Mob, cx: &mut Cx, given: Option<&[Move]>, accumulate_fall: bool) {
    // `isAffectedByBlocks`: a vex, which flies through blocks, still feels them.
    if m.removed || (m.no_physics && m.ty != super::types_gen::id::VEX) {
        return;
    }
    let mut own = Vec::new();
    if given.is_none() {
        own = std::mem::take(&mut m.moves);
        way::complete(&mut own, m.old_pos, m.pos);
    }
    let moves = given.unwrap_or(&own);
    let ep = on_pos_legacy(m, cx.view);
    let es = state_at(cx.view, ep);
    if m.on_ground {
        step_on(m, cx, ep, es);
    }
    let was_on_fire = m.on_fire();
    let was_freezing = m.frozen_ticks > 0;
    let prev_fire = m.fire_ticks;
    let (v, size) = (cx.view, [m.width(), m.height()]);
    let mut on_way = OnWay { m, cx, effects: Effects::default(), passed: Vec::new() };
    way::walk(v, moves, size, &mut on_way);
    let (effects, passed) = (on_way.effects, on_way.passed);
    if !passed.is_empty() {
        cx.push(super::Action::Passed { blocks: passed });
    }
    apply_effects(m, cx, effects);
    // What a client moves has fallen with each of its moves (`steer::follow`).
    if accumulate_fall && !super::steer::client_driven(m, cx) {
        // updateFallDistanceAndCheckFallDamage
        let dy: f64 = moves.iter().map(|w| w.to[1] - w.from[1]).sum();
        if dy < 0.0 {
            m.fall_distance -= dy;
        }
        m.fall_distance *= fall_distance_multiplier(m);
        check_fall_damage(m, cx, es, ep);
    }
    if in_rain(m, cx) {
        m.fire_ticks = m.fire_ticks.min(0);
    }
    if (was_on_fire && !m.on_fire()) || (was_freezing && m.frozen_ticks <= 0) {
        extinguish_sound(m, cx, was_on_fire && !m.on_fire());
    }
    let ignited = m.fire_ticks > prev_fire;
    if !m.on_fire() && !ignited {
        m.fire_ticks = 0;
    }
    if given.is_none() {
        own.clear();
        m.moves = own;
    }
}

/// A mob on its way through blocks.
struct OnWay<'m, 'a> {
    m: &'m mut Mob,
    cx: &'m mut Cx<'a>,
    effects: Effects,
    /// The blocks it went through, if somebody looks at them.
    passed: Vec<([i32; 3], way::Passed)>,
}

impl way::Walker for OnWay<'_, '_> {
    fn alive(&self) -> bool {
        self.m.alive()
    }
    fn fallen(&self) -> f64 {
        self.m.fall_distance
    }
    fn minds(&self, state: u16) -> bool {
        blocks::minds_mobs(state)
    }
    fn shown(&self) -> bool {
        self.cx.tell_blocks
    }
    fn pass(&mut self, p: [i32; 3], how: way::Passed) {
        self.passed.push((p, how));
    }
    fn meet(&mut self, met: &Met) {
        if met.block {
            entity_inside(self.m, self.cx, met);
            self.effects.meet_block(met);
            if met.breaks_fall {
                self.m.fall_distance = 0.0;
            }
        }
        if let Some(f) = met.fluid {
            let contact = if f.is_water() { &mut self.m.water } else { &mut self.m.lava };
            contact.touched = true;
            self.effects.meet_fluid(met, f);
        }
    }
}

/// Bedrock hears and sees what goes out in its own way, and nothing of what thaws.
fn extinguish_sound(m: &mut Mob, cx: &mut Cx, burned: bool) {
    if m.extinguish_cooldown <= 0 {
        m.extinguish_cooldown = 20;
        if !m.silent {
            let p = 1.6 + (m.rng.float() - m.rng.float()) * 0.4;
            combat::mob_sound(m, cx, "entity.generic.extinguish_fire", "", 0.7, p);
            if burned {
                cx.push(super::Action::GoesOut { pos: m.pos, width: m.width(), height: m.height() });
            }
        }
    }
}

/// `EntityFluidInteraction.getFallDistanceMultiplier`.
pub fn fall_distance_multiplier(m: &Mob) -> f64 {
    if m.water.touched {
        return 0.0;
    }
    let mut f = 1.0f64;
    if m.water.height > 0.0 {
        f = 0.0;
    }
    if m.lava.height > 0.0 {
        f = f.min(0.5);
    }
    f
}

/// Vanilla `Block.entityInside` for the blocks that do something at once.
fn entity_inside(m: &mut Mob, cx: &mut Cx, met: &Met) {
    let (p, s, sp) = (met.pos, met.state, met.special);
    match sp {
        // Spider.makeStuckInBlock: spiders walk through cobwebs.
        Special::Cobweb if m.t.is_a(super::types_gen::base::SPIDER) => {}
        Special::Cobweb => {
            let mult = if m.has_effect(effect::WEAVING) { [0.5, 0.25, 0.5] } else { [0.25, 0.05_f32 as f64, 0.25] };
            stuck_in(m, mult);
        }
        Special::SweetBerryBush if m.t.has(super::MobType::LIVING) => {
            use super::types_gen::id;
            if m.ty != id::FOX && m.ty != id::BEE {
                stuck_in(m, [0.8_f32 as f64, 0.75, 0.8_f32 as f64]);
                if registry().prop(s, "age") != Some("0") {
                    let d = if super::steer::client_driven(m, cx) { super::steer::known_movement(m, cx) } else { [0, 1, 2].map(|a| m.old_pos[a] - m.pos[a]) };
                    if d[0] * d[0] + d[2] * d[2] > 0.0 && (d[0].abs() >= 0.003_f32 as f64 || d[2].abs() >= 0.003_f32 as f64) {
                        combat::hurt(m, cx, Damage::of(DamageKind::SweetBerryBush), 1.0);
                    }
                }
            }
        }
        Special::PowderSnow => {
            if !m.t.has(super::MobType::LIVING) || block_name(state_at(cx.view, m.block_pos())) == "powder_snow" {
                // Frostbite.makeStuckInBlock: frostbites wade through as if it were nothing.
                if m.ty != super::types_gen::id::FROSTBITE {
                    stuck_in(m, [0.9_f32 as f64, 1.5, 0.9_f32 as f64]);
                }
                let going = super::steer::known_movement(m, cx);
                if (going[0] != 0.0 || going[2] != 0.0) && m.rng.bool() {
                    cx.push(super::Action::Snowflake { pos: [m.pos[0], p[1] as f64 + 1.0, m.pos[2]] });
                }
            }
        }
        Special::Campfire | Special::SoulCampfire if m.t.has(super::MobType::LIVING) => {
            if registry().prop(s, "lit") == Some("true") {
                combat::hurt(m, cx, Damage::of(DamageKind::Campfire), if sp == Special::SoulCampfire { 2.0 } else { 1.0 });
            }
        }
        Special::Cactus => {
            combat::hurt(m, cx, Damage::of(DamageKind::Cactus), 1.0);
        }
        Special::WitherRose if m.t.has(super::MobType::LIVING) => {
            if cx.difficulty != super::Difficulty::Peaceful && !combat::invulnerable_to(m, cx, &Damage::of(DamageKind::Wither)) {
                combat::add_effect(m, crate::game::effect::Effect::new(effect::WITHER, 40, 0));
            }
        }
        Special::Eyeblossom => {
            let bee = m.ty == super::types_gen::id::BEE && super::kinds::bee::attracts_bees(s);
            if bee && cx.difficulty != super::Difficulty::Peaceful && !m.has_effect(effect::POISON) {
                combat::add_effect(m, crate::game::effect::Effect::new(effect::POISON, 25, 0));
            }
        }
        Special::Honey => {
            if honey_sliding(m, p) {
                honey_slide(m);
                // `maybeDoSlideEffects`.
                if m.t.has(super::MobType::LIVING) || m.t.is_a(base::ABSTRACTMINECART) || m.t.is_a(base::ABSTRACTBOAT) {
                    if m.rng.int(5) == 0 {
                        combat::mob_sound(m, cx, "block.honey_block.slide", "", 1.0, 1.0);
                    }
                    if m.rng.int(5) == 0 {
                        cx.push(super::Action::EntityEvent { id: m.id, event: 53 });
                    }
                }
            }
        }
        Special::BubbleColumn => {
            if met.precise {
                let above = state_at(cx.view, [p[0], p[1] + 1, p[2]]);
                let down = registry().prop(s, "drag") == Some("true");
                let nothing_above = registry().shapes[registry().info(above).shape as usize].is_empty() && fluid::of(above).is_empty();
                let b = m.b;
                if nothing_above && b.above_bubble_column(m, cx, down) {
                    return;
                }
                let v = &mut m.vel;
                if nothing_above {
                    v[1] = if down { (-0.9f64).max(v[1] - 0.03) } else { (1.8f64).min(v[1] + 0.1) };
                    cx.push(super::Action::BubbleBurst { pos: p });
                } else {
                    v[1] = if down { (-0.3f64).max(v[1] - 0.03) } else { (0.7f64).min(v[1] + 0.06) };
                    m.fall_distance = 0.0;
                }
            }
        }
        Special::Crop => {
            if m.ty == super::types_gen::id::RAVAGER && cx.mob_griefing {
                cx.push(super::Action::DestroyBlock { pos: p, drop: true, by: m.id });
            }
        }
        Special::NetherPortal => super::portal::touch(m, cx, PortalKind::Nether, p),
        Special::EndPortal => super::portal::touch(m, cx, PortalKind::End, p),
        Special::EndGateway => {
            if super::portal::can_use(m, false) {
                cx.push(super::Action::Gateway { id: m.id, pos: p });
            }
        }
        _ => {
            // Pressure plates, tripwires, big dripleaves...
            if blocks::touch_sensitive(s) {
                cx.push(super::Action::Touch { pos: p, by: m.id });
            }
            // DetectorRailBlock.entityInside: an unpowered detector rail looks for carts.
            if m.t.is_a(base::ABSTRACTMINECART) && super::vehicle::minecart::rail(s).is_some_and(|r| r.kind == super::vehicle::minecart::RailKind::Detector && !r.powered) {
                cx.push(super::Action::Touch { pos: p, by: m.id });
            }
            // LilyPadBlock.entityInside: boats break lily pads.
            if m.t.is_a(base::ABSTRACTBOAT) && block_name(s) == "lily_pad" {
                cx.push(super::Action::DestroyBlock { pos: p, drop: true, by: m.id });
            }
        }
    }
}

/// `HoneyBlock.isSlidingDown`.
pub fn honey_sliding(m: &Mob, p: [i32; 3]) -> bool {
    if m.on_ground {
        return false;
    }
    if m.pos[1] > p[1] as f64 + 0.9375 - 1.0e-7 {
        return false;
    }
    if honey_old_dy(m.vel[1]) >= -0.08 {
        return false;
    }
    let dx = (p[0] as f64 + 0.5 - m.pos[0]).abs();
    let dz = (p[2] as f64 + 0.5 - m.pos[2]).abs();
    let r = 0.4375 + (m.width() as f32 / 2.0) as f64;
    dx + 1.0e-7 > r || dz + 1.0e-7 > r
}

/// `HoneyBlock.getOldDeltaY`: the fall speed before this tick's gravity and drag.
fn honey_old_dy(dy: f64) -> f64 {
    dy / 0.98_f32 as f64 + 0.08
}

/// `HoneyBlock.doSlideMovement`: a slide of 0.05 a tick, as gravity and drag will leave it.
pub fn honey_slide(m: &mut Mob) {
    let v = m.vel;
    let old = honey_old_dy(v[1]);
    let new_dy = (-0.05 - 0.08) * 0.98_f32 as f64;
    if old < -0.13 {
        let f = -0.05 / old;
        m.vel = [v[0] * f, new_dy, v[2] * f];
    } else {
        m.vel = [v[0], new_dy, v[2]];
    }
    m.fall_distance = 0.0;
}

/// `TurtleEggBlock.canDestroyEgg` for a mob.
fn crushes_eggs(m: &Mob, cx: &Cx) -> bool {
    use super::types_gen::id;
    cx.mob_griefing && m.t.has(super::MobType::LIVING) && m.ty != id::TURTLE && m.ty != id::BAT
}

/// `applyEffectsFromBlocks`: who stands on a block lets it know.
pub fn stands_on(m: &mut Mob, cx: &mut Cx) {
    if m.on_ground {
        let p = on_pos_legacy(m, cx.view);
        step_on(m, cx, p, state_at(cx.view, p));
    }
}

/// `Block.stepOn`.
fn step_on(m: &mut Mob, cx: &mut Cx, p: [i32; 3], s: u16) {
    match blocks::special(s) {
        Special::Magma => {
            // Only the living burn their feet (`entity instanceof LivingEntity`).
            if m.t.has(super::MobType::LIVING) && !m.crouching && !combat::frost_walker(m) {
                combat::hurt(m, cx, Damage::of(DamageKind::HotFloor), 1.0);
            }
        }
        Special::Slime => {
            let ay = m.vel[1].abs();
            if ay < 0.1 && !m.crouching {
                let f = 0.4 + ay * 0.2;
                m.vel[0] *= f;
                m.vel[2] *= f;
            }
        }
        Special::TurtleEgg => {
            if !m.crouching && crushes_eggs(m, cx) && m.rng.int(100) == 0 {
                cx.push(super::Action::Trample { pos: p, by: m.id });
            }
        }
        // Sculk sensors and shriekers feel what stands on them (sim/sculk.rs).
        Special::Sculk | Special::BrittleIce => cx.push(super::Action::StepOn { pos: p, by: m.id }),
        _ => {
            // RedStoneOreBlock.stepOn: not a careful (sneaking) step.
            if (block_name(s) == "redstone_ore" || block_name(s) == "deepslate_redstone_ore") && !m.crouching {
                cx.push(super::Action::Touch { pos: p, by: m.id });
            }
        }
    }
}

/// `checkFallDamage` and `Block.fallOn`.
fn check_fall_damage(m: &mut Mob, cx: &mut Cx, s: u16, p: [i32; 3]) {
    let b = m.b;
    if b.check_fall_damage(m, cx) {
        return;
    }
    // Types that never land (bats, parrots, ghasts), and striders in lava.
    if !b.causes_fall_damage(m) {
        if m.in_lava() {
            m.fall_distance = 0.0;
        }
        return;
    }
    if !m.on_ground {
        return;
    }
    if m.fall_distance > 0.0 {
        let fd = m.fall_distance;
        if m.t.has(super::MobType::LIVING)
            && let Some((pos, count)) = landing_dust(s, p, m.pos, fd, m.attr(attr::SAFE_FALL_DISTANCE))
        {
            cx.push(super::Action::LandingDust { id: m.id, state: s, pos, count });
        }
        match blocks::special(s) {
            // Entity event 54 are drops of honey.
            Special::Honey => {
                combat::mob_sound(m, cx, "block.honey_block.slide", "", 1.0, 1.0);
                cx.push(super::Action::EntityEvent { id: m.id, event: 54 });
            }
            Special::Farmland => {
                // FarmlandBlock.fallOn: trample with chance fall - 0.5.
                let big = m.width() * m.width() * m.height() > 0.512_f32 as f64;
                if (m.rng.float() as f64) < fd - 0.5 && m.t.has(super::MobType::LIVING) && cx.mob_griefing && big {
                    cx.push(super::Action::Trample { pos: p, by: m.id });
                }
            }
            Special::TurtleEgg => {
                if !m.t.is_a(base::ZOMBIE) && crushes_eggs(m, cx) && m.rng.int(3) == 0 {
                    cx.push(super::Action::Trample { pos: p, by: m.id });
                }
            }
            Special::PowderSnow => {
                if fd >= 4.0 && m.t.has(super::MobType::LIVING) {
                    let (j, b) = if fd < 7.0 { m.b.fall_sound_small(m) } else { m.b.fall_sound_big(m) };
                    combat::mob_sound(m, cx, j, b, 1.0, 1.0);
                }
            }
            _ => {}
        }
        if let Some((far, modifier, kind)) = fall_on(s, fd, m.crouching) {
            cause_fall_damage_kind(m, cx, far, modifier, kind);
        }
        // Landing is heard (`GameEvent.HIT_GROUND`).
        cx.push(super::Action::GameEvent { event: GameEvent::HitGround, pos: m.pos, by: Some(m.id), state: Some(s) });
    }
    m.fall_distance = 0.0;
}

/// `Block.fallOn`: how far a fall of `fd` onto the block `s` counts, how much of it is felt and
/// what kind of harm it does. `None`: no harm at all. `crouching`: not wanting to bounce.
pub fn fall_on(s: u16, fd: f64, crouching: bool) -> Option<(f64, f32, DamageKind)> {
    Some(match blocks::special(s) {
        Special::PowderSnow => return None,
        Special::Slime if crouching => return None,
        Special::Slime => (fd, 0.0, DamageKind::Fall),
        Special::Hay | Special::Honey => (fd, 0.2, DamageKind::Fall),
        // Beds and shelf mushrooms halve the way, not the harm.
        Special::Bed => (fd * 0.5, 1.0, DamageKind::Fall),
        // Dripstone and icicles: onto the point.
        Special::PointedDripstone if registry().prop(s, "vertical_direction") == Some("up") && registry().prop(s, "thickness") == Some("tip") => (fd + 2.5, 2.0, DamageKind::Stalagmite),
        _ => (fd, 1.0, DamageKind::Fall),
    })
}

/// `LivingEntity.checkFallDamage`: a landing on the block `s` at `p` further down than the
/// `safe` distance raises dust. Where, and how much of it.
pub fn landing_dust(s: u16, p: [i32; 3], pos: [f64; 3], fd: f64, safe: f64) -> Option<([f64; 3], i32)> {
    let power = (fd + 1.0e-6 - safe).floor();
    if power <= 0.0 || registry().info(s).has(crate::data::blocks::flag::AIR) {
        return None;
    }
    let mut at = pos;
    if p[0] != pos[0].below() || p[2] != pos[2].below() {
        // On the edge of a block next to the one above the abyss: at that block's side.
        let (dx, dz) = (pos[0] - p[0] as f64 - 0.5, pos[2] - p[2] as f64 - 0.5);
        let far = dx.abs().max(dz.abs());
        at[0] = p[0] as f64 + 0.5 + dx / far * 0.5;
        at[2] = p[2] as f64 + 0.5 + dz / far * 0.5;
    }
    Some((at, (150.0 * (0.2_f32 as f64 + power / 15.0).min(2.5)) as i32))
}

/// `causeFallDamage`, with the type's own part after it.
fn cause_fall_damage_kind(m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) {
    let b = m.b;
    if !b.cause_fall_damage(m, cx, fd, modifier, kind) {
        living_fall_damage(m, cx, fd, modifier, kind);
    }
    b.fell(m, fd);
}

/// `LivingEntity.calculateFallDamage`.
pub fn fall_damage(m: &Mob, fd: f64, modifier: f32) -> i32 {
    if m.tagged("fall_damage_immune") {
        return 0;
    }
    let safe = m.attr(attr::SAFE_FALL_DISTANCE);
    let mul = m.attr(attr::FALL_DAMAGE_MULTIPLIER);
    ((fd + 1.0e-6 - safe) * modifier as f64 * mul).below() - m.b.fall_damage_relief(m)
}

/// `propagateFallToPassengers`: whoever sits on it falls as far (on types that never mind a
/// fall, nobody does).
pub fn propagate_fall(m: &Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) {
    if !m.passengers.is_empty() && !m.tagged("fall_damage_immune") {
        cx.push(super::Action::PassengersFall { riders: m.passengers.clone(), distance: fd, modifier, kind });
    }
}

/// `causeFallDamage` for a mob whose mount fell.
pub fn fall_with_mount(m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) {
    cause_fall_damage_kind(m, cx, fd, modifier, kind);
}

/// `playBlockFallSound`: the thud of the block landed on.
pub fn block_fall_sound(m: &Mob, cx: &mut Cx) {
    if m.silent {
        return;
    }
    // Java looks right under the feet: on a fence that is the air above its block. Bedrock
    // hears the block it stands on, by its state (BDS 1.26.71).
    let under = state_at(cx.view, [m.pos[0].floor() as i32, (m.pos[1] - 0.2_f32 as f64).floor() as i32, m.pos[2].floor() as i32]);
    let on = state_at(cx.view, on_pos_legacy(m, cx.view));
    let set = |s: u16| if registry().info(s).has(crate::data::blocks::flag::AIR) { None } else { crate::data::sounds::block_sounds(s) };
    let (java, bedrock) = (set(under), if set(on).is_some() { "fall" } else { "" });
    let Some(b) = java.or(set(on)) else { return };
    let (volume, pitch) = (b.volume * 0.5, b.pitch * 0.75);
    let java = java.map_or("", |b| b.fall);
    cx.push(super::Action::Sound { java, bedrock, pos: m.pos, volume, pitch, source: m.b.sound_source(m), mob: Some((m.ty, m.is_baby())), block: on });
}

/// `LivingEntity.causeFallDamage` (`calculateFallDamage`).
fn living_fall_damage(m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, kind: DamageKind) {
    propagate_fall(m, cx, fd, modifier, kind);
    if !m.t.has(super::MobType::LIVING) {
        // `Entity.causeFallDamage`: a fall hurts only who rides a cart.
        return;
    }
    let dmg = fall_damage(m, fd, modifier);
    if dmg > 0 {
        let (j, b) = if dmg > 4 { m.b.fall_sound_big(m) } else { m.b.fall_sound_small(m) };
        combat::mob_sound(m, cx, j, b, 1.0, 1.0);
        block_fall_sound(m, cx);
        combat::hurt(m, cx, Damage::of(kind), dmg as f32);
    }
}

/// `Entity.updateFluidInteraction`, for entities that run it from their own tick instead
/// of `baseTick` (minecarts, after they moved).
pub fn update_fluid_interaction(m: &mut Mob, cx: &mut Cx, first: bool) {
    update_fluids(m, cx, first);
}

/// `lavaIgnite` and `lavaHurt`, for entities that do them from their own tick (minecarts).
pub fn lava_ignite_and_hurt(m: &mut Mob, cx: &mut Cx) {
    if m.fire_immune() {
        return;
    }
    ignite_for_ticks(m, 300, None);
    if combat::hurt(m, cx, Damage::of(DamageKind::Lava), 4.0) && !m.silent {
        let p = 2.0 + m.rng.float() * 0.4;
        combat::mob_sound(m, cx, "entity.generic.burn", "", 0.4, p);
    }
}

/// `updateFallDistanceAndCheckFallDamage` after a move that went `dy` up or down, for
/// entities whose own `move` does it (minecarts).
pub fn fall_after_move(m: &mut Mob, cx: &mut Cx, dy: f64) {
    if dy < 0.0 {
        m.fall_distance -= dy;
    }
    m.fall_distance *= fall_distance_multiplier(m);
    let ep = on_pos_legacy(m, cx.view);
    let es = state_at(cx.view, ep);
    check_fall_damage(m, cx, es, ep);
}

// ----- the tick -----

/// `Entity.baseTick` and `LivingEntity.baseTick` after the portal step (without effects and
/// death, which `combat` ticks).
pub fn base_tick(m: &mut Mob, cx: &mut Cx) {
    let first = m.age <= 1;
    let told = cx.out.len();
    if let Some((t, of)) = m.swing {
        m.swing = (t <= of).then_some((t + 1, of));
    }
    m.extinguish_cooldown -= 1;
    m.was_in_powder_snow = m.in_powder_snow;
    m.in_powder_snow = false;
    update_fluids(m, cx, first);
    update_swimming(m, cx);
    if m.fire_ticks > 0 {
        if m.fire_immune() {
            m.fire_ticks = m.fire_ticks.min(0);
        } else {
            if m.fire_ticks % 20 == 0 && !m.in_lava() {
                combat::hurt(m, cx, Damage::of(DamageKind::OnFire), 1.0);
            }
            m.fire_ticks -= 1;
        }
    }
    if m.pos[1] < (cx.dim.min_y - 64) as f64 {
        combat::hurt(m, cx, Damage::of(DamageKind::Void), 4.0);
    }
    let fire = m.fire_ticks > 0 || m.visual_fire;
    m.set_shared_flag(super::data::flag::ON_FIRE, fire);
    // The end of Entity.baseTick: leads.
    if m.leash.is_some() {
        super::leash::tick(m, cx);
    }
    if !m.t.has(super::MobType::LIVING) {
        return;
    }
    if m.alive() {
        if in_wall(m, cx.view) {
            combat::hurt(m, cx, Damage::of(DamageKind::InWall), 1.0);
        }
        let eye = m.eye();
        let eye_block = state_at(cx.view, [eye[0].below(), eye[1].below(), eye[2].below()]);
        let max_air = m.b.max_air(m);
        if m.water.eyes && block_name(eye_block) != "bubble_column" {
            let helped = m.has_effect(effect::WATER_BREATHING) || m.has_effect(effect::CONDUIT_POWER);
            let held = m.has_effect(effect::BREATH_OF_THE_NAUTILUS);
            let can_drown = !m.b.can_breathe_underwater(m) && !helped && !held;
            if can_drown {
                m.attrs.touch(attr::OXYGEN_BONUS);
                let bonus = m.attr(attr::OXYGEN_BONUS);
                if !(bonus > 0.0 && m.rng.double() >= 1.0 / (bonus + 1.0)) {
                    set_air(m, m.air - 1);
                }
                cx.push(super::Action::BedrockEvent { pos: mouth(m), id: BEDROCK_BUBBLES.0, data: BEDROCK_BUBBLES.1 });
                if m.air <= -20 {
                    set_air(m, 0);
                    cx.push(super::Action::EntityEvent { id: m.id, event: 67 });
                    combat::hurt(m, cx, Damage::of(DamageKind::Drown), 2.0);
                }
            } else if m.air < max_air && (helped || !held) {
                set_air(m, m.b.increase_air(m, m.air));
            }
            if m.vehicle.and_then(|v| cx.scene.get(v)).is_some_and(|v| super::types::is(v.ty, "dismounts_underwater")) {
                cx.push(super::Action::Dismount { id: m.id });
            }
        } else if m.air < max_air {
            set_air(m, m.b.increase_air(m, m.air));
        }
    }
    if m.hurt_time > 0 {
        m.hurt_time -= 1;
    }
    if m.invulnerable_time > 0 {
        m.invulnerable_time -= 1;
    }
    for a in &mut cx.out[told..] {
        if let super::Action::Hurt { target, event_only: false, on_hit, .. } = a
            && *target == m.id
        {
            on_hit.late = true;
        }
    }
}

/// The level event with which Mojang's Bedrock server shows the breath of a mob under water, in
/// every tick, and how many bubbles that is. (Java's players see bubbles when it hurts.)
const BEDROCK_BUBBLES: (i32, i32) = (2015, 8);

/// Where those bubbles rise: at the height of the head, for an animal before its body.
fn mouth(m: &Mob) -> [f64; 3] {
    let animal = super::ride::is_animal(m.ty) && m.ty != super::types_gen::id::HOGLIN;
    let (before, yaw) = (if animal { m.width() * 0.85 } else { 0.0 }, (m.body_yaw as f64).to_radians());
    [m.pos[0] - yaw.sin() * before, m.pos[1] + m.height() * 0.85, m.pos[2] + yaw.cos() * before]
}

pub fn set_air(m: &mut Mob, air: i32) {
    m.air = air;
    m.data.set_int(super::types_gen::meta::ENTITY_AIR_SUPPLY, air);
}

/// `LivingEntity.isInWall`: the eyes are inside a suffocating block.
pub fn in_wall(m: &Mob, v: &dyn BlockView) -> bool {
    if m.no_physics {
        return false;
    }
    let w = m.width() * 0.8;
    let e = m.eye();
    let eb = Aabb { min: [e[0] - w / 2.0, e[1] - 5.0e-7, e[2] - w / 2.0], max: [e[0] + w / 2.0, e[1] + 5.0e-7, e[2] + w / 2.0] };
    let reg = registry();
    for x in eb.min[0].below()..=eb.max[0].below() {
        for y in eb.min[1].below()..=eb.max[1].below() {
            for z in eb.min[2].below()..=eb.max[2].below() {
                let s = v.block(x, y, z);
                let info = reg.info(s);
                if !crate::data::reloaded::suffocates(s) {
                    continue;
                }
                let hit = reg.shapes[info.shape as usize].iter().any(|b| {
                    let o = Aabb {
                        min: [x as f64 + b[0] as f64, y as f64 + b[1] as f64, z as f64 + b[2] as f64],
                        max: [x as f64 + b[3] as f64, y as f64 + b[4] as f64, z as f64 + b[5] as f64],
                    };
                    o.reaches_into(&eb)
                });
                if hit {
                    return true;
                }
            }
        }
    }
    false
}

/// `LivingEntity.canGlide`: in the air, on nothing and with wings where they are worn.
fn can_glide(m: &Mob) -> bool {
    !m.on_ground && m.vehicle.is_none() && !m.has_effect(effect::LEVITATION) && gliders(m).next().is_some()
}

/// The slots with something in them that lets it glide.
fn gliders(m: &Mob) -> impl Iterator<Item = usize> {
    (0..super::slot::COUNT).filter(|&s| crate::game::sim::elytra::glides_in(&m.equipment[s], super::slot::NAMES[s]))
}

/// `updateFallFlying`: whoever cannot glide any more stops, and what carries it wears down.
/// (Mobs only glide because data says so.)
fn update_fall_flying(m: &mut Mob, cx: &mut Cx) {
    if m.vel[1] > -0.5 && m.fall_distance > 1.0 {
        m.fall_distance = 1.0;
    }
    if !can_glide(m) {
        m.set_shared_flag(super::data::flag::FALL_FLYING, false);
        return;
    }
    let ticks = m.glided + 1;
    if ticks % 10 == 0 {
        if ticks % 20 == 0 {
            let n = m.rng.int(gliders(m).count() as i32);
            let slot = gliders(m).nth(n as usize);
            if let Some(slot) = slot {
                combat::damage_item(m, cx, slot, 1);
            }
        }
        cx.push(super::Action::GameEvent { event: crate::game::gameevent::GameEvent::ElytraGlide, pos: m.pos, by: Some(m.id), state: None });
    }
}

/// `LivingEntity.aiStep` (`serverAiStep` passed in as `ai`, since only `Mob` has goals).
pub fn ai_step(m: &mut Mob, cx: &mut Cx, ai: impl FnOnce(&mut Mob, &mut Cx)) {
    if m.no_jump_delay > 0 {
        m.no_jump_delay -= 1;
    }
    // A player steers it: the player's client moves it, or the server does by the keys.
    let rider = if m.steer.is_some() { super::steer::rider(m, cx) } else { None };
    if rider.as_ref().is_some_and(|r| !r.input.server) {
        m.vel = scale(m.vel, 0.98);
    }
    let v = m.vel;
    m.vel = [if v[0].abs() < 0.003 { 0.0 } else { v[0] }, if v[1].abs() < 0.003 { 0.0 } else { v[1] }, if v[2].abs() < 0.003 { 0.0 } else { v[2] }];
    m.xxa *= 0.98;
    m.zza *= 0.98;
    if m.health <= 0.0 || m.dead || m.b.immobile(m) {
        m.jumping = false;
        m.xxa = 0.0;
        m.zza = 0.0;
    } else if rider.is_some() {
        // Not `isEffectiveAi`: the mount does nothing of its own accord.
        m.jumping = false;
    } else if !m.no_ai {
        let pose = m.pose();
        ai(m, cx);
        if m.pose() != pose || m.ty == super::types_gen::id::SNIFFER {
            m.refit(cx.view);
        }
    }
    if m.jumping && m.b.affected_by_fluids(m) {
        let threshold = if m.on_ground { m.fluid_jump_threshold() } else { 0.0 };
        let in_water = m.water.height > threshold;
        let in_lava = m.lava.height > threshold;
        if in_water || in_lava {
            m.b.jump_in_liquid(m, in_lava && !in_water);
        } else if m.on_ground && m.no_jump_delay == 0 {
            jump_from_ground(m, cx);
            m.no_jump_delay = 10;
        }
    } else {
        m.no_jump_delay = 0;
    }
    if m.data.flag(super::types_gen::meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING) {
        update_fall_flying(m, cx);
    }
    let input = [m.xxa as f64, m.yya as f64, m.zza as f64];
    if m.has_effect(effect::SLOW_FALLING) || m.has_effect(effect::LEVITATION) {
        m.fall_distance = 0.0;
    }
    // `canSimulateMovement() && isEffectiveAi()`: a mob without AI does not travel at all. It
    // neither falls nor moves when shoved (checked against vanilla 26.4.1: a NoAI pig summoned
    // in the air stays there).
    if let Some(r) = rider.filter(|_| m.alive()) {
        super::steer::travel_ridden(m, cx, &r);
    } else if !m.no_ai || m.b.moves_without_ai(m) {
        travel(m, cx, input);
    }
    block_effects(m, cx);
    // freezing
    if !can_freeze(m) || (!m.in_powder_snow && !m.has_effect(effect::FREEZING)) {
        set_frozen(m, (m.frozen_ticks - 2).max(0));
    }
    let slow = if m.frozen_ticks > 0 { Some(-0.05 * (m.frozen_ticks.min(TICKS_TO_FREEZE) as f64 / TICKS_TO_FREEZE as f64)) } else { None };
    match slow {
        Some(a) => m.attrs.set_transient(attr::MOVEMENT_SPEED, "minecraft:powder_snow", a as f32 as f64, 0),
        None => m.attrs.remove_modifier(attr::MOVEMENT_SPEED, "minecraft:powder_snow"),
    }
    if m.age % 40 == 0 && m.frozen_ticks >= TICKS_TO_FREEZE && can_freeze(m) {
        let d = if m.has_effect(effect::FREEZING) { 1.5 } else { 1.0 };
        combat::hurt(m, cx, Damage::of(DamageKind::Freeze), d);
    }
    push_entities(m, cx);
    if m.b.sensitive_to_water(m) && in_water_or_rain(m, cx) {
        combat::hurt(m, cx, Damage::of(DamageKind::Drown), 1.0);
    }
}

/// `Entity.push` between somebody at `a` and somebody at `b`: how `a` is shoved (`b` goes
/// the other way), or nothing when they stand in one spot.
pub fn shove(a: [f64; 3], b: [f64; 3]) -> Option<[f64; 2]> {
    let (xa, za) = (a[0] - b[0], a[2] - b[2]);
    let dd = xa.abs().max(za.abs());
    if dd < 0.01_f32 as f64 {
        return None;
    }
    let dd = dd.sqrt();
    let pow = (1.0 / dd).min(1.0);
    Some([xa, za].map(|d| d / dd * pow * 0.05_f32 as f64))
}

/// `Entity.push(x, 0, z)`: shoved aside.
pub fn nudge(m: &mut Mob, [x, z]: [f64; 2]) {
    m.vel = add(m.vel, [x, 0.0, z]);
    m.tracker.force = true;
}

/// `LivingEntity.pushEntities`: shove away from overlapping mobs and players; cramming
/// damage too. Each pair pushes twice a tick, once in the turn of either, and each time both
/// make room.
fn push_entities(m: &mut Mob, cx: &mut Cx) {
    use super::scene::Ent;
    use super::types_gen::id as ty;
    // Those with a rule of their own, or none. (The dying shove too, but are not shoved.)
    if matches!(m.ty, ty::ARMOR_STAND | ty::BAT) {
        return;
    }
    // Whoever is ridden stays put (`Entity.push`: `!isVehicle()`).
    let moves = m.passengers.is_empty() && pushable(m, cx);
    let bb = m.bb();
    // Everyone it touches, and those of them who ride nothing.
    let (mut count, mut free) = (0usize, 0usize);
    // Riders and their mounts don't shove each other (`isPassengerOfSameVehicle`).
    let root = cx.scene.root(m.id, m.vehicle);
    let stacked = m.vehicle.is_some() || !m.passengers.is_empty();
    let scene = cx.scene;
    let team = if scene.teams().rules.is_empty() { None } else { scene.team_of(m) };
    for e in scene.bumped(&bb, m.id) {
        if !scene.takes_shoves(e, m.pos) || climbing(e, e.pos, cx.view) || !scene.teams().may_push(&team, &e.team) {
            continue;
        }
        count += 1;
        free += e.vehicle.is_none() as usize;
        // AbstractMinecart.push, on both of them (`Sim::push_cart_from`), if the cart carries
        // the mob or not.
        let cart = super::vehicle::minecart::is_minecart(e.ty);
        if if cart { m.vehicle == Some(e.id) } else { (stacked || e.vehicle.is_some()) && scene.root(e.id, e.vehicle) == root } {
            continue;
        }
        let b = m.b;
        b.do_push(m, cx, e);
        if cart {
            cx.out.push(super::Action::PushCart { cart: e.id, by: m.id });
            continue;
        }
        // AbstractBoat.push: a boat and a mob shove each other only when the mob is no
        // higher than the boat's bottom.
        if bb.min[1] > e.bb.min[1] && super::vehicle::boat::is_boat(e.ty) {
            continue;
        }
        let Some([x, z]) = shove(m.pos, e.pos) else { continue };
        // Nothing comes of pushing a shulker (`Shulker.push`) or a sleeper, and parrots leave
        // players alone. Vexes pass through everyone in their own tick.
        if m.no_physics || e.ty == ty::SHULKER || (e.living() && e.has(Ent::SLEEPING)) || (e.player && m.ty == ty::PARROT) {
            continue;
        }
        if moves && m.ty != ty::SHULKER {
            nudge(m, [x, z]);
        }
        if e.player {
            // It moves out of the way by itself; this is for the server's copy of its motion.
            if e.vehicle.is_none() {
                cx.out.push(super::Action::Shove { player: e.id, vel: [-x, 0.0, -z] });
            }
        } else if !e.has(Ent::RIDDEN) {
            cx.out.push(super::Action::Nudge { target: e.id, vel: [-x, -z] });
        }
    }
    let cram = cx.max_cramming;
    if cram > 0 && count > (cram - 1) as usize && m.rng.int(4) == 0 && free > (cram - 1) as usize {
        combat::hurt(m, cx, Damage::of(DamageKind::Cramming), 6.0);
    }
    if m.removed {
        shove_successor(m, cx);
    }
}

/// One that turned into something else in its own turn still ends that turn: it goes a step
/// on, and shoves the new one, which stands where it stood.
fn shove_successor(m: &Mob, cx: &mut Cx) {
    let view = cx.view;
    let new = cx.out.iter_mut().rev().find_map(|a| match a {
        super::Action::Converted { from, mob, .. } if *from == m.id => Some(&mut mob.0),
        _ => None,
    });
    if let Some(new) = new
        && m.passengers.is_empty()
        && m.vehicle.is_none()
        && !m.no_physics
        && new.b.pushable(new)
        && !on_climbable(new, view)
        && m.bb().intersects(&new.bb())
        && cx.scene.teams().may_push(&None, &m.team)
        && let Some([x, z]) = shove(new.pos, m.pos)
    {
        nudge(new, [x, z]);
    }
}

/// `onClimbable` of an entity of the scene that says it can be pushed: whoever climbs is not.
/// (Mobs that never climb, and spiders, which do it their own way, have said so already.)
pub fn climbing(e: &super::scene::Ent, at: [f64; 3], v: &dyn BlockView) -> bool {
    use super::scene::Ent;
    e.living() && !e.has(Ent::NO_LADDERS | Ent::FLYING) && climbs_at(v, at.map(|c| c.below()), false)
}

/// `LivingEntity.isPushable`.
pub fn pushable(m: &Mob, cx: &Cx) -> bool {
    (m.alive() || super::scene::always_pushable(m.ty)) && m.b.pushable(m) && (m.ty == super::types_gen::id::PARROT || !on_climbable(m, cx.view))
}

/// Mobs that burn in daylight (`Mob.burnUndead`).
pub fn burn_in_daylight(m: &mut Mob, cx: &mut Cx) {
    if !m.alive() || !cx.env(Attr::MONSTERS_BURN, m.pos).as_bool() {
        return;
    }
    let e = m.eye();
    let p = [m.pos[0].below(), e[1].below(), m.pos[2].below()];
    let br = cx.brightness(p);
    let wet = in_water_or_rain(m, cx) || m.in_powder_snow || m.was_in_powder_snow;
    if br > 0.5 && m.rng.float() * 30.0 < (br - 0.4) * 2.0 && !wet && super::nav::can_see_sky(cx.view, p) {
        let slot = m.b.sun_protection_slot(m);
        if !m.equipment[slot].is_empty() && crate::plugin::item_uses::shades(&m.equipment[slot]) {
            let n = m.rng.int(2);
            combat::damage_item(m, cx, slot, n);
        } else {
            ignite_for_ticks(m, 160, Some(FireCause::Sun.into()));
        }
    }
}

/// `LivingEntity.tick` after `aiStep`: body and head turning.
pub fn turn(m: &mut Mob) {
    super::nav::body_tick(m);
    while m.yaw - m.old_yaw < -180.0 {
        m.old_yaw -= 360.0;
    }
    while m.yaw - m.old_yaw >= 180.0 {
        m.old_yaw += 360.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Aabb {
        Aabb { min: [x0, y0, z0], max: [x1, y1, z1] }
    }

    #[test]
    fn collides_like_vanilla() {
        let mob = bx(0.2, 1.0, 0.2, 0.8, 2.0, 0.8);
        let floor = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        // Falling onto a block stops at its top.
        assert_eq!(collide_with([0.0, -0.5, 0.0], &mob, &[floor]), [0.0, 0.0, 0.0]);
        // Touching sides do not stop horizontal movement.
        let wall = bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        assert_eq!(collide_with([0.5, 0.0, 0.0], &mob, &[wall]), [0.5, 0.0, 0.0]);
        let wall2 = bx(1.0, 1.0, 0.0, 2.0, 2.0, 1.0);
        let r = collide_with([0.5, 0.0, 0.0], &mob, &[wall2]);
        assert!((r[0] - 0.2).abs() < 1e-9);
    }

    /// Giants and what goes very far in one tick are stopped by blocks like anybody else (once
    /// they fell through the ground), and what goes on and on is not looked for.
    #[test]
    fn the_vast_and_the_fast_are_stopped() {
        let mut v = view::TestView::new();
        v.floor(-60, 40, "stone");
        v.set(200, -58, 100, "stone");
        let collide = |b: &Aabb, mv: [f64; 3]| {
            collide_stepping(b, mv, 0.6, false, |area, out| {
                out.clear();
                view::block_boxes(&v, area, out);
            })
        };
        let giant = bx(-32.0, -58.5, -32.0, 32.0, 5.5, 32.0);
        assert_eq!(collide(&giant, [0.0, -3.0, 0.0]), [0.0, -0.5, 0.0]);
        assert!(!view::has_collision(&v, &giant) && view::has_collision(&v, &giant.offset([0.0, -0.6, 0.0])));
        let small = bx(0.0, -58.0, 100.0, 0.98, -57.02, 100.98);
        assert_eq!(collide(&small, [100_000.0, 0.0, 0.0])[0], 200.0 - 0.98);
        assert_eq!(collide(&small, [300.0, 0.0, 0.5]), [200.0 - 0.98, 0.0, 0.5]);
        assert_eq!(collide(&small, [1.0e300, 0.0, 0.0]), [1.0e300, 0.0, 0.0]);
    }
}
