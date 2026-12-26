//! Plugins' own particles (`plugin::sparks`), for Java clients.
//!
//! A pack cannot add a particle to Java's game, so each one is a text display with one character:
//! its picture, which always faces the player. Only this client is told of it. The client moves,
//! turns, sizes and fades such an entity by itself from where it is to what it was last told, so
//! a particle takes a few packets in its life: as many as its way has bends.
//!
//! Checked against the code of the 26.4.1 client (`Display`, `Display.TextDisplay`,
//! `DisplayRenderer.TextDisplayRenderer`).

use super::Play;
use crate::game::command_out::CmdEvent;
use crate::game::mob::types_gen::{meta, ser};
use crate::java::packets::{JavaPut, cb};
use crate::net::buf::Put;
use crate::plugin::content;
use crate::plugin::sparks::{Burst, FONT, GLYPH, Kind, MOST};
use crate::text::Text;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

mod effects;

/// The numbers of these entities: after those of `apart`, and before those of cracks in blocks.
const FIRST: i32 = -(1 << 29);
const NUMBERS: i32 = 1 << 28;

/// How many a client has at the same time, or fewer where the connection or the device is slow.
const MOST_AT_ONCE: i32 = 512;

const TICK: Duration = Duration::from_millis(50);
/// The client takes what it is told within one of its ticks for one and the same, so whatever is to
/// begin from what it was told before comes this many ticks later.
const APART: u32 = 2;
/// The longest way it goes by itself, in ticks, and the shortest where its way is bent.
const LONGEST: u32 = 57;
const SHORTEST: u32 = 3;
/// How far a straight way may be from the bent one, in blocks.
const OFF: f32 = 0.05;
/// Of 26.x's `Display.BillboardConstraints`: it always faces the player.
pub(super) const CENTER: u8 = 3;
/// `Brightness.FULL_BRIGHT` packed.
pub(super) const BRIGHT: i32 = 15 << 4 | 15 << 20;

/// The particles a client has.
pub(super) struct Sparks {
    all: Vec<Spark>,
    effects: effects::Effects,
    /// Their ticks are counted from here.
    since: Instant,
    told: i32,
}

impl Default for Sparks {
    fn default() -> Sparks {
        Sparks { all: Vec::new(), effects: Default::default(), since: Instant::now(), told: 0 }
    }
}

impl Sparks {
    /// All entities, for a client that is to forget them.
    pub(super) fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.all.iter().map(|s| s.id).chain(self.effects.ids())
    }

    /// The client is in another dimension and has forgotten them all.
    pub(super) fn clear(&mut self) {
        self.all.clear();
        self.effects = Default::default();
    }

    /// When the client has to be told something of one of them.
    pub(super) fn deadline(&self) -> Option<Instant> {
        let all = self.all.iter().map(|s| s.born + s.due() as u64);
        all.chain(self.effects.due()).min().map(|tick| self.since + TICK * tick as u32)
    }

    fn now(&self) -> u64 {
        (self.since.elapsed().as_millis() / TICK.as_millis()) as u64
    }

    /// The number of the next one.
    fn number(&mut self) -> i32 {
        let number = FIRST + self.told;
        self.told = (self.told + 1) % NUMBERS;
        number
    }
}

/// Where one flies, tick by tick.
#[derive(Clone, Debug)]
struct Flight {
    age: u32,
    pos: [f64; 3],
    speed: [f64; 3],
    gravity: f64,
    drag: f64,
}

impl Flight {
    fn go(&mut self, age: u32) {
        while self.age < age {
            self.age += 1;
            self.speed[1] -= self.gravity;
            for (p, v) in self.pos.iter_mut().zip(&mut self.speed) {
                *p += *v;
                *v *= 1.0 - self.drag;
            }
        }
    }

