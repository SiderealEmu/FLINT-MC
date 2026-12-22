//! Leads (vanilla `Leashable`): a mob or a boat tied to a player, to another entity or to
//! a knot on a fence.
//!
//! The leashed entity does all the work in its own tick, at the end of its base tick:
//! it finds its holder again after a load, lets go when either end is gone or the lead is
//! stretched past its snapping length, is pulled like a damped spring beyond the slack
//! length (which also turns it), and otherwise walks after its holder. The holder does
//! nothing at all, so a lead costs one distance check a tick.
//!
//! What needs more than the entity itself (a knot to be made, a knot nobody is tied to any
//! more, getting off a vehicle) goes to the simulation as a `Note` (`sim/leash.rs`, which
//! also has everything players do with leads).

use super::goal::flag;
use super::scene::Ent;
use super::types_gen::{base, id};
use super::{Action, Cx, DEG, Leash, Mob, MobType, cos, motion, sin, slot};
use crate::game::ItemStack;
use crate::game::physics::Aabb;

/// `LEASH_TOO_FAR_DIST`: a lead longer than this snaps.
pub const SNAP: f64 = 12.0;
/// `LEASH_ELASTIC_DIST`: a lead longer than this pulls.
pub const ELASTIC: f64 = 6.0;
/// `AXIS_SPECIFIC_ELASTICITY`.
const ELASTICITY: [f64; 3] = [0.8, 0.2, 0.8];
/// `TORSIONAL_ELASTICITY`.
const TORSION: f64 = 10.0;
/// `STIFFNESS`.
const STIFFNESS: f64 = 0.11;
/// `SHARED_QUAD_ATTACHMENT_POINTS`: where four leads hold both ends.
const QUAD: [[f64; 3]; 4] = [[-0.5, 0.5, 0.5], [-0.5, 0.5, -0.5], [0.5, 0.5, -0.5], [0.5, 0.5, 0.5]];
/// `ENTITY_ATTACHMENT_POINT` and `LEASHER_ATTACHMENT_POINT`, in widths and heights.
const ENTITY_POINT: [[f64; 3]; 1] = [[0.0, 0.5, 0.5]];
const HOLDER_POINT: [[f64; 3]; 1] = [[0.0, 0.5, 0.0]];

/// A knot's size (`leash_knot`: 0.375 wide, 0.5 high) and where it sits in its block.
pub const KNOT_WIDTH: f64 = 0.375;
pub const KNOT_HEIGHT: f64 = 0.5;

/// `LeashFenceKnotEntity.recalculateBoundingBox`: the knot's position for a fence block.
pub fn knot_pos(p: [i32; 3]) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.375, p[2] as f64 + 0.5]
}

/// A player's width and height in its pose (`Player.getDefaultDimensions`), as the floats
/// vanilla keeps them.
pub fn player_size(crouching: bool, gliding: bool, sleeping: bool) -> (f64, f64) {
    if sleeping {
        (0.2_f32 as f64, 0.2_f32 as f64)
    } else if gliding {
        (0.6_f32 as f64, 0.6_f32 as f64)
    } else if crouching {
        (0.6_f32 as f64, 1.5_f32 as f64)
    } else {
        (0.6_f32 as f64, 1.8_f32 as f64)
    }
}

/// Something only the simulation can do for a lead (`Action::Leash`).
#[derive(Clone, Debug)]
pub enum Note {
    /// A leashed entity came back from its save tied to this fence
    /// (`LeashFenceKnotEntity.getOrCreateKnot`): find the knot or make it.
    Tie { mob: i32, pos: [i32; 3] },
    /// A holder lost one it held (`notifyLeasheeRemoved`): a knot with nothing tied to it
    /// goes away.
    Freed { holder: i32 },
    /// Something that hangs from four leads hangs on this happy ghast
    /// (`notifyLeashHolder`).
    Carried { holder: i32 },
    /// A leashed entity does not ride (`setLeashedTo` ends with `stopRiding`).
    Dismount { mob: i32 },
}

pub fn lead() -> ItemStack {
    crate::data::items::item_id("lead").map_or(ItemStack::EMPTY, |i| ItemStack::new(i, 1))
}

// ----- what each type does with a lead -----

/// `leashSnapDistance` and `leashElasticDistance`: ghasts hang on longer leads.
pub fn distances(ty: u16) -> (f64, f64) {
    if ty == id::GHAST || ty == id::HAPPY_GHAST { (16.0, 10.0) } else { (SNAP, ELASTIC) }
}

