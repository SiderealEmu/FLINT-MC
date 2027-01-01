//! The part of a player's motion that is the server's: the client moves the player, but the
//! vanilla server moves its own copy too, every tick, from where the client last put it and
//! without any keys (`LivingEntity.aiStep`, `travel`), and puts it back. The speed that
//! leaves is what a hit starts from (somebody standing is thrown 0.36 blocks a tick up,
//! somebody falling not at all), and how loud a swimmer or a splash is.
//!
//! And what the players around hear of one who walks, climbs, swims and falls into water
//! (`Entity.applyMovementEmissionAndPlaySound`): the player's own client makes those sounds
//! itself. Bedrock clients make them for the other players too.

use super::update::P;
use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::combat::{self, Flavor, Footing, Owed};
use crate::game::damage::DamageKind;
use crate::game::effect;
use crate::game::player::Doing;
use crate::game::gameevent::GameEvent;
use crate::game::mob::blocks::{Special, special};
use crate::game::mob::motion;
use crate::game::mob::track::{Body, MobUpdate};
use crate::game::mob::types_gen::attr;
use super::player_moves::Went;
use crate::game::mob::view::Region;
use crate::game::mob::way::Move;

/// How far steps and splashes are heard.
const HEARD: f64 = 16.0;

/// `LivingEntity.tick` for something the server moves: the speed that is left after a tick.
struct Motion {
    vel: [f64; 3],
    /// How far it got.
    moved: [f64; 3],
    /// It came down on something.
    grounded: bool,
    /// The speed it lost against a wall while gliding.
    crash: f64,
    /// It ran into a wall.
    wall: bool,
    /// How far it was to go, for the blocks on the way.
    asked: [f64; 3],
    /// It hung on a ladder or the like: no fall.
    climbs: bool,
    /// It came back off a slime block, a bed or, with the attribute, anything.
    bounced: bool,
}

/// The state behind `playAmethystStepSound`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chime {
    intensity: f32,
    last: u64,
}

impl Chime {
    /// Another step on crystal at tick `now`: the volume and pitch of the chime, at most one
    /// a second, louder and higher the longer the player walks on.
    fn ring(&mut self, now: u64, random: f32) -> Option<(f32, f32)> {
        if self.last != 0 && now < self.last + 20 {
            return None;
        }
        self.intensity *= 0.997_f64.powf((now - self.last) as f64) as f32;
        self.intensity = (self.intensity + 0.07).min(1.0);
        self.last = now;
        Some((0.1 + self.intensity * 1.2, 0.5 + self.intensity * random * 1.2))
    }
}

/// `Entity.waterSwimSound` and `doWaterSplashEffect`: how loud moving through water at speed
/// `v` is.
fn wet_volume(v: [f64; 3], scale: f32) -> f32 {
    let flat = 0.2_f32 as f64;
    ((v[0] * v[0] * flat + v[1] * v[1] + v[2] * v[2] * flat).sqrt() as f32 * scale).min(1.0)
}

impl Player {
    /// A new speed (`setDeltaMovement` and `syncVelocity`): the client is told at the end of
    /// the tick, and the player's next push starts from it.
    pub(super) fn thrown(&mut self, v: [f64; 3]) {
        self.melee.server_vel = v;
        self.melee.owed = Owed::Push;
        self.tracker.force = true;
    }

    /// Tell the client the speed it is owed, if any. (Mojang's Bedrock server leaves a player
    /// that was hurt but not pushed alone.)
    pub(super) fn tell_speed(&mut self) -> bool {
        let owed = std::mem::take(&mut self.melee.owed);
        if owed == Owed::Push || owed == Owed::Hurt && self.snap.edition == Edition::Java {
            self.send(Event::Velocity(self.melee.server_vel));
        }
        owed != Owed::Nothing
    }

    /// `Entity.push`, on top of how the player moves already.
    pub(super) fn pushed(&mut self, v: [f64; 3]) {
        if v == [0.0; 3] {
            return;
        }
        let s = &mut self.melee.server_vel;
        *s = [s[0] + v[0], s[1] + v[1], s[2] + v[2]];
        self.tracker.force = true;
    }

    /// `getEffectiveGravity`.
    pub(super) fn pull(&self) -> f64 {
        let g = self.attr(attr::GRAVITY);
        if self.melee.server_vel[1] <= 0.0 && self.effect(effect::SLOW_FALLING).is_some() { g.min(0.01) } else { g }
    }
}

