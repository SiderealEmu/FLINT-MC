//! Flying projectiles and the items that fire them, ported from vanilla 26.4.1 `Projectile`,
//! `AbstractArrow`, `ThrowableProjectile`, `ProjectileUtil`, `Arrow`, `SpectralArrow`,
//! `ThrownTrident`, `Snowball`, `ThrownEgg`, `ThrownEnderpearl`, `ThrownExperienceBottle`,
//! `BowItem`, `ProjectileWeaponItem` and the throwable items.
//!
//! Projectiles are entities of the mob framework (`mob::projectile` holds their state and
//! saving). They fly here, in their turns among the mobs' (`turns.rs`), with the world, players
//! and mobs at hand, so a hit applies at once as in vanilla: an arrow learns whether it hurt what it hit (and
//! bounces off if not), sticks into blocks, and is picked up again.

use super::sections::{shot_to_hit, turn};
use super::enchant_fx::{InUse, of_item, wear};
use super::update::*;
use super::*;
use crate::data::reloaded::ItemTag;
use crate::game::collide::{self, Who};
use crate::game::enchant_fx::{self, What};
use crate::game::mob::cloud as cl;
use crate::game::mob::free_spot::{after_growth, around, free_spot};
use crate::game::mob::projectile::{self as pj, Class, Pickup, Shooter};
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::angle_of;
use crate::game::mob::view::Region;
use crate::game::mob::way::Move;
use crate::game::mob::{self, Damage, Mob, MobType, combat};
use crate::game::player::PortalKind;
use crate::plugin::{Behind, Ev, ShotOutcome};
use crate::nbt::Tag;

pub(super) mod blocks;
mod bullet;
mod eye;
mod firework;
mod fishing;
mod spit;

/// A block a ray reached (vanilla `BlockHitResult`): the point, the block, the face it went
/// in through, and whether the ray started inside the block's shape.
#[derive(Clone, Copy, Debug)]
pub(super) struct BlockHit {
    pub pos: [f64; 3],
    pub block: P,
    pub face: u8,
    /// Not a block, but the end of the world (`BlockHitResult.isWorldBorderHit`).
    pub border: bool,
    /// Not a block of the world, but one of a moving structure (`block` is the place behind
    /// the face that was met).
    pub aboard: Option<Aboard>,
}

/// The block of a moving structure a shot meets.
#[derive(Clone, Copy, Debug)]
pub(super) struct Aboard {
    pub structure: i32,
    /// Its place in the structure, and the side of it as it was before any turn.
    pub at: [i32; 3],
    pub face: u8,
    /// How far the shot came in this tick.
    pub far: f64,
}

/// A player's riptide spin attack (`LivingEntity.autoSpinAttackTicks`, `autoSpinAttackDmg`,
/// `autoSpinAttackItemStack`).
#[derive(Clone, Debug)]
pub struct Spin {
    pub ticks: i32,
    pub damage: f32,
    pub item: ItemStack,
}

/// An entity a projectile can hit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Target {
    pub id: i32,
    player: bool,
    pub bb: Aabb,
    pos: [f64; 3],
}

/// What of a projectile matters to whom it hits.
struct Impact {
    id: i32,
    ty: u16,
    pos: [f64; 3],
    vel: [f64; 3],
    piercing: bool,
    /// Breach on what shot it.
    breach: u8,
    /// Players feel it even when it does no harm (`#knocks_back_players_even_with_zero_damage`,
    /// asked of the balls, which are their own weapon).
    felt: bool,
    /// Its name, when it hits a player.
    name: Option<crate::text::Text>,
}

#[derive(Clone, Copy, Debug)]
enum Hit {
    Block(BlockHit),
    Entity(Target, [f64; 3]),
}

impl Hit {
    fn pos(&self) -> [f64; 3] {
        match self {
            Hit::Block(b) => b.pos,
            Hit::Entity(_, p) => *p,
        }
    }
}

// ---------- geometry ----------

fn expand_towards(b: &Aabb, d: [f64; 3]) -> Aabb {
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

fn grow(b: &Aabb, v: f64) -> Aabb {
    Aabb { min: [b.min[0] - v, b.min[1] - v, b.min[2] - v], max: [b.max[0] + v, b.max[1] + v, b.max[2] + v] }
}

/// `AABB.contains`.
fn grow3(b: &Aabb, x: f64, y: f64, z: f64) -> Aabb {
    Aabb { min: [b.min[0] - x, b.min[1] - y, b.min[2] - z], max: [b.max[0] + x, b.max[1] + y, b.max[2] + z] }
}

fn in_block_tag(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

/// How much of a potion somebody gets, after what plugins made of it (`Sim::plugin_splash`).
fn strength_of(now: &Option<Vec<(i32, f64)>>, t: &Target, usual: f64) -> Option<f64> {
    now.as_ref().map_or(Some(usual), |now| now.iter().find(|(id, _)| *id == t.id).map(|&(_, strength)| strength))
}

/// `AABB.distanceToSqr(AABB)`: the squared gap between two boxes (0 when they touch).
fn box_dist2(a: &Aabb, b: &Aabb) -> f64 {
    let d = |i: usize| (a.min[i] - b.max[i]).max(b.min[i] - a.max[i]).max(0.0);
    let (x, y, z) = (d(0), d(1), d(2));
    x * x + y * y + z * z
}

pub(super) fn contains(b: &Aabb, p: [f64; 3]) -> bool {
    (0..3).all(|a| p[a] >= b.min[a] && p[a] < b.max[a])
}

fn center(b: &Aabb) -> [f64; 3] {
    [(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0, (b.min[2] + b.max[2]) / 2.0]
}

fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Vanilla `AABB.clip`/`getDirection`: where a segment from `from` to `to` enters a box
/// through a face it is heading into (strictly after `from`), as a fraction and the face.
fn clip_box(min: [f64; 3], max: [f64; 3], from: [f64; 3], to: [f64; 3]) -> Option<(f64, u8)> {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let mut best = 1.0f64;
    let mut face = None;
    // (axis, the other two axes, face when moving +, face when moving -)
    for (a, b, c, pos_face, neg_face) in [(0, 1, 2, WEST, EAST), (1, 2, 0, DOWN, UP), (2, 0, 1, NORTH, SOUTH)] {
        let (plane, f) = if d[a] > 1.0e-7 {
            (min[a], pos_face)
        } else if d[a] < -1.0e-7 {
            (max[a], neg_face)
        } else {
            continue;
        };
        let s = (plane - from[a]) / d[a];
        let pb = from[b] + s * d[b];
        let pc = from[c] + s * d[c];
        if 0.0 < s && s < best && min[b] - 1.0e-7 < pb && pb < max[b] + 1.0e-7 && min[c] - 1.0e-7 < pc && pc < max[c] + 1.0e-7 {
            best = s;
            face = Some(f);
        }
    }
    face.map(|f| (best, f))
}

/// `AABB.clip` for an entity's box: the entry point.
pub(super) fn clip_aabb(b: &Aabb, from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
    clip_box(b.min, b.max, from, to).map(|(t, _)| [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, from[2] + (to[2] - from[2]) * t])
}

/// `Direction.getApproximateNearest(d).getOpposite()`.
pub(super) fn facing_back(d: [f64; 3]) -> u8 {
    let dirs: [(u8, [f64; 3]); 6] = [
        (DOWN, [0.0, -1.0, 0.0]),
        (UP, [0.0, 1.0, 0.0]),
        (NORTH, [0.0, 0.0, -1.0]),
        (SOUTH, [0.0, 0.0, 1.0]),
        (WEST, [-1.0, 0.0, 0.0]),
        (EAST, [1.0, 0.0, 0.0]),
    ];
    let mut best = (NORTH, f64::MIN);
    for (f, v) in dirs {
        let dot = d[0] * v[0] + d[1] * v[1] + d[2] * v[2];
        if dot > best.1 {
            best = (f, dot);
        }
    }
    match best.0 {
        DOWN => UP,
        UP => DOWN,
        NORTH => SOUTH,
        SOUTH => NORTH,
        WEST => EAST,
        _ => WEST,
    }
}

/// Vanilla `Level.clip` with `ClipContext.Block.COLLIDER` and no fluids: the first block
/// collision shape a segment meets (`BlockGetter.traverseBlocks` with `VoxelShape.clip`), for
/// a projectile that starts at `from`.
pub(super) fn clip_blocks(world: &World, from: [f64; 3], to: [f64; 3]) -> Option<BlockHit> {
    clip_blocks_for(world, &Who::thing(from[1]), from, to)
}

/// `CollisionGetter.clipIncludingBorder`: the first block or the world border, whatever a
/// projectile (or spear) meets first.
pub(super) fn clip_flight(world: &World, who: &Who, from: [f64; 3], to: [f64; 3]) -> Option<BlockHit> {
    or_border(world, from, to, clip_blocks_for(world, who, from, to))
}

/// A projectile, as blocks see it: powder snow stops one that has fallen for a while.
pub(super) fn shot_who(m: &Mob) -> Who<'static> {
    Who { fallen: m.fall_distance, ..Who::thing(m.pos[1]) }
}

fn or_border(world: &World, from: [f64; 3], to: [f64; 3], hit: Option<BlockHit>) -> Option<BlockHit> {
    let to = hit.map_or(to, |h| h.pos);
    let Some(pos) = world.border().stops(from, to) else { return hit };
    let face = facing_back([from[0] - to[0], from[1] - to[1], from[2] - to[2]]);
    Some(BlockHit { pos, block: pos.map(|v| v.floor() as i32), face, border: true, aboard: None })
}

pub(super) fn arrow_tip(m: &Mob) -> Aabb {
    Aabb { min: m.pos.map(|c| c - 0.06), max: m.pos.map(|c| c + 0.06) }
}

/// `AbstractArrow.shouldFall`: the block it was in is gone, and no boat or shulker (`solids`)
/// is around it either.
fn arrow_should_fall(world: &World, solids: &[(i32, Aabb)], m: &mut Mob) -> bool {
    let b = arrow_tip(m);
    let falls = !solids.iter().any(|(_, x)| x.intersects(&b)) && !physics::block_boxes(world, &b).iter().any(|x| x.intersects(&b));
    let held = if falls { None } else { arrow_hangs_on(world, m.pos, &b) };
    if let Some(p) = pj::proj_mut(m) {
        p.held = held;
    }
    falls
}

/// The block an arrow whose surroundings are `b` hangs on by (none if it is something else, a
/// shulker box's lid or what a piston moves).
fn arrow_hangs_on(world: &World, pos: [f64; 3], b: &Aabb) -> Option<pj::Held> {
    let (lo, hi) = (b.min.map(|c| c.floor() as i32), b.max.map(|c| c.floor() as i32));
    for y in (lo[1] - 1..=hi[1]).rev() {
        for z in lo[2]..=hi[2] {
            for x in lo[0]..=hi[0] {
                let (at, state) = ([x, y, z], world.get_block(x, y, z));
                if collide::boxes(state, at, &Who::NONE).iter().any(|o| (0..3).all(|i| at[i] as f64 + (o[i] as f64) < b.max[i] && at[i] as f64 + o[i + 3] as f64 > b.min[i])) {
                    return Some(pj::Held { pos, at, state });
                }
            }
        }
    }
    None
}

/// `AbstractArrow.startFalling`.
fn arrow_falls(m: &mut Mob) {
    pj::set_in_ground(m, false);
    pj::proj_mut(m).unwrap().stuck = None;
    let (a, b, c) = (m.rng.float() * 0.2, m.rng.float() * 0.2, m.rng.float() * 0.2);
    m.vel = [m.vel[0] * a as f64, m.vel[1] * b as f64, m.vel[2] * c as f64];
    pj::proj_mut(m).unwrap().life = 0;
}

/// `AbstractArrow.move`: a stuck arrow that something else has moved falls unless there is a
/// block around it. (Nothing for all others.)
pub(super) fn arrow_moved(world: &World, solids: &[(i32, Aabb)], m: &mut Mob) {
    if pj::proj(m).is_some_and(|p| p.in_ground && p.stuck.is_none()) && arrow_should_fall(world, solids, m) {
        arrow_falls(m);
    }
}

/// The first block `who` meets on the way (`BlockGetter.clip` with its colliders).
pub(super) fn clip_blocks_for(world: &World, who: &Who, from: [f64; 3], to: [f64; 3]) -> Option<BlockHit> {
    if from == to {
        return None;
    }
    let diff = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let test = |p: P| -> Option<BlockHit> {
        let s = world.get_block(p[0], p[1], p[2]);
        let mut boxes = collide::boxes(s, p, who);
        let moving;
        if boxes.is_empty() {
            moving = world.moved_boxes(p);
            boxes = &moving;
        }
        if boxes.is_empty() || diff[0] * diff[0] + diff[1] * diff[1] + diff[2] * diff[2] < 1.0e-7 {
            return None;
        }
        let o = [p[0] as f64, p[1] as f64, p[2] as f64];
        let tp = [from[0] + diff[0] * 0.001, from[1] + diff[1] * 0.001, from[2] + diff[2] * 0.001];
        let inside = boxes.iter().any(|b| (0..3).all(|a| tp[a] - o[a] >= b[a] as f64 && tp[a] - o[a] < b[a + 3] as f64));
        if inside {
            return Some(BlockHit { pos: tp, block: p, face: facing_back(diff), border: false, aboard: None });
        }
        let mut best: Option<(f64, u8)> = None;
        for b in boxes {
            let min = [o[0] + b[0] as f64, o[1] + b[1] as f64, o[2] + b[2] as f64];
            let max = [o[0] + b[3] as f64, o[1] + b[4] as f64, o[2] + b[5] as f64];
            if let Some((t, f)) = clip_box(min, max, from, to) {
                if best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, f));
                }
            }
        }
        best.map(|(t, f)| BlockHit { pos: [from[0] + diff[0] * t, from[1] + diff[1] * t, from[2] + diff[2] * t], block: p, face: f, border: false, aboard: None })
    };
    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
    let (tx, ty_, tz) = (lerp(-1.0e-7, to[0], from[0]), lerp(-1.0e-7, to[1], from[1]), lerp(-1.0e-7, to[2], from[2]));
    let (fx, fy, fz) = (lerp(-1.0e-7, from[0], to[0]), lerp(-1.0e-7, from[1], to[1]), lerp(-1.0e-7, from[2], to[2]));
    let (mut x, mut y, mut z) = (fx.floor() as i32, fy.floor() as i32, fz.floor() as i32);
    if let Some(h) = test([x, y, z]) {
        return Some(h);
    }
    let (dx, dy, dz) = (tx - fx, ty_ - fy, tz - fz);
    let (sx, sy, sz) = (sign(dx), sign(dy), sign(dz));
    let ddx = if sx == 0 { f64::MAX } else { sx as f64 / dx };
    let ddy = if sy == 0 { f64::MAX } else { sy as f64 / dy };
    let ddz = if sz == 0 { f64::MAX } else { sz as f64 / dz };
    let frac = |v: f64| v - v.floor();
    let mut tmx = ddx * if sx > 0 { 1.0 - frac(fx) } else { frac(fx) };
    let mut tmy = ddy * if sy > 0 { 1.0 - frac(fy) } else { frac(fy) };
    let mut tmz = ddz * if sz > 0 { 1.0 - frac(fz) } else { frac(fz) };
    let mut steps = 0;
    while tmx <= 1.0 || tmy <= 1.0 || tmz <= 1.0 {
        steps += 1;
        if steps > 4096 {
            break;
        }
        if tmx < tmy {
            if tmx < tmz {
                x += sx;
                tmx += ddx;
            } else {
                z += sz;
                tmz += ddz;
            }
        } else if tmy < tmz {
            y += sy;
            tmy += ddy;
        } else {
            z += sz;
            tmz += ddz;
        }
        if let Some(h) = test([x, y, z]) {
            return Some(h);
        }
    }
    None
}

/// `Mth.sign`.
fn sign(v: f64) -> i32 {
    if v == 0.0 {
        0
    } else if v > 0.0 {
        1
    } else {
        -1
    }
}

/// Whether a box touches water (`updateInWaterStateAndDoFluidPushing`, box shrunk by 0.001).
pub(super) fn touching_fluid(world: &World, bb: &Aabb, water: bool) -> bool {
    let b = grow(bb, -0.001);
    let (x0, x1) = (b.min[0].floor() as i32, b.max[0].ceil() as i32);
    let (y0, y1) = (b.min[1].floor() as i32, b.max[1].ceil() as i32);
    let (z0, z1) = (b.min[2].floor() as i32, b.max[2].ceil() as i32);
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                let f = mob::fluid::of(world.get_block(x, y, z));
                if f.is_empty() || f.is_water() != water {
                    continue;
                }
                let h = if mob::fluid::of(world.get_block(x, y + 1, z)).kind == f.kind { 1.0 } else { f.own_height() as f64 };
                if y as f64 + h >= b.min[1] {
                    return true;
                }
            }
        }
    }
    false
}

/// The start of `Entity.move` for the rockets and bobbers that use it: a cobweb or powder snow
/// (`stuckSpeedMultiplier`) shortens the move and takes the speed.
fn take_stuck(m: &mut Mob, d: [f64; 3]) -> [f64; 3] {
    if length(m.stuck) * length(m.stuck) <= 1.0e-7 {
        return d;
    }
    m.vel = [0.0; 3];
    let stuck = std::mem::take(&mut m.stuck);
    [0, 1, 2].map(|i| d[i] * stuck[i])
}

/// `Projectile.lerpRotation`.
fn lerp_rotation(mut old: f32, new: f32) -> f32 {
    while new - old < -180.0 {
        old -= 360.0;
    }
    while new - old >= 180.0 {
        old += 360.0;
    }
    old + 0.2 * (new - old)
}

/// `Projectile.updateRotation`: turn a fifth of the way towards the motion.
fn update_rotation(m: &mut Mob) {
    let v = m.vel;
    let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
    m.pitch = lerp_rotation(m.pitch, angle_of(v[1], sd));
    m.yaw = lerp_rotation(m.yaw, angle_of(v[0], v[2]));
    m.head_yaw = m.yaw;
}

/// `ProjectileUtil.rotateTowardsMovement`: turn part of the way (`speed`) towards the motion.
fn rotate_towards_movement(m: &mut Mob, speed: f32) {
    let v = m.vel;
    if v == [0.0; 3] {
        return;
    }
    let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
    let mut yaw = angle_of(v[2], v[0]) + 90.0;
    let mut pitch = angle_of(sd, v[1]) - 90.0;
    let (mut oy, mut op) = (m.yaw, m.pitch);
    while pitch - op < -180.0 {
        op -= 360.0;
    }
    while pitch - op >= 180.0 {
        op += 360.0;
    }
    while yaw - oy < -180.0 {
        oy -= 360.0;
    }
    while yaw - oy >= 180.0 {
        oy += 360.0;
    }
    pitch = op + speed * (pitch - op);
    yaw = oy + speed * (yaw - oy);
    m.pitch = pitch;
    m.yaw = yaw;
    m.head_yaw = yaw;
}

/// Gravity per tick for a type (`getDefaultGravity`).
fn gravity(t: u16) -> f64 {
    match t {
        ty::ARROW | ty::SPECTRAL_ARROW | ty::TRIDENT | ty::SPLASH_POTION | ty::LINGERING_POTION => 0.05,
        ty::EXPERIENCE_BOTTLE => 0.07,
        _ => 0.03,
    }
}

/// Bedrock's actor events of an arrow that shakes in what it hit, and of a crossbow that is loaded.
const ARROW_SHAKE: u8 = 39;
const CHARGED_ITEM: u8 = 74;

/// Java sound to Bedrock level sound event, for the sounds projectiles make.
fn bedrock_sound(java: &str) -> &'static str {
    match java {
        "entity.arrow.hit" | "item.crossbow.hit" => "bow.hit",
        "entity.arrow.shoot" => "bow",
        "item.crossbow.shoot" => "crossbow.shoot",
        "item.crossbow.loading_start" => "crossbow.loading.start",
        "item.crossbow.loading_middle" => "crossbow.loading.middle",
        "item.crossbow.loading_end" => "crossbow.loading.end",
        "item.crossbow.quick_charge_1" | "item.crossbow.quick_charge_2" | "item.crossbow.quick_charge_3" => "crossbow.quick_charge.start",
        "item.trident.hit" => "item.trident.hit",
        "item.trident.hit_ground" => "item.trident.hit_ground",
        "item.trident.return" => "item.trident.return",
        "item.trident.throw" => "item.trident.throw",
        "item.trident.riptide_1" => "item.trident.riptide_1",
        "item.trident.riptide_2" => "item.trident.riptide_2",
        "item.trident.riptide_3" => "item.trident.riptide_3",
        "entity.snowball.throw"
        | "entity.ice_ball.throw"
        | "entity.egg.throw"
        | "entity.ender_pearl.throw"
        | "entity.experience_bottle.throw"
        | "entity.splash_potion.throw"
        | "entity.lingering_potion.throw"
        | "entity.wind_charge.throw" => "throw",
        "entity.player.teleport" => "teleport",
        "entity.firework_rocket.launch" => "launch",
        "entity.fishing_bobber.throw" => "throw",
        "entity.fishing_bobber.splash" => "splash",
        "entity.shulker_bullet.hit" | "entity.shulker_bullet.hurt" => "bullet.hit",
        "entity.ender_eye.launch" => "throw",
        _ => "",
    }
}