    /// How many ticks it flies as good as straight ahead; None if it goes nowhere.
    fn straight(&self) -> Option<u32> {
        let speed = self.speed.iter().map(|v| v * v).sum::<f64>().sqrt();
        let bend = self.gravity.abs() + self.drag * speed;
        if bend == 0.0 {
            return (speed > 0.0).then_some(LONGEST);
        }
        // (A few lengths only: each other one than before has to be told.)
        let ticks = (8.0 * OFF as f64 / bend).sqrt() as u32;
        Some([40, 20, 12, 7, 5].into_iter().find(|n| *n <= ticks).unwrap_or(SHORTEST))
    }
}

struct Spark {
    id: i32,
    kind: Arc<Kind>,
    /// `#ff8800`.
    colour: String,
    scale: f32,
    /// The tick it appeared in, and how many it lives.
    born: u64,
    life: u32,
    flight: Flight,
    /// Where the client was told that it goes, in 1/4096 blocks, and how fast.
    at: [i64; 3],
    ticks: u32,
    /// The degrees it starts with and turns by.
    angle: f32,
    spin: f32,
    /// The age at which the client is told the next part of its way, and of its look.
    moves: u32,
    looks: u32,
    /// Which picture the client shows.
    frame: u32,
}

/// What a client is told of the look of one: what differs from before, and how long it takes
/// to look so.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    frame: Option<u32>,
    /// Ticks, None where nothing but the picture changes in its life.
    takes: Option<u32>,
    size: Option<f32>,
    angle: Option<f32>,
    opacity: Option<u8>,
}

const NEVER: u32 = u32::MAX;

/// How far away a client draws a particle that everyone is to see (`/particle ... force`), as
/// `Display.shouldRenderAtSqrDistance` counts: in 64 blocks. That is as far as such a particle is
/// sent. The others are left as every display is: nobody further away than 32 blocks hears of them.
const FAR: f32 = 8.0;

impl Spark {
    fn due(&self) -> u32 {
        self.life.min(self.moves).min(self.looks)
    }

    /// In 1/4096 blocks, as the client counts.
    fn exact(pos: [f64; 3]) -> [i64; 3] {
        pos.map(|v| (v * 4096.0 + 0.5).floor() as i64)
    }

    /// The next part of its way: how far it goes, and in how many ticks. What it goes in the last of
    /// them is told again with the next part, so that it does not wait for that one.
    fn go_on(&mut self) -> Option<([i64; 3], u32)> {
        let age = self.moves;
        self.flight.go(age);
        let straight = self.flight.straight().filter(|_| age < self.life);
        let Some(straight) = straight else {
            self.moves = NEVER;
            return None;
        };
        let ticks = (straight + 1).min(self.life - age);
        let mut there = self.flight.clone();
        there.go(age + ticks);
        let to = Spark::exact(there.pos);
        let way = [0, 1, 2].map(|i| to[i] - self.at[i]);
        self.at = to;
        self.moves = age + straight;
        if self.moves >= self.life {
            self.moves = NEVER;
        }
        Some((way, ticks))
    }

    fn frame_at(&self, age: u32) -> u32 {
        (age * self.kind.frames / self.life).min(self.kind.frames - 1)
    }

    fn size_at(&self, age: u32) -> f32 {
        let [start, end] = self.kind.size;
        // (Nothing at all has no shape that a client could draw.)
        ((start + (end - start) * (age as f32 / self.life as f32)) * self.scale).max(0.001)
    }

    fn changes_size(&self) -> bool {
        self.kind.size[0] != self.kind.size[1]
    }

    /// The age from which it is less than half there. The client counts on from 128 to 127 by way of
    /// 255, as they are one byte with a sign, so it is told of that step at once.
    fn half(&self) -> u32 {
        if self.kind.fades { self.life / 2 } else { NEVER }
    }