impl Sim {
    /// `ServerEntity.sendChanges` for players, in id order: what of their data and attributes is
    /// others, where they are, and the speeds that hits and pushes left.
    pub(super) fn tell_of_players(&mut self) {
        let mut ids: Vec<i32> = self.players.keys().copied().collect();
        ids.sort_unstable();
        let (mut java, mut looks, mut attributes) = (Vec::new(), Vec::new(), Vec::new());
        // (Every start and stop of a walker is news to Bedrock players alone.)
        let mut bedrock_looks = Vec::new();
        let mut dressed = Vec::new();
        let now = self.tick;
        for id in ids {
            let spins = self.eng.spins.contains_key(&id);
            let Some(p) = self.players.get_mut(&id) else { continue };
            p.show_stance();
            if p.post_effects_dirty {
                p.tell_post_effects();
            }
            let placed = p.placed.load(std::sync::atomic::Ordering::Relaxed);
            if std::mem::replace(&mut p.tracker.placed, placed) != placed {
                // (Where the teleport turned it: what its client says since then turns the body.)
                p.tracker.facing = f32::from_bits(p.placed_facing.load(std::sync::atomic::Ordering::Relaxed));
            }
            // Others see the health too (in the look).
            let seen = &p.snap.look;
            let moved = p.health.max(0.0) != seen.health || p.absorption != seen.absorption || p.score != seen.score;
            let again = std::mem::take(&mut p.flags_again);
            // (Nobody follows a body that is gone; the next one is looked at anew.)
            if (std::mem::take(&mut p.effects_dirty) || moved || again) && !p.unseeing() {
                let look = p.look();
                if again || *p.snap.look != look {
                    let for_all = again || !look.same_for_java(&p.snap.look);
                    p.tracker.data_changed |= for_all;
                    p.snap.look = Arc::new(look);
                    let look = p.snap.look.clone();
                    let to = if for_all { &mut looks } else { &mut bedrock_looks };
                    to.push(if again { Event::LookAgain { id, look } } else { Event::Look { id, look } });
                }
            }
            // (`ColorParticleOption` has no `equals`: a colour set again is news on Java's server.)
            if std::mem::take(&mut p.effects_again) && p.gamemode != 3 {
                p.tracker.data_changed |= p.snap.look.particles.iter().any(|q| effect::particle_has_color(q.0));
            }
            // What was told as it happened is news for the tracker as well.
            let doing = Doing { using: p.using.as_ref().map(|u| (u.hand, u.start)), spins, bed: p.sleep.bed, shoulders: p.snap.shoulders };
            p.tracker.data_changed |= p.doing_told != doing;
            p.doing_told = doing;
            let mut due = false;
            if !p.body_gone() {
                let gliding = p.fall_flying;
                let body = Body { id, pos: &p.snap.pos, vel: p.melee.server_vel, on_ground: p.melee.grounded, riding: p.vehicle.is_some(), gliding };
                due = p.tracker.changes(&body, now, &mut java);
            }
            // (Attributes wait for the next update. A Bedrock client moves by its own.)
            if (due || p.snap.edition == Edition::Bedrock) && std::mem::take(&mut p.attrs_changed) {
                let list: Vec<_> = p.attrs.iter().filter(|a| a.synced() && !p.attrs_sent.iter().any(|s| s == *a)).cloned().collect();
                let speed = p.attr(attr::MOVEMENT_SPEED) as f32;
                let sent_speed = p.attrs_sent.iter().find(|a| a.id == attr::MOVEMENT_SPEED).map(|a| a.value() as f32);
                if !list.is_empty() || sent_speed != Some(speed) {
                    attributes.push(Event::Attributes { id, list, speed });
                    p.show_attrs();
                }
                p.attrs_sent = p.attrs.clone();
            }
            if p.tell_speed() {
                java.push(MobUpdate::Motion { id, vel: p.melee.server_vel });
            }
            if (!p.wears.all.is_empty() || p.snap.on_body.is_some()) && p.show_on_body(now, &mut java) {
                dressed.push(id);
            }
        }
        // (Before the turns of what is new on them.)
        dressed.into_iter().for_each(|id| self.tell_on_body(id));
        if !java.is_empty() {
            self.broadcast(Event::Moves { moved: Vec::new(), java, wire: Default::default(), bedrock: Default::default() });
        }
        for e in bedrock_looks {
            self.broadcast_only(Some(Edition::Bedrock), e);
        }
        for e in looks.into_iter().chain(attributes) {
            self.broadcast(e);
        }
    }