/// `supportQuadLeash`: horses (not llamas), camels, sniffers and boats hang from four leads
/// under a holder that takes four.
pub fn quad(m: &Mob) -> bool {
    (m.t.is_a(base::ABSTRACTHORSE) && !m.t.is_a(base::LLAMA)) || m.ty == id::SNIFFER || m.t.is_a(base::ABSTRACTBOAT)
}

/// `supportQuadLeashAsHolder`.
pub fn quad_holder(ty: u16) -> bool {
    ty == id::GHAST || ty == id::HAPPY_GHAST
}

/// `canBeLeashed`: boats always; mobs unless they are enemies, with the exceptions the
/// types make.
pub fn can_be_leashed(m: &Mob) -> bool {
    let t = m.t;
    if !t.is_a(base::LEASHABLE) {
        return false;
    }
    if !t.is_a(base::MOB) {
        return true;
    }
    match m.ty {
        id::WOLF => !matches!(m.kind, super::kinds::Kind::Wolf { angry: true, .. }),
        id::DOLPHIN | id::SQUID | id::GLOW_SQUID | id::AXOLOTL | id::HOGLIN | id::ZOGLIN => true,
        id::PANDA | id::TURTLE => false,
        // A zombie horse someone else's mob rides stays with its rider.
        id::ZOMBIE_HORSE => m.tame() || !m.controlled_by_mob,
        id::CAMEL_HUSK => !m.controlled_by_mob,
        id::NAUTILUS => !super::kinds::nautilus::aggravated(m),
        id::ZOMBIE_NAUTILUS => !super::kinds::nautilus::aggravated(m) && !m.controlled_by_mob,
        id::SULFUR_CUBE => !m.equipment[slot::BODY].is_empty(),
        _ if t.is_a(base::TAMABLEANIMAL) => true,
        _ if t.is_a(base::WATERANIMAL) || t.is_a(base::AGEABLEWATERCREATURE) || t.is_a(base::ABSTRACTVILLAGER) || t.is_a(base::AMBIENTCREATURE) => false,
        _ => !t.is_a(base::ENEMY),
    }
}

/// `shouldStayCloseToLeashHolder`.
fn stays_close(ty: u16) -> bool {
    ty != id::HAPPY_GHAST && ty != id::ALLAY
}

/// `followLeashSpeed`.
fn follow_speed(m: &Mob) -> f64 {
    if m.t.is_a(base::LLAMA) { 2.0 } else { 1.0 }
}

// ----- tying and letting go -----

/// `setLeashedTo(holder, sync)`: tie it to a holder (or to another one). Viewers hear of it
/// at the end of the tick. Returns the holder it had before, if that was another one (it
/// must hear that it lost one), and whether the entity has to get off what it rides.
pub fn attach(m: &mut Mob, to: Leash) -> (Option<i32>, bool) {
    let old = m.leash.as_ref().and_then(|l| l.holder());
    if m.leash.is_none() {
        m.leash_spin = 0.0;
    }
    let new = to.holder();
    m.leash = Some(to);
    m.tracker.leash = true;
    m.data.set_leash(new);
    (old.filter(|o| Some(*o) != new), m.vehicle.is_some())
}

/// The state part of `dropLeash`: the lead is off. Returns the holder to tell, or None when
/// no holder had it (a lead still waiting for its holder after a load stays as it is).
pub fn release(m: &mut Mob) -> Option<i32> {
    let holder = m.leash.as_ref().and_then(|l| l.holder())?;
    m.leash = None;
    m.leash_spin = 0.0;
    // Mob.onLeashRemoved
    if m.t.is_a(base::MOB) {
        m.home = None;
    }
    m.tracker.leash = true;
    m.data.set_leash(None);
    Some(holder)
}

/// `dropLeash` (with the lead as an item) or `removeLeash` (without) from the entity's
/// own tick.
pub fn drop(m: &mut Mob, cx: &mut Cx, drop_lead: bool) {
    let Some(holder) = release(m) else { return };
    if drop_lead {
        cx.push(Action::DropItem { pos: m.pos, stack: lead(), vel: None });
    }
    cx.push(Action::Leash(Note::Freed { holder }));
}

/// The same inside `tick`, where a knot that is only about to be made counts as there
/// (vanilla has made it by now): the lead goes, and no holder needs to hear of it.
fn let_go(m: &mut Mob, cx: &mut Cx, drop_lead: bool) {
    if !matches!(m.leash, Some(Leash::Knot(_))) {
        return drop(m, cx, drop_lead);
    }
    m.leash = None;
    m.leash_spin = 0.0;
    if m.t.is_a(base::MOB) {
        m.home = None;
    }
    if drop_lead {
        cx.push(Action::DropItem { pos: m.pos, stack: lead(), vel: None });
    }
}