    /// The next part of its look: what it is like at the end of it.
    fn look_on(&mut self) -> Look {
        let age = self.looks;
        let frame = self.frame_at(age);
        let mut look = Look { frame: (frame != self.frame).then_some(frame), ..Look::default() };
        self.frame = frame;
        let next_frame = (age + 1..self.life).find(|a| self.frame_at(*a) != frame).unwrap_or(self.life);
        let moving = self.changes_size() || self.kind.fades || self.spin != 0.0;
        if !moving {
            self.looks = if next_frame < self.life { next_frame } else { NEVER };
            return look;
        }
        let half = self.half();
        // (What it turns by in one go is less than half a turn, or it would go the other way.)
        let turned = if self.spin == 0.0 { NEVER } else { age + (90.0 / self.spin.abs()) as u32 };
        let (then, takes) = if age == half {
            ((age + APART).min(self.life), 0)
        } else {
            let then = next_frame.min(turned).min(if age < half { half } else { NEVER });
            (then, then - age)
        };
        let seen = if takes == 0 { age } else { then };
        look.takes = Some(takes);
        look.size = self.changes_size().then(|| self.size_at(seen));
        look.angle = (self.spin != 0.0).then(|| self.angle + self.spin * seen as f32);
        look.opacity = self.kind.fades.then(|| {
            let left = (255.0 * (1.0 - seen as f32 / self.life as f32)) as u8;
            // (Older clients draw what is all but gone as if it were all there.)
            if age < half { left.max(128) } else { left.clamp(4, 127) }
        });
        self.looks = if then < self.life { then } else { NEVER };
        look
    }
}

/// A turn about the way the player looks, as a quaternion.
fn turn(degrees: f32) -> [f32; 4] {
    let (sin, cos) = (degrees.to_radians() / 2.0).sin_cos();
    [0.0, 0.0, sin, cos]
}