    /// `yHeadRot = getYRot()` at the end of a player's own turn: others see the head turn after
    /// the body.
    pub(super) fn head_follows(&mut self, id: i32) {
        if let Some(p) = self.players.get_mut(&id).filter(|p| !p.body_gone() && p.sleep.bed.is_none()) {
            p.tracker.facing = p.snap.pos.yaw;
        }
    }

    /// `LivingEntity.markHurt` and `dealDefaultKnockback`: what a hit that counts in full does
    /// to the motion of a player. It is thrown away from where the damage comes from (`from`,
    /// else the attacker), or anywhere when that is nowhere. `blocked`: a shield took part of
    /// the hit.
    pub(super) fn jolt(&mut self, id: i32, kind: DamageKind, attacker: Option<i32>, from: Option<super::shield::DamageFrom>, blocked: bool) {
        let source = from.map(|f| f.pos).or_else(|| self.entity_pos(attacker?));
        let Some(p) = self.players.get_mut(&id) else { return };
        if !kind.no_impact() {
            p.melee.owed = p.melee.owed.max(Owed::Hurt);
        }
        if kind.no_knockback() {
            return;
        }
        let [x, z] = match (from.and_then(|f| f.along), source) {
            (Some([x, z]), _) => [-x, -z],
            (None, Some(s)) => [s[0] - p.snap.pos.x, s[2] - p.snap.pos.z],
            (None, None) => [0.0; 2],
        };
        if !blocked {
            // `ServerPlayer.indicateDamage`: the view tilts away from the blow.
            p.send(Event::HurtTilt { yaw: (mob::atan2(z, x) * (180.0 / std::f32::consts::PI) as f64 - p.snap.pos.yaw as f64) as f32 });
        }
        match self.s.combat.knockback {
            Flavor::Java => self.knock_player(id, mob::combat::KNOCKBACK, x, z),
            Flavor::Bedrock => {
                let Some(t) = self.knock_target_bedrock(id) else { return };
                self.blow_starts_from(id, t.vel);
                let turn = fastrand::f64() * std::f64::consts::TAU;
                let v = combat::knockback_bedrock(&t, combat::unit(-x, -z, [turn.cos(), turn.sin()]), false, 0);
                if v != t.vel
                    && let Some(p) = self.players.get_mut(&id)
                {
                    p.thrown(v);
                }
            }
        }
    }