/// The owner of a projectile as found this tick: its id and whether it is a player.
#[derive(Clone, Copy, Debug)]
struct Owner {
    id: i32,
    player: bool,
}

/// Where shots flew in their turns.
#[derive(Default)]
pub(super) struct Flights(Vec<MobUpdate>);

impl Sim {
    // ---------- the tick ----------

    /// The dead spin no more.
    pub(super) fn stop_dead_spins(&mut self) {
        if !self.eng.spins.is_empty() {
            let mut gone: Vec<i32> = self.eng.spins.keys().copied().filter(|id| self.players.get(id).is_none_or(|p| p.dead)).collect();
            gone.sort_unstable();
            gone.into_iter().for_each(|id| self.stop_spin(id));
        }
    }

    /// The turn of a shot, a cloud, a bolt of lightning or an ominous item spawner
    /// (`turns.rs`).
    pub(super) fn shot_turn(&mut self, id: i32, flights: &mut Flights) {
        if !self.arrow_waits(id) {
            self.whole_shot_turn(id, flights);
        }
    }

    pub(super) fn whole_shot_turn(&mut self, id: i32, flights: &mut Flights) {
        self.mobs.list.settle();
        // Out of the list while it flies, so it never finds itself.
        let Some(mut m) = self.mobs.list.remove(&id) else { return };
        if let Some(shooter) = pj::proj(&m).filter(|p| p.owner.is_some()).map(|p| p.owner_id) {
            // (What it does is that one's doing.)
            self.plugins.behind = Behind::who(shooter);
        }
        m.old_pos = m.pos;
        m.old_yaw = m.yaw;
        m.age = m.age.wrapping_add(1);
        m.spared -= (m.spared > 0) as i32;
        match pj::class(m.ty) {
            Some(Class::Arrow) => self.arrow_tick(&mut m),
            Some(Class::Throwable) => self.throwable_tick(&mut m),
            Some(Class::Hurting) => self.hurting_tick(&mut m),
            Some(Class::Firework) => self.firework_tick(&mut m),
            Some(Class::Bobber) => self.bobber_tick(&mut m),
            Some(Class::Spit) => self.spit_tick(&mut m),
            Some(Class::Bullet) => self.bullet_tick(&mut m),
            Some(Class::Eye) => self.eye_tick(&mut m),
            None if m.ty == ty::AREA_EFFECT_CLOUD => self.cloud_tick(&mut m),
            None if m.ty == ty::LIGHTNING_BOLT => self.lightning_tick(&mut m),
            None if m.ty == ty::OMINOUS_ITEM_SPAWNER => self.item_spawner_tick(&mut m),
            None => {}
        }
        // (Where it hit too.)
        if !m.removed && m.pos != m.old_pos {
            flights.0.push(MobUpdate::Flight { id, pos: m.pos, yaw: m.yaw, pitch: m.pitch });
        }
        if m.removed && m.age == 1 {
            self.show_at_once(&m);
        }
        self.mobs.list.insert(id, m);
        // Advancements that test the projectile wait until it is back in the list.
        if !self.adv_later.is_empty() {
            self.adv_fire_later();
        }
    }