fn gaussian() -> f64 {
    let (u, v) = (fastrand::f64().max(f64::MIN_POSITIVE), fastrand::f64());
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

pub(super) fn put_floats(b: &mut Vec<u8>, at: u8, kind: i32, values: &[f32]) {
    b.u8(at);
    b.var(kind);
    values.iter().for_each(|v| b.f32_be(*v));
}

pub(super) fn put_int(b: &mut Vec<u8>, at: u8, value: i32) {
    b.u8(at);
    b.var(ser::INT);
    b.var(value);
}

pub(super) fn put_byte(b: &mut Vec<u8>, at: u8, value: u8) {
    b.u8(at);
    b.var(ser::BYTE);
    b.u8(value);
}

impl Play {
    /// Some particles of a plugin's appear.
    pub(super) fn burst(&mut self, burst: &Burst) {
        let Some(kind) = content::get().and_then(|c| c.particle(&burst.id).cloned()) else { return };
        if !self.has_pack {
            // Their pictures are in the pack, which this player did not want.
            if let Some(particle) = burst.as_dust(&kind) {
                let &Burst { force, pos, spread: delta, speed, count, .. } = burst;
                self.cmd_event(&CmdEvent::Particle { particle, force, pos, delta, speed, count: count.min(MOST) });
            }
            return;
        }
        if kind.effect.is_some() {
            return self.effect_begins(&kind, burst);
        }
        let Some(n) = self.particle_count(burst.count.clamp(1, MOST), burst.force) else { return };
        for _ in 0..n {
            // A client whose particles are set to "decreased" leaves out every third.
            if burst.force || self.tune.particles == 0 || fastrand::u8(..3) > 0 {
                self.spark(&kind, burst);
            }
        }
    }

    fn spark(&mut self, kind: &Arc<Kind>, burst: &Burst) {
        if self.sparks.all.len() + self.sparks.effects.len() >= self.tune.tuner.particle_count(MOST_AT_ONCE) as usize {
            return;
        }
        let speed = burst.speed as f64;
        let spread = burst.spread.map(f64::from);
        let (pos, way) = match burst.count {
            0 => (burst.pos, spread.map(|v| v * speed)),
            _ => ([0, 1, 2].map(|i| burst.pos[i] + gaussian() * spread[i]), [(); 3].map(|_| gaussian() * speed)),
        };
        let number = self.sparks.number();
        let [r, g, b] = burst.tint.map(|v| (v * 255.0).round() as u8);
        let mut s = Spark {
            id: number,
            kind: kind.clone(),
            colour: format!("#{r:02x}{g:02x}{b:02x}"),
            scale: burst.scale,
            // (The tick that has begun is not whole any more.)
            born: self.sparks.now() + 1,
            life: fastrand::u32(kind.life[0]..=kind.life[1]),
            flight: Flight { age: 0, pos, speed: way, gravity: kind.gravity as f64, drag: kind.drag as f64 },
            at: Spark::exact(pos),
            ticks: 0,
            angle: if kind.spin > 0.0 { fastrand::f32() * 360.0 } else { 0.0 },
            spin: if fastrand::bool() { kind.spin } else { -kind.spin },
            moves: 0,
            looks: APART,
            frame: 0,
        };
        let way = s.go_on();
        s.ticks = way.map_or(0, |(_, ticks)| ticks);
        self.spark_appears(number, pos);
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(number);
            if s.ticks > 0 {
                put_int(b, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, s.ticks as i32);
            }
            put_floats(b, meta::DISPLAY_SCALE, ser::VECTOR3, &[s.size_at(0) / GLYPH; 3]);
            if s.spin != 0.0 {
                put_floats(b, meta::DISPLAY_LEFT_ROTATION, ser::QUATERNION, &turn(s.angle));
            }
            put_byte(b, meta::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS, CENTER);
            if burst.force {
                put_floats(b, meta::DISPLAY_VIEW_RANGE, ser::FLOAT, &[FAR]);
            }
            if s.kind.glows {
                put_int(b, meta::DISPLAY_BRIGHTNESS_OVERRIDE, BRIGHT);
            }
            s.put_picture(b, 0);
            put_int(b, meta::TEXT_DISPLAY_BACKGROUND_COLOR, 0);
            b.u8(0xff);
        });
        if let Some((way, _)) = way {
            self.spark_flies(number, way);
        }
        self.sparks.all.push(s);
    }

    fn spark_appears(&mut self, id: i32, pos: [f64; 3]) {
        self.c.send(cb::ADD_ENTITY, |b| {
            b.var(id);
            b.uuid(&Uuid::new_v4());
            b.var(crate::java::mobs::entity_type(crate::game::mob::types_gen::id::TEXT_DISPLAY));
            pos.iter().for_each(|v| b.f64_be(*v));
            b.u8(0); // velocity (LpVec3 zero)
            b.bytes(&[0; 3]); // angles
            b.var(0);
        });
    }

    /// `way` in 1/4096 blocks: more than a packet can say takes several.
    fn spark_flies(&mut self, id: i32, mut way: [i64; 3]) {
        while way != [0; 3] {
            let part = way.map(|v| v.clamp(i16::MIN as i64, i16::MAX as i64));
            self.c.send(crate::java::mobs::id::MOVE_ENTITY_POS, |b| {
                b.var(id);
                b.var(0); // in the air, one step
                part.iter().for_each(|v| b.i16_be(*v as i16));
            });
            (0..3).for_each(|i| way[i] -= part[i]);
        }
    }

    /// Tell the client what is due of its particles.
    pub(super) fn sparks_turn(&mut self) {
        let now = self.sparks.now();
        self.effects_turn(now);
        if self.sparks.all.is_empty() {
            return;
        }
        let mut all = std::mem::take(&mut self.sparks.all);
        let mut gone = Vec::new();
        all.retain_mut(|s| {
            let over = s.born + s.life as u64 <= now;
            if over {
                gone.push(s.id);
            } else {
                self.spark_goes_on(s, now);
            }
            !over
        });
        self.sparks.all = all;
        if !gone.is_empty() {
            self.c.send(cb::REMOVE_ENTITIES, |b| {
                b.var(gone.len() as i32);
                gone.iter().for_each(|id| b.var(*id));
            });
        }
    }

    fn spark_goes_on(&mut self, s: &mut Spark, now: u64) {
        while s.born + s.moves as u64 <= now {
            let Some((way, ticks)) = s.go_on() else { break };
            if ticks != s.ticks {
                s.ticks = ticks;
                self.c.send(cb::SET_ENTITY_DATA, |b| {
                    b.var(s.id);
                    put_int(b, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, ticks as i32);
                    b.u8(0xff);
                });
            }
            self.spark_flies(s.id, way);
        }
        while s.born + s.looks as u64 <= now {
            let look = s.look_on();
            if look == Look::default() {
                continue;
            }
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(s.id);
                if let Some(takes) = look.takes {
                    put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, 0);
                    put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, takes as i32);
                }
                if let Some(size) = look.size {
                    put_floats(b, meta::DISPLAY_SCALE, ser::VECTOR3, &[size / GLYPH; 3]);
                }
                if let Some(angle) = look.angle {
                    put_floats(b, meta::DISPLAY_LEFT_ROTATION, ser::QUATERNION, &turn(angle));
                }
                if let Some(frame) = look.frame {
                    s.put_picture(b, frame);
                }
                if let Some(opacity) = look.opacity {
                    put_byte(b, meta::TEXT_DISPLAY_TEXT_OPACITY, opacity);
                }
                b.u8(0xff);
            });
        }
    }
}