    /// `Entity.push` on a player: added to its motion. As on vanilla a Java player's client
    /// hears of it only if a hurt goes with it; `sync` sends it either way.
    pub(super) fn push_player(&mut self, id: i32, vel: [f64; 3], sync: bool) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.alive() && p.gamemode != 3) else { return };
        p.pushed(vel);
        if vel != [0.0; 3] && (sync || p.snap.edition == Edition::Bedrock) {
            p.melee.owed = Owed::Push;
        }
    }

    /// `LivingEntity.knockback` for a player: thrown away from `(x, z)`. The client hears of
    /// it with the hurt, if that counted; the player's next push starts from it either way.
    pub(super) fn knock_player(&mut self, id: i32, strength: f64, mut x: f64, mut z: f64) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let resistance = p.attr(super::attribute::KNOCKBACK_RESISTANCE).clamp(0.0, 1.0);
        if resistance >= 1.0 || strength <= 0.0 {
            return;
        }
        while x * x + z * z < 1.0e-5 {
            x = (fastrand::f64() - fastrand::f64()) * 0.01;
            z = (fastrand::f64() - fastrand::f64()) * 0.01;
        }
        let len = (x * x + z * z).sqrt();
        let t = combat::Target { vel: p.melee.server_vel, on_ground: p.melee.grounded, resistance };
        p.tracker.force = true;
        p.melee.server_vel = combat::knock_java(&t, t.vel, strength, [x / len, z / len]);
        if p.melee.owed == Owed::Hurt {
            p.melee.owed = Owed::Push;
        }
    }

    /// Once a tick for each living player: the server moves its copy of them.
    pub(super) fn player_server_motion(&mut self, id: i32) {
        if let Some(p) = self.players.get_mut(&id)
            && p.fall_distance > 0.0
            && (p.vehicle.is_some() || p.is_flying() || p.effect(effect::SLOW_FALLING).is_some() || p.effect(effect::LEVITATION).is_some())
        {
            p.end_fall();
        }
        let (moved, wall) = self.server_moves(id);
        if !self.eng.spins.is_empty() {
            self.spin_attack_step(id, moved, wall);
        }
    }

    /// How far it moved its copy, and whether into a wall.
    fn server_moves(&mut self, id: i32) -> ([f64; 3], bool) {
        const NOT: ([f64; 3], bool) = ([0.0; 3], false);
        let Some(p) = self.players.get_mut(&id) else { return NOT };
        p.melee.slid = [0.0; 3];
        // (`Entity.move` of a body that was taken out of the world makes no sound.)
        if p.body_gone() {
            return NOT;
        }
        // Somebody asleep does not go anywhere, but sculk hears how the mattress gives. Nor does a
        // rider (`Entity.rideTick` stops it, and its own tick then only pulls at it).
        if p.sleep.bed.is_some() && p.vehicle.is_none() {
            let (v, g, at) = (p.melee.server_vel, p.pull(), p.feet());
            let Some(p) = self.players.get(&id) else { return NOT };
            let m = self.server_travel(p, v, g);
            if let Some(p) = self.players.get_mut(&id) {
                p.melee.server_vel = m.vel;
            }
            if m.bounced {
                self.player_bounced(id, [0, 1, 2].map(|i| at[i] + m.moved[i]));
            }
            return NOT;
        }
        if p.vehicle.is_some() {
            let g = p.pull();
            let Some(p) = self.players.get(&id) else { return NOT };
            // (`rideTick` stopped it; who bumped into it since counts.)
            let m = self.server_travel(p, p.melee.server_vel, g);
            if let Some(p) = self.players.get_mut(&id) {
                (p.melee.server_vel, p.melee.slid) = (m.vel, m.moved);
            }
            return NOT;
        }
        let v = &mut p.melee.server_vel;
        if v[0] * v[0] + v[2] * v[2] < 9.0e-6 {
            (v[0], v[2]) = (0.0, 0.0);
        }
        if v[1].abs() < 0.003 {
            v[1] = 0.0;
        }
        let v = *v;
        let g = p.pull();
        // (A step that was due while the player flew or crept is taken now, though they stand.)
        let due = p.emit.move_dist > p.emit.next_step;
        let plain = !due && !p.env.in_water && !p.env.in_lava && !p.is_flying() && !p.fall_flying;
        // Nearly everyone, nearly always: standing or walking on the ground, held down by it.
        // (One without any speed was just put there by a command, which only claims that there
        // is ground.)
        if p.melee.grounded && plain && p.env.held == [0.0; 3] && v[0] == 0.0 && v[2] == 0.0 && v[1] < 0.0 && -v[1] <= g && p.effect(effect::LEVITATION).is_none() && self.held_up(id) {
            let Some(p) = self.players.get_mut(&id) else { return NOT };
            p.melee.server_vel[1] = -g * motion::modified_friction(0.98, p.attr(attr::AIR_DRAG_MODIFIER) as f32) as f64;
            p.melee.stopped_below = true;
            return NOT;
        }
        let Some(p) = self.players.get(&id) else { return NOT };
        let m = self.server_travel(p, v, g);
        let pos = [p.snap.pos.x + m.moved[0], p.snap.pos.y + m.moved[1], p.snap.pos.z + m.moved[2]];
        let Some(p) = self.players.get_mut(&id) else { return NOT };
        p.melee.server_vel = m.vel;
        p.melee.slid = m.moved;
        if m.asked[1] != 0.0 {
            p.stands(m.grounded, pos, m.moved);
            p.melee.stopped_below = m.grounded;
        }
        p.env.held = [0.0; 3];
        if m.climbs {
            p.end_fall();
        }
        if m.bounced {
            self.player_bounced(id, pos);
        }
        let Some(p) = self.players.get_mut(&id) else { return NOT };
        let gone = motion::len2(m.moved);
        if p.alive() && (gone > 1.0e-7 || motion::len2(m.asked) - gone < 1.0e-7) {
            p.record_move(Move { from: p.feet(), to: pos, asked: Some(m.asked) });
        }
        // Its steps count as well: somebody on a ladder slides down in the server's eyes,
        // and is heard more than their climb alone would be.
        if due || m.moved != [0.0; 3] {
            // (How loud one swims goes by the speed during the move, before the water slows it.)
            let during = [0, 1, 2].map(|i| if m.moved[i] == m.asked[i] { m.asked[i] } else { 0.0 });
            p.melee.server_vel = during;
            self.walked(id, m.moved, pos, m.grounded);
            if let Some(p) = self.players.get_mut(&id) {
                p.melee.server_vel = m.vel;
            }
        }
        // `handleFallFlyingCollisions`.
        let harm = (m.crash * 10.0 - 3.0) as f32;
        if harm > 0.0 {
            let (java, bedrock) = if harm as i32 > 4 { ("entity.player.big_fall", "fall.big") } else { ("entity.player.small_fall", "fall.small") };
            self.player_sound(id, pos, java, 1.0, 1.0);
            self.player_level_sound(id, false, 0.0, bedrock, -1);
            self.hurt(id, harm, DamageKind::FlyIntoWall, None, 0.0);
        }
        (m.moved, m.wall)
    }

    /// `restituteMovementAfterCollisions`: what is left of speed `v` under gravity `g` after a
    /// move that began at `from` and may have met something, and whether it bounced off that.
    pub(super) fn rebound(&self, p: &Player, v: [f64; 3], went: &Went, from: [f64; 3], g: f64) -> ([f64; 3], bool) {
        let (asked, moved) = (went.asked, went.moved);
        let bouncy = if p.env.sneaking { 0.0 } else { p.attr(attr::BOUNCINESS) };
        let (mut after, mut bounced) = (v, false);
        for axis in [0, 2] {
            if !motion::mth_equal(asked[axis], moved[axis]) {
                after[axis] = -v[axis] * bouncy;
                bounced |= bouncy > 0.0;
            }
        }
        // (A move that goes neither up nor down, though it may climb a step, leaves
        // `verticalCollision` as it was, and that counts only for who runs into something.)
        let level = asked[1] == 0.0;
        let aside = [0, 2].into_iter().any(|a| !motion::mth_equal(asked[a], moved[a]));
        let met = if level { aside && p.melee.stopped_below } else { asked[1] != moved[1] };
        if met {
            let mut k = bouncy;
            if asked[1] < 0.0 || level {
                let under = self.bs([from[0].floor() as i32, (from[1] + moved[1] - 0.2_f32 as f64).floor() as i32, from[2].floor() as i32]);
                let bounces = -v[1] > g && !p.env.sneaking && !motion::suppresses_bounce(under);
                k = if bounces { bouncy.max(motion::bounce_restitution(under) as f64) } else { 0.0 };
            }
            after[1] = 0.0;
            if k > 0.0 {
                bounced = true;
                let part = moved[1] / v[1];
                let drag = motion::modified_friction(0.98, p.attr(attr::AIR_DRAG_MODIFIER) as f32) as f64;
                after[1] = (part * g - v[1]) * (1.0 + part * (drag - 1.0)) * k;
            }
        }
        (after, bounced)
    }

    /// What a player's bounce does besides (`Block.bounceOn`, `GameEvent.BOUNCE`).
    pub(super) fn player_bounced(&mut self, id: i32, at: [f64; 3]) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.tracker.bounced = true;
        let Some(p) = self.players.get(&id) else { return };
        let (under, _) = self.player_support(at, p.width(), Some(Footing { at, came: [0.0; 3] }));
        let state = self.bs([under[0], (at[1] - 0.2_f32 as f64).floor() as i32, under[2]]);
        if registry().block_of(state).name == "shelf_mushroom" {
            let below = [under[0], (at[1] - 0.500001_f32 as f64).floor() as i32, under[2]];
            let pos = below.map(|c| c as f64 + 0.5);
            self.broadcast_near(pos, 16.0, Event::Sound { java: "block.shelf_mushroom.bounce", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        }
        self.game_event(GameEvent::Bounce, at, GameCtx::by(id));
    }

    /// `LivingEntity.travel` with no keys pressed, at speed `v` under gravity `g`.
    fn server_travel(&self, p: &Player, v: [f64; 3], g: f64) -> Motion {
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let feet = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
        // (`Player.travel`: nobody flies who sits on something.)
        let (flying, was_grounded) = (p.is_flying() && p.vehicle.is_none(), p.melee.grounded);
        let region = Region::new(&self.world);
        let mut v = v;
        // `Player.travel`: swimmers go where they look.
        if p.stance.swimming && !flying {
            let look = motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw)[1];
            if look <= 0.0 || fluid_at(self.bs([feet[0], (at[1] + 1.0 - 0.1).floor() as i32, feet[2]])) {
                v[1] += (look - v[1]) * if look < -0.2 { 0.085 } else { 0.06 };
            }
        }
        let climbing = !flying && p.gamemode != 3 && !self.nook(p).is_open(feet, feet) && motion::climbs_at(&region, feet, p.fall_flying);
        let wet = (p.env.in_water || p.env.in_lava) && !flying;
        let gliding = p.fall_flying && !wet && !climbing;
        if gliding {
            v = motion::glide(v, p.snap.pos.pitch, p.snap.pos.yaw, g);
        } else if climbing && !wet {
            // `handleOnClimbable`: slowly down, or not at all holding on.
            let max = 0.15_f32 as f64;
            let holds = p.env.sneaking && special(self.bs(feet)) != Special::Scaffolding;
            v = [v[0].clamp(-max, max), v[1].max(-max), v[2].clamp(-max, max)];
            if v[1] < 0.0 && holds {
                v[1] = 0.0;
            }
        }
        // `Entity.move`: what sticks to it lets it go only so far, and takes its speed.
        let by = p.env.held;
        let held = by != [0.0; 3];
        let mut asked = if held { [v[0] * by[0], v[1] * by[1], v[2] * by[2]] } else { v };
        let mut moved = asked;
        if p.gamemode != 3 && asked != [0.0; 3] {
            let (mut bb, walls) = (p.bb(), self.walls_for(p));
            // Bedrock's places are single floats: who stands on what does not end at a whole block
            // (a happy ghast) may be a hair inside it, where nothing would hold them up.
            let hair = if p.snap.edition == Edition::Bedrock { 2.0e-4 } else { 0.0 };
            bb.min[1] += hair;
            asked = walls.kept_on_edge(p, &bb, asked);
            moved = motion::collide_stepping(&bb, asked, p.attr(attr::STEP_HEIGHT) as f32, was_grounded, |area, out| walls.boxes(&bb, area, out));
            if hair != 0.0 && asked[1] < 0.0 && moved[1] != asked[1] {
                moved[1] = (moved[1] + hair).min(0.0);
            }
        }
        let hit = [!motion::mth_equal(asked[0], moved[0]), asked[1] != moved[1], !motion::mth_equal(asked[2], moved[2])];
        let mut grounded = was_grounded;
        if asked[1] != 0.0 {
            grounded = hit[1] && asked[1] < 0.0;
        }
        let (mut after, bounced) = self.rebound(p, v, &Went { to: at, asked, moved, fine: true }, at, g);
        if held {
            after = [0.0; 3];
        }
        if after[0] != 0.0 || after[2] != 0.0 {
            let to = [at[0] + moved[0], at[1] + moved[1], at[2] + moved[2]];
            let footing = if asked[1] != 0.0 { grounded.then_some(Footing { at: to, came: moved }) } else { p.footing() };
            let f = self.block_speed_at(p, to, footing) as f64;
            (after[0], after[2]) = (after[0] * f, after[2] * f);
        }
        let wall = hit[0] || hit[2];
        let flat = |v: [f64; 3]| (v[0] * v[0] + v[2] * v[2]).sqrt();
        let crash = if gliding && wall { flat(p.melee.server_vel) - flat(after) } else { 0.0 };
        let vel = if gliding {
            after
        } else if wet {
            let falling = v[1] <= 0.0;
            if climbing && wall {
                after[1] = 0.2;
            }
            if p.env.in_water {
                let mut slow = if p.sprinting { 0.9 } else { 0.8_f32 };
                let walker = p.attr(attr::WATER_MOVEMENT_EFFICIENCY) as f32 * if was_grounded { 1.0 } else { 0.5 };
                if walker > 0.0 {
                    slow += (0.54600006 - slow) * walker;
                }
                if p.effect(effect::DOLPHINS_GRACE).is_some() {
                    slow = 0.96;
                }
                let v = [after[0] * slow as f64, after[1] * 0.8_f32 as f64, after[2] * slow as f64];
                if p.sprinting { v } else { motion::fluid_falling(g, falling, v) }
            } else {
                let v = if p.env.lava_depth > 0.4 {
                    after.map(|c| c * 0.5)
                } else {
                    let v = [after[0] * 0.5, after[1] * 0.8_f32 as f64, after[2] * 0.5];
                    if p.sprinting { v } else { motion::fluid_falling(g, falling, v) }
                };
                [v[0], v[1] - g / 4.0, v[2]]
            }
        } else {
            // `travelInAir`.
            let slip = if was_grounded && (after[0] != 0.0 || after[2] != 0.0) {
                motion::modified_friction(motion::block_friction(self.player_moves_on(p, at, p.footing())), p.attr(attr::FRICTION_MODIFIER) as f32)
            } else {
                1.0
            };
            if climbing && wall {
                after[1] = 0.2;
            }
            let up = match p.effect(effect::LEVITATION) {
                Some(l) => after[1] + (0.05 * (l.amplifier as f64 + 1.0) - after[1]) * 0.2,
                None => after[1] - g,
            };
            let drag = p.attr(attr::AIR_DRAG_MODIFIER) as f32;
            let along = (slip * motion::modified_friction(0.91, drag)) as f64;
            [after[0] * along, up * motion::modified_friction(0.98, drag) as f64, after[2] * along]
        };
        // `Player.travel`: flying ignores the pull.
        let vel = if flying { [vel[0], v[1] * 0.6, vel[2]] } else { vel };
        Motion { vel, moved, grounded, crash, wall, asked, climbs: climbing && !wet, bounced }
    }

    /// `applyMovementEmissionAndPlaySound`: a player moved by `d` to `at`, on foot if
    /// `grounded`. Runs for every move, so it only looks at blocks when a step is due or
    /// the player goes up or down (climbing counts its height).
    pub(super) fn walked(&mut self, id: i32, d: [f64; 3], at: [f64; 3], grounded: bool) {
        let Some(p) = self.players.get(&id) else { return };
        // `Player.getMovementEmission`: none while flying or sneaking along the ground.
        // A jump of more than a few blocks in one packet is a teleport, not a walk.
        let len = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        if p.gamemode == 3 || p.is_flying() || p.env.sneaking && grounded || len > 100.0 {
            return;
        }
        let (crouching, swimming, in_water, vel) = (p.stance.pose == super::super::stance::pose::CROUCHING, p.stance.swimming, p.env.in_water, p.melee.server_vel);
        let (mut e, width) = (p.emit, p.width());
        // (Only a move up or down looks for what holds it up now.)
        let footing = if d[1] != 0.0 { grounded.then_some(Footing { at, came: d }) } else { p.footing() };
        let mut support = None;
        let mut climbed = 0.0;
        if d[1] != 0.0 {
            let s = self.player_support(at, width, footing);
            if motion::climbable_state(s.1) {
                climbed = d[1];
            }
            support = Some(s);
        }
        e.move_dist += ((d[0] * d[0] + d[2] * d[2] + climbed * climbed).sqrt() * 0.6_f32 as f64) as f32;
        let mut step = None;
        if e.move_dist > e.next_step {
            let (on, state) = support.unwrap_or_else(|| self.player_support(at, width, footing));
            if !registry().info(state).has(flag::AIR) {
                let walks = |s: u16| (grounded || motion::climbable_state(s) || crouching && d[1] == 0.0) && !swimming && !registry().info(s).has(flag::AIR);
                // `getOnPosLegacy`: the block a little further down (under a carpet) sounds.
                let under = [on[0], (at[1] - 0.2_f32 as f64).floor() as i32, on[2]];
                let tall = matches!(special(state), Special::Fence | Special::Wall | Special::FenceGate);
                let under = if under == on || tall { (on, state) } else { (under, self.bs(under)) };
                let (sounds, felt) = (walks(under.1), walks(state));
                if sounds || felt {
                    e.next_step = e.move_dist.floor() + 1.0;
                    step = Some((sounds.then_some(under), felt.then_some(GameEvent::Step), state));
                } else if in_water {
                    e.next_step = e.move_dist.floor() + 1.0;
                    step = Some((None, Some(GameEvent::Swim), state));
                }
            }
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.emit = e;
        }
        let Some((sound, felt, state)) = step else { return };
        if let Some((on, state)) = sound {
            self.step_sound(id, at, on, state, in_water, vel);
        }
        match felt {
            Some(GameEvent::Swim) => {
                self.swim_sound(id, at, vel);
                self.game_event(GameEvent::Swim, at, super::gameevent::GameCtx::by(id));
            }
            Some(ev) => self.game_event(ev, at, super::gameevent::GameCtx::by_block(Some(id), state)),
            None => {}
        }
    }

    /// `Player.playStepSound` and the chime of `walkingStepSound`.
    fn step_sound(&mut self, id: i32, at: [f64; 3], on: P, state: u16, in_water: bool, vel: [f64; 3]) {
        if in_water {
            self.swim_sound(id, at, vel);
            self.block_step_sound(id, at, state, 0.05, 0.8);
        } else {
            // `getPrimaryStepSoundBlockPos`: what lies on the block (snow, petals, carpets).
            let above = self.bs([on[0], on[1] + 1, on[2]]);
            if motion::tag_has("combination_step_sound_blocks", above) {
                self.block_step_sound(id, at, above, 0.15, 1.0);
                self.block_step_sound(id, at, state, 0.05, 0.8);
            } else if motion::tag_has("inside_step_sound_blocks", above) {
                self.block_step_sound(id, at, above, 0.15, 1.0);
            } else {
                self.block_step_sound(id, at, state, 0.15, 1.0);
            }
        }
        if motion::tag_has("crystal_sound_blocks", state) {
            let (now, random) = (self.tick, fastrand::f32());
            if let Some((volume, pitch)) = self.players.get_mut(&id).and_then(|p| p.emit.chime.ring(now, random)) {
                self.player_sound(id, at, "block.amethyst_block.chime", volume, pitch);
            }
        }
    }

    fn block_step_sound(&self, id: i32, at: [f64; 3], state: u16, volume: f32, pitch: f32) {
        if let Some(s) = crate::data::sounds::block_sounds(state).filter(|s| !s.step.is_empty()) {
            self.player_sound(id, at, s.step, s.volume * volume, s.pitch * pitch);
        }
    }

    /// `Entity.waterSwimSound`.
    fn swim_sound(&self, id: i32, at: [f64; 3], vel: [f64; 3]) {
        self.player_sound(id, at, "entity.player.swim", wet_volume(vel, 0.35), wet_pitch());
    }

    /// `doWaterSplashEffect`: a player goes into water (the bubbles are the client's).
    pub(super) fn player_splash(&mut self, id: i32) {
        let Some(p) = self.players.get(&id).filter(|p| p.gamemode != 3) else { return };
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let volume = wet_volume(p.melee.server_vel, 0.2);
        let java = if volume < 0.25 { "entity.player.splash" } else { "entity.player.splash.high_speed" };
        self.player_sound(id, at, java, volume, wet_pitch());
        // (Mojang's Bedrock server says nothing of one who comes to be in water without a speed.)
        if splash_data(volume) > 0 {
            self.player_level_sound(id, true, 0.9, "splash", splash_data(volume));
        }
        self.game_event(GameEvent::Splash, at, super::gameevent::GameCtx::by(id));
    }

    /// A sound of the player's, `up` above its feet, for the Bedrock players around, and for
    /// the player itself with `own` (Mojang's server plays a dive to the diver too).
    pub(super) fn player_level_sound(&self, id: i32, own: bool, up: f64, name: &'static str, extra: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y + up, p.snap.pos.z];
        self.broadcast_near_except((!own).then_some(id), pos, HEARD, Event::PlayerSound { id, pos, name, extra });
    }

    /// `Player.playSound`: for the Java players around but the one who makes it.
    pub(super) fn player_sound(&self, id: i32, pos: [f64; 3], java: &'static str, volume: f32, pitch: f32) {
        let ev = Event::MobSound { java, bedrock: "", pos, volume, pitch, source: PLAYERS, entity: "minecraft:player", baby: false, block: 0 };
        self.broadcast_near_except(Some(id), pos, crate::game::enchant_fx::sound_reach(java, volume), ev);
    }
}

/// What a splash of this volume carries as extra data on Bedrock: a tenth of the speed times
/// 2^25, as Mojang's server sends it.
pub fn splash_data(volume: f32) -> i32 {
    (volume * 16_777_216.0) as i32
}

fn wet_pitch() -> f32 {
    1.0 + (fastrand::f32() - fastrand::f32()) * 0.4
}

fn fluid_at(state: u16) -> bool {
    !crate::game::fluid::of(state).is_empty()
}