// ----- the tick -----

/// The holder as the leashed entity needs it.
struct Holder {
    pos: [f64; 3],
    center: [f64; 3],
    width: f64,
    height: f64,
    yaw: f32,
    /// `getHolderMovement`: how it moves (nothing for a mob without AI).
    movement: [f64; 3],
    quad: bool,
}

impl Holder {
    fn knot(p: [i32; 3]) -> Holder {
        let pos = knot_pos(p);
        Holder { pos, center: [pos[0], pos[1] + KNOT_HEIGHT / 2.0, pos[2]], width: KNOT_WIDTH, height: KNOT_HEIGHT, yaw: 0.0, movement: [0.0; 3], quad: false }
    }

    fn of(e: &Ent, cx: &Cx) -> Holder {
        if e.ty == id::LEASH_KNOT {
            return Holder::knot([e.pos[0].floor() as i32, e.pos[1].floor() as i32, e.pos[2].floor() as i32]);
        }
        if e.player {
            let (width, height) = player_size(e.has(Ent::CROUCHING), e.has(Ent::GLIDING), e.has(Ent::SLEEPING));
            return Holder {
                pos: e.pos,
                center: [e.pos[0], e.pos[1] + height / 2.0, e.pos[2]],
                width,
                height,
                yaw: e.yaw,
                movement: cx.scene.known_movement(e),
                quad: false,
            };
        }
        let bb = &e.bb;
        Holder {
            pos: e.pos,
            center: center(bb),
            width: bb.max[0] - bb.min[0],
            height: bb.max[1] - bb.min[1],
            yaw: e.yaw,
            movement: if e.has(Ent::NO_AI) { [0.0; 3] } else { cx.scene.known_movement(e) },
            quad: quad_holder(e.ty),
        }
    }
}

fn center(b: &Aabb) -> [f64; 3] {
    [b.min[0] + (b.max[0] - b.min[0]) * 0.5, b.min[1] + (b.max[1] - b.min[1]) * 0.5, b.min[2] + (b.max[2] - b.min[2]) * 0.5]
}

/// `canInteractWithLevel`: alive, there, and not a spectator.
fn interacts(e: &Ent) -> bool {
    if e.living() { e.alive() && !e.has(Ent::SPECTATOR) } else { true }
}

/// `Vec3.yRot`.
fn y_rot(v: [f64; 3], radians: f32) -> [f64; 3] {
    let (c, s) = (cos(radians) as f64, sin(radians) as f64);
    [v[0] * c + v[2] * s, v[1], v[2] * c - v[0] * s]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// `Vec3.normalize`.
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let d = length(v);
    if d < 1.0e-5_f32 as f64 { [0.0; 3] } else { [v[0] / d, v[1] / d, v[2] / d] }
}

/// The knot entity on a fence block in the tick's picture (`LeashFenceKnotEntity.getKnot`).
pub fn knot_in_scene(cx: &Cx, p: [i32; 3]) -> Option<i32> {
    let at = knot_pos(p);
    let area = Aabb::at(at, KNOT_WIDTH, KNOT_HEIGHT);
    cx.scene.touching(&area).filter(|e| e.ty == id::LEASH_KNOT && e.pos == at).map(|e| e.id).min()
}

/// `isAlive`: not removed, and for the living not dead.
fn is_alive(m: &Mob) -> bool {
    if m.t.has(MobType::LIVING) { m.alive() } else { !m.removed }
}

