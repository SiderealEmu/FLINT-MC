//! Particle effects from files (`plugin::particle_files`), for Java clients: which of their particles appear when, and what
//! a client is told of each. As the others here, each is a text display that only this client knows of.
//!
//! The whole life of a particle is known as soon as it appears. So what the client is told is made at once too: as few
//! straight ways and even changes as come close to it.

use super::super::Play;
use super::*;
use crate::plugin::particle_files::{Emitter, Frame, Stands};
use std::collections::VecDeque;

/// How many effects a client has at the same time, and how many particles of one.
const MOST_EFFECTS: usize = 48;
const MOST_OF_ONE: f32 = 96.0;
/// Further away than this an effect that goes on and on is over, and nothing of it appears from here on.
const OVER: f64 = 96.0;
const SEEN: f64 = 40.0;
/// How long the straight parts of a way and of a change can be, in ticks.
const LENGTHS: [usize; 6] = [40, 20, 12, 7, 5, 3];
/// Of 26.x's `Display.BillboardConstraints`: as it was put there, and turned to the player but upright.
const FIXED: u8 = 0;
const VERTICAL: u8 = 1;

#[derive(Default)]
pub(super) struct Effects {
    going: Vec<Going>,
    flakes: Vec<Flake>,
}

/// An effect that has not ended yet.
struct Going {
    kind: Arc<Kind>,
    emitter: Emitter,
    at: [f64; 3],
    force: bool,
    /// The tick in which more of it may appear.
    next: u64,
}

/// One particle a client has.
struct Flake {
    id: i32,
    kind: Arc<Kind>,
    born: u64,
    life: u32,
    told: VecDeque<(u32, Tell)>,
}

/// What a client is told of one at some age.
#[derive(Clone, Debug, PartialEq)]
enum Tell {
    /// Where to, in 1/4096 blocks, and in how many ticks.
    Way([i64; 3], u32),
    /// And how it looked before.
    Look(Look, Look),
}

/// How it is to look, and in how many ticks. The colour and the picture change at once.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    takes: u32,
    size: [f32; 2],
    angle: f32,
    alpha: u8,
    colour: [u8; 3],
    tile: u32,
}

impl Look {
    fn of(f: &Frame, takes: u32) -> Look {
        let [r, g, b, a] = f.colour.map(|v| (v * 255.0).round() as u8);
        // (Older clients draw what is all but gone as if it were all there.)
        Look { takes, size: f.size, angle: f.angle, alpha: a.max(4), colour: [r, g, b], tile: f.tile }
    }

    /// Whether a client counts from one to the other in the right direction: it takes the byte for one with a sign.
    fn one_side(&self, to: &Look) -> bool {
        (self.alpha < 128) == (to.alpha < 128)
    }
}

fn exact(pos: [f32; 3]) -> [i64; 3] {
    pos.map(|v| (v as f64 * 4096.0).round() as i64)
}

/// The parts of its way, each with the age at which it is told.
fn ways(film: &[Frame]) -> Vec<(u32, Tell)> {
    let last = film.len() - 1;
    let mut out = Vec::new();
    let (mut at, mut age) = (exact(film[0].pos), 0);
    while age < last {
        let straight = |n: usize| {
            let (from, to) = (film[age].pos, film[(age + n + 1).min(last)].pos);
            let ticks = ((age + n + 1).min(last) - age) as f32;
            (1..ticks as usize).all(|i| {
                let off = (0..3).map(|k| (from[k] + (to[k] - from[k]) * i as f32 / ticks - film[age + i].pos[k]).powi(2)).sum::<f32>();
                off <= OFF * OFF
            })
        };
        let n = LENGTHS.into_iter().find(|n| straight(*n)).unwrap_or(LENGTHS[LENGTHS.len() - 1]);
        // (What it goes in the last tick is told again with the next part, so that it does not wait for that one.)
        let there = (age + n + 1).min(last);
        let to = exact(film[there].pos);
        let way = [0, 1, 2].map(|i| to[i] - at[i]);
        if way != [0; 3] {
            out.push((age as u32, Tell::Way(way, (there - age) as u32)));
        }
        at = to;
        age += n;
    }
    out
}