    /// The turn of an arrow that sticks in a block and has nothing to do but grow old: nothing
    /// has moved it or set it alight, the block it is in is what it was, and nothing around it
    /// does anything to it. False: it needs a whole turn (`arrow_tick`), which does the same and
    /// more. Most arrows spend most of their time so.
    pub(super) fn arrow_waits(&mut self, id: i32) -> bool {
        let watched = self.passes_are_watched();
        let Some(m) = self.mobs.list.get(&id) else { return false };
        // (A trident may have to go back to its owner.)
        if !matches!(m.ty, ty::ARROW | ty::SPECTRAL_ARROW) || watched {
            return false;
        }
        let Some(p) = pj::proj(m) else { return false };
        let waits = p.in_ground && p.shake <= 0 && p.stuck.is_none() && !p.no_physics && !m.no_physics;
        let still = m.pos == m.old_pos && m.vel == [0.0; 3] && !(m.on_ground && m.fall_distance > 0.0);
        let cold = m.fire_ticks == 0 && !m.visual_fire && m.frozen_ticks <= 0 && m.spared <= 0 && !m.data.flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::ON_FIRE);
        // (It goes after a minute, and tipped ones lose their potion after half of one.)
        let young = p.life + 1 < 1200 && (p.in_ground_time + 1 < 600 || p.item.component("potion_contents").is_none());
        if !(waits && still && cold && young && !m.removed) {
            return false;
        }
        let inside = m.pos.map(|c| c.floor() as i32);
        let holds = |h: pj::Held| h.pos == m.pos && self.bs(h.at) == h.state;
        if p.last_state != Some(self.bs(inside)) && !p.held.is_some_and(holds) {
            return false;
        }
        let bb = m.bb();
        let (lo, hi) = (bb.min.map(|c| c.floor() as i32), bb.max.map(|c| c.floor() as i32));
        let quiet = (lo[1]..=hi[1]).all(|y| (lo[2]..=hi[2]).all(|z| (lo[0]..=hi[0]).all(|x| blocks::leaves_shots_alone(self.bs([x, y, z])))));
        if !quiet {
            return false;
        }
        let Some(m) = self.mobs.list.secretly_one(id) else { return false };
        m.old_yaw = m.yaw;
        m.age = m.age.wrapping_add(1);
        let p = pj::proj_mut(m).unwrap();
        p.life += 1;
        p.in_ground_time += 1;
        true
    }

    /// Only Bedrock clients need these; Java clients fly projectiles themselves.
    pub(super) fn tell_flights(&mut self, flights: Flights) {
        if !flights.0.is_empty() {
            let ev = Arc::new(Event::MobUpdates(flights.0.into()));
            self.players.overhear(&ev);
            for p in self.players.values().filter(|p| matches!(p.snap.edition, Edition::Bedrock)) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// (Tests may fly them apart from the other entities.)
    #[cfg(test)]
    pub(super) fn tick_projectiles(&mut self) {
        self.entities_have_their_turns(super::turns::Who::Shots);
        if !self.turns_due {
            self.projectile_pickups(None);
        }
    }

    /// The owner (`Projectile.getOwner`): a player in any dimension, as long as there is a body of
    /// theirs, or a mob of this one. A player who is elsewhere is only within reach while the
    /// projectile leaves them; whoever asks more about them calls `reach_doer` (all hits do).
    fn owner_of(&mut self, m: &mut Mob) -> Option<Owner> {
        let p = pj::proj(m)?;
        let uuid = p.owner?;
        let (cached, leaves) = (p.owner_id, !p.left_owner || !p.has_been_shot);
        if cached != 0 {
            if self.players.get_near(&cached).is_some_and(|pl| pl.snap.uuid == uuid && !pl.body_gone()) {
                return Some(Owner { id: cached, player: true });
            }
            if self.mobs.list.get(&cached).is_some_and(|o| o.uuid == uuid && !o.removed) {
                return Some(Owner { id: cached, player: false });
            }
        }
        let player = self.body_by_uuid(uuid);
        if player.is_some() && leaves {
            self.reach_player(uuid);
        }
        let mob = || self.mobs.list.by_uuid(uuid).filter(|id| self.mobs.list.get(id).is_some_and(|o| !o.removed));
        let found = player.map(|id| Owner { id, player: true }).or_else(|| mob().map(|id| Owner { id, player: false }));
        let p = pj::proj_mut(m).unwrap();
        p.owner_id = found.map_or(0, |o| o.id);
        if let Some(o) = found {
            p.owner_player = o.player;
        }
        found
    }

    /// An entity's box, if it is one projectiles can hit (`canBeHitByProjectile`).
    pub(super) fn target_of(&self, id: i32) -> Option<Target> {
        if let Some(p) = self.players.get(&id) {
            return self.player_target(p);
        }
        let Some(m) = self.mobs.list.get(&id) else {
            // One of the dragon's body parts (the dragon itself can't be hit, its parts can).
            let (d, i) = self.dragon_part(id)?;
            let m = self.mobs.list.get(&d)?;
            let part = mob::dragon::dragon(m)?;
            return m.alive().then(|| Target { id, player: false, bb: part.part_box(i), pos: part.parts[i] });
        };
        Self::mob_target(m)
    }

    fn player_target(&self, p: &Player) -> Option<Target> {
        let there = p.alive() && p.gamemode != 3 && p.snap.dim == self.players.dim;
        there.then(|| Target { id: p.snap.id, player: true, bb: p.bb(), pos: p.feet() })
    }

    fn mob_target(m: &Mob) -> Option<Target> {
        let id = m.id;
        if !m.t.has(MobType::LIVING) {
            // Boats, minecarts, end crystals, item frames and paintings can be hit too
            // (`isPickable`); what a hit does to them is theirs to say.
            return (!m.removed && m.pickable_object()).then(|| Target { id, player: false, bb: m.bb(), pos: m.pos });
        }
        if m.removed || !m.alive() || mob::decor::stand::is_marker(m) || m.ty == ty::ENDER_DRAGON {
            return None;
        }
        Some(Target { id, player: false, bb: m.bb(), pos: m.pos })
    }

    /// What a flying projectile can hit in an area: the living entities, the projectiles
    /// that can be hit, which a hurting projectile only hits while they have physics, falling
    /// blocks and lit TNT.
    pub(super) fn hit_targets_in(&self, m: &Mob, area: &Aabb) -> Vec<Target> {
        let hurting = pj::class(m.ty) == Some(Class::Hurting);
        let out = self.targets_with(area, |o| if shot_to_hit(o.ty) { !(o.no_physics && hurting) } else { false });
        self.and_fallers(out, area)
    }

    /// `FallingBlockEntity.isPickable`, `PrimedTnt.isPickable`: they stop shots and spears,
    /// though nothing hurts them.
    pub(super) fn and_fallers(&self, mut out: Vec<Target>, area: &Aabb) -> Vec<Target> {
        let near = self.entities.bodies_near(area);
        let mut fallers = near.into_iter().filter(|e| matches!(e.body, Body::Falling(_) | Body::Tnt(_))).peekable();
        if fallers.peek().is_none() {
            return out;
        }
        let place = |t: &Target| match (self.players.get(&t.id), self.mobs.list.get(&t.id)) {
            (Some(p), _) => turn(&p.listed, t.pos),
            (_, Some(m)) => turn(&m.listed, m.pos),
            // (The dragon's parts come last.)
            _ => (i64::MAX, u64::MAX),
        };
        let mut all: Vec<_> = out.drain(..).map(|t| (place(&t), t)).collect();
        all.extend(fallers.map(|e| (turn(&e.listed, e.pos), Target { id: e.listed.id, player: false, bb: e.bb(), pos: e.pos })));
        all.sort_by_key(|t| t.0);
        out.extend(all.into_iter().map(|t| t.1));
        out
    }

    /// Whether an entity is a living one (a player or a living mob).
    pub(super) fn is_living(&self, id: i32, player: bool) -> bool {
        player || self.mobs.list.get(&id).is_some_and(|o| o.t.has(MobType::LIVING))
    }

    /// `getOwner() instanceof LivingEntity`: a boat or a crystal that shoots is nobody.
    fn alive_at_all(&self, owner: Option<Owner>) -> Option<Owner> {
        owner.filter(|o| self.is_living(o.id, o.player))
    }

    fn is_projectile(&self, t: Target) -> bool {
        !t.player && self.mobs.list.get(&t.id).is_some_and(|o| pj::is_flown(o.ty))
    }

    /// `getEntitiesOfClass(LivingEntity)`: who lives in an area, which boats, carts and end
    /// crystals don't, and the dragon does as a whole.
    fn living_in(&self, area: &Aabb) -> Vec<Target> {
        let mut out = self.near_targets(area, |m| m.ty == ty::ENDER_DRAGON && m.alive());
        out.retain(|t| self.is_living(t.id, t.player));
        out
    }

    /// What projectiles can hit whose boxes touch an area, in the order vanilla finds them; the
    /// dragon's parts come last.
    pub(super) fn targets_in(&self, area: &Aabb) -> Vec<Target> {
        self.targets_with(area, |_| false)
    }

    /// The same, and the mobs of which `more` says so.
    pub(super) fn targets_with(&self, area: &Aabb, more: impl Fn(&Mob) -> bool) -> Vec<Target> {
        let mut out = self.near_targets(area, more);
        for m in self.mobs.list.of_kind(ty::ENDER_DRAGON).filter(|m| m.alive()) {
            let Some(d) = mob::dragon::dragon(m) else { continue };
            let part = |i: usize| Target { id: m.id + 1 + i as i32, player: false, bb: d.part_box(i), pos: d.parts[i] };
            out.extend((0..mob::dragon::part::COUNT).map(part).filter(|t| t.bb.intersects(area)));
        }
        out
    }

    fn near_targets(&self, area: &Aabb, more: impl Fn(&Mob) -> bool) -> Vec<Target> {
        let mut out: Vec<Target> = self.players.values().filter_map(|p| self.player_target(p)).filter(|t| t.bb.intersects(area)).collect();
        let several = !out.is_empty();
        for m in self.mobs.list.bodies_near(area) {
            let whole = || more(m).then(|| Target { id: m.id, player: false, bb: m.bb(), pos: m.pos });
            out.extend(Self::mob_target(m).or_else(whole));
        }
        if several {
            out.sort_by_cached_key(|t| match self.players.get(&t.id) {
                Some(p) => turn(&p.listed, t.pos),
                None => self.mobs.list.get(&t.id).map_or((0, 0), |m| turn(&m.listed, m.pos)),
            });
        }
        out
    }

    /// `Projectile.checkLeftOwner`: once the owner is clear of the projectile's path it can
    /// be hit by it.
    fn check_left_owner(&mut self, m: &mut Mob, owner: Option<Owner>) {
        let p = pj::proj(m).unwrap();
        if p.left_owner || p.left_owner_checked {
            return;
        }
        let area = grow(&expand_towards(&m.bb(), m.vel), 1.0);
        let clear = |id: i32| self.target_of(id).map(|t| t.bb).or_else(|| self.mobs.list.get(&id).map(|o| o.bb())).is_none_or(|bb| !bb.intersects(&area));
        // (And of what the owner rides, with all who ride along.)
        let left = owner.is_none_or(|o| {
            let root = self.root_vehicle(o.id);
            clear(root) && (root == o.id && self.passengers_of(root).is_empty() || self.indirect_passengers(root).into_iter().all(clear))
        });
        let p = pj::proj_mut(m).unwrap();
        p.left_owner = left;
        p.left_owner_checked = true;
    }

    /// `Projectile.canHitEntity` with `AbstractArrow`'s and `ThrownTrident`'s additions.
    fn can_hit(&self, m: &Mob, owner: Option<Owner>, t: &Target) -> bool {
        let p = pj::proj(m).unwrap();
        if let Some(o) = owner {
            // (Nor what its owner rides, or who rides along, or the dragon's own body.)
            if !p.left_owner && (o.id == t.id || self.root_vehicle(self.whole(o.id)) == self.root_vehicle(self.whole(t.id))) {
                return false;
            }
            // `Player.canHarmPlayer`: teammates without friendly fire are safe.
            if pj::class(m.ty) == Some(Class::Arrow) && o.player && t.player && o.id != t.id && !self.players_may_harm(o.id, t.id) {
                return false;
            }
        }
        if p.passed.contains(&t.id) || p.pierced.as_ref().is_some_and(|l| l.contains(&t.id)) {
            return false;
        }
        // `AbstractWindCharge.canHitEntity`: not each other, and end crystals neither.
        let wind = |ty| matches!(ty, ty::WIND_CHARGE | ty::BREEZE_WIND_CHARGE);
        if wind(m.ty) && !t.player && self.mobs.list.get(&t.id).is_some_and(|o| wind(o.ty) || o.ty == ty::END_CRYSTAL) {
            return false;
        }
        // `AbstractHurtingProjectile` and `ShulkerBullet.canHitEntity`: they pass through
        // entities without physics (vexes, other shulker bullets).
        if matches!(pj::class(m.ty), Some(Class::Hurting | Class::Bullet)) && !t.player && self.mobs.list.get(&t.id).is_some_and(|o| o.no_physics) {
            return false;
        }
        true
    }

    /// `ProjectileUtil.getHitResultOnMoveVector`: the first block along this tick's motion,
    /// or the nearest entity before it.
    fn hit_on_move_vector(&self, m: &Mob, owner: Option<Owner>) -> Option<Hit> {
        let from = m.pos;
        let mut to = add(from, m.vel);
        let mut hit = self.clip_way(m, from, to).map(Hit::Block);
        if let Some(h) = hit {
            to = h.pos();
        }
        if let Some((t, at)) = self.nearest_entity_hit(m, owner, from, to) {
            hit = Some(Hit::Entity(t, at));
        }
        hit
    }

    /// `ServerPlayer.canHarmPlayer`, also of players and themselves (their own arrows and
    /// blasts): not without the `pvp` rule, nor on one team without friendly fire. True
    /// where one of the two is no player.
    pub(super) fn players_may_harm(&self, a: i32, b: i32) -> bool {
        let (Some((name, team)), Some((_, other))) = (self.side_of(a), self.side_of(b)) else { return true };
        self.s.pvp && (team.is_none() || team != other || self.teams().team_of(name).is_none_or(|t| t.friendly_fire))
    }

    /// `ProjectileUtil.computeMargin`: how much entity boxes grow for a projectile of this age.
    fn margin(m: &Mob) -> f64 {
        ((m.age as f64 - 2.0) / 20.0).clamp(0.0, 0.3) as f32 as f64
    }

    /// `ProjectileUtil.getManyEntityHitResult` (arrows: no hits from inside, the hit point
    /// on the grown box).
    fn many_entity_hits(&self, m: &Mob, owner: Option<Owner>, from: [f64; 3], to: [f64; 3]) -> Vec<(Target, [f64; 3])> {
        let area = grow(&expand_towards(&m.bb(), m.vel), 1.0);
        let margin = Self::margin(m);
        let mut out = Vec::new();
        for t in self.hit_targets_in(m, &area) {
            if !self.can_hit(m, owner, &t) {
                continue;
            }
            if let Some(p) = clip_aabb(&t.bb, from, to) {
                out.push((t, p));
            } else if margin > 0.0 {
                if let Some(outside) = clip_aabb(&grow(&t.bb, margin), from, to) {
                    let mut towards = center(&t.bb);
                    let hit = clip_blocks_for(&self.world, &shot_who(m), outside, towards);
                    if let Some(h) = or_border(&self.world, outside, towards, hit) {
                        towards = h.pos;
                    }
                    if clip_aabb(&t.bb, outside, towards).is_some() {
                        out.push((t, outside));
                    }
                }
            }
        }
        out
    }

    /// `ProjectileUtil.getEntityHitResult`: the nearest entity along a segment, boxes grown
    /// by the margin.
    fn nearest_entity_hit(&self, m: &Mob, owner: Option<Owner>, from: [f64; 3], to: [f64; 3]) -> Option<(Target, [f64; 3])> {
        let area = grow(&expand_towards(&m.bb(), m.vel), 1.0);
        let margin = Self::margin(m);
        let mut best: Option<(f64, Target, [f64; 3])> = None;
        for t in self.hit_targets_in(m, &area) {
            if !self.can_hit(m, owner, &t) {
                continue;
            }
            if let Some(p) = clip_aabb(&grow(&t.bb, margin), from, to) {
                let d = dist2(from, p);
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, t, p));
                }
            }
        }
        best.map(|(_, t, p)| (t, p))
    }

    /// `Entity.baseTick` for a projectile in flight (a bolt, an item spawner): portals, water
    /// and lava, burning down.
    pub(super) fn projectile_base_tick(&mut self, m: &mut Mob) {
        if self.projectile_portal(m) {
            return;
        }
        m.extinguish_cooldown -= 1;
        m.was_in_powder_snow = m.in_powder_snow;
        m.in_powder_snow = false;
        self.projectile_fluids(m);
        if m.fire_ticks > 0 {
            if m.fire_immune() {
                m.fire_ticks = 0;
            } else {
                if m.fire_ticks % 20 == 0 && m.lava.height <= 0.0 {
                    self.shot_hurt(m, true);
                }
                m.fire_ticks -= 1;
            }
        }
        m.data.set_flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::ON_FIRE, m.fire_ticks > 0 || m.visual_fire);
        if let Some(p) = pj::proj_mut(m) {
            p.first_tick = false;
        }
        if m.pos[1] < (self.dim().min_y() - 64) as f64 {
            m.removed = true;
        }
    }

    /// `Entity.doWaterSplashEffect`.
    fn projectile_splash(&mut self, m: &mut Mob) {
        let v = m.vel;
        let speed = (((v[0] * v[0] * 0.2_f32 as f64 + v[1] * v[1] + v[2] * v[2] * 0.2_f32 as f64).sqrt() as f32) * 0.2).min(1.0);
        let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.4;
        // (A Bedrock bobber splashes when a fish makes it, which the client is told: fishing.rs.)
        let bedrock = if m.ty == ty::FISHING_BOBBER { "" } else { "splash" };
        self.broadcast(Event::MobSound { java: "entity.generic.splash", bedrock, pos: m.pos, volume: speed, pitch, source: 6, entity: m.t.bedrock, baby: false, block: 0 });
        self.game_event(GameEvent::Splash, m.pos, GameCtx::by(m.id));
    }

    /// `Projectile.tick`'s own part: the first tick's shoot event, then the owner check.
    fn projectile_tick_tail(&mut self, m: &mut Mob, owner: Option<Owner>) {
        if let Some(p) = pj::proj_mut(m) {
            if !p.has_been_shot {
                p.has_been_shot = true;
                self.game_event(GameEvent::ProjectileShoot, m.pos, GameCtx::maybe(owner.map(|o| o.id)));
            }
        }
        self.check_left_owner(m, owner);
        self.projectile_base_tick(m);
        if let Some(p) = pj::proj_mut(m) {
            p.left_owner_checked = false;
        }
    }

    fn in_water_or_rain(&self, m: &Mob) -> bool {
        pj::proj(m).is_some_and(|p| p.in_water) || self.shot_in_rain(m)
    }

    /// `Entity.playSound`: a silent one makes none.
    fn sound_of(&self, m: &Mob, java: &'static str, volume: f32, pitch: f32) {
        if m.silent {
            return;
        }
        // Mojang's Bedrock server names what hit something, and not what comes back.
        let bedrock = bedrock_sound(java);
        if matches!(bedrock, "bow.hit" | "item.trident.hit" | "item.trident.hit_ground") {
            self.broadcast_near(m.pos, 16.0, Event::Sound { java, bedrock: "", pos: m.pos, volume, pitch });
            self.broadcast_near(m.pos, 16.0, Event::LevelSound { pos: m.pos, name: bedrock, extra: -1, state: 0, entity: m.t.bedrock });
        } else {
            self.projectile_sound(m.pos, java, volume, pitch);
        }
    }

    /// Something of kind `t` is thrown from `at`.
    fn throw_sound(&self, t: u16, at: [f64; 3], java: &'static str, pitch: f32) {
        self.broadcast_near(at, 16.0, Event::Sound { java, bedrock: "", pos: at, volume: 0.5, pitch });
        self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "throw", extra: -1, state: 0, entity: mob::types::get(t).bedrock });
    }

    /// A sound at a projectile, heard by those near.
    fn projectile_sound(&self, pos: [f64; 3], java: &'static str, volume: f32, pitch: f32) {
        self.broadcast_near(pos, 16.0 * volume.max(1.0) as f64, Event::Sound { java, bedrock: bedrock_sound(java), pos, volume, pitch });
    }

    // ---------- arrows ----------

    /// `AbstractArrow.tick` (with `ThrownTrident.tick` in front for tridents).
    fn arrow_tick(&mut self, m: &mut Mob) {
        let owner = self.owner_of(m);
        if m.ty == ty::TRIDENT && !self.trident_return(m, owner) {
            return;
        }
        let physics = !pj::proj(m).unwrap().no_physics;
        let movement = m.vel;
        let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        let state = self.world.get_block(bp[0], bp[1], bp[2]);
        if !crate::data::behavior::air(state) && physics {
            let o = [bp[0] as f64, bp[1] as f64, bp[2] as f64];
            let within = |b: &[f32; 6]| (0..3).all(|a| m.pos[a] >= o[a] + b[a] as f64 && m.pos[a] < o[a] + b[a + 3] as f64);
            let was = pj::proj(m).unwrap().in_ground;
            if collide::shape_at(state, bp).iter().any(within) || self.world.moved_boxes(bp).iter().any(within) {
                m.vel = [0.0; 3];
                pj::set_in_ground(m, true);
                // `onSyncedDataUpdated`: stuck in a block that came to it, it shakes too.
                let first = m.age <= 1;
                let p = pj::proj_mut(m).unwrap();
                if !was && p.shake <= 0 && !first {
                    p.shake = pj::SHAKE_TIME;
                }
            }
        }
        {
            let p = pj::proj_mut(m).unwrap();
            if p.shake > 0 {
                p.shake -= 1;
            }
        }
        if self.in_water_or_rain(m) {
            m.fire_ticks = 0;
        }
        let in_ground = pj::proj(m).unwrap().in_ground;
        if in_ground && physics {
            let p = pj::proj(m).unwrap();
            let loose = match &p.stuck {
                Some(on) => !self.holds_shot(on),
                None => p.last_state != Some(state),
            };
            if loose {
                // (Of a structure that is gone the blocks may stand in the world now.)
                pj::proj_mut(m).unwrap().stuck = None;
            }
            if loose && arrow_should_fall(&self.world, &self.solids_in_box(&arrow_tip(m)), m) && !self.stick_again(m) {
                arrow_falls(m);
            } else {
                // `tickDespawn` (a returning trident someone may pick up never despawns).
                let loyal = m.ty == ty::TRIDENT && m.data.byte(meta::THROWN_TRIDENT_ID_LOYALTY) > 0;
                let p = pj::proj_mut(m).unwrap();
                if !(loyal && p.pickup == Pickup::Allowed) {
                    p.life += 1;
                    if p.life >= 1200 {
                        m.removed = true;
                    }
                }
            }
            pj::proj_mut(m).unwrap().in_ground_time += 1;
            if !m.removed {
                let way = Move::straight(m.old_pos, m.pos);
                self.projectile_block_effects(m, way);
            }
            m.data.set_flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::ON_FIRE, m.fire_ticks > 0 || m.visual_fire);
            self.arrow_ground_effects(m);
            return;
        }
        pj::proj_mut(m).unwrap().in_ground_time = 0;
        let origin = m.pos;
        if pj::proj(m).is_some_and(|p| p.in_water) {
            let k = if m.ty == ty::TRIDENT { 0.99_f32 as f64 } else { 0.6_f32 as f64 };
            m.vel = [m.vel[0] * k, m.vel[1] * k, m.vel[2] * k];
        }
        let yaw = if physics { angle_of(movement[0], movement[2]) } else { angle_of(-movement[0], -movement[2]) };
        let pitch = angle_of(movement[1], (movement[0] * movement[0] + movement[2] * movement[2]).sqrt());
        m.pitch = lerp_rotation(m.pitch, pitch);
        m.yaw = lerp_rotation(m.yaw, yaw);
        m.head_yaw = m.yaw;
        self.check_left_owner(m, owner);
        if physics {
            let to = add(origin, movement);
            let block = self.clip_way(m, origin, to);
            self.step_move_and_hit(m, owner, block, to);
        } else {
            m.pos = add(origin, movement);
        }
        let gone = m.removed;
        if gone && m.portal.inside.is_some() {
            return;
        }
        if !pj::proj(m).is_some_and(|p| p.in_water) {
            m.vel = [m.vel[0] * 0.99_f32 as f64, m.vel[1] * 0.99_f32 as f64, m.vel[2] * 0.99_f32 as f64];
        }
        if physics && !pj::proj(m).unwrap().in_ground && !m.no_gravity {
            m.vel[1] -= gravity(m.ty);
        }
        if gone {
            // (One that is spent still ends its turn: it falls into the water where it hit.)
            return self.projectile_fluids(m);
        }
        self.projectile_tick_tail(m, owner);
    }

    /// What a stuck arrow keeps doing: tipped arrows lose their potion after 30 seconds
    /// (`Arrow.tick`: entity event 0 and a plain arrow to pick up).
    fn arrow_ground_effects(&mut self, m: &mut Mob) {
        if m.ty != ty::ARROW {
            return;
        }
        let p = pj::proj(m).unwrap();
        if p.in_ground_time >= 600 && p.item.component("potion_contents").is_some() {
            self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id: m.id, event: 0 }].into()));
            pj::set_item(m, pj::default_item(ty::ARROW));
        }
    }

    /// `AbstractArrow.stepMoveAndHit`: move to the first entity hit (or the block), hit it,
    /// and with piercing go on through.
    fn step_move_and_hit(&mut self, m: &mut Mob, owner: Option<Owner>, block: Option<BlockHit>, to: [f64; 3]) {
        let end = block.map_or(to, |b| b.pos);
        while !m.removed {
            let start = m.pos;
            // `ThrownTrident.findHitEntities`: only the nearest, on its grown box.
            let mut hits = if m.ty == ty::TRIDENT { self.nearest_entity_hit(m, owner, start, end).into_iter().collect() } else { self.many_entity_hits(m, owner, start, end) };
            hits.sort_by(|a, b| dist2(start, a.0.pos).total_cmp(&dist2(start, b.0.pos)));
            let next = hits.first().map_or(end, |h| h.1);
            m.pos = next;
            self.projectile_block_effects(m, Move::straight(start, next));
            if m.portal.inside.is_some() {
                if self.portal_holds(m) {
                    return;
                }
                self.projectile_portal(m);
            }
            if m.removed {
                break;
            }
            if hits.is_empty() {
                if let Some(b) = block {
                    self.hit_target_or_deflect(m, owner, Hit::Block(b));
                    m.mark_moved();
                }
                break;
            }
            if pj::proj(m).unwrap().no_physics {
                break;
            }
            let mut deflected = false;
            let (n, passed) = (hits.len(), pj::proj(m).map_or(0, |p| p.passed.len()));
            for (t, at) in hits {
                deflected = self.hit_target_or_deflect(m, owner, Hit::Entity(t, at));
                if m.removed || deflected {
                    break;
                }
            }
            m.mark_moved();
            // (Plugins may have let it through all of them.)
            if pj::proj(m).is_some_and(|p| p.pierce_level > 0 || p.passed.len() == passed + n) && !deflected {
                continue;
            }
            break;
        }
    }

    /// `Projectile.hitTargetOrDeflectSelf`: hit, unless it is air. Returns whether the
    /// projectile was deflected.
    fn hit_target_or_deflect(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) -> bool {
        self.reach_doer(owner.map(|o| o.id));
        if let Hit::Block(BlockHit { aboard: Some(on), .. }) = hit {
            // A block of a moving structure does nothing by itself; plugins say what comes of it.
            if let Some(state) = self.structure_stops(m, owner.map(|o| o.id), &on, hit.pos()) {
                if pj::class(m.ty) == Some(Class::Arrow) {
                    pj::proj_mut(m).unwrap().last_state = Some(state);
                }
                self.projectile_on_hit(m, owner, hit);
                self.game_event_from(GameEvent::ProjectileLand, hit.pos(), m, Some(state));
            }
            return false;
        }
        if let Hit::Block(b) = hit {
            let state = self.world.get_block(b.block[0], b.block[1], b.block[2]);
            if b.border && matches!(pj::class(m.ty), Some(Class::Arrow | Class::Bobber)) {
                // `shouldBounceOnWorldBorder`.
                Self::deflect_reverse(m, [0.2; 3]);
                return true;
            }
            if !b.border && crate::data::behavior::air(state) {
                return false;
            }
            // `AbstractArrow.onHitBlock` remembers the block before the block reacts.
            if pj::class(m.ty) == Some(Class::Arrow) {
                pj::proj_mut(m).unwrap().last_state = Some(state);
            }
            // Every kind's `onHitBlock` starts with `Projectile.onHitBlock`, unless plugins say that
            // the block does nothing (`on-projectile-hit`).
            match self.plugin_projectile_hit(m, owner.map(|o| o.id), Some(b.block), None) {
                ShotOutcome::Hits => self.projectile_hit_block(m, owner, b),
                // It does nothing either: an arrow only sticks there, a potion is only broken.
                ShotOutcome::Spent => {
                    match pj::class(m.ty) {
                        Some(Class::Arrow) => self.arrow_hit_block(m, b),
                        Some(Class::Bobber) => self.bobber_hit(m, hit),
                        Some(Class::Eye) | None => {}
                        _ => {
                            self.thrown_item_breaks(m, b.pos);
                            m.removed = true;
                        }
                    }
                    return false;
                }
                ShotOutcome::Idle => {}
            }
        }
        // `Entity.deflection`: who turns shots back, each once in a row. Breezes, the only ones
        // unless a data pack has more, let wind charges through (and are heard doing it).
        if let Hit::Entity(t, _) = hit {
            let of = if t.player { Some(ty::PLAYER) } else { self.mobs.list.get(&t.id).map(|b| b.ty) };
            let breeze = of == Some(ty::BREEZE);
            let wind = matches!(m.ty, ty::WIND_CHARGE | ty::BREEZE_WIND_CHARGE);
            if !(breeze && wind) && of.is_some_and(|of| mob::types::is(of, "deflects_projectiles")) {
                if pj::proj(m).unwrap().last_deflected_by != Some(t.id) && pj::can_deflect(m) {
                    if breeze {
                        self.breeze_deflect_sound(t);
                    }
                    Self::deflect_reverse(m, [1.0; 3]);
                    pj::on_deflection(m, false);
                    pj::proj_mut(m).unwrap().last_deflected_by = Some(t.id);
                }
                return true;
            }
        }
        // Plugins hear of the hit, and may let it fly on.
        if let Hit::Entity(t, _) = hit
            && self.plugin_projectile_hit(m, owner.map(|o| o.id), None, Some(t.id)) != ShotOutcome::Hits
        {
            if let Some(p) = pj::proj_mut(m) {
                p.passed.push(t.id);
            }
            return false;
        }
        // `Projectile.onHit`: a projectile that hits a fireball or wind charge sends it the way
        // its own owner looks (a shulker bullet: the way the bullet flew), and makes it theirs.
        if let Hit::Entity(t, _) = hit {
            if self.is_projectile(t) && self.mobs.list.get(&t.id).is_some_and(|o| o.tagged("redirectable_projectile")) {
                let look = if m.ty == ty::SHULKER_BULLET {
                    // `ProjectileDeflection.MOMENTUM_DEFLECT` at power 1.
                    let l = length(m.vel);
                    Some(if l < 1.0e-4 { [0.0; 3] } else { [m.vel[0] / l, m.vel[1] / l, m.vel[2] / l] })
                } else {
                    owner.and_then(|o| self.look_of(o))
                };
                let p = pj::proj(m).unwrap();
                let new_owner = p.owner.map(|u| (p.owner_id, u, p.owner_player));
                if let Some(o) = self.mobs.list.get_mut(&t.id) {
                    Self::deflect_aim(o, look, new_owner, true);
                }
            }
        }
        // `Projectile.onHit`: after the hit itself, the landing is heard.
        let landed = match &hit {
            Hit::Entity(_, at) => (*at, None),
            Hit::Block(b) => (pos_f(b.block), Some(b.block)),
        };
        self.projectile_on_hit(m, owner, hit);
        let state = landed.1.map(|p| self.bs(p));
        self.game_event_from(GameEvent::ProjectileLand, landed.0, m, state);
        false
    }

    /// Each kind's `onHitEntity` and `onHitBlock`.
    fn projectile_on_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match pj::class(m.ty) {
            Some(Class::Arrow) => match hit {
                Hit::Entity(t, _) => self.arrow_hit_entity(m, owner, t),
                Hit::Block(b) => {
                    // `hitBlockEnchantmentEffects` with the trident itself as the weapon.
                    if !self.arrow_block_fx(m, owner, b) && m.ty == ty::TRIDENT {
                        let item = pj::proj(m).unwrap().item.clone();
                        self.channeling_hit_block(&item, owner.filter(|o| o.player).map(|o| o.id), b.block, b.pos);
                    }
                    self.arrow_hit_block(m, b)
                }
            },
            Some(Class::Throwable) => self.throwable_hit(m, owner, hit),
            Some(Class::Hurting) => self.hurting_hit(m, owner, hit),
            Some(Class::Firework) => self.firework_hit(m, owner, hit),
            Some(Class::Bobber) => self.bobber_hit(m, hit),
            Some(Class::Spit) => self.spit_hit(m, owner, hit),
            Some(Class::Bullet) => self.bullet_hit(m, owner, hit),
            Some(Class::Eye) | None => {}
        }
    }

    /// Hurt an entity on behalf of a projectile (`hurtOrSimulate` with an arrow, trident or
    /// thrown damage source). Knockback goes the way the projectile flew. Returns whether
    /// it was hurt.
    fn projectile_hurt(&mut self, m: &mut Mob, owner: Option<Owner>, t: Target, kind: DamageKind, amount: f32, push: [f64; 3]) -> bool {
        if m.age == 1 {
            self.show_at_once(m); // (The blow names it.)
        }
        let p = pj::proj(m);
        static FELT: ItemTag = ItemTag::new("knocks_back_players_even_with_zero_damage");
        let shot = Impact {
            id: m.id,
            ty: m.ty,
            pos: m.pos,
            vel: m.vel,
            piercing: pj::class(m.ty) == Some(Class::Arrow) && p.is_some_and(|p| p.pierce_level > 0),
            breach: pj::weapon(m).map_or(0, |w| w.enchantment("breach")),
            felt: matches!(m.t.name, "snowball" | "ice_ball") && p.is_some_and(|p| FELT.has(p.item.id)),
            name: t.player.then(|| self.mob_display_name(m)),
        };
        // (Who is hit may look at what hit it: closed shulkers and armoured withers mind arrows,
        // and so do advancements that hear of a player's harm.)
        self.lend(m, |s| s.impact(shot, owner, t, kind, amount, push))
    }

    /// The projectile back among the entities while a mob is hit by it or effects of data packs'
    /// enchantments run: they may ask about it, or change it.
    pub(super) fn lend<R>(&mut self, m: &mut Mob, f: impl FnOnce(&mut Sim) -> R) -> R {
        let id = m.id;
        let real = std::mem::replace(m, Mob::new(m.ty, id, m.pos, mob::SpawnReason::Triggered));
        self.mobs.list.insert(id, Box::new(real));
        let r = f(self);
        match self.mobs.list.remove(&id) {
            Some(back) => *m = *back,
            None => m.removed = true,
        }
        r
    }

    fn impact(&mut self, m: Impact, owner: Option<Owner>, t: Target, kind: DamageKind, amount: f32, push: [f64; 3]) -> bool {
        let outer = self.blow_begins(t.id, owner.map(|o| o.id), crate::plugin::KnockbackCause::Shot);
        let hurt = self.impact_now(m, owner, t, kind, amount, push);
        self.blow_ends(outer);
        hurt
    }

    fn impact_now(&mut self, m: Impact, owner: Option<Owner>, t: Target, kind: DamageKind, amount: f32, push: [f64; 3]) -> bool {
        // A shulker bullet goes at any hit (`ShulkerBullet.hurtServer`).
        if !t.player && self.mobs.list.get(&t.id).is_some_and(|o| o.ty == ty::SHULKER_BULLET) {
            return self.bullet_hurt(t.id);
        }
        // (`DamageSources.fireball`: one that nobody shot answers for itself.)
        let attacker = owner.map(|o| o.id).or((kind == DamageKind::UnattributedFireball).then_some(m.id));
        // What a wither skull without an owner does is magic: nobody's, and from nowhere.
        let magic = kind == DamageKind::Magic;
        // What an arrow or trident without a shooter does is its own doing, for the
        // conditions of enchantments.
        let own = |d: Damage| Damage { attacker: d.attacker.or(matches!(kind, DamageKind::Arrow | DamageKind::Trident).then_some(m.id)), ..d };
        // Knockback from a projectile follows its motion, a rocket's goes away from it
        // (`calculateHorizontalHurtKnockbackDirection`).
        let (kx, kz) = if pj::class(m.ty) == Some(Class::Firework) { (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]) } else { (m.vel[0], m.vel[2]) };
        let from = (!magic).then_some([t.pos[0] - kx, t.pos[1], t.pos[2] - kz]);
        let d = Damage { kind, attacker, direct: from.map(|_| m.id), pos: from, breach: m.breach };
        if t.player {
            // A rocket's blast pushes away from it (`FireworkRocketEntity`).
            let along = (kind != DamageKind::Fireworks).then_some([kx, kz]);
            // A shield faces the projectile, not whoever shot it; Piercing gets through.
            let from = super::shield::DamageFrom::at(m.pos, None);
            self.eng.damage_from = (!magic).then_some(super::shield::DamageFrom { piercing: m.piercing, along, shot: Some(m.id), breach: m.breach, ..from });
            if let Some(name) = m.name.filter(|_| !magic) {
                self.note_direct(name); // what a death message names when no one shot it
            }
            // Of the harmless ones only snowballs push by Java's rules, not eggs and ender
            // pearls.
            let felt = m.felt || self.s.combat.knockback == crate::game::combat::Flavor::Bedrock;
            let hurt = if amount > 0.0 { self.hurt(t.id, amount, kind, attacker, 0.0) } else { self.hurt_player_lightly(t.id, kind, attacker, felt) };
            if hurt {
                self.push_player(t.id, push, false);
            }
            hurt
        } else if let Some((dragon, part)) = self.mobs.list.get(&t.id).is_none().then(|| self.dragon_part(t.id)).flatten() {
            // A dragon part: the dragon is hurt there (`EnderDragonPart.hurtServer`); parts
            // are not living, so no knockback.
            let Some(amount) = self.plugin_entity_damage(dragon, amount, kind, attacker) else { return false };
            let guard = self.fx_guard(dragon, &own(d));
            self.with_mob_by(dragon, attacker, |mm, cx| {
                if let Some(dd) = mob::dragon::dragon_mut(mm) {
                    dd.hit_part = part;
                }
                cx.guard = guard;
                cx.ask_damage = false; // asked above
                combat::hurt(mm, cx, d, amount)
            })
            .unwrap_or(false)
        } else {
            // A plugin cancelled the damage, or it is a cushion the shooter may not break.
            let Some(amount) = self.plugin_entity_damage(t.id, amount, kind, attacker) else { return false };
            if self.breaking_denied_at(t.id, attacker) {
                return false;
            }
            let guard = self.fx_guard(t.id, &own(d));
            self.with_mob_by(t.id, attacker, |mm, cx| {
                cx.guard = guard;
                cx.ask_damage = false; // asked above
                let hurt = combat::hurt(mm, cx, d, amount);
                if hurt && push != [0.0; 3] {
                    mm.vel = add(mm.vel, push);
                    mm.tracker.force = true;
                }
                hurt
            })
            .unwrap_or(false)
        }
    }

    /// A player hit for no damage: parrots leave the shoulders (`Player.hurtServer`), and if it is
    /// `felt` (snowballs; by Bedrock's rules eggs too) there is the hurt flash and the knockback,
    /// unless just hurt or not in survival (`LivingEntity.hurtServer` with 0). Not between players
    /// who may not hurt each other.
    fn hurt_player_lightly(&mut self, id: i32, kind: DamageKind, attacker: Option<i32>, felt: bool) -> bool {
        self.reach_doer(attacker);
        let from = self.eng.damage_from.take();
        let direct = from.and_then(|f| f.shot);
        if !self.players.get(&id).is_some_and(|p| p.alive() && p.survival_like() && p.spawn_protection == 0) || attacker.is_some_and(|a| !self.players_may_harm(id, a)) {
            return false;
        }
        self.drop_shoulder_parrots(id);
        if !felt {
            return false;
        }
        self.wake_up(id);
        if self.players.get(&id).is_none_or(|p| p.rests()) {
            return false;
        }
        let blocked = self.apply_item_blocking(id, 0.0, kind, attacker, from);
        let Some(p) = self.players.get_mut(&id) else { return false };
        p.last_hurt = 0.0;
        p.rest_begins();
        let pos = p.snap.pos;
        let is_blocked = blocked.is_some();
        if let Some(b) = blocked {
            // A shield in the way: the block sound, and no push.
            self.on_blocked(id, b);
        } else {
            self.tell_hurt(super::shield::told(id, kind, attacker, from, pos, false));
            self.jolt(id, kind, attacker, from, false);
        }
        self.adv_player_hurt(id, &Damage { direct, attacker, ..Damage::of(kind) }, 0.0, 0.0, is_blocked);
        !is_blocked
    }

    /// `AbstractArrow.onHitEntity` (and `ThrownTrident.onHitEntity`).
    fn arrow_hit_entity(&mut self, m: &mut Mob, owner: Option<Owner>, t: Target) {
        if m.ty == ty::TRIDENT {
            return self.trident_hit_entity(m, owner, t);
        }
        let pow = length(m.vel);
        // Without a shooter it is the arrow's own doing.
        let blow = Damage { direct: Some(m.id), attacker: owner.map(|o| o.id).or(Some(m.id)), ..Damage::of(DamageKind::Arrow) };
        let fx = pj::weapon(m).filter(|w| enchant_fx::has_any(w)).cloned();
        let mut dmg = pj::proj(m).unwrap().base_damage;
        if let Some(w) = &fx {
            let victim = self.whole(t.id);
            dmg = self.lend(m, |s| s.fx_blow(What::Damage, w, victim, &blow, dmg as f32)).map_or(dmg, |d| d as f64);
        }
        let p = pj::proj(m).unwrap();
        if let Some(w) = &p.weapon {
            // Power (enchantment damage effect for arrows): +1, +0.5 a level after the first.
            let power = w.enchantment("power");
            if power > 0 {
                dmg += 1.0 + 0.5 * (power as f64 - 1.0);
            }
        }
        let mut damage = (pow * dmg).clamp(0.0, i32::MAX as f64).ceil() as i64;
        let pierce = p.pierce_level;
        if pierce > 0 {
            let p = pj::proj_mut(m).unwrap();
            let list = p.pierced.get_or_insert_with(Vec::new);
            if list.len() >= pierce as usize + 1 {
                m.removed = true;
                return;
            }
            list.push(t.id);
        }
        if pj::proj(m).unwrap().crit {
            let extra = m.rng.int((damage / 2 + 2) as i32) as i64;
            damage = (damage + extra).min(i32::MAX as i64);
        }
        let on_fire = m.fire_ticks > 0;
        let fire_before = self.fire_ticks_of(t);
        if on_fire {
            self.ignite_target(t, 100, owner.map(|o| o.id));
        }
        // Punch: knockback 1 + 1 a level after the first, times 0.6.
        let punch = pj::proj(m).unwrap().weapon.as_ref().map_or(0, |w| w.enchantment("punch"));
        let push = self.punch(m.vel, t, punch as f32);
        let hurt = self.projectile_hurt(m, owner, t, DamageKind::Arrow, damage as f32, push);
        if hurt {
            if t.player && pierce == 0 {
                if let Some(p) = self.players.get_mut(&t.id) {
                    p.env.arrows += 1;
                }
            } else if pierce == 0 {
                if let Some(mm) = self.mobs.list.get_mut(&t.id).filter(|mm| mm.t.has(MobType::LIVING)) {
                    let n = mm.data.int(meta::LIVING_ENTITY_ARROW_COUNT);
                    mm.data.set_int(meta::LIVING_ENTITY_ARROW_COUNT, n + 1);
                }
            }
            if let Some(w) = &fx {
                let knock = self.lend(m, |s| s.fx_blow(What::Knockback, w, t.id, &blow, 0.0)).unwrap_or(0.0);
                let push = self.punch(m.vel, t, knock);
                self.shove(t, push);
            }
            self.shot_struck(m, t, &blow);
            self.arrow_post_hurt(m, owner, t);
            // The shooter hears the "ding" when it hits another player.
            if t.player && !m.silent {
                if let Some(o) = owner.filter(|o| o.player && o.id != t.id) {
                    if let Some(op) = self.players.get(&o.id) {
                        op.send(Event::GameEvent { event: 6, value: 0.0 });
                    }
                }
            }
            self.adv_arrow_hit(m, owner.filter(|o| o.player).map(|o| o.id), t.id, pierce > 0);
            let sound = pj::proj(m).unwrap().sound;
            let pitch = 1.2 / (m.rng.float() * 0.2 + 0.9);
            self.sound_of(m, sound, 1.0, pitch);
            if pierce == 0 {
                m.removed = true;
            }
        } else if self.projectile_side_effects(t, false) {
            // Bounced off: the target keeps its fire, the arrow flies back slowly (endermen
            // let it fly on).
            self.set_fire_ticks_of(t, fire_before);
            Self::deflect_reverse(m, [0.2; 3]);
            if length(m.vel).powi(2) < 1.0e-7 {
                if pj::proj(m).unwrap().pickup == Pickup::Allowed {
                    let stack = pj::proj(m).unwrap().item.clone();
                    let pos = [m.pos[0], m.pos[1] + 0.1, m.pos[2]];
                    self.spawn_entity(pos, [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1], Body::Item { stack, pickup_delay: 10 });
                }
                m.removed = true;
            }
        }
    }

    /// `AbstractArrow.doKnockback`: along its flight, less what the target resists.
    fn punch(&self, vel: [f64; 3], t: Target, level: f32) -> [f64; 3] {
        if level <= 0.0 || !self.is_alive_being(t.id) {
            return [0.0; 3];
        }
        let k = level as f64 * 0.6 * (1.0 - self.knockback_resistance(t)).max(0.0);
        let h = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();
        if h > 1.0e-4 && k > 0.0 { [vel[0] / h * k, 0.1, vel[2] / h * k] } else { [0.0; 3] }
    }

    /// `Entity.push`.
    fn shove(&mut self, t: Target, push: [f64; 3]) {
        if push == [0.0; 3] {
            return;
        }
        if t.player {
            self.push_player(t.id, push, false);
        } else if let Some(mm) = self.mobs.list.get_mut(&t.id) {
            mm.vel = add(mm.vel, push);
            mm.tracker.force = true;
        }
    }

    /// The dragon a part belongs to, or the entity itself.
    fn whole(&self, id: i32) -> i32 {
        self.dragon_part(id).map_or(id, |(dragon, _)| dragon)
    }

    /// `doPostAttackEffectsWithItemSource` for an arrow or trident that hurt something: what
    /// data packs' enchantments on the victim and on the weapon do.
    fn shot_struck(&mut self, m: &mut Mob, t: Target, blow: &Damage) {
        if !enchant_fx::any() || m.ty != ty::TRIDENT && !self.is_alive_being(t.id) {
            return;
        }
        let weapon = pj::weapon(m).cloned();
        let had = weapon.is_some();
        let mut used = InUse { owner: None, slot: None, loose: Some(weapon.unwrap_or(ItemStack::EMPTY)) };
        let victim = self.whole(t.id);
        self.lend(m, |s| s.post_attack(victim, blow, Some(&mut used)));
        if had {
            Self::keep_weapon(m, used.loose);
        }
    }

    /// What `hit_block` effects of data packs' enchantments do where an arrow or trident
    /// landed. True when the weapon carries any.
    fn arrow_block_fx(&mut self, m: &mut Mob, owner: Option<Owner>, b: BlockHit) -> bool {
        let Some(w) = pj::weapon(m).filter(|w| enchant_fx::has_any(w)).cloned() else { return false };
        // `clampLocationWithin`: just inside the block that was hit.
        let e = 1.0e-5_f32 as f64;
        let at: [f64; 3] = std::array::from_fn(|k| b.pos[k].clamp(b.block[k] as f64 + e, b.block[k] as f64 + 1.0 - e));
        let state = self.bs(b.block);
        let mut used = InUse { owner: owner.map(|o| o.id), slot: None, loose: Some(w.clone()) };
        let id = m.id;
        self.lend(m, |s| s.hit_block_fx(&w, &mut used, id, at, state));
        Self::keep_weapon(m, used.loose);
        true
    }

    /// What effects left of the weapon of a shot. A trident is its own, and goes with it.
    fn keep_weapon(m: &mut Mob, left: Option<ItemStack>) {
        let left = left.filter(|w| !w.is_empty());
        if m.ty == ty::TRIDENT {
            match (&left, pj::proj_mut(m)) {
                (Some(w), Some(p)) => p.item = w.clone(),
                _ => m.removed = true,
            }
        }
        if let Some(p) = pj::proj_mut(m) {
            p.weapon = left;
        }
    }

    /// `Projectile.applyOnProjectileSpawned`: someone shot or threw the projectile `id`, which
    /// is now in the world, with (or as) `item`. Data packs' enchantments on the item and on
    /// the weapon it came from have their say.
    pub(super) fn shot_fx(&mut self, id: i32, item: &ItemStack) {
        if !enchant_fx::any() {
            return;
        }
        let Some((ty, p)) = self.mobs.list.get(&id).and_then(|m| Some((m.ty, pj::proj(m)?))) else { return };
        let owner = Some(p.owner_id).filter(|o| *o != 0);
        let weapon = p.weapon.clone().filter(|w| w.id != item.id);
        if ty == ty::TRIDENT && enchant_fx::has_any(item) {
            // `getLoyaltyFromItem`.
            let loyalty = self.fx_entity(What::TridentReturn, item, id, 0.0).map_or(0, |v| (v as i32).clamp(0, 127));
            if let Some(m) = self.mobs.list.get_mut(&id) {
                m.data.set_byte(meta::THROWN_TRIDENT_ID_LOYALTY, loyalty as u8);
            }
        }
        self.spawned_fx(&mut InUse { owner, slot: None, loose: Some(item.clone()) }, id);
        if let Some(w) = weapon.filter(enchant_fx::has_any) {
            let mut used = InUse { owner, slot: None, loose: Some(w) };
            self.spawned_fx(&mut used, id);
            if let Some(p) = self.mobs.list.get_mut(&id).and_then(|m| pj::proj_mut(m)) {
                p.weapon = used.loose.filter(|w| !w.is_empty());
            }
        }
    }

    /// The same for what a mob shot. Fireballs and the like come out of no item.
    pub(super) fn mob_shot_fx(&mut self, id: i32) {
        if !enchant_fx::any() {
            return;
        }
        let item = self.mobs.list.get(&id).filter(|m| matches!(pj::class(m.ty), Some(Class::Arrow | Class::Throwable | Class::Firework)));
        if let Some(item) = item.and_then(|m| pj::proj(m)).map(|p| p.item.clone()) {
            self.shot_fx(id, &item);
        }
    }

    /// `SoundEvents.BREEZE_DEFLECT`, at the breeze.
    fn breeze_deflect_sound(&mut self, t: Target) {
        let Some(b) = self.mobs.list.get(&t.id) else { return };
        let (source, entity) = (b.b.sound_source(b), b.t.bedrock);
        let (java, bedrock) = ("entity.breeze.deflect", "reflect");
        self.sound_from(None, b.id, b.pos, java, 1.0, 1.0, source);
        self.broadcast(Event::MobSound { java: "", bedrock, pos: b.pos, volume: 1.0, pitch: 1.0, source, entity, baby: false, block: 0 });
    }

    /// `ProjectileDeflection.REVERSE`: back the other way at half of `power`, turned around.
    fn deflect_reverse(m: &mut Mob, power: [f64; 3]) {
        let turn = 170.0 + m.rng.float() * 20.0;
        m.vel = [m.vel[0] * -power[0] * 0.5, m.vel[1] * -power[1] * 0.5, m.vel[2] * -power[2] * 0.5];
        m.yaw += turn;
        m.old_yaw += turn;
        m.mark_moved();
    }

    /// `Projectile.deflect` with `ProjectileDeflection.AIM_DEFLECT` at power 1: along `look`
    /// (unchanged without one), owned by `owner`. False when it refuses (a young wind charge).
    fn deflect_aim(o: &mut Mob, look: Option<[f64; 3]>, owner: Option<(i32, uuid::Uuid, bool)>, by_attack: bool) -> bool {
        if !pj::can_deflect(o) {
            return false;
        }
        if let Some(v) = look {
            o.vel = v;
            o.tracker.force = true;
            o.mark_moved();
        }
        pj::set_owner(o, owner);
        pj::on_deflection(o, by_attack);
        true
    }

    /// `Entity.getLookAngle` of a player or mob.
    fn look_of(&self, o: Owner) -> Option<[f64; 3]> {
        let (pitch, yaw) = if o.player {
            let p = self.players.get(&o.id)?;
            (p.snap.pos.pitch, p.snap.pos.yaw)
        } else {
            let m = self.mobs.list.get(&o.id)?;
            (m.pitch, m.yaw)
        };
        Some(mob::motion::view_vector(pitch, yaw))
    }

    /// `Player.deflectProjectile`: a player hitting a fireball or wind charge bats it the way
    /// they look and makes it theirs; hitting a shulker bullet breaks it. True when it was
    /// batted or broken (the attack ends there).
    pub(super) fn deflect_by_attack(&mut self, id: i32, target: i32) -> bool {
        if !self.players.get(&id).is_some_and(|p| p.alive() && p.gamemode != 3) {
            return false;
        }
        if self.mobs.list.get(&target).is_some_and(|o| o.ty == ty::SHULKER_BULLET && !o.removed) {
            return self.bullet_hurt(target);
        }
        let Some(p) = self.players.get(&id) else { return false };
        let (pitch, yaw, uuid, pos) = (p.snap.pos.pitch, p.snap.pos.yaw, p.snap.uuid, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        let Some(o) = self.mobs.list.get_mut(&target) else { return false };
        if o.removed || !pj::is_flown(o.ty) || !o.tagged("redirectable_projectile") {
            return false;
        }
        if !Self::deflect_aim(o, Some(mob::motion::view_vector(pitch, yaw)), Some((id, uuid, true)), true) {
            return false;
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.attack_ticker = 0;
        }
        let java = "entity.player.attack.nodamage";
        self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        true
    }

    /// `doPostHurtEffects`: a tipped arrow's potion (an eighth as long), a spectral arrow's glow.
    fn arrow_post_hurt(&mut self, m: &mut Mob, owner: Option<Owner>, t: Target) {
        let p = pj::proj(m).unwrap();
        let effects: Vec<crate::game::effect::Effect> = match m.ty {
            ty::SPECTRAL_ARROW => vec![crate::game::effect::Effect::new(crate::game::effect::GLOWING, p.duration, 0)],
            ty::ARROW => {
                let scale = match p.item.component("potion_duration_scale").and_then(|t| t.as_f64()) {
                    Some(s) => s as f32,
                    None if p.item.info().name == "tipped_arrow" => 0.125,
                    None => 1.0,
                };
                crate::game::effect::potion_effects(p.item.component("potion_contents"), scale)
            }
            _ => Vec::new(),
        };
        for e in effects {
            self.give_effect_by(m, owner.map(|o| o.id), t, e);
        }
    }

    /// An effect a projectile gives: from its owner, or itself if it has none
    /// (`Projectile.getEffectSource`).
    fn give_effect_by(&mut self, m: &mut Mob, owner: Option<i32>, t: Target, e: crate::game::effect::Effect) {
        match owner {
            // (Of mobs only plugins ask who it was.)
            None if t.player || self.plugins.wants(Ev::MobEffect) => {
                let id = m.id;
                self.lend(m, |s| s.give_effect(t, e, Some(id)));
            }
            _ => self.give_effect(t, e, owner),
        }
    }

    /// An effect on a player or a mob.
    pub(super) fn give_effect(&mut self, t: Target, e: crate::game::effect::Effect, source: Option<i32>) {
        if t.player {
            // (`isAffectedByPotions`: the dead are not.)
            if self.players.get(&t.id).is_some_and(|p| p.alive()) {
                self.add_effect_from(t.id, e, source);
            }
        } else {
            self.mob_takes_effect(t.id, e, source);
        }
    }

    fn fire_ticks_of(&self, t: Target) -> i32 {
        if t.player { self.players.get(&t.id).map_or(0, |p| p.env.fire) } else { self.mobs.list.get(&t.id).map_or(0, |m| m.fire_ticks) }
    }

    fn set_fire_ticks_of(&mut self, t: Target, v: i32) {
        if t.player {
            if let Some(p) = self.players.get_mut(&t.id) {
                p.env.fire = v;
            }
        } else if let Some(m) = self.mobs.list.get_mut(&t.id) {
            m.fire_ticks = v;
        }
    }

    /// `igniteForTicks`.
    fn ignite_target(&mut self, t: Target, ticks: i32, by: Option<i32>) {
        let lit = Some(super::plugin_fights::Lit::by(crate::plugin::FireCause::Shot, by));
        if let Some(p) = self.players.get_mut(&t.id).filter(|_| t.player) {
            super::environment::ignite_for(p, ticks, lit);
        } else if let Some(m) = self.mobs.list.get_mut(&t.id).filter(|_| !t.player) {
            mob::motion::ignite_for_ticks(m, ticks, lit);
        }
    }

    fn knockback_resistance(&self, t: Target) -> f64 {
        if t.player {
            self.players.get(&t.id).map_or(0.0, |p| p.attr(super::attribute::KNOCKBACK_RESISTANCE))
        } else {
            self.mobs.list.get(&t.id).map_or(0.0, |m| m.attr(mob::types_gen::attr::KNOCKBACK_RESISTANCE))
        }
    }

    /// `AbstractArrow.onHitBlock`: stick in, back off a hair, and go quiet.
    fn arrow_hit_block(&mut self, m: &mut Mob, b: BlockHit) {
        let v = m.vel;
        m.pos =
            [m.pos[0] - sign(v[0]) as f64 * 0.05_f32 as f64, m.pos[1] - sign(v[1]) as f64 * 0.05_f32 as f64, m.pos[2] - sign(v[2]) as f64 * 0.05_f32 as f64];
        m.vel = [0.0; 3];
        let sound = pj::proj(m).unwrap().sound;
        let pitch = 1.2 / (m.rng.float() * 0.2 + 0.9);
        self.sound_of(m, sound, 1.0, pitch);
        pj::set_in_ground(m, true);
        pj::set_crit(m, false);
        pj::set_pierce_level(m, 0);
        let p = pj::proj_mut(m).unwrap();
        p.shake = pj::SHAKE_TIME;
        if m.ty != ty::TRIDENT {
            let shakes = MobUpdate::BedrockEvent { id: m.id, event: ARROW_SHAKE, data: pj::SHAKE_TIME };
            self.show_at_once(m);
            self.broadcast(Event::MobUpdates(vec![shakes].into()));
        }
        let p = pj::proj_mut(m).unwrap();
        p.sound = "entity.arrow.hit";
        p.pierced = None;
        p.pierced_killed = None;
        if let Some(on) = b.aboard {
            self.stick_to(m, &on);
        }
    }

    // ---------- what projectiles do to blocks ----------

    /// `Projectile.mayInteract`: a player's projectile may where the player may, a mob's only
    /// with mob griefing on.
    fn projectile_may_interact(&self, owner: Option<Owner>, p: P) -> bool {
        match owner {
            Some(o) if o.player => self.may_interact(o.id, p),
            Some(_) => self.rules.bool("mob_griefing"),
            None => true,
        }
    }

    /// `Projectile.mayBreak`: impact projectiles break blocks while the game rule allows,
    /// unless an adventure mode player (or, with no owner, an adventure default game mode)
    /// or a mob without mob griefing threw them. An arrow whose item has a `can_break` that names
    /// the block may in any case.
    fn projectile_may_break(&self, m: &Mob, owner: Option<Owner>, at: P) -> bool {
        let named = || {
            let list = pj::proj(m).and_then(|p| p.can_break.as_deref());
            list.is_some() && super::special_items::preds_of(list).iter().any(|b| self.block_pred_at(b, at))
        };
        m.tagged("impact_projectiles")
            && self.rules.bool("projectiles_can_break_blocks")
            && (match owner {
                Some(o) if o.player => self.players.get(&o.id).is_some_and(|p| p.gamemode != 2),
                Some(_) => self.rules.bool("mob_griefing"),
                None => self.s.gamemode != 2,
            } || named())
    }

    /// `BlockBehaviour.onProjectileHit` of the blocks that react: target blocks give a signal,
    /// bells ring, amethyst chimes, big dripleaves tip, burning projectiles prime TNT and light
    /// campfires and candles, and impact projectiles break chorus flowers, decorated pots and
    /// (tridents only) pointed dripstone.
    fn projectile_hit_block(&mut self, m: &mut Mob, owner: Option<Owner>, b: BlockHit) {
        let p = b.block;
        let state = self.world.get_block(p[0], p[1], p[2]);
        // `isOnFire` (wither skulls never are).
        let burning = m.fire_ticks > 0 && !m.t.has(MobType::FIRE_IMMUNE) && m.ty != ty::WITHER_SKULL;
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        match kind::of(state) {
            Kind::Target => {
                let signal = self.target_hit(state, p, b.face, b.pos, pj::class(m.ty) == Some(Class::Arrow));
                if let Some(o) = owner.filter(|o| o.player) {
                    self.award_custom(o.id, crate::game::stats::custom::TARGET_HIT, 1);
                    self.adv_target_hit_later(o.id, m.id, signal);
                }
            }
            Kind::Bell => {
                self.bell_hit(state, p, b.face, b.pos[1] - p[1] as f64);
            }
            Kind::Tnt => {
                // (Only an arrow has an item that may name TNT.)
                let arrow = pj::proj(m).filter(|_| pj::class(m.ty) == Some(Class::Arrow)).map(|a| a.item.clone()).unwrap_or_default();
                let lights = |s: &Sim| owner.is_none_or(|o| !o.player || s.may_light_tnt(o.id, &arrow, p));
                if burning && self.projectile_may_interact(owner, p) && lights(self) && self.prime_tnt(p, owner.map(|o| o.id)) {
                    self.remove_block(p, false);
                }
            }
            _ => match crate::data::items::block_extra(kind::block(state)).class {
                "AmethystBlock" | "BuddingAmethystBlock" | "AmethystClusterBlock" => {
                    let pitch = 0.5 + fastrand::f32() * 1.2;
                    self.broadcast_near(
                        at,
                        16.0,
                        Event::Sound { java: "block.amethyst_block.chime", bedrock: "chime.amethyst_block", pos: at, volume: 1.0, pitch },
                    );
                    self.broadcast_near(at, 16.0, Event::LevelSound { pos: p.map(|c| c as f64), name: "hit", extra: 0, state, entity: "" });
                }
                "BigDripleafBlock" => self.dripleaf_tilt(state, p, "full", true),
                "CampfireBlock" | "CandleBlock" | "CandleCakeBlock" => {
                    // Candles ask nothing more; campfires want someone allowed to.
                    let campfire = super::campfire::is_campfire(registry().block_of(state).name);
                    if burning && super::campfire::can_light(state) && (!campfire || self.projectile_may_interact(owner, p)) {
                        self.set_block_flags(p, kind::set_bool(state, "lit", true), fl::ALL | fl::IMMEDIATE);
                        // (Java says nothing here, Mojang's Bedrock server does.)
                        let at = p.map(|c| c as f64 + 0.5);
                        self.broadcast_near(at, 16.0, Event::LevelSound { pos: p.map(f64::from), name: "ignite", extra: -1, state: 0, entity: "" });
                    }
                }
                "ChorusFlowerBlock" if self.projectile_may_interact(owner, p) && self.projectile_may_break(m, owner, p) => {
                    let id = m.id;
                    self.lend(m, |s| s.destroy_block_by(p, true, UPDATE_LIMIT, Some(id)));
                }
                "DecoratedPotBlock" if self.projectile_may_interact(owner, p) && self.projectile_may_break(m, owner, p) => {
                    self.set_block_flags(p, kind::set_bool(state, "cracked", true), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
                    // `destroy_block_by` spills the item the pot holds.
                    let id = m.id;
                    self.lend(m, |s| s.destroy_block_by(p, true, UPDATE_LIMIT, Some(id)));
                }
                _ if super::speleothem::kind_of(state).is_some()
                    && m.ty == ty::TRIDENT
                    && length(m.vel) > 0.6
                    && self.projectile_may_interact(owner, p)
                    && self.projectile_may_break(m, owner, p) =>
                {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
                _ => {}
            },
        }
    }

    // ---------- tridents ----------

    /// `ThrownTrident.tick`'s loyalty part. False when the trident is gone.
    fn trident_return(&mut self, m: &mut Mob, owner: Option<Owner>) -> bool {
        let p = pj::proj(m).unwrap();
        if p.in_ground_time > 4 {
            pj::proj_mut(m).unwrap().dealt_damage = true;
        }
        let loyalty = m.data.byte(meta::THROWN_TRIDENT_ID_LOYALTY) as f64;
        let p = pj::proj(m).unwrap();
        if loyalty <= 0.0 || !(p.dealt_damage || p.no_physics) {
            return true;
        }
        let Some(o) = owner else { return true };
        // (In another dimension too: it flies to where they would be in this one.)
        self.reach_doer(Some(o.id));
        let p = pj::proj(m).unwrap();
        let alive = if o.player {
            self.players.get(&o.id).is_some_and(|pl| pl.alive() && pl.gamemode != 3)
        } else {
            self.mobs.list.get(&o.id).is_some_and(|om| om.alive())
        };
        if !alive {
            if p.pickup == Pickup::Allowed {
                let stack = p.item.clone();
                let pos = [m.pos[0], m.pos[1] + 0.1, m.pos[2]];
                self.spawn_entity(pos, [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1], Body::Item { stack, pickup_delay: 10 });
            }
            m.removed = true;
            return false;
        }
        let (eye, width) = if o.player {
            let pl = &self.players[&o.id];
            (pl.eye(), pl.width())
        } else {
            let om = &self.mobs.list[&o.id];
            ([om.pos[0], om.pos[1] + om.eye_height(), om.pos[2]], om.bb().max[0] - om.bb().min[0])
        };
        let to = [eye[0] - m.pos[0], eye[1] - m.pos[1], eye[2] - m.pos[2]];
        if !o.player && length(to) < width + 1.0 {
            m.removed = true;
            return false;
        }
        pj::set_no_physics(m, true);
        m.pos[1] += to[1] * 0.015 * loyalty;
        let accel = 0.05 * loyalty;
        let l = length(to).max(1.0e-4);
        m.vel = [m.vel[0] * 0.95 + to[0] / l * accel, m.vel[1] * 0.95 + to[1] / l * accel, m.vel[2] * 0.95 + to[2] / l * accel];
        if pj::proj(m).unwrap().return_ticks == 0 {
            self.sound_of(m, "item.trident.return", 10.0, 1.0);
        }
        pj::proj_mut(m).unwrap().return_ticks += 1;
        true
    }

    /// `ThrownTrident.onHitEntity`: 8 damage (Impaling more against water mobs), then it
    /// bounces back up.
    fn trident_hit_entity(&mut self, m: &mut Mob, owner: Option<Owner>, t: Target) {
        let item = pj::proj(m).unwrap().item.clone();
        let blow = Damage { direct: Some(m.id), attacker: owner.map(|o| o.id).or(Some(m.id)), ..Damage::of(DamageKind::Trident) };
        let fx = enchant_fx::has_any(&item);
        let mut dmg = 8.0f32;
        if fx {
            let victim = self.whole(t.id);
            dmg = self.lend(m, |s| s.fx_blow(What::Damage, &item, victim, &blow, dmg)).unwrap_or(dmg);
        }
        let impaling = item.enchantment("impaling");
        if impaling > 0 && !t.player && self.mobs.list.get(&t.id).is_some_and(|tm| tm.tagged("sensitive_to_impaling")) {
            dmg += 2.5 * impaling as f32;
        }
        pj::proj_mut(m).unwrap().dealt_damage = true;
        let hurt = self.projectile_hurt(m, owner, t, DamageKind::Trident, dmg, [0.0; 3]);
        if hurt {
            // `doPostAttackEffectsWithItemSource`: channeling.
            self.channeling_attack(&item, owner.filter(|o| o.player).map(|o| o.id), t.pos);
            self.shot_struck(m, t, &blow);
            if fx {
                let knock = self.lend(m, |s| s.fx_blow(What::Knockback, &item, t.id, &blow, 0.0)).unwrap_or(0.0);
                let push = self.punch(m.vel, t, knock);
                self.shove(t, push);
            }
            self.arrow_post_hurt(m, owner, t);
        }
        if !self.projectile_side_effects(t, hurt) {
            return;
        }
        self.sound_of(m, "item.trident.hit", 1.0, 1.0);
        // `deflect(REVERSE, ..., (0.02, 0.2, 0.02))`.
        Self::deflect_reverse(m, [0.02, 0.2, 0.02]);
    }

    /// `Entity.projectileReceivesSideEffectsOnHit` for what an arrow or trident hit.
    fn projectile_side_effects(&self, t: Target, hurt: bool) -> bool {
        if t.player {
            return true;
        }
        self.mobs.list.get(&t.id).is_none_or(|tm| tm.b.projectile_side_effects(tm, hurt))
    }

    // ---------- thrown items ----------

    /// `ThrowableProjectile.tick`: gravity and drag first, then the move and its hit.
    fn throwable_tick(&mut self, m: &mut Mob) {
        let owner = self.owner_of(m);
        if m.ty == ty::ENDER_PEARL && !self.pearl_owner_alive(m) {
            m.removed = true;
            return;
        }
        if pj::proj(m).is_some_and(|p| p.first_tick) {
            self.thrown_in_bubbles(m);
        }
        if !m.no_gravity {
            m.vel[1] -= gravity(m.ty);
        }
        let k = if pj::proj(m).is_some_and(|p| p.in_water) { 0.8_f32 as f64 } else { 0.99_f32 as f64 };
        m.vel = [m.vel[0] * k, m.vel[1] * k, m.vel[2] * k];
        // `ProjectileUtil.getHitResultOnMoveVector`.
        let from = m.pos;
        let mut to = add(from, m.vel);
        let mut hit = self.clip_way(m, from, to).map(Hit::Block);
        if let Some(h) = hit {
            to = h.pos();
        }
        if let Some((t, at)) = self.nearest_entity_hit(m, owner, from, to) {
            hit = Some(Hit::Entity(t, at));
        }
        m.pos = hit.map_or(to, |h| h.pos());
        let way = Move::straight(from, m.pos);
        self.projectile_block_effects(m, way);
        // `updateRotation`.
        let v = m.vel;
        let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
        m.pitch = lerp_rotation(m.pitch, angle_of(v[1], sd));
        m.yaw = lerp_rotation(m.yaw, angle_of(v[0], v[2]));
        m.head_yaw = m.yaw;
        self.projectile_tick_tail(m, owner);
        if let Some(h) = hit {
            if !m.removed {
                self.hit_target_or_deflect(m, owner, h);
            }
        }
        if m.ty == ty::ENDER_PEARL {
            self.pearl_ticket(m, from);
        }
    }

    // ---------- wind charges, fireballs, wither skulls, dragon fireballs ----------

    /// `AbstractHurtingProjectile.tick`: speed up along the motion (none for wind charges),
    /// slow down by the inertia, fly straight, turn towards the motion, hit.
    fn hurting_tick(&mut self, m: &mut Mob) {
        let owner = self.owner_of(m);
        let wind = matches!(m.ty, ty::WIND_CHARGE | ty::BREEZE_WIND_CHARGE);
        // `applyInertia`: wind charges keep their speed in water too; blue wither skulls
        // slow down quickly.
        let p = pj::proj(m).unwrap();
        let inertia = if wind {
            1.0
        } else if p.in_water {
            0.8_f32 as f64
        } else if pj::is_dangerous(m) {
            0.73_f32 as f64
        } else {
            0.95_f32 as f64
        };
        let accel = p.acceleration;
        let len = length(m.vel);
        let n = if len < 1.0e-5 { [0.0; 3] } else { [m.vel[0] / len, m.vel[1] / len, m.vel[2] / len] };
        let v: [f64; 3] = std::array::from_fn(|a| (m.vel[a] + n[a] * accel) * inertia);
        // (`setDeltaMovement` takes no speed without an end.)
        if v.iter().all(|c| c.is_finite()) {
            m.vel = v;
        }
        let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        if !self.world.is_loaded(ChunkPos { x: bp[0] >> 4, z: bp[2] >> 4 }) {
            m.removed = true;
            return;
        }
        // `killIfTooHigh`: wind charges burst, large fireballs and wither skulls explode on
        // their way out.
        if bp[1] > self.dim().max_y() - 1 + 30 {
            match m.ty {
                _ if wind => self.wind_burst(m, owner, m.pos),
                ty::FIREBALL => self.fireball_explode(m, owner),
                ty::WITHER_SKULL => self.skull_explode(m, owner),
                _ => {}
            }
            m.removed = true;
            return;
        }
        let from = m.pos;
        let mut to = add(from, m.vel);
        let mut hit = self.clip_way(m, from, to).map(Hit::Block);
        if let Some(h) = hit {
            to = h.pos();
        }
        if let Some((t, at)) = self.nearest_entity_hit(m, owner, from, to) {
            hit = Some(Hit::Entity(t, at));
        }
        rotate_towards_movement(m, 0.2);
        m.pos = hit.map_or(to, |h| h.pos());
        let way = Move::straight(from, m.pos);
        self.projectile_block_effects(m, way);
        self.projectile_tick_tail(m, owner);
        if let Some(p) = pj::proj_mut(m) {
            p.no_deflect = (p.no_deflect - 1).max(0);
        }
        // `shouldBurn`: fireballs burn as they fly (`igniteForSeconds(1)`).
        if pj::is_fireball(m.ty) {
            mob::motion::ignite_for_ticks(m, 20, None);
        }
        if let Some(h) = hit {
            if !m.removed {
                self.hit_target_or_deflect(m, owner, h);
            }
        }
    }

    /// What a hurting projectile does when it hits (`onHitEntity`, `onHitBlock`, `onHit`),
    /// after which it is gone.
    fn hurting_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match m.ty {
            ty::WIND_CHARGE | ty::BREEZE_WIND_CHARGE => self.wind_hit(m, owner, hit),
            ty::FIREBALL => {
                // `LargeFireball`: 6 damage to what it hit, then the blast (fiery with mob griefing).
                if let Hit::Entity(t, _) = hit {
                    let kind = if owner.is_some() { DamageKind::Fireball } else { DamageKind::UnattributedFireball };
                    self.projectile_hurt(m, owner, t, kind, 6.0, [0.0; 3]);
                }
                self.fireball_explode(m, owner);
            }
            ty::SMALL_FIREBALL => self.small_fireball_hit(m, owner, hit),
            ty::WITHER_SKULL => {
                if let Hit::Entity(t, _) = hit {
                    self.skull_hit_entity(m, owner, t);
                }
                self.skull_explode(m, owner);
            }
            ty::DRAGON_FIREBALL => self.dragon_breath(m, owner),
            _ => {}
        }
        m.removed = true;
    }

    /// `AbstractWindCharge.onHitEntity` / `onHitBlock`: 1 damage to an entity and a burst
    /// where it is, or a burst a quarter block out from the face it hit.
    fn wind_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match hit {
            Hit::Entity(t, _) => {
                self.projectile_hurt(m, self.alive_at_all(owner), t, DamageKind::WindCharge, 1.0, [0.0; 3]);
                self.wind_burst(m, owner, m.pos);
            }
            Hit::Block(b) => {
                let (dx, dy, dz) = crate::game::place::DIRS[b.face as usize];
                let at = [b.pos[0] + dx as f64 * 0.25, b.pos[1] + dy as f64 * 0.25, b.pos[2] + dz as f64 * 0.25];
                self.wind_burst(m, owner, at);
            }
        }
    }

    /// `LargeFireball.explode`: a blast of its explosion power that sets fires and breaks
    /// blocks only with mob griefing (whoever shot it).
    fn fireball_explode(&mut self, m: &mut Mob, owner: Option<Owner>) {
        let power = pj::proj(m).map_or(1, |p| p.explosion_power) as f32;
        let grief = self.rules.bool("mob_griefing");
        let (at, id) = (m.pos, m.id);
        self.lend(m, |s| s.explode(at, power, grief, super::explosion::Interaction::Mob, Some(id), owner.map(|o| o.id)));
    }

    /// `SmallFireball.onHitEntity` / `onHitBlock`: sets what it hit on fire for 5 seconds
    /// with 5 damage (no fire if that did not hurt), or lights the space in front of the face
    /// it hit (a mob's only with mob griefing).
    fn small_fireball_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        match hit {
            Hit::Entity(t, _) => {
                let before = self.fire_ticks_of(t);
                self.ignite_target(t, 100, owner.map(|o| o.id));
                let kind = if owner.is_some() { DamageKind::Fireball } else { DamageKind::UnattributedFireball };
                if !self.projectile_hurt(m, owner, t, kind, 5.0, [0.0; 3]) {
                    self.set_fire_ticks_of(t, before);
                }
            }
            Hit::Block(b) => {
                // (No fire beside a moving structure: it would hang in the air.)
                if b.aboard.is_some() || owner.is_some_and(|o| !o.player) && !self.rules.bool("mob_griefing") {
                    return;
                }
                let (dx, dy, dz) = crate::game::place::DIRS[b.face as usize];
                let at = [b.block[0] + dx, b.block[1] + dy, b.block[2] + dz];
                if crate::data::behavior::air(self.world.get_block(at[0], at[1], at[2])) {
                    let fire = self.fire_state_at(at);
                    self.set_block_flags(at, fire, 3);
                }
            }
        }
    }

    /// `WitherSkull.onHitEntity`: 8 damage from a living owner (who heals 5 on a kill), else
    /// 5 magic damage; then Wither II for 10 seconds on normal, 40 on hard.
    fn skull_hit_entity(&mut self, m: &mut Mob, owner: Option<Owner>, t: Target) {
        let hurt = match self.alive_at_all(owner) {
            Some(o) => {
                let hurt = self.projectile_hurt(m, owner, t, DamageKind::WitherSkull, 8.0, [0.0; 3]);
                let alive = if t.player { self.players.get(&t.id).is_some_and(|p| p.alive()) } else { self.mobs.list.get(&t.id).is_some_and(|tm| tm.alive()) };
                if hurt && !alive {
                    if o.player {
                        if let Some(p) = self.players.get_mut(&o.id).filter(|p| p.alive()) {
                            p.health = (p.health + 5.0).min(p.max_health());
                            p.health_dirty = true;
                        }
                    } else if let Some(om) = self.mobs.list.get_mut(&o.id) {
                        combat::heal(om, 5.0);
                    }
                }
                hurt
            }
            None => self.projectile_hurt(m, None, t, DamageKind::Magic, 5.0, [0.0; 3]),
        };
        let living = t.player || self.mobs.list.get(&t.id).is_some_and(|tm| tm.t.has(MobType::LIVING));
        let seconds = match self.s.difficulty {
            2 => 10,
            3 => 40,
            _ => 0,
        };
        if hurt && living && seconds > 0 {
            self.give_effect_by(m, owner.map(|o| o.id), t, crate::game::effect::Effect::new(crate::game::effect::WITHER, 20 * seconds, 1));
        }
    }

    /// `WitherSkull.explode`: a blast of 1 without fire (a blue skull's breaks more).
    fn skull_explode(&mut self, m: &mut Mob, owner: Option<Owner>) {
        let special = super::explosion::Special { wither: pj::is_dangerous(m), ..Default::default() };
        let (id, at) = (m.id, m.pos);
        self.lend(m, |s| s.explode_ext(at, 1.0, false, super::explosion::Interaction::Mob, Some(id), owner.map(|o| o.id), special));
    }

    /// `DragonFireball.onHit`: a cloud of dragon's breath (instant damage II), on the first
    /// living entity within 4 blocks if there is one.
    fn dragon_breath(&mut self, m: &Mob, owner: Option<Owner>) {
        let mut at = m.pos;
        for t in self.living_in(&grow3(&m.bb(), 4.0, 2.0, 4.0)) {
            if dist2(m.pos, t.pos) < 16.0 {
                at = t.pos;
                break;
            }
        }
        let p = pj::proj(m).unwrap();
        // `cloud.setOwner` only takes a living owner.
        let owner = self.alive_at_all(owner).and_then(|o| p.owner.map(|u| (u, o.id)));
        let cloud = cl::dragon_breath(at, owner);
        let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        // Level event 2006 (the splash and its sound; Bedrock shows ender eye particles and
        // plays an explosion, as Geyser does).
        let data = if m.silent { -1 } else { 1 };
        self.broadcast_near(m.pos, 64.0, Event::LevelEvent { x: bp[0], y: bp[1], z: bp[2], java: 2006, bedrock: 2003, data });
        if !m.silent {
            self.broadcast_near(m.pos, 16.0, Event::Sound { java: "", bedrock: "explode", pos: m.pos, volume: 1.0, pitch: 1.0 });
        }
        self.add_mob(cloud);
    }

    /// `WindCharge.explode` / `BreezeWindCharge.explode`: a blast of 1.2 (a breeze's 3) that
    /// pushes and triggers blocks but hurts nothing.
    fn wind_burst(&mut self, m: &Mob, owner: Option<Owner>, at: [f64; 3]) {
        let (power, blast) = if m.ty == ty::WIND_CHARGE { (1.2, Blast::WindCharge) } else { (3.0, Blast::BreezeWindCharge) };
        let special = super::explosion::Special { blast, silent: m.silent, ..Default::default() };
        self.explode_ext(at, power, false, super::explosion::Interaction::Trigger, Some(m.id), owner.map(|o| o.id), special);
    }

    /// Java players nearby are told of a thing that is gone in the tick it came, thrown at a
    /// wall right before its thrower, or they would never see its bits.
    fn show_at_once(&mut self, m: &Mob) {
        for w in self.watchers() {
            if !w.java || !w.sees(m.t.tracking as i32, m.old_pos) || m.seen_by.as_ref().is_some_and(|by| !by.contains(&w.uuid)) {
                continue;
            }
            let seen = self.mobs.seen.entry(w.id).or_default();
            if let Err(at) = seen.binary_search(&m.id) {
                seen.insert(at, m.id);
                let first = mob::track::MobSpawn { pos: m.old_pos, ..mob::track::spawn(m) };
                if let Some(p) = self.players.get(&w.id) {
                    p.send(Event::MobsShown(vec![first]));
                }
            }
        }
    }

    /// Entity event 3 of thrown items: the bits of a broken snowball, egg or ice ball.
    fn thrown_item_breaks(&mut self, m: &Mob, pos: [f64; 3]) {
        self.show_at_once(m);
        self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id: m.id, event: 3 }].into()));
        if let Some(p) = pj::proj(m) {
            let item = p.item.clone();
            self.broadcast_near(pos, 64.0, Event::BedrockItemBreak { pos, item });
        }
    }

    /// What a thrown item does when it hits (`onHitEntity`, `onHitBlock`, `onHit`).
    fn throwable_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        if let Hit::Entity(t, _) = hit {
            let dmg = match m.ty {
                // Snowballs only hurt blazes.
                ty::SNOWBALL => {
                    if !t.player && self.mobs.list.get(&t.id).is_some_and(|tm| tm.t.name == "blaze") {
                        3.0
                    } else {
                        0.0
                    }
                }
                _ if m.t.name == "ice_ball" => (length(m.vel) as f32 * 1.3).clamp(0.0, 2.1474836E9).ceil(),
                _ => 0.0,
            };
            if (matches!(m.ty, ty::SNOWBALL | ty::EGG | ty::ENDER_PEARL) || m.t.name == "ice_ball") && self.projectile_hurt(m, owner, t, DamageKind::Thrown, dmg, [0.0; 3]) && dmg > 0.0 {
                // `ThrowableBallProjectile.onHitEntity`: the ball is the weapon.
                let d = Damage { direct: Some(m.id), attacker: owner.map(|o| o.id), ..Damage::of(DamageKind::Thrown) };
                self.thorns(t.id, d.attacker);
                self.shot_struck(m, t, &d);
            }
        }
        let pos = hit.pos();
        match m.ty {
            ty::SNOWBALL | ty::EGG => {
                let mut n = 0;
                if m.ty == ty::EGG {
                    if m.rng.int(8) == 0 {
                        n = if m.rng.int(32) == 0 { 4 } else { 1 };
                    }
                    n = self.plugin_hatch(m, owner.map(|o| o.id), n);
                }
                if n > 0 && pj::proj(m).is_some() {
                    let item = pj::proj(m).unwrap().item.info().name;
                    for _ in 0..n {
                        if !self.hatch_chick(m.pos, m.yaw, item) {
                            break;
                        }
                    }
                }
                self.thrown_item_breaks(m, pos);
                m.removed = true;
            }
            ty::ENDER_PEARL => {
                self.pearl_teleport(m);
                m.removed = true;
            }
            ty::SPLASH_POTION | ty::LINGERING_POTION => {
                self.potion_hit(m, owner, hit);
                m.removed = true;
            }
            ty::EXPERIENCE_BOTTLE => {
                let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
                self.broadcast(Event::LevelEvent { x: bp[0], y: bp[1], z: bp[2], java: 2002, bedrock: 0, data: -13083194 });
                if !m.silent {
                    self.broadcast(Event::LevelEvent { x: bp[0], y: bp[1], z: bp[2], java: 1053, bedrock: 0, data: 0 });
                }
                self.bottle_breaks(m, pos, -13083194);
                let amount = 3 + m.rng.int(5) + m.rng.int(5);
                let dir = match hit {
                    Hit::Block(b) => crate::game::place::DIRS.get(b.face as usize).map_or([0.0; 3], |d| [d.0 as f64, d.1 as f64, d.2 as f64]),
                    Hit::Entity(..) => [-m.vel[0], -m.vel[1], -m.vel[2]],
                };
                self.award_xp_towards(pos, dir, amount);
                m.removed = true;
            }
            _ => {
                if m.t.name == "ice_ball" {
                    self.thrown_item_breaks(m, pos);
                    if !m.silent {
                        let pitch = 0.4 / (fastrand::f32() * 0.4 + 0.8);
                        self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.ice_ball.break", bedrock: "", pos, volume: 0.5, pitch });
                    }
                    self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "land", extra: -1, state: 0, entity: "minecraft:ice_ball" });
                }
                m.removed = true;
            }
        }
    }

    /// `AbstractThrownPotion.onHit`: water douses fire and burning or water-hating
    /// entities; a splash potion's effects reach those within 4 blocks, weaker further away;
    /// then the splash (instant potions have their own particles).
    fn potion_hit(&mut self, m: &mut Mob, owner: Option<Owner>, hit: Hit) {
        let item = pj::proj(m).unwrap().item.clone();
        let contents = item.component("potion_contents");
        let is = |tag: &str| crate::game::effect::potion_is(contents, tag);
        let thrower = owner.map(|o| o.id);
        // `onHitBlock`: #douses_fire (water) puts out fire, candles and campfires around.
        if let (Hit::Block(b), true) = (hit, is("minecraft:douses_fire")) {
            let (dx, dy, dz) = crate::game::place::DIRS[b.face as usize];
            let at = [b.block[0] + dx, b.block[1] + dy, b.block[2] + dz];
            self.douse_fire(at, m.id, thrower);
            self.douse_fire([at[0] - dx, at[1] - dy, at[2] - dz], m.id, thrower);
            for (hx, hz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                self.douse_fire([at[0] + hx, at[1], at[2] + hz], m.id, thrower);
            }
        }
        let attacker = owner.map(|o| o.id);
        let bb = m.bb();
        let around = grow3(&bb, 4.0, 2.0, 4.0);
        // `affectEntitiesAround`: water hurts endermen, blazes, snow golems and striders and
        // puts out anything burning.
        let (hurts, puts_out) = (is("minecraft:hurts_water_sensitive_entities"), is("minecraft:extinguishes_entities"));
        if hurts || puts_out {
            let melts = |s: &Sim, t: &Target| hurts && !t.player && s.mobs.list.get(&t.id).is_some_and(|tm| tm.b.sensitive_to_water(tm));
            let mut wet = self.living_in(&around);
            wet.retain(|t| dist2(m.pos, t.pos) < 16.0 && (melts(self, t) || puts_out && self.fire_ticks_of(*t) > 0));
            let all: Vec<_> = wet.iter().map(|&t| (t, 1.0)).collect();
            if let Some(now) = self.plugin_splash(m, Some(&item), thrower, &[], &all) {
                wet.retain(|t| now.iter().any(|&(id, _)| id == t.id));
            }
            for t in wet {
                if melts(self, &t) {
                    let d = Damage { kind: DamageKind::IndirectMagic, attacker, direct: Some(m.id), pos: Some(m.pos), breach: 0 };
                    self.with_mob_by(t.id, d.attacker, |mm, cx| combat::hurt_by_potion(mm, cx, d, 1.0, true));
                }
                if puts_out && self.fire_ticks_of(t) > 0 {
                    self.set_fire_ticks_of(t, 0);
                }
            }
        }
        if is("minecraft:rehydrates_axolotls") {
            for t in self.living_in(&around) {
                if let Some(a) = self.mobs.list.get_mut(&t.id).filter(|a| a.ty == ty::AXOLOTL) {
                    mob::kinds::axolotl::rehydrate(a);
                }
            }
        }
        let effects = crate::game::effect::potion_effects(contents, 1.0);
        if m.ty == ty::SPLASH_POTION && !effects.is_empty() {
            let at = hit.pos();
            let moved = Aabb {
                min: add(bb.min, [at[0] - m.pos[0], at[1] - m.pos[1], at[2] - m.pos[2]]),
                max: add(bb.max, [at[0] - m.pos[0], at[1] - m.pos[1], at[2] - m.pos[2]]),
            };
            let duration_scale = item.component("potion_duration_scale").and_then(|t| t.as_f64()).unwrap_or(1.0);
            let margin = Self::margin(m);
            let mut reached = Vec::new();
            for t in self.living_in(&grow3(&moved, 4.0, 2.0, 4.0)) {
                if !t.player && self.mobs.list.get(&t.id).is_some_and(|tm| tm.t.name == "armor_stand") {
                    continue;
                }
                let d = box_dist2(&moved, &grow(&t.bb, margin));
                if d < 16.0 {
                    reached.push((t, 1.0 - d.sqrt() / 4.0));
                }
            }
            let now = self.plugin_splash(m, Some(&item), thrower, &effects, &reached);
            for (t, scale) in reached {
                let Some(scale) = strength_of(&now, &t, scale) else { continue };
                for e in &effects {
                    if crate::game::effect::is_instant(e.id) {
                        self.splash_instant(t, e.id, e.amplifier, scale, m, attacker);
                    } else {
                        let mut e = e.clone();
                        // (`mapDuration`: what never ends does not end sooner, either.)
                        if e.duration > 0 {
                            e.duration = (scale * e.duration as f64 * duration_scale + 0.5) as i32;
                        }
                        e.hidden = None;
                        if e.duration > 20 || e.duration == -1 {
                            self.give_effect_by(m, thrower, t, e);
                        }
                    }
                }
            }
        }
        // `ThrownLingeringPotion.onHitAsPotion`: a cloud where the entity hit stands, or here.
        if m.ty == ty::LINGERING_POTION && !effects.is_empty() {
            let at = match hit {
                Hit::Entity(t, _) => t.pos,
                Hit::Block(_) => m.pos,
            };
            let by = self.alive_at_all(owner).and_then(|o| pj::proj(m).and_then(|p| p.owner).map(|u| (u, o.id)));
            self.add_mob(cl::lingering(at, by, &item));
        }
        let bp = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        let color = pj::potion_color(contents).unwrap_or(-13083194);
        let instant = crate::game::effect::potion_is_instant(contents);
        let (particles, sound) = if instant { (2007, 1054) } else { (2002, 1053) };
        self.broadcast(Event::LevelEvent { x: bp[0], y: bp[1], z: bp[2], java: particles, bedrock: 0, data: color });
        if !m.silent {
            self.broadcast(Event::LevelEvent { x: bp[0], y: bp[1], z: bp[2], java: sound, bedrock: 0, data: 0 });
        }
        self.bottle_breaks(m, hit.pos(), color);
        if m.ty == ty::SPLASH_POTION {
            let (pos, item) = (hit.pos(), pj::proj(m).map(|p| p.item.clone()).unwrap_or_default());
            self.broadcast_near(pos, 64.0, Event::BedrockItemBreak { pos, item });
        }
    }

    /// A thrown bottle breaks for Bedrock players: the splash and its glass are one level
    /// event, and it lands with a sound of its kind.
    fn bottle_breaks(&self, m: &Mob, pos: [f64; 3], color: i32) {
        self.broadcast_near(pos, 64.0, Event::BedrockLevelEvent { pos: pos.map(|v| v as f32), id: 2002, data: color });
        if !m.silent {
            self.broadcast_near(pos, 64.0, Event::LevelSound { pos, name: "land", extra: -1, state: 0, entity: m.t.bedrock });
        }
    }

    /// `AreaEffectCloud.serverTick`: wait, shrink, and every 5 ticks give the potion to the
    /// living entities inside the radius that it has not affected lately (instant effects at
    /// half strength), shrinking or shortening with each one.
    fn cloud_tick(&mut self, m: &mut Mob) {
        self.projectile_base_tick(m);
        let tick = m.age as i32;
        let Some(c) = cl::cloud(m).filter(|_| !m.removed) else { return };
        if c.duration != -1 && tick - c.wait_time >= c.duration {
            m.removed = true;
            return;
        }
        let should_wait = tick < c.wait_time;
        let per_tick = c.radius_per_tick;
        if cl::waiting(m) != should_wait {
            cl::set_waiting(m, should_wait);
        }
        if should_wait {
            return;
        }
        let mut radius = cl::radius(m);
        if per_tick != 0.0 {
            radius += per_tick;
            if radius < 0.5 {
                m.removed = true;
                return;
            }
            cl::set_radius(m, radius);
        }
        if tick % 5 != 0 {
            return;
        }
        let c = cl::cloud_mut(m).unwrap();
        c.victims.retain(|&(_, until)| tick < until);
        let effects = crate::game::effect::potion_effects(c.potion.as_ref(), c.duration_scale);
        if effects.is_empty() {
            c.victims.clear();
            return;
        }
        let owner = self.cloud_owner(m);
        let takes = |s: &Sim, t: &Target| {
            t.player || s.mobs.list.get(&t.id).is_some_and(|tm| tm.t.name != "armor_stand" && effects.iter().any(|e| combat::can_be_affected(tm, e)))
        };
        let around = self.living_in(&m.bb());
        let now = self.plugins.wants(Ev::Splash).then(|| {
            let old = &cl::cloud(m).unwrap().victims;
            let near = |t: &Target| (t.pos[0] - m.pos[0]).powi(2) + (t.pos[2] - m.pos[2]).powi(2) <= (radius * radius) as f64;
            let news = around.iter().filter(|t| near(t) && takes(self, t) && !old.iter().any(|v| v.0 == t.id));
            let news: Vec<_> = news.map(|&t| (t, 1.0)).collect();
            self.plugin_splash(m, None, owner, &effects, &news)
        });
        let now = now.flatten();
        if m.removed {
            return;
        }
        for t in around {
            if !takes(self, &t) {
                continue;
            }
            let (xd, zd) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
            let c = cl::cloud_mut(m).unwrap();
            if c.victims.iter().any(|v| v.0 == t.id) {
                continue;
            }
            if xd * xd + zd * zd > (radius * radius) as f64 {
                continue;
            }
            c.victims.push((t.id, tick + c.reapplication_delay));
            let (on_use, duration_on_use) = (c.radius_on_use, c.duration_on_use);
            let Some(strength) = strength_of(&now, &t, 1.0) else { continue };
            for e in &effects {
                if crate::game::effect::is_instant(e.id) {
                    self.splash_instant(t, e.id, e.amplifier, 0.5 * strength, m, owner);
                } else {
                    let mut e = e.clone();
                    if strength != 1.0 && e.duration > 0 {
                        e.duration = (strength * e.duration as f64 + 0.5) as i32;
                    }
                    self.give_effect_by(m, None, t, e);
                }
            }
            if on_use != 0.0 {
                radius += on_use;
                if radius < 0.5 {
                    m.removed = true;
                    return;
                }
                cl::set_radius(m, radius);
            }
            let c = cl::cloud_mut(m).unwrap();
            if duration_on_use != 0 && c.duration != -1 {
                c.duration += duration_on_use;
                if c.duration <= 0 {
                    m.removed = true;
                    return;
                }
            }
        }
    }

    /// A cloud's owner (`getOwner`), as an entity id: a player in any dimension, or a mob of this
    /// one.
    fn cloud_owner(&mut self, m: &mut Mob) -> Option<i32> {
        let uuid = cl::cloud(m)?.owner?;
        let mob = || self.mobs.list.by_uuid(uuid).filter(|id| self.mobs.list.get(id).is_some_and(|o| !o.removed));
        let found = self.body_by_uuid(uuid).or_else(mob);
        cl::cloud_mut(m).unwrap().owner_id = found.unwrap_or(0);
        found
    }

    /// `HealOrHarmMobEffect.applyInstantenousEffect` scaled by distance (and saturation,
    /// which is not).
    fn splash_instant(&mut self, t: Target, id: u8, amp: u8, scale: f64, by: &mut Mob, attacker: Option<i32>) {
        use crate::game::effect::{INSTANT_DAMAGE, INSTANT_HEALTH, SATURATION};
        let undead = !t.player && self.mobs.list.get(&t.id).is_some_and(|tm| tm.tagged("inverted_healing_and_harm"));
        let heal = (scale * crate::game::effect::heal_amount(amp) as f64 + 0.5) as i32 as f32;
        let harm = (scale * crate::game::effect::harm_amount(amp) as f64 + 0.5) as i32 as f32;
        match (id, undead) {
            (INSTANT_HEALTH, false) | (INSTANT_DAMAGE, true) => {
                if t.player {
                    self.heal_player(t.id, heal, crate::plugin::HealCause::Healing);
                } else {
                    self.with_mob(t.id, |mm, _| combat::heal(mm, heal));
                }
            }
            (INSTANT_HEALTH, true) | (INSTANT_DAMAGE, false) => {
                if t.player {
                    let from = super::shield::DamageFrom { shot: Some(by.id), ..super::shield::DamageFrom::at(by.pos, None) };
                    self.lend(by, |s| {
                        s.eng.damage_from = Some(from);
                        s.note_direct_of(from.shot.unwrap_or_default()); // what the death message names if nobody threw it
                        s.hurt(t.id, harm, DamageKind::IndirectMagic, attacker, 0.0);
                    });
                } else {
                    let d = Damage { kind: DamageKind::IndirectMagic, attacker, direct: Some(by.id), pos: Some(by.pos), breach: 0 };
                    let contents = pj::proj(by).and_then(|p| p.item.component("potion_contents"));
                    let like_water = crate::game::effect::potion_is(contents, "minecraft:hurts_water_sensitive_entities");
                    self.with_mob_by(t.id, attacker, |mm, cx| combat::hurt_by_potion(mm, cx, d, harm, like_water));
                }
            }
            (SATURATION, _) if t.player => self.apply_now_or_add(t.id, crate::game::effect::Effect::new(SATURATION, 1, amp)),
            _ => {}
        }
    }

    /// `AbstractThrownPotion.douseFire`.
    fn douse_fire(&mut self, p: [i32; 3], potion: i32, owner: Option<i32>) {
        let [x, y, z] = p;
        let state = self.world.get_block(x, y, z);
        let r = registry();
        let posf = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
        if in_block_tag("fire", state) {
            self.set_block(x, y, z, 0, true);
            self.broadcast(Event::BlockBroken { by: 0, x, y, z, state });
            self.game_event_at(GameEvent::BlockDestroy, p, GameCtx::by_block(Some(potion), state));
        } else if (in_block_tag("candles", state) || in_block_tag("candle_cakes", state)) && r.prop(state, "lit") == Some("true") {
            self.set_block(x, y, z, r.with_prop(state, "lit", "false"), true);
            self.broadcast_near(posf, 16.0, Event::Sound { java: "block.candle.extinguish", bedrock: "extinguish.candle", pos: posf, volume: 1.0, pitch: 1.0 });
            self.game_event_at(GameEvent::BlockChange, p, GameCtx::maybe(None));
        } else if in_block_tag("campfires", state) && r.prop(state, "lit") == Some("true") {
            self.broadcast(Event::LevelEvent { x, y, z, java: 1009, bedrock: 0, data: 0 });
            self.broadcast_near(posf, 16.0, Event::Sound { java: "", bedrock: "extinguish.fire", pos: posf, volume: 0.5, pitch: 2.6 });
            self.game_event_at(GameEvent::BlockChange, p, GameCtx::maybe(owner));
            self.set_block(x, y, z, r.with_prop(state, "lit", "false"), true);
        }
    }

    /// `ThrownEgg.onHit`: a baby chicken (of the egg's temperature) where the egg broke, if there
    /// is room for it.
    pub(super) fn hatch_chick(&mut self, pos: [f64; 3], yaw: f32, egg: &str) -> bool {
        let Some(chicken) = mob::types::by_name("chicken") else { return false };
        let id = self.alloc_id();
        let mut c = Mob::new(chicken, id, pos, mob::SpawnReason::Triggered);
        c.set_baby_age(-24000);
        c.yaw = yaw;
        c.head_yaw = yaw;
        c.body_yaw = yaw;
        let variant = match egg {
            "blue_egg" => Some("cold"),
            "brown_egg" => Some("warm"),
            _ => None,
        };
        if let Some(v) = variant {
            if let Some(i) = mob::kinds::animal::variant_id("chicken_variant", v) {
                c.data.set_int(meta::CHICKEN_VARIANT, i);
            }
        }
        let size = [c.width() as f32, c.height() as f32];
        let spot = after_growth(&Region::new(&self.world), &Who::mob(&c), pos, [0.0; 2], size);
        let Some(spot) = spot else { return false };
        c.pos = spot;
        self.add_mob(c);
        true
    }

    /// `ExperienceOrb.awardWithDirection`: orbs sent off roughly away from what was hit.
    pub(super) fn award_xp_towards(&mut self, pos: [f64; 3], dir: [f64; 3], mut amount: i32) {
        const SIZES: [i32; 11] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];
        let l = length(dir);
        while amount > 0 {
            let v = *SIZES.iter().find(|&&s| amount >= s).unwrap_or(&1);
            amount -= v;
            if self.xp_merge_to_existing(pos, v as i16) {
                continue;
            }
            let mut vel = [(fastrand::f64() * 0.2 - 0.1) * 2.0, fastrand::f64() * 0.2 * 2.0, (fastrand::f64() * 0.2 - 0.1) * 2.0];
            if l > 0.0 && dir[0] * vel[0] + dir[1] * vel[1] + dir[2] * vel[2] < 0.0 {
                vel = [-vel[0], -vel[1], -vel[2]];
            }
            let off = if l > 0.0 { [dir[0] / l * 0.25, dir[1] / l * 0.25, dir[2] / l * 0.25] } else { [0.0; 3] };
            let at = self.orb_spot(add(pos, off));
            self.spawn_entity(at, vel, Body::Xp { value: v as i16, count: 1 });
        }
    }

    /// `ExperienceOrb.unstuckIfPossible`: a new orb that would be inside a block starts at the
    /// nearest place up to half its size away where it is not, if there is one.
    fn orb_spot(&self, pos: [f64; 3]) -> [f64; 3] {
        const SIZE: [f64; 3] = [0.5; 3];
        let center = [pos[0], pos[1] + 0.25, pos[2]];
        let spot = free_spot(&Region::new(&self.world), &Who::thing_at(pos), &around(center, SIZE), center, SIZE);
        spot.map_or(pos, |c| [c[0], c[1] - 0.25, c[2]])
    }

    // ---------- pickup ----------

    /// `AbstractArrow.playerTouch` for every player (or one): stuck arrows and tridents within reach
    /// go into their inventory.
    pub(super) fn projectile_pickups(&mut self, only: Option<i32>) {
        let players: Vec<(i32, Aabb, bool, uuid::Uuid)> =
            self.takers(only).into_iter().filter_map(|id| self.players.get(&id)).map(|p| (p.snap.id, p.bb().inflate(1.0, 0.5, 1.0), p.gamemode == 1, p.snap.uuid)).collect();
        let mut taken = Vec::new();
        for (pid, reach, creative, uuid) in players {
            for m in self.mobs.list.near(&reach) {
                let Some(p) = pj::proj(m).filter(|p| pj::class(m.ty) == Some(Class::Arrow) && (p.in_ground || p.no_physics) && p.shake <= 0) else { continue };
                // Tridents come back only to their owner (or anyone, without one).
                if m.ty != ty::TRIDENT || p.owner.is_none_or(|o| o == uuid) {
                    taken.push((m.id, pid, creative));
                }
            }
        }
        for (id, pid, creative) in taken {
            let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { continue };
            let p = pj::proj(m).unwrap();
            let (pickup, item, owned) = (p.pickup, p.item.clone(), p.owner == self.players.get(&pid).map(|pl| pl.snap.uuid));
            let (no_physics, is_trident) = (p.no_physics, m.ty == ty::TRIDENT);
            let ok = match pickup {
                Pickup::Disallowed => false,
                Pickup::Allowed => self.give_whole(pid, item.clone()),
                Pickup::CreativeOnly => creative,
            } || (is_trident && no_physics && owned && pickup != Pickup::Allowed && self.give_whole(pid, item));
            if ok {
                self.broadcast(Event::TakeItem { collector: pid, item: id, count: 1, orb: None });
                // (`ServerPlayer.take`, before the arrow goes.)
                if only.is_some() {
                    self.tell_inventory(pid);
                }
                if let Some(m) = self.mobs.list.get_mut(&id) {
                    m.removed = true;
                }
            }
        }
    }

    /// True only when all of it fit (a partial fit stays in the inventory, as vanilla does).
    fn give_whole(&mut self, pid: i32, stack: ItemStack) -> bool {
        let Some(p) = self.players.get_mut(&pid) else { return false };
        p.add_item(stack).is_empty()
    }

    // ---------- items that fire projectiles ----------

    /// A player as a shooter.
    pub(super) fn shooter(&self, id: i32) -> Option<Shooter> {
        let p = self.players.get(&id)?;
        Some(Shooter {
            id,
            uuid: p.snap.uuid,
            player: true,
            pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
            eye_height: p.eye_height(),
            vel: self.known_motion(id),
            on_ground: p.on_ground(),
            yaw: p.snap.pos.yaw,
            pitch: p.snap.pos.pitch,
        })
    }

    /// Right click with an item that throws or draws (`use` of the throwable items, bows and
    /// tridents). True when the item was one of them.
    pub(super) fn use_projectile_item(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let name = stack.info().name;
        let (t, pow, y_off, java) = match name {
            "snowball" => (ty::SNOWBALL, 1.5, 0.0, "entity.snowball.throw"),
            "egg" | "blue_egg" | "brown_egg" => (ty::EGG, 1.5, 0.0, "entity.egg.throw"),
            "ender_pearl" => (ty::ENDER_PEARL, 1.5, 0.0, "entity.ender_pearl.throw"),
            "experience_bottle" => (ty::EXPERIENCE_BOTTLE, 0.7, -20.0, "entity.experience_bottle.throw"),
            "splash_potion" => (ty::SPLASH_POTION, 0.5, -20.0, "entity.splash_potion.throw"),
            "lingering_potion" => (ty::LINGERING_POTION, 0.5, -20.0, "entity.lingering_potion.throw"),
            "ice_ball" => match mob::types::by_name("ice_ball") {
                Some(t) => (t, 1.5, 0.0, "entity.ice_ball.throw"),
                None => return false,
            },
            "wind_charge" => return self.throw_wind_charge(id, slot, &stack),
            "bow" => return self.start_drawing_bow(id, hand),
            "crossbow" => return self.use_crossbow(id, hand),
            "trident" => return self.start_aiming_trident(id, hand),
            "firework_rocket" => return self.boost_with_firework(id, hand),
            "fishing_rod" => return self.use_fishing_rod(id, hand),
            "ender_eye" => return self.throw_ender_eye(id, hand),
            "carrot_on_a_stick" | "warped_fungus_on_a_stick" => return self.use_food_on_a_stick(id, hand),
            _ => return false,
        };
        if self.on_cooldown(id, &stack) {
            return true;
        }
        let Some(s) = self.shooter(id) else { return true };
        let pitch =
            if matches!(t, ty::SPLASH_POTION | ty::LINGERING_POTION) { 1.0 / (fastrand::f32() * 0.4 + 0.8) } else { 0.4 / (fastrand::f32() * 0.4 + 0.8) };
        let at = s.pos;
        self.throw_sound(t, at, java, pitch);
        let mut m = pj::from_shooter(t, &s, stack.clone(), None);
        pj::shoot_from_rotation(&mut m, &s, s.pitch, s.yaw, y_off, pow, 1.0);
        let thrown = self.add_mob(m);
        self.shot_fx(thrown, &stack);
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        let p = self.players.get_mut(&id).unwrap();
        if p.gamemode != 1 {
            let mut st = stack.clone();
            st.shrink(1);
            p.inv.set(slot, st);
        }
        self.swing(id);
        true
    }

    /// `ShootProjectileDispenseBehavior.execute` and `playSuccessSound`: the item's projectile
    /// (`ProjectileItem.asProjectile`) leaves `scale` blocks out of the dispenser's face plus
    /// `offset`, shot along the facing at `power` with `uncertainty`, and the behaviour's sound
    /// plays (a dispenser launch by default). False for items with no projectile yet.
    pub(super) fn dispense_projectile(&mut self, p: P, facing: u8, stack: &ItemStack, cfg: &serde_json::Value) -> bool {
        let num = |v: &serde_json::Value, d: f64| v.as_f64().unwrap_or(d);
        let off = cfg["offset"].as_array().map_or([0.0, 0.1, 0.0], |a| [num(&a[0], 0.0), num(&a[1], 0.0), num(&a[2], 0.0)]);
        let scale = num(&cfg["scale"], 0.7_f32 as f64);
        let (power, uncertainty) = shoot_power(cfg);
        let (dx, dy, dz) = crate::game::place::DIRS[facing as usize];
        let d = [dx as f64, dy as f64, dz as f64];
        let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        let at = [c[0] + scale * d[0] + off[0], c[1] + scale * d[1] + off[1], c[2] + scale * d[2] + off[2]];
        if self.shoot_item(at, d, stack, power, uncertainty).is_none() {
            return false;
        }
        // The sound, half a block out of the face.
        let pos = [c[0] + 0.5 * d[0], c[1] + 0.5 * d[1], c[2] + 0.5 * d[2]];
        self.shoot_sound(cfg, pos, super::dispenser::smoke_from(p, facing), true);
        true
    }

    /// `ProjectileItem.asProjectile` and `Projectile.spawnProjectileUsingShoot`: the item's
    /// projectile at `at`, shot along `d` at `power` with `uncertainty` (dispensers, ominous
    /// item spawners). None for items with no projectile yet; else the new entity's id
    /// (a firework rocket has none to give).
    pub(super) fn shoot_item(&mut self, at: [f64; 3], d: [f64; 3], stack: &ItemStack, power: f32, uncertainty: f32) -> Option<Option<i32>> {
        let name = stack.info().name;
        let t = match name {
            "arrow" | "tipped_arrow" => ty::ARROW,
            "spectral_arrow" => ty::SPECTRAL_ARROW,
            "trident" => ty::TRIDENT,
            "snowball" => ty::SNOWBALL,
            "egg" | "blue_egg" | "brown_egg" => ty::EGG,
            "experience_bottle" => ty::EXPERIENCE_BOTTLE,
            "splash_potion" => ty::SPLASH_POTION,
            "lingering_potion" => ty::LINGERING_POTION,
            "wind_charge" => ty::WIND_CHARGE,
            "fire_charge" => ty::SMALL_FIREBALL,
            "ice_ball" => mob::types::by_name("ice_ball")?,
            "firework_rocket" => ty::FIREWORK_ROCKET,
            _ => return None,
        };
        let m = if t == ty::FIREWORK_ROCKET {
            self.firework_from_dispenser(at, d, stack, power, uncertainty);
            None
        } else if t == ty::SMALL_FIREBALL {
            // (`FireChargeItem.shoot` does nothing, but it is the fireball itself that is shot.)
            let mut m = pj::hurting_at(t, at, d);
            pj::set_item(&mut m, stack.with_count(1));
            pj::shoot(&mut m, d, power, uncertainty);
            Some(m)
        } else {
            let mut m = if t == ty::WIND_CHARGE { pj::thrown_wind(t, at) } else { pj::new(t, at) };
            if t != ty::WIND_CHARGE {
                pj::set_item(&mut m, stack.with_count(1));
            }
            if let Some(pr) = pj::proj_mut(&mut m).filter(|_| pj::class(t) == Some(Class::Arrow)) {
                pr.pickup = Pickup::Allowed;
            }
            if t == ty::TRIDENT {
                pj::set_trident(&mut m, stack);
                // A thrown trident is its own weapon (`getWeaponItem`).
                if let Some(pr) = pj::proj_mut(&mut m) {
                    pr.weapon = Some(stack.with_count(1));
                }
            }
            pj::shoot(&mut m, d, power, uncertainty);
            Some(m)
        };
        let id = m.map(|m| self.add_mob(m));
        if let Some(id) = id {
            self.shot_fx(id, stack);
        }
        Some(id)
    }

    /// The sound of a `shoot_projectile` behaviour at `pos` (a dispenser launch when it names
    /// none). `bedrock`: where Bedrock players hear theirs, by level event; `launch`: whether
    /// the default sound plays at all.
    pub(super) fn shoot_sound(&mut self, cfg: &serde_json::Value, pos: [f64; 3], bedrock: [f64; 3], launch: bool) {
        let sound = &cfg["sound"];
        let volume = float_provider(&sound["volume"], 1.0);
        let pitch = float_provider(&sound["pitch"], 1.2);
        // (By its name, or as `{sound_id, range}`.)
        let named = &sound["sound"];
        let range = named["range"].as_f64().map(|r| r as f32);
        let name = named.as_str().or_else(|| named["sound_id"].as_str());
        let java: &'static str = match name.map(|s| s.trim_start_matches("minecraft:")) {
            Some("entity.wind_charge.throw") if range.is_none() => "entity.wind_charge.throw",
            Some("entity.blaze.shoot") if range.is_none() => "entity.blaze.shoot",
            Some("entity.firework_rocket.shoot") if range.is_none() => "entity.firework_rocket.shoot",
            // One a data pack has chosen.
            Some(own) => {
                let id = if own.contains(':') { own.to_string() } else { format!("minecraft:{own}") };
                return self.fx_sound(&enchant_fx::Heard { id, range }, 4, pos, volume, pitch);
            }
            None if launch => "block.dispenser.launch",
            None => return,
        };
        // (BDS 1.26.71: a bow or a ghast, at a pitch of 1.2, and nothing of a wind charge's own.
        // A rocket is heard when it sets off.)
        let bedrock_event = match java {
            "block.dispenser.launch" | "entity.wind_charge.throw" => 1002,
            "entity.blaze.shoot" => 1008,
            _ => 0,
        };
        let reach = 16.0 * volume.max(1.0) as f64;
        self.broadcast_near(pos, reach, Event::MobSound { java, bedrock: "", pos, volume, pitch, source: 4, entity: "", baby: false, block: 0 });
        if bedrock_event != 0 {
            self.broadcast_near(pos, 64.0, Event::BedrockLevelEvent { pos: bedrock.map(|v| v as f32), id: bedrock_event, data: 78_642 });
        }
    }

    /// `WindChargeItem.use`.
    fn throw_wind_charge(&mut self, id: i32, slot: usize, stack: &ItemStack) -> bool {
        if self.on_cooldown(id, stack) {
            return true;
        }
        let Some(s) = self.shooter(id) else { return true };
        let thrown = self.add_mob(pj::wind_charge(&s));
        self.shot_fx(thrown, stack);
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        let pitch = 0.4 / (fastrand::f32() * 0.4 + 0.8);
        self.throw_sound(ty::WIND_CHARGE, s.pos, "entity.wind_charge.throw", pitch);
        let p = self.players.get_mut(&id).unwrap();
        if p.gamemode != 1 {
            let mut st = stack.clone();
            st.shrink(1);
            p.inv.set(slot, st);
        }
        self.swing(id);
        true
    }

    /// `BowItem.use`: draw only with arrows to shoot (or in creative).
    fn start_drawing_bow(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return true };
        if p.gamemode != 1 && find_ammo(p, false).is_none() {
            return true;
        }
        self.start_using(id, hand);
        true
    }

    /// `TridentItem.use`: aim unless the next throw would break it (Riptide only in water or
    /// rain).
    fn start_aiming_trident(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return true };
        let stack = if hand == 0 { p.inv.held().clone() } else { p.inv.slots[inventory::OFFHAND].clone() };
        if stack.is_damageable() && stack.damage() + 1 >= stack.max_damage() {
            return true;
        }
        if spin_strength(&stack) > 0.0 && !self.player_in_water_or_rain(id) {
            return true;
        }
        self.start_using(id, hand);
        true
    }

    /// `Player.startAutoSpinAttack`: shoulder parrots jump off, and everyone sees the spin.
    pub(super) fn start_spin_attack(&mut self, id: i32, ticks: i32, damage: f32, item: ItemStack) {
        self.drop_shoulder_parrots(id);
        self.eng.spins.insert(id, Spin { ticks, damage, item });
        self.broadcast(Event::SpinAttack { id, on: true });
    }

    /// `LivingEntity.aiStep`'s spin part (`checkAutoSpinAttack`), once the server moved its
    /// copy of the player by `moved`: the first living thing on the way of their (spinning,
    /// 0.6 high) box takes a spin attack, which ends the spin, as a wall does.
    pub(super) fn spin_attack_step(&mut self, id: i32, moved: [f64; 3], wall: bool) {
        let Some(spin) = self.eng.spins.get_mut(&id) else { return };
        spin.ticks -= 1;
        let (damage, item) = (spin.damage, spin.item.clone());
        let Some(p) = self.players.get(&id).filter(|p| !p.dead) else { return self.stop_spin(id) };
        let way = mob::motion::expand_towards(&p.bb(), moved);
        let hit = self.targets_in(&way).into_iter().find(|t| t.id != id && self.spin_target(t));
        if let Some(t) = &hit {
            self.eng.spin_attack = Some((damage, item));
            self.attack(id, t.id);
            self.eng.spin_attack = None;
            if let Some(p) = self.players.get_mut(&id) {
                p.melee.server_vel = p.melee.server_vel.map(|c| c * -0.2);
            }
        }
        if hit.is_some() || wall || self.eng.spins.get(&id).is_none_or(|s| s.ticks <= 0) {
            self.stop_spin(id);
        }
    }

    fn stop_spin(&mut self, id: i32) {
        if self.eng.spins.remove(&id).is_some() {
            self.broadcast(Event::SpinAttack { id, on: false });
        }
    }

    /// Living things a spin attack hits: players not spectating, living mobs.
    fn spin_target(&self, t: &Target) -> bool {
        if t.player {
            self.players.get(&t.id).is_some_and(|p| p.alive() && p.gamemode != 3)
        } else {
            self.mobs.list.get(&t.id).is_some_and(|m| m.t.has(MobType::LIVING) && m.alive())
        }
    }

    fn player_in_water_or_rain(&self, id: i32) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        touching_fluid(&self.world, &p.bb(), true)
            || self.is_raining_at([pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32])
            || self.is_raining_at([pos[0].floor() as i32, (pos[1] + p.height()).floor() as i32, pos[2].floor() as i32])
    }

    /// Letting go of the use button (`releaseUsing` of bows and tridents). True when the
    /// item in use was one of them.
    pub(super) fn release_projectile_item(&mut self, id: i32, using: Using) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if using.hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        if stack.id != using.item {
            return false;
        }
        let held = self.tick.saturating_sub(using.start) as i32;
        let before = stack.clone();
        let shot = match stack.info().name {
            "bow" => self.release_bow(id, slot, stack, held),
            "trident" => self.release_trident(id, slot, stack, held),
            _ => return false,
        };
        if shot {
            self.after_use(id, slot, &before, false);
        }
        true
    }

    /// `BowItem.releaseUsing`: power from how long it was drawn, then the arrow.
    fn release_bow(&mut self, id: i32, slot: usize, bow: ItemStack, held: i32) -> bool {
        if self.players.get(&id).is_none_or(|p| p.gamemode != 1 && find_ammo(p, false).is_none()) {
            return false;
        }
        let pow = bow_power(held);
        if pow < 0.1 {
            return false;
        }
        let drawn = self.draw(id, &bow, false);
        let Some(s) = self.shooter(id) else { return false };
        self.shoot_drawn(id, slot, &s, drawn, |shot, s, angle| {
            pj::shoot_from_rotation(shot, s, s.pitch, s.yaw + angle, 0.0, pow * 3.0, 1.0);
            if pow == 1.0 {
                pj::set_crit(shot, true);
            }
        });
        let pitch = 1.0 / (fastrand::f32() * 0.4 + 1.2) + pow * 0.5;
        self.broadcast_near(s.pos, 16.0, Event::Sound { java: "entity.arrow.shoot", bedrock: "bow", pos: s.pos, volume: 1.0, pitch });
        self.award_item_stat(id, crate::game::stats::USED, bow.id, 1);
        true
    }

    /// `ProjectileWeaponItem.draw`: what a bow shoots or a crossbow is loaded with. One
    /// arrow, and with Multishot free copies of it.
    fn draw(&mut self, id: i32, weapon: &ItemStack, crossbow: bool) -> Vec<ItemStack> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let creative = p.gamemode == 1;
        let ammo_slot = find_ammo(p, crossbow);
        let mut ammo = match ammo_slot {
            Some(i) => p.inv.slots[i].clone(),
            None if creative => ItemStack::new(items::item_id("arrow").unwrap_or(0), 1),
            None => return Vec::new(),
        };
        let copy = ammo.clone();
        let n = self.fx_entity(What::Count, weapon, id, 1.0).map_or(1 + 2 * weapon.enchantment("multishot") as i32, |v| v as i32);
        let mut drawn = Vec::new();
        for i in 0..n {
            // `useAmmo`: free (and intangible, creative players alone can pick it up) for the
            // copies, in creative, or with Infinity on plain arrows.
            let from = if i == 0 { &ammo } else { &copy };
            let uses = if i > 0 || creative {
                0
            } else {
                let infinite = weapon.enchantment("infinity") > 0 && ammo.info().name == "arrow";
                of_item(What::AmmoUse, weapon, &ammo, 1.0, &mut fastrand::f32).map_or(!infinite as i32, |v| v as i32)
            };
            if uses == 0 {
                let mut one = from.with_count(1);
                one.set_component("intangible_projectile", Tag::Compound(crate::nbt::Compound::new()));
                drawn.push(one);
            } else if (1..=ammo.count as i32).contains(&uses) {
                drawn.push(ammo.split(uses as u8));
                if let (Some(i), Some(p)) = (ammo_slot, self.players.get_mut(&id)) {
                    p.inv.set(i, ammo.clone());
                }
            }
        }
        drawn
    }

    /// `ProjectileWeaponItem.shoot`: everything drawn or loaded flies off, spread out by
    /// Multishot, each for its wear on the weapon, until that breaks.
    fn shoot_drawn(&mut self, id: i32, slot: usize, s: &Shooter, drawn: Vec<ItemStack>, aim: impl Fn(&mut Mob, &Shooter, f32)) {
        let Some(p) = self.players.get(&id) else { return };
        let (creative, weapon) = (p.gamemode == 1, p.inv.slots[slot].clone());
        let spread = self.fx_entity(What::Spread, &weapon, id, 0.0).map_or(10.0 * weapon.enchantment("multishot") as f32, |v| v.max(0.0));
        let crossbow = weapon.info().name == "crossbow";
        let angles = pj::spread_angles(drawn.len(), spread);
        for (i, (stack, angle)) in drawn.into_iter().zip(angles).enumerate() {
            let Some(weapon) = self.players.get(&id).map(|p| p.inv.slots[slot].clone()) else { return };
            let rocket = stack.info().name == "firework_rocket";
            let mut m = if rocket {
                // `CrossbowItem.createProjectile`: a rocket shot at an angle from just below
                // the eyes.
                let at = [s.pos[0], s.pos[1] + s.eye_height - 0.15_f32 as f64, s.pos[2]];
                pj::firework_shot(stack.clone(), at, Some((s.id, s.uuid, s.player)))
            } else {
                let t = if stack.info().name == "spectral_arrow" { ty::SPECTRAL_ARROW } else { ty::ARROW };
                let mut m = pj::from_shooter(t, s, stack.clone(), Some(weapon.clone()));
                if let Some(p) = pj::proj_mut(&mut m) {
                    if crossbow {
                        p.sound = "item.crossbow.hit";
                    }
                }
                m
            };
            aim(&mut m, s, angle);
            // Flame (projectile_spawned): burning for 100 seconds.
            if weapon.enchantment("flame") > 0 && !rocket {
                m.fire_ticks = m.fire_ticks.max(2000);
                m.data.set_flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::ON_FIRE, true);
            }
            let shot = self.add_mob(m);
            self.shot_fx(shot, &stack);
            if crossbow {
                let pitch = pj::crossbow_shot_pitch(i);
                self.broadcast_near(s.pos, 16.0, Event::Sound { java: "item.crossbow.shoot", bedrock: "crossbow.shoot", pos: s.pos, volume: 1.0, pitch });
            }
            let Some(p) = self.players.get_mut(&id).filter(|_| !creative) else { continue };
            damage_item(p, slot, if rocket { 3 } else { 1 });
            // (Told after each of them, before the next one flies.)
            self.adv_worn(id);
            if self.players.get(&id).is_none_or(|p| p.inv.slots[slot].is_empty()) {
                break;
            }
        }
    }

    /// `TridentItem.releaseUsing`: thrown after half a second of aiming (Riptide launches
    /// the player instead; the client moves itself).
    fn release_trident(&mut self, id: i32, slot: usize, trident: ItemStack, held: i32) -> bool {
        if held < 10 {
            return false;
        }
        let riptide = spin_strength(&trident);
        if riptide > 0.0 && (!self.player_in_water_or_rain(id) || self.vehicle_of(id).is_some()) {
            return false;
        }
        if trident.is_damageable() && trident.damage() + 1 >= trident.max_damage() {
            return false;
        }
        let creative = self.players.get(&id).is_some_and(|p| p.gamemode == 1);
        let Some(s) = self.shooter(id) else { return false };
        self.award_item_stat(id, crate::game::stats::USED, trident.id, 1);
        let own = enchant_fx::trident_sound(&trident);
        let sound: &'static str = match trident.enchantment("riptide") {
            0 => "item.trident.throw",
            1 => "item.trident.riptide_1",
            2 => "item.trident.riptide_2",
            _ => "item.trident.riptide_3",
        };
        let play = |sim: &mut Sim, from: i32, pos: [f64; 3]| match own {
            Some(h) => sim.fx_sound_from(from, h, 7, pos),
            None => {
                // (It goes along with what flies, which nobody has been shown yet.)
                match from == id {
                    true => sim.sound_from(None, from, pos, sound, 1.0, 1.0, 7),
                    false => sim.mobs.at_sight.push(Event::SoundFrom { id: from, pos, java: sound, volume: 1.0, pitch: 1.0, source: 7 }),
                }
                sim.broadcast_near(pos, 16.0, Event::Sound { java: "", bedrock: bedrock_sound(sound), pos, volume: 1.0, pitch: 1.0 });
            }
        };
        // `hurtWithoutBreaking(1)`.
        let mut thrown = trident.clone();
        if !creative {
            let n = wear(&thrown, 1, &mut fastrand::f32);
            if n != 0 {
                let damage = (thrown.damage() as i32 + n).clamp(0, thrown.max_damage() as i32 - 1) as u16;
                if let Some(p) = self.players.get_mut(&id) {
                    p.wear_later.push((slot, thrown.clone(), damage));
                }
                // (Told while it is still in the hand.)
                self.adv_worn(id);
                thrown.set_damage(damage);
            }
        }
        if riptide != 0.0 {
            let now = self.tick;
            let p = self.players.get_mut(&id).unwrap();
            p.inv.set(slot, thrown.clone());
            if riptide < 0.0 {
                return true;
            }
            // The client pushes itself (`TridentItem.getTridentSpinAttackStrength`); the server
            // runs the spin attack.
            let look = mob::motion::view_vector(s.pitch, s.yaw);
            p.pushed(look.map(|c| c * riptide as f64));
            if p.guard.on {
                p.guard.pushes.push((crate::game::guard::Push::Burst(riptide as f64), now));
            }
            self.start_spin_attack(id, 20, 8.0, thrown);
            play(self, id, s.pos);
            return true;
        }
        // (A data pack may let tridents stack: one flies, the others stay.)
        let mut left = thrown.clone();
        left.shrink(1);
        thrown.count = 1;
        let mut m = pj::from_shooter(ty::TRIDENT, &s, thrown.clone(), None);
        // A thrown trident is its own weapon (`getWeaponItem`).
        if let Some(p) = pj::proj_mut(&mut m) {
            p.weapon = Some(thrown.clone());
        }
        pj::set_trident(&mut m, &thrown);
        pj::shoot_from_rotation(&mut m, &s, s.pitch, s.yaw, 0.0, 2.5, 1.0);
        if creative {
            pj::proj_mut(&mut m).unwrap().pickup = Pickup::CreativeOnly;
        }
        let at = m.pos;
        // (`consumeAndReturn`: out of the hand before it flies.)
        if !creative && let Some(p) = self.players.get_mut(&id) {
            p.inv.set(slot, left);
        }
        let flying = self.add_mob(m);
        self.shot_fx(flying, &thrown);
        play(self, flying, at);
        true
    }

    // ---------- crossbows ----------

    /// `CrossbowItem.use`: a loaded crossbow fires; an empty one starts loading if there is
    /// ammo (creative players always have some).
    fn use_crossbow(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return true };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let cb = p.inv.slots[slot].clone();
        if !charged(&cb).is_empty() {
            self.shoot_crossbow(id, slot, cb);
            return true;
        }
        if p.gamemode != 1 && find_ammo(p, true).is_none() {
            return true;
        }
        self.start_using(id, hand);
        true
    }

    /// `CrossbowItem.onUseTick`: the loading sounds at a fifth and half way, then loading
    /// when fully drawn.
    pub(super) fn crossbow_tick(&mut self, id: i32, held: u64) {
        let Some(p) = self.players.get(&id) else { return };
        let Some(u) = &p.using else { return };
        let slot = if u.hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let cb = p.inv.slots[slot].clone();
        if cb.id != u.item || cb.info().name != "crossbow" {
            return;
        }
        let held = held as i32;
        let charge = crossbow_charge_ticks(&cb);
        let pct = |t: i32| t as f32 / charge as f32;
        // (Loaded in no time, not a number comes before.)
        let crossed = |at: f32| pct(held) >= at && !(held > 0 && pct(held - 1) >= at);
        let own = enchant_fx::charging_sounds(&cb);
        let (start, mid): (&'static str, Option<&'static str>) = match cb.enchantment("quick_charge") {
            0 => ("item.crossbow.loading_start", Some("item.crossbow.loading_middle")),
            1 => ("item.crossbow.quick_charge_1", None),
            2 => ("item.crossbow.quick_charge_2", None),
            _ => ("item.crossbow.quick_charge_3", None),
        };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        if let Some(own) = own {
            for (at, h) in [(0.2, &own.start), (0.5, &own.mid)] {
                if let Some(h) = h.as_ref().filter(|_| crossed(at)) {
                    self.fx_sound(h, 7, pos, 0.5, 1.0);
                }
            }
            if pct(held) >= 1.0 && charged(&cb).is_empty() && self.load_crossbow(id, slot, cb) {
                if let Some(h) = &own.end {
                    self.fx_sound(h, 7, pos, 1.0, 1.0 / (fastrand::f32() * 0.5 + 1.0) + 0.2);
                }
            }
            return;
        }
        if crossed(0.2) {
            self.broadcast_near(pos, 16.0, Event::Sound { java: start, bedrock: bedrock_sound(start), pos, volume: 0.5, pitch: 1.0 });
        }
        if let Some(mid) = mid.filter(|_| crossed(0.5)) {
            self.broadcast_near(pos, 16.0, Event::Sound { java: mid, bedrock: bedrock_sound(mid), pos, volume: 0.5, pitch: 1.0 });
        }
        if pct(held) >= 1.0 && charged(&cb).is_empty() && self.load_crossbow(id, slot, cb) {
            let end = "item.crossbow.loading_end";
            let pitch = 1.0 / (fastrand::f32() * 0.5 + 1.0) + 0.2;
            self.broadcast_near(pos, 16.0, Event::Sound { java: end, bedrock: bedrock_sound(end), pos, volume: 1.0, pitch });
            self.broadcast(Event::BedrockPlayerEvent { id, event: CHARGED_ITEM, data: 0 });
        }
    }

    /// `CrossbowItem.tryLoadProjectiles`: what is drawn goes into the crossbow's
    /// `charged_projectiles`.
    fn load_crossbow(&mut self, id: i32, slot: usize, mut cb: ItemStack) -> bool {
        let drawn = self.draw(id, &cb, true);
        let Some(p) = self.players.get_mut(&id).filter(|_| !drawn.is_empty()) else { return false };
        cb.set_component("charged_projectiles", Tag::List(10, drawn.iter().map(|s| Tag::Compound(s.to_template())).collect()));
        p.inv.set(slot, cb);
        true
    }

    /// `CrossbowItem.performShooting` for a player: every loaded arrow, crits, Multishot's
    /// spread, a durability point each.
    fn shoot_crossbow(&mut self, id: i32, slot: usize, mut cb: ItemStack) {
        let loaded = charged(&cb);
        cb.remove_component("charged_projectiles");
        let Some(p) = self.players.get_mut(&id) else { return };
        p.inv.set(slot, cb.clone());
        let Some(s) = self.shooter(id) else { return };
        let power = if loaded.iter().any(|x| x.info().name == "firework_rocket") { 1.6 } else { 3.15 };
        self.shoot_drawn(id, slot, &s, loaded, |shot, s, angle| {
            if shot.ty != ty::FIREWORK_ROCKET {
                pj::set_crit(shot, true);
            }
            pj::shoot(shot, pj::crossbow_direction(s.pitch, s.yaw, angle), power, 1.0);
        });
        // `ShotCrossbowTrigger` with the crossbow as the shots left it.
        let now = self.players.get(&id).map(|p| p.inv.slots[slot].clone()).unwrap_or_default();
        self.adv_item(id, crate::game::sim::commands::triggers::kind::SHOT_CROSSBOW, &now);
        self.award_item_stat(id, crate::game::stats::USED, cb.id, 1);
    }

    // ---------- item cooldowns ----------

    /// Whether the item, or what rests together with it, is still resting.
    pub(super) fn on_cooldown(&self, id: i32, item: &ItemStack) -> bool {
        !self.item_cooldowns.is_empty() && self.item_cooldowns.get(&(id, item.cooldown_group())).is_some_and(|&until| until > self.tick)
    }

    /// `ItemCooldowns.addCooldown`: the item can't be used for a while; the client greys it.
    pub(super) fn start_cooldown(&mut self, id: i32, item: &ItemStack, ticks: i32) {
        self.start_group_cooldown(id, item.cooldown_group(), ticks);
    }

    /// The same for a cooldown group by its name (`ItemStack::cooldown_group`).
    pub(super) fn start_group_cooldown(&mut self, id: i32, group: std::borrow::Cow<'static, str>, ticks: i32) {
        self.item_cooldowns.retain(|_, &mut until| until > self.tick);
        self.item_cooldowns.insert((id, group.clone()), self.tick + ticks as u64);
        let until = self.tick + ticks as u64;
        if let Some(p) = self.players.get_mut(&id) {
            if p.snap.edition == Edition::Java {
                p.resting.retain(|(g, _)| *g != group);
                p.resting.push((group.clone(), until));
            }
            p.send(Event::Cooldown { group, ticks });
        }
    }
}