/// `Leashable.tickLeash`, at the end of `Entity.baseTick`.
pub fn tick(m: &mut Mob, cx: &mut Cx) {
    let Some(leash) = m.leash else { return };
    let scene = cx.scene;
    let me_ok = is_alive(m);
    // restoreLeashFromSave, then the holder as it is now.
    let holder = match leash {
        Leash::Uuid(u) => match scene.by_uuid(u) {
            Some(e) => {
                let (_, riding) = attach(m, Leash::Entity(e.id, u));
                if riding {
                    cx.push(Action::Leash(Note::Dismount { mob: m.id }));
                }
                Some(e)
            }
            None => {
                // The holder never came: the lead falls off.
                if m.age > 100 {
                    cx.push(Action::DropItem { pos: m.pos, stack: lead(), vel: None });
                    m.leash = None;
                    m.leash_spin = 0.0;
                }
                return;
            }
        },
        Leash::Knot(p) => {
            match knot_in_scene(cx, p) {
                Some(k) => {
                    let (_, riding) = attach(m, Leash::Tied(k, p));
                    if riding {
                        cx.push(Action::Leash(Note::Dismount { mob: m.id }));
                    }
                    scene.get(k)
                }
                None if !me_ok => {
                    // Dead on arrival: no knot is made for it.
                    if cx.entity_drops {
                        cx.push(Action::DropItem { pos: m.pos, stack: lead(), vel: None });
                    }
                    m.leash = None;
                    m.leash_spin = 0.0;
                    return;
                }
                None => {
                    // The simulation makes the knot after this pass; until then the
                    // fence block stands in for it.
                    cx.push(Action::Leash(Note::Tie { mob: m.id, pos: p }));
                    None
                }
            }
        }
        Leash::Entity(h, _) | Leash::Tied(h, _) => scene.get(h),
    };
    let h = match (m.leash, holder) {
        (Some(Leash::Knot(p)), None) => Holder::knot(p),
        (_, Some(e)) if me_ok && interacts(e) => Holder::of(e, cx),
        _ => {
            // Either end is gone: the lead comes off, as an item where things drop.
            drop(m, cx, cx.entity_drops);
            return;
        }
    };

    // Leashable.tickLeash: holders that take four leads hear of each one that uses them.
    if h.quad && quad(m) && holder.is_some_and(|e| e.ty == id::HAPPY_GHAST) {
        cx.push(Action::Leash(Note::Carried { holder: holder.map_or(0, |e| e.id) }));
    }
    let (snap, elastic) = distances(m.ty);
    let distance = length(sub(h.center, center(&m.bb())));
    // whenLeashedTo: a walking mob's home is where its holder is.
    if m.t.is_a(base::PATHFINDERMOB) {
        m.home = Some(([h.pos[0].floor() as i32, h.pos[1].floor() as i32, h.pos[2].floor() as i32], elastic as i32 - 1));
    }
    let mut spin = m.leash_spin;
    if distance > snap {
        cx.push(Action::Sound {
            java: "item.lead.break",
            bedrock: "lead.break",
            pos: h.pos,
            volume: 1.0,
            pitch: 1.0,
            source: 6,
            mob: Some((m.ty, false)),
            block: 0,
        });
        // leashTooFarBehaviour
        let_go(m, cx, true);
        if m.t.is_a(base::MOB) {
            m.ai.goals.set_flag(flag::MOVE, false);
        }
    } else if distance > elastic - h.width - m.width() && pull(m, cx, &h, elastic, &mut spin) {
        // onElasticLeashPull (`checkFallDistanceAccumulation`)
        if m.vel[1] > -0.5 && m.fall_distance > 1.0 {
            m.fall_distance = 1.0;
        }
        let b = m.b;
        b.leash_pulled(m, cx);
    } else {
        close_range(m, cx, &h);
    }
    m.yaw = (m.yaw as f64 - spin) as f32;
    spin *= angular_friction(m, cx) as f64;
    if m.leash.is_some() {
        m.leash_spin = spin;
    }
}

/// `angularFriction`: how fast the turning dies down.
fn angular_friction(m: &Mob, cx: &Cx) -> f32 {
    if m.on_ground {
        let below = motion::pos_below(m, cx.view);
        motion::block_friction(cx.view.block(below[0], below[1], below[2])) * 0.91
    } else if m.in_liquid() {
        0.8
    } else {
        0.91
    }
}