/// The changes of its look after the first.
fn looks(film: &[Frame]) -> Vec<(u32, Tell)> {
    let last = film.len() - 1;
    let mut out = Vec::new();
    let mut shown = Look::of(&film[0], 0);
    // (What is to begin from the first look comes a bit after it.)
    let mut age = APART as usize;
    while age < last {
        let now = Look::of(&film[age], 0);
        let next = Look::of(&film[age + 1], 0);
        let (look, then) = if !now.one_side(&next) || !shown.one_side(&now) {
            // Over that step at once.
            (next, age + APART as usize)
        } else {
            let even = |n: usize| {
                let to = age + n;
                to <= last
                    && (1..=n).all(|i| {
                        let (a, b, f) = (&film[age], &film[to], &film[age + i]);
                        let part = i as f32 / n as f32;
                        let off = |a: f32, b: f32, f: f32| (a + (b - a) * part - f).abs();
                        let same = |a: f32, b: f32, f: f32, most: f32| off(a, b, f) <= most;
                        (0..2).all(|k| same(a.size[k], b.size[k], f.size[k], 0.02 + f.size[k] * 0.06))
                            && same(a.angle, b.angle, f.angle, 8.0)
                            && same(a.colour[3], b.colour[3], f.colour[3], 0.06)
                            && now.one_side(&Look::of(f, 0))
                            && (0..3).all(|k| (a.colour[k] - f.colour[k]).abs() <= 0.1)
                            && (f.tile == a.tile || i == n)
                    })
                    // (Less than half a turn, or it would go the other way.)
                    && (film[to].angle - film[age].angle).abs() < 120.0
            };
            let rest = last - age;
            let n = std::iter::once(rest).filter(|n| *n <= LENGTHS[0]).chain(LENGTHS).chain([2]).find(|n| even(*n)).unwrap_or(1);
            let there = Look::of(&film[age + n], n as u32);
            (Look { colour: now.colour, tile: now.tile, ..there }, age + n)
        };
        if (Look { takes: 0, ..look }) != (Look { takes: 0, ..shown }) {
            out.push((age as u32, Tell::Look(look, shown)));
            shown = look;
        }
        age = then;
    }
    out
}

/// All that a client is told of one after it has appeared.
fn told(film: &[Frame]) -> VecDeque<(u32, Tell)> {
    let mut all = ways(film);
    all.extend(looks(film));
    all.sort_by_key(|(age, _)| *age);
    all.into()
}

/// How one stands, as a quaternion.
fn turned(stands: Stands, angle: f32) -> [f32; 4] {
    let [_, _, z, w] = turn(angle);
    match stands {
        Stands::Facing | Stands::Upright => [0.0, 0.0, z, w],
        // (Its face, which looks south, is turned up first.)
        Stands::Flat => [-w, z, z, w].map(|v| v * std::f32::consts::FRAC_1_SQRT_2),
    }
}

impl Effects {
    pub(super) fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.flakes.iter().map(|f| f.id)
    }

    /// The tick in which something has to be done.
    pub(super) fn due(&self) -> Option<u64> {
        let flakes = self.flakes.iter().map(|f| f.born + f.told.front().map_or(f.life, |(age, _)| (*age).min(f.life)) as u64);
        self.going.iter().map(|g| g.next).chain(flakes).min()
    }

    pub(super) fn len(&self) -> usize {
        self.flakes.len()
    }
}

impl Flake {
    fn look(&self, b: &mut Vec<u8>, look: &Look, before: Option<&Look>) {
        let new = |of: fn(&Look) -> [f32; 2]| before.is_none_or(|b| of(b) != of(look));
        if before.is_some() && (new(|l| l.size) || new(|l| [l.angle, l.alpha as f32])) {
            put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, 0);
            put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, look.takes as i32);
        }
        if new(|l| l.size) {
            // (Nothing at all has no shape that a client could draw.)
            let [w, h] = look.size.map(|v| v.max(0.001) / GLYPH);
            put_floats(b, meta::DISPLAY_SCALE, ser::VECTOR3, &[w, h, 1.0]);
        }
        let stands = self.kind.effect.as_ref().map_or(Stands::Facing, |e| e.stands);
        if new(|l| [l.angle, 0.0]) && (before.is_some() || look.angle != 0.0 || stands == Stands::Flat) {
            put_floats(b, meta::DISPLAY_LEFT_ROTATION, ser::QUATERNION, &turned(stands, look.angle));
        }
        if before.is_none_or(|b| (b.colour, b.tile) != (look.colour, look.tile)) {
            let [r, g, bl] = look.colour;
            b.u8(meta::TEXT_DISPLAY_TEXT);
            b.var(ser::COMPONENT);
            Text::plain(self.kind.text(look.tile)).color(&format!("#{r:02x}{g:02x}{bl:02x}")).font(FONT).write_java(b);
        }
        if before.map_or(look.alpha != 255, |b| b.alpha != look.alpha) {
            put_byte(b, meta::TEXT_DISPLAY_TEXT_OPACITY, look.alpha);
        }
    }
}