impl Spark {
    fn put_picture(&self, b: &mut Vec<u8>, frame: u32) {
        b.u8(meta::TEXT_DISPLAY_TEXT);
        b.var(ser::COMPONENT);
        Text::plain(self.kind.text(frame)).color(&self.colour).font(FONT).write_java(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{CustomParticle, content::tests::png, sparks::check};

    fn kind(p: CustomParticle) -> Arc<Kind> {
        check(vec![("gems".into(), p)], &mut Vec::new()).remove(0)
    }

    fn plain() -> CustomParticle {
        CustomParticle {
            name: "spark".into(),
            texture: png(8, [255; 4]),
            size: 0.2,
            end_size: None,
            min_life: 40,
            max_life: 40,
            gravity: 0.0,
            drag: 0.0,
            spin: 0.0,
            glows: false,
            fades: false,
            file: None,
        }
    }

    fn spark(p: CustomParticle, speed: [f64; 3]) -> Spark {
        let kind = kind(p);
        let life = kind.life[0];
        let (gravity, drag, spin) = (kind.gravity as f64, kind.drag as f64, kind.spin);
        let flight = Flight { age: 0, pos: [0.0; 3], speed, gravity, drag };
        Spark {
            id: 1,
            kind,
            colour: String::new(),
            scale: 1.0,
            born: 0,
            life,
            flight,
            at: [0; 3],
            ticks: 0,
            angle: 0.0,
            spin,
            moves: 0,
            looks: APART,
            frame: 0,
        }
    }

    /// Where a client shows it each tick, with how often it was told: `InterpolationHandler` goes the
    /// rest of the way in even steps.
    fn flown(mut s: Spark) -> (Vec<[f64; 3]>, usize) {
        let (mut at, mut goal, mut left, mut told) = ([0.0; 3], [0.0; 3], 0u32, 0);
        let mut out = Vec::new();
        for age in 0..s.life {
            while s.moves <= age {
                let Some((way, ticks)) = s.go_on() else { break };
                goal = [0, 1, 2].map(|i| goal[i] + way[i] as f64 / 4096.0);
                left = ticks;
                told += 1;
            }
            if left > 0 {
                at = [0, 1, 2].map(|i| at[i] + (goal[i] - at[i]) / left as f64);
                left -= 1;
            }
            out.push(at);
        }
        (out, told)
    }

    #[test]
    fn a_client_goes_the_way_of_a_particle() {
        let cases = [
            (plain(), [0.0; 3], 0),
            (plain(), [0.1, 0.2, 0.0], 1),
            (CustomParticle { min_life: 200, max_life: 200, ..plain() }, [0.0, 0.02, 0.0], 4),
            // As a dropped item, as confetti, and as smoke.
            (CustomParticle { gravity: 0.04, ..plain() }, [0.1, 0.4, 0.0], 14),
            (CustomParticle { gravity: 0.004, drag: 0.1, ..plain() }, [0.2, 0.5, 0.0], 9),
            (CustomParticle { gravity: -0.002, drag: 0.02, ..plain() }, [0.0; 3], 4),
        ];
        for (n, (p, speed, most)) in cases.into_iter().enumerate() {
            let s = spark(p, speed);
            let mut real = s.flight.clone();
            let (seen, told) = flown(s);
            assert!(told <= most, "{n}: told {told} times");
            for (i, at) in seen.iter().enumerate() {
                real.go(i as u32 + 1);
                let off = (0..3).map(|k| (at[k] - real.pos[k]).powi(2)).sum::<f64>().sqrt();
                assert!(off < 0.15, "{n}: {off} blocks off after {i} ticks");
            }
        }
    }

    /// How a client shows it at each age: size, degrees and opacity. `Display` starts from what it
    /// shows, and counts the opacity as a byte with a sign.
    fn seen(mut s: Spark) -> (Vec<(f32, f32, u8, u32)>, usize) {
        let (mut from, mut to) = ([s.size_at(0), 0.0, -1.0], [s.size_at(0), 0.0, -1.0]);
        let (mut start, mut takes, mut told, mut frame) = (0, 0, 0, 0);
        let now = |from: [f32; 3], to: [f32; 3], start: u32, takes: u32, age: u32| {
            let part = if takes == 0 { 1.0 } else { ((age - start) as f32 / takes as f32).min(1.0) };
            [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * part)
        };
        let mut out = Vec::new();
        for age in 0..s.life {
            while s.looks <= age {
                let look = s.look_on();
                told += (look != Look::default()) as usize;
                frame = look.frame.unwrap_or(frame);
                from = now(from, to, start, takes, age);
                (start, takes) = (age, look.takes.unwrap_or(0));
                to = [look.size.unwrap_or(to[0]), look.angle.unwrap_or(to[1]), look.opacity.map_or(to[2], |o| o as i8 as f32)];
            }
            let [size, angle, opacity] = now(from, to, start, takes, age);
            out.push((size, angle, opacity as i8 as u8, frame));
        }
        (out, told)
    }

    #[test]
    fn a_client_sees_it_change_evenly() {
        // Nothing changes: nothing is told.
        assert_eq!(seen(spark(plain(), [0.0; 3])).1, 0);
        // It shrinks: told once.
        let (shown, told) = seen(spark(CustomParticle { end_size: Some(0.0), ..plain() }, [0.0; 3]));
        assert_eq!(told, 1);
        for (age, (size, ..)) in shown.iter().enumerate() {
            assert!((size - 0.2 * (1.0 - age as f32 / 40.0)).abs() < 0.012, "{size} at {age}");
        }
        // It fades: never brighter than before.
        let (shown, told) = seen(spark(CustomParticle { fades: true, ..plain() }, [0.0; 3]));
        assert_eq!(told, 3);
        for (age, two) in shown.windows(2).enumerate() {
            assert!(two[1].2 <= two[0].2, "{two:?} at {age}");
        }
        for (age, (_, _, opacity, _)) in shown.iter().enumerate() {
            assert!((*opacity as f32 - 255.0 * (1.0 - age as f32 / 40.0)).abs() < 15.0, "{opacity} at {age}");
        }
        // All at once, with four pictures, for lives of any length.
        for life in 1..60 {
            let mut strip = crate::skin::image::Image::new(4, 16);
            strip.rgba.fill(255);
            let p = CustomParticle { min_life: life, max_life: life, spin: 30.0, fades: true, end_size: Some(1.0), texture: strip.encode_png(), ..plain() };
            let (shown, told) = seen(spark(p, [0.0; 3]));
            assert!(told as u32 <= life / 3 + 6, "{told} for {life}");
            for (age, (size, angle, opacity, frame)) in shown.iter().enumerate() {
                let part = age as f32 / life as f32;
                let slack = 2.0 / life as f32 + 0.02;
                assert!((size - 0.2 - 0.8 * part).abs() < 0.8 * slack, "{size} at {age} of {life}");
                assert!((angle - 30.0 * age as f32).abs() < 61.0, "{angle} at {age} of {life}");
                assert!((*opacity as f32 / 255.0 - (1.0 - part)).abs() < slack + 0.05, "{opacity} at {age} of {life}");
                assert!(frame.abs_diff((4.0 * part) as u32) <= 2.min(life), "picture {frame} at {age} of {life}");
            }
        }
    }
}