/// What a crossbow holds (`charged_projectiles`).
/// A sample of a float provider as data gives it: a number, `uniform` or `trapezoid`.
fn float_provider(v: &serde_json::Value, default: f32) -> f32 {
    if let Some(n) = v.as_f64() {
        return n as f32;
    }
    let dice = &mut crate::world::worldgen::rand::Random::legacy(fastrand::i64(..));
    crate::world::worldgen::providers::FloatP::parse(v).map_or(default, |p| p.sample(dice))
}

pub(super) fn charged(cb: &ItemStack) -> Vec<ItemStack> {
    match cb.component("charged_projectiles") {
        Some(Tag::List(_, l)) => l.iter().filter_map(|t| t.as_compound()).map(ItemStack::from_nbt).filter(|x| !x.is_empty()).collect(),
        _ => Vec::new(),
    }
}

/// `CrossbowItem.getChargeDuration`: 1.25 s, a quarter second less a level of Quick Charge.
pub(super) fn crossbow_charge_ticks(cb: &ItemStack) -> i32 {
    mob::crossbow::charge_ticks(cb, &mut fastrand::f32)
}

/// `EnchantmentHelper.getTridentSpinAttackStrength`: Riptide's push, 1.5 and 0.75 more a
/// level after the first.
fn spin_strength(trident: &ItemStack) -> f32 {
    if enchant_fx::has_any(trident) {
        return enchant_fx::plain(trident, What::TridentSpin, 0.0, &mut fastrand::f32);
    }
    match trident.enchantment("riptide") {
        0 => 0.0,
        n => 1.5 + 0.75 * (n as f32 - 1.0),
    }
}