impl Play {
    /// An effect begins.
    pub(super) fn effect_begins(&mut self, kind: &Arc<Kind>, burst: &Burst) {
        let Some(effect) = &kind.effect else { return };
        let Some(most) = self.particle_count(MOST_OF_ONE as i32, burst.force) else { return };
        // (A client whose particles are set to "decreased" leaves out every third.)
        let fewer = if burst.force || self.tune.particles == 0 { 1.0 } else { 0.67 };
        let emitter = Emitter::new(effect.clone(), burst.given.as_deref().unwrap_or_default(), most as f32 * fewer);
        let going = &mut self.sparks.effects.going;
        if going.len() >= MOST_EFFECTS {
            going.remove(0);
        }
        let next = self.sparks.now();
        self.sparks.effects.going.push(Going { kind: kind.clone(), emitter, at: burst.pos, force: burst.force, next });
        self.effects_turn(next);
    }

    /// Tell the client what is due.
    pub(super) fn effects_turn(&mut self, now: u64) {
        if self.sparks.effects.due().is_none_or(|due| due > now) {
            return;
        }
        let me = [self.pos.x, self.pos.y, self.pos.z];
        let mut all = std::mem::take(&mut self.sparks.effects);
        let mut gone = Vec::new();
        all.flakes.retain_mut(|f| {
            let age = now.saturating_sub(f.born) as u32;
            if now >= f.born && age >= f.life {
                gone.push(f.id);
                return false;
            }
            while f.told.front().is_some_and(|(at, _)| f.born + *at as u64 <= now) {
                let Some((_, tell)) = f.told.pop_front() else { break };
                self.flake_goes_on(f, tell);
            }
            true
        });
        if !gone.is_empty() {
            self.c.send(cb::REMOVE_ENTITIES, |b| {
                b.var(gone.len() as i32);
                gone.iter().for_each(|id| b.var(*id));
            });
        }
        all.going.retain_mut(|g| {
            let far = (0..3).map(|i| (g.at[i] - me[i]).powi(2)).sum::<f64>().sqrt();
            // (Of a client that was not heard of for long nobody wants to see all that it missed.)
            g.next = g.next.max(now.saturating_sub(20));
            while g.next <= now {
                let Some(new) = g.emitter.go().filter(|_| far < OVER) else { return false };
                if g.force || far < SEEN {
                    new.into_iter().for_each(|p| self.flake(&mut all.flakes, g, p.film()));
                }
                g.next += 1;
            }
            true
        });
        self.sparks.effects = all;
    }