/// `checkElasticInteractions`: the stretched lead pulls the entity toward its holder and
/// turns it. False when no attachment point is beyond the slack length.
fn pull(m: &mut Mob, cx: &Cx, h: &Holder, slack: f64, spin: &mut f64) -> bool {
    let four = h.quad && quad(m);
    let (mine, theirs): (&[[f64; 3]], &[[f64; 3]]) = if four { (&QUAD, &QUAD) } else { (&ENTITY_POINT, &HOLDER_POINT) };
    // getHolderMovement(entity): a mob without AI counts as standing still.
    let known = known_movement(m, cx);
    let current = if m.t.is_a(base::MOB) && m.no_ai { [0.0; 3] } else { known };
    let my_yaw = m.yaw * DEG;
    let my_size = [m.width(), m.height(), m.width()];
    let their_yaw = h.yaw * DEG;
    let their_size = [h.width, h.height, h.width];
    let (mut force, mut torque, mut any) = ([0.0f64; 3], 0.0f64, false);
    for i in 0..mine.len() {
        let lever = y_rot([mine[i][0] * my_size[0], mine[i][1] * my_size[1], mine[i][2] * my_size[2]], -my_yaw);
        let object = [m.pos[0] + lever[0], m.pos[1] + lever[1], m.pos[2] + lever[2]];
        let arm = y_rot([theirs[i][0] * their_size[0], theirs[i][1] * their_size[1], theirs[i][2] * their_size[2]], -their_yaw);
        let pivot = [h.pos[0] + arm[0], h.pos[1] + arm[1], h.pos[2] + arm[2]];
        // computeDampenedSpringInteraction
        let distance = length(sub(object, pivot));
        if distance < slack {
            continue;
        }
        let n = normalize(sub(pivot, object));
        let stretch = distance - slack;
        let mut d = [n[0] * stretch, n[1] * stretch, n[2] * stretch];
        torque += lever[2] * d[0] - lever[0] * d[2];
        // Already moving that way: a gentler pull.
        if current[0] * d[0] + current[1] * d[1] + current[2] * d[2] >= 0.0 {
            let k = 0.3_f32 as f64;
            d = [d[0] * k, d[1] * k, d[2] * k];
        }
        force = [force[0] + d[0], force[1] + d[1], force[2] + d[2]];
        any = true;
    }
    if !any {
        return false;
    }
    let scale = if four { 0.25 } else { 1.0 };
    force = [force[0] * scale, force[1] * scale, force[2] * scale];
    torque *= scale;
    *spin += TORSION * torque;
    let rel = sub(h.movement, known);
    for a in 0..3 {
        m.vel[a] += force[a] * ELASTICITY[a] + rel[a] * STIFFNESS;
    }
    true
}

/// `Entity.getKnownMovement`: its own motion, or what the player steering it last did.
fn known_movement(m: &Mob, cx: &Cx) -> [f64; 3] {
    match m.controller.and_then(|c| cx.scene.get(c)) {
        Some(c) if c.player && is_alive(m) => cx.scene.known_movement(c),
        _ => m.vel,
    }
}

/// `PathfinderMob.closeRangeLeashBehaviour`: on a slack lead a walking mob keeps within
/// two blocks of its holder.
fn close_range(m: &mut Mob, cx: &mut Cx, h: &Holder) {
    if !m.t.is_a(base::PATHFINDERMOB) || !stays_close(m.ty) || panicking(m) {
        return;
    }
    m.ai.goals.set_flag(flag::MOVE, true);
    // Entity.distanceTo works in floats.
    let d = [(m.pos[0] - h.pos[0]) as f32, (m.pos[1] - h.pos[1]) as f32, (m.pos[2] - h.pos[2]) as f32];
    let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let n = normalize(sub(h.pos, m.pos));
    let by = (distance - 2.0).max(0.0) as f64;
    let to = [m.pos[0] + n[0] * by, m.pos[1] + n[1] * by, m.pos[2] + n[2] * by];
    let speed = follow_speed(m);
    let mut nav = std::mem::take(&mut m.ai.nav);
    nav.move_to(m, cx, to, speed);
    m.ai.nav = nav;
}

/// `PathfinderMob.isPanicking`.
fn panicking(m: &Mob) -> bool {
    m.ai.mind.has(super::brain::Mem::IsPanicking) || m.ai.goals.running::<super::goals::basic::Panic>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_pulls_toward_the_holder_and_turns() {
        // A point 8 blocks east of its pivot on a 6 block lead: 2 blocks of stretch west.
        let n = normalize(sub([0.0, 0.0, 0.0], [8.0, 0.0, 0.0]));
        assert_eq!(n, [-1.0, 0.0, 0.0]);
        // Vec3.yRot turns as vanilla does: a quarter turn takes +z to +x.
        let v = y_rot([0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2);
        assert!((v[0] - 1.0).abs() < 1e-6 && v[2].abs() < 1e-3, "{v:?}");
        assert_eq!(normalize([1.0e-6, 0.0, 0.0]), [0.0; 3], "too short to have a direction");
    }

    #[test]
    fn knots_sit_low_in_their_fence() {
        assert_eq!(knot_pos([3, -60, -7]), [3.5, -59.625, -6.5]);
        let h = Holder::knot([3, -60, -7]);
        assert_eq!(h.center, [3.5, -59.375, -6.5]);
    }

    #[test]
    fn long_leads_for_ghasts() {
        assert_eq!(distances(id::COW), (12.0, 6.0));
        assert_eq!(distances(id::HAPPY_GHAST), (16.0, 10.0));
    }
}