/// `BowItem.getPowerForTime`.
pub(super) fn bow_power(held: i32) -> f32 {
    let p = held as f32 / 20.0;
    ((p * p + p * 2.0) / 3.0).min(1.0)
}

/// `Player.getProjectile`: arrows (or for a crossbow, firework rockets too) in the off hand,
/// then the main hand, then arrows in the inventory in slot order.
fn find_ammo(p: &Player, crossbow: bool) -> Option<usize> {
    let is_arrow = |s: &ItemStack| !s.is_empty() && matches!(s.info().name, "arrow" | "tipped_arrow" | "spectral_arrow");
    let held = |s: &ItemStack| is_arrow(s) || crossbow && !s.is_empty() && s.info().name == "firework_rocket";
    if held(&p.inv.slots[inventory::OFFHAND]) {
        return Some(inventory::OFFHAND);
    }
    if held(p.inv.held()) {
        return Some(p.inv.selected);
    }
    (0..inventory::OFFHAND).find(|&i| is_arrow(&p.inv.slots[i]))
}


/// The `power` and `uncertainty` of a `shoot_projectile` dispense behaviour
/// (`ShootProjectileDispenseBehavior.DEFAULT`: 1.1 and 6).
pub(super) fn shoot_power(cfg: &serde_json::Value) -> (f32, f32) {
    (cfg["power"].as_f64().unwrap_or(1.1) as f32, cfg["uncertainty"].as_f64().unwrap_or(6.0) as f32)
}