    /// One more particle.
    fn flake(&mut self, flakes: &mut Vec<Flake>, g: &Going, film: Vec<Frame>) {
        if self.sparks.all.len() + flakes.len() >= self.tune.tuner.particle_count(MOST_AT_ONCE) as usize {
            return;
        }
        let id = self.sparks.number();
        let life = (film.len() as u32 - 1).max(1);
        let mut f = Flake { id, kind: g.kind.clone(), born: g.next + 1, life, told: told(&film) };
        let pos = [0, 1, 2].map(|i| g.at[i] + film[0].pos[i] as f64);
        // What it does at once goes along with it.
        let way = f.told.front().and_then(|(age, tell)| if let (0, Tell::Way(way, ticks)) = (age, tell) { Some((*way, *ticks)) } else { None });
        if way.is_some() {
            f.told.pop_front();
        }
        self.spark_appears(id, pos);
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            if let Some((_, ticks)) = way {
                put_int(b, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, ticks as i32);
            }
            let stands = f.kind.effect.as_ref().map_or(Stands::Facing, |e| e.stands);
            put_byte(b, meta::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS, [CENTER, VERTICAL, FIXED][stands as usize]);
            if g.force {
                put_floats(b, meta::DISPLAY_VIEW_RANGE, ser::FLOAT, &[FAR]);
            }
            if f.kind.glows {
                put_int(b, meta::DISPLAY_BRIGHTNESS_OVERRIDE, BRIGHT);
            }
            f.look(b, &Look::of(&film[0], 0), None);
            put_int(b, meta::TEXT_DISPLAY_BACKGROUND_COLOR, 0);
            b.u8(0xff);
        });
        if let Some((way, _)) = way {
            self.spark_flies(id, way);
        }
        flakes.push(f);
    }

    fn flake_goes_on(&mut self, f: &Flake, tell: Tell) {
        match tell {
            Tell::Way(way, ticks) => {
                self.c.send(cb::SET_ENTITY_DATA, |b| {
                    b.var(f.id);
                    put_int(b, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, ticks as i32);
                    b.u8(0xff);
                });
                self.spark_flies(f.id, way);
            }
            Tell::Look(look, before) => self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(f.id);
                f.look(b, &look, Some(&before));
                b.u8(0xff);
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::particle_files::{Effect, tests::file};
    use serde_json::{Value as Json, json as j};

    fn films(parts: Json, curves: Json) -> Vec<Vec<Frame>> {
        let effect = Arc::new(Effect::read(&file(parts, curves)).unwrap());
        let mut emitter = Emitter::new(effect, &[], 1000.0);
        std::iter::from_fn(|| emitter.go()).take(200).flatten().map(|p| p.film()).collect()
    }

    /// What a client shows at each age: `InterpolationHandler` goes the rest of its way in even steps, and `Display` its look
    /// from what it shows, the opacity as a byte with a sign.
    fn seen(film: &[Frame]) -> Vec<([f32; 3], Look)> {
        let mut told = told(film);
        let first = Look::of(&film[0], 0);
        let whole = |l: &Look| [l.size[0], l.size[1], l.angle, l.alpha as i8 as f32];
        let (mut at, mut goal, mut left) = (film[0].pos, exact(film[0].pos), 0);
        let (mut from, mut to, mut start, mut look) = (whole(&first), whole(&first), 0, first);
        let mut out = Vec::new();
        for age in 0..film.len() as u32 - 1 {
            let shown = |from: [f32; 4], to: [f32; 4], start: u32, takes: u32| {
                let part = if takes == 0 { 1.0 } else { ((age - start) as f32 / takes as f32).min(1.0) };
                [0, 1, 2, 3].map(|i| from[i] + (to[i] - from[i]) * part)
            };
            while told.front().is_some_and(|(at, _)| *at <= age) {
                match told.pop_front().unwrap().1 {
                    Tell::Way(way, ticks) => (goal, left) = ([0, 1, 2].map(|i| goal[i] + way[i]), ticks),
                    Tell::Look(l, before) => {
                        assert_eq!(before, look);
                        (from, start, look, to) = (shown(from, to, start, look.takes), age, l, whole(&l));
                    }
                }
            }
            if left > 0 {
                at = [0, 1, 2].map(|i| at[i] + (goal[i] as f32 / 4096.0 - at[i]) / left as f32);
                left -= 1;
            }
            let [w, h, angle, alpha] = shown(from, to, start, look.takes);
            out.push((at, Look { size: [w, h], angle, alpha: alpha as i8 as u8, ..look }));
        }
        assert!(told.is_empty(), "{told:?}");
        out
    }

    #[test]
    fn a_client_sees_about_what_the_file_says() {
        let fade = j!({ "minecraft:particle_appearance_tinting": { "color": { "interpolant": "v.particle_age / v.particle_lifetime", "gradient": { "0.0": "#FFFFFFFF", "0.5": "#FFFF8000", "1.0": "#00FF0000" } } } });
        let fountain = j!({
            "minecraft:emitter_rate_instant": { "num_particles": 20 },
            "minecraft:emitter_shape_disc": { "radius": 0.15, "direction": ["math.random(-0.3, 0.3)", 1, "math.random(-0.3, 0.3)"] },
            "minecraft:particle_initial_speed": 7,
            "minecraft:particle_initial_spin": { "rotation": "math.random(0, 360)", "rotation_rate": "math.random(-200, 200)" },
            "minecraft:particle_lifetime_expression": { "max_lifetime": "math.random(1.2, 1.6)" },
            "minecraft:particle_motion_dynamic": { "linear_acceleration": [0, -9, 0], "linear_drag_coefficient": 0.2 },
            "minecraft:particle_appearance_billboard": { "size": ["v.size * 0.15", 0.1], "uv": { "texture_width": 8, "texture_height": 32, "flipbook": { "base_UV": [0, 0], "size_UV": [8, 8], "step_UV": [0, 8], "frames_per_second": 4, "max_frame": 4, "loop": true } } },
        });
        let mut fountain = fountain;
        fountain.as_object_mut().unwrap().extend(fade.as_object().unwrap().clone());
        let bends =
            j!({ "v.size": { "type": "catmull_rom", "nodes": [0, 0.3, 1, 0.8, 0, 0], "input": "v.particle_age", "horizontal_range": "v.particle_lifetime" } });
        let spiral = j!({
            "minecraft:emitter_rate_steady": { "spawn_rate": 10 }, "minecraft:emitter_lifetime_once": { "active_time": 1 },
            "minecraft:particle_motion_parametric": { "relative_position": ["math.cos(v.particle_age * 180)", "v.particle_age", "math.sin(v.particle_age * 180)"] },
            "minecraft:particle_lifetime_expression": { "max_lifetime": 3 },
        });
        let all = [(fountain, bends, 32), (spiral, j!({}), 20)];
        for (seed, (parts, curves, most)) in (0..20).flat_map(|seed| all.iter().map(move |one| (seed, one))) {
            fastrand::seed(seed);
            let films = films(parts.clone(), curves.clone());
            assert!(films.len() >= 10);
            for film in films {
                let told = told(&film).len();
                assert!(told <= *most, "{told} things told of one");
                for (age, (at, look)) in seen(&film).iter().enumerate() {
                    let (real, next) = (&film[age], &film[age + 1]);
                    let off = (0..3).map(|k| (at[k] - next.pos[k]).powi(2)).sum::<f32>().sqrt();
                    assert!(off < 0.25, "{off} blocks off at {age}");
                    let is = Look::of(real, 0);
                    // (The first look stays for two ticks, and what comes then begins from it.)
                    let slack = if age <= APART as usize { 2.5 } else { 1.0 };
                    assert!((0..2).all(|k| (look.size[k] - is.size[k]).abs() < 0.05 * slack), "{look:?} at {age}, not {is:?}");
                    assert!((look.angle - is.angle).abs() < 24.0 * slack, "{look:?} at {age}, not {is:?}");
                    assert!((look.alpha as f32 - is.alpha as f32).abs() < 30.0, "{look:?} at {age}, not {is:?}");
                    assert!((0..3).all(|k| look.colour[k].abs_diff(is.colour[k]) < 45), "{look:?} at {age}, not {is:?}");
                    // (At most a tick too early or too late.)
                    assert!(age < 3 || film[age - 1..=age + 1].iter().any(|f| f.tile == look.tile), "{look:?} at {age}, not {is:?}");
                }
            }
        }
    }

    #[test]
    fn what_stays_the_same_is_not_told() {
        let still =
            films(j!({ "minecraft:emitter_rate_instant": { "num_particles": 1 }, "minecraft:particle_lifetime_expression": { "max_lifetime": 5 } }), j!({}))
                .remove(0);
        assert_eq!((still.len(), told(&still).len()), (101, 0));
    }

    #[test]
    fn one_that_lies_flat_shows_its_face_to_the_sky() {
        let [x, y, z, w] = turned(Stands::Flat, 30.0);
        // The way south, (0, 0, 1), turned by it.
        let up = [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)];
        assert!(up[0].abs() < 1e-5 && (up[1] - 1.0).abs() < 1e-5 && up[2].abs() < 1e-5, "{up:?}");
    }
}
