//! What the server makes of a player's motion, and what others hear of it. The numbers are
//! the vanilla server's (tools/steps_bot.py plays the same against either).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;

const G0: f64 = 0.08 * 0.98_f32 as f64;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

struct Two {
    t: TestSim,
    /// Who moves, with what it is sent, and who listens.
    a: i32,
    own: Rx,
    other: Rx,
}

fn two(name: &str) -> Two {
    let mut t = sim(name);
    let (a, own) = join(&mut t, [0.5, -60.0, 0.5]);
    let (_, other) = join(&mut t, [3.5, -60.0, 5.5]);
    let mut w = Two { t, a, own, other };
    w.tick(3);
    w
}

impl Two {
    fn tick(&mut self, n: u32) {
        for _ in 0..n {
            self.t.tick += 1;
            self.t.whole_player_tick(self.a);
        }
    }

    fn vel(&self) -> [f64; 3] {
        self.t.players[&self.a].melee.server_vel
    }

    fn go(&mut self, to: [f64; 3], on_ground: bool) {
        let to = Pos { x: to[0], y: to[1], z: to[2], yaw: 0.0, pitch: 0.0, on_ground };
        let p = self.t.players.get_mut(&self.a).unwrap();
        let from = p.snap.pos;
        if (to.x - from.x).abs().max((to.y - from.y).abs()) > 6.0 {
            // Further than anybody walks: put there.
            (p.snap.pos, p.melee.grounded, p.fall_distance) = (to, on_ground, 0.0);
            p.env.moves.clear();
        } else {
            self.t.moved(self.a, to);
        }
    }

    /// One tick at a time along +x; what the listener hears.
    fn walk(&mut self, from: [f64; 3], step: [f64; 3], n: u32, on_ground: bool) -> Vec<(&'static str, f32, f32)> {
        self.go(from, on_ground);
        self.tick(2);
        self.heard();
        for i in 1..=n {
            self.go([0, 1, 2].map(|a| from[a] + step[a] * i as f64), on_ground);
            self.tick(1);
        }
        self.heard()
    }

    fn heard(&mut self) -> Vec<(&'static str, f32, f32)> {
        let of = |rx: &mut Rx| {
            let mut v = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::MobSound { java, volume, pitch, source: 7, .. } = *e {
                    v.push((java, volume, pitch));
                }
            }
            v
        };
        assert!(of(&mut self.own).is_empty(), "nobody is sent the sounds of their own steps");
        of(&mut self.other)
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

#[test]
fn the_server_feels_gravity_for_a_player() {
    let mut w = two("pm_gravity");
    assert!(close(w.vel()[1], -G0), "held down on the ground: {:?}", w.vel());
    // A jump: 0.42, then the pull, tick by tick.
    w.go([0.5, -59.58, 0.5], false);
    assert!(close(w.vel()[1], 0.42_f32 as f64));
    let (mut y, mut v) = (-59.58, 0.42_f32 as f64);
    for _ in 0..8 {
        w.tick(1);
        v = (v - 0.08) * 0.98_f32 as f64;
        assert!(close(w.vel()[1], v), "{} is not {v}", w.vel()[1]);
        assert!(!w.t.players[&w.a].melee.grounded);
        y += v;
        w.go([0.5, y, 0.5], false);
    }
    // Close enough to the ground to reach it this tick: the server has the player land
    // before the client says so.
    w.go([0.5, -59.9, 0.5], false);
    w.tick(1);
    assert!(w.t.players[&w.a].melee.grounded);
    assert!(close(w.vel()[1], -G0));
    // Riding (`rideTick` stopped it before) there is the pull of its own tick.
    w.t.players.get_mut(&w.a).unwrap().melee.server_vel = [0.0; 3];
    w.t.players.get_mut(&w.a).unwrap().vehicle = Some(999);
    w.t.turn_begins(w.a);
    w.t.player_server_motion(w.a);
    assert!(w.vel()[0] == 0.0 && close(w.vel()[1], -G0) && w.vel()[2] == 0.0);
    assert!(!w.t.players[&w.a].melee.grounded);
}

#[test]
fn ladders_water_slow_falling_and_pushes() {
    let mut w = two("pm_ladder");
    for y in -60..-54 {
        w.t.command_setblock([0, y, 1], "stone");
        w.t.command_setblock([0, y, 0], "ladder[facing=north]");
    }
    // On a ladder one slides at 0.15 at most.
    w.go([0.5, -57.0, 0.5], false);
    w.tick(20);
    assert!(close(w.vel()[1], (-(0.15_f32 as f64) - 0.08) * 0.98_f32 as f64), "{:?}", w.vel());
    // Sneaking one holds on.
    w.t.players.get_mut(&w.a).unwrap().env.sneaking = true;
    w.tick(1);
    assert!(close(w.vel()[1], -G0), "{:?}", w.vel());
    w.t.players.get_mut(&w.a).unwrap().env.sneaking = false;
    // Water: standing in it, and sinking.
    for y in [-60, -59, -58] {
        w.t.command_setblock([5, y, 0], "water");
    }
    w.go([5.5, -60.0, 0.5], true);
    w.tick(5);
    assert!(close(w.vel()[1], -0.005), "standing in water: {:?}", w.vel());
    w.go([5.5, -59.0, 0.5], false);
    w.tick(60);
    assert!((w.vel()[1] + 0.025).abs() < 1.0e-4, "sinking: {:?}", w.vel());
    // A push fades like any flight: 0.91 a tick in the air, the ground stops it sooner.
    w.go([2.5, -50.0, 0.5], false);
    w.t.players.get_mut(&w.a).unwrap().thrown([1.0, 0.0, 0.0]);
    w.tick(1);
    assert!(close(w.vel()[0], 0.91_f32 as f64));
    w.go([2.5, -60.0, 0.5], true);
    w.t.players.get_mut(&w.a).unwrap().thrown([1.0, -0.05, 0.0]);
    w.tick(1);
    assert!((w.vel()[0] - 0.546).abs() < 1.0e-6, "{:?}", w.vel());
}

#[test]
fn others_hear_steps() {
    let mut w = two("pm_steps");
    let (from, step) = ([0.5, -60.0, 0.5], [0.2, 0.0, 0.0]);
    let grass = ("block.grass.step", 0.15, 1.0);
    let heard = w.walk(from, step, 25, true);
    assert!((2..=3).contains(&heard.len()) && heard.iter().all(|s| *s == grass), "{heard:?}");
    // Snow and carpets sound with the block below them, petals instead of it, a pressure
    // plate not at all.
    let muffled = ("block.grass.step", 0.05, 0.8);
    for (top, lift, want) in [
        ("snow[layers=1]", 0.0, vec![("block.snow.step", 0.15, 1.0), muffled]),
        ("white_carpet", 0.0625, vec![("block.wool.step", 0.15, 1.0), muffled]),
        ("snow[layers=3]", 0.25, vec![("block.snow.step", 0.15, 1.0)]),
        ("pink_petals", 0.0, vec![("block.pink_petals.step", 0.15, 1.0)]),
        ("oak_pressure_plate", 0.0, vec![grass]),
    ] {
        for x in -1..8 {
            w.t.command_setblock([x, -60, 0], top);
        }
        let heard = w.walk([from[0], from[1] + lift, from[2]], step, 25, true);
        assert!(heard.len() >= 2 * want.len(), "{top}: {heard:?}");
        for (i, s) in heard.iter().enumerate() {
            let e = want[i % want.len()];
            assert!(s.0 == e.0 && (s.1 - e.1).abs() < 1.0e-6 && (s.2 - e.2).abs() < 1.0e-6, "{top}: {heard:?}");
        }
    }
    for x in -1..8 {
        w.t.command_setblock([x, -60, 0], "air");
    }
    // Sneaking, flying, in the air and as a spectator: silence.
    w.t.players.get_mut(&w.a).unwrap().env.sneaking = true;
    assert_eq!(w.walk(from, [0.065, 0.0, 0.0], 60, true), []);
    w.t.players.get_mut(&w.a).unwrap().env.sneaking = false;
    assert_eq!(w.walk([0.5, -55.0, 0.5], step, 25, false), []);
    w.t.players.get_mut(&w.a).unwrap().gamemode = 3;
    assert_eq!(w.walk(from, step, 25, true), []);
    w.t.players.get_mut(&w.a).unwrap().gamemode = 0;
    // Amethyst chimes, once a second at most.
    // (The step still due from the way back here is taken on the grass.)
    w.walk(from, [0.0; 3], 2, true);
    for x in -1..8 {
        w.t.command_setblock([x, -61, 0], "amethyst_block");
    }
    let heard = w.walk(from, step, 25, true);
    let chimes = heard.iter().filter(|s| s.0 == "block.amethyst_block.chime").count();
    assert!((1..=2).contains(&chimes), "{heard:?}");
    assert!((heard[1].1 - 0.184).abs() < 1.0e-4, "the first chime is soft: {heard:?}");
}

#[test]
fn others_hear_climbing_swimming_and_splashes() {
    let mut w = two("pm_wet");
    for y in -60..-50 {
        w.t.command_setblock([0, y, 1], "stone");
        w.t.command_setblock([0, y, 0], "ladder[facing=north]");
    }
    let heard = w.walk([0.5, -60.0, 0.4], [0.0, 0.1176, 0.0], 49, false);
    assert!((5..=9).contains(&heard.len()) && heard.iter().all(|s| *s == ("block.ladder.step", 0.15, 1.0)), "{heard:?}");
    for x in 2..9 {
        w.t.command_setblock([x, -60, 0], "water");
    }
    // Wading: a stroke and a muffled step.
    let heard = w.walk([2.5, -60.0, 0.5], [0.1, 0.0, 0.0], 50, true);
    assert!(heard.len() >= 4, "{heard:?}");
    for pair in heard.chunks(2) {
        assert!(pair[0].0 == "entity.player.swim" && (pair[0].1 - 0.005 * 0.35).abs() < 1.0e-5, "{heard:?}");
        assert!(pair[1].0 == "block.grass.step" && (pair[1].1 - 0.05).abs() < 1.0e-6, "{heard:?}");
    }
    // Swimming over the ground: strokes alone.
    for x in 2..9 {
        for y in [-59, -58] {
            w.t.command_setblock([x, y, 0], "water");
        }
    }
    let heard = w.walk([2.5, -59.0, 0.5], [0.2, 0.0, 0.0], 25, false);
    assert!(heard.len() >= 2 && heard.iter().all(|s| s.0 == "entity.player.swim" && s.1 < 0.0784 * 0.35), "{heard:?}");
    // Falling in: a splash, louder the faster.
    for (ticks, name) in [(3, "entity.player.splash"), (30, "entity.player.splash.high_speed")] {
        w.go([12.5, -40.0, 0.5], false);
        w.t.players.get_mut(&w.a).unwrap().melee.server_vel = [0.0; 3];
        w.tick(ticks);
        w.go([4.5, -58.5, 0.5], false);
        w.heard();
        w.tick(1);
        let heard = w.heard();
        assert_eq!(heard.iter().map(|s| s.0).collect::<Vec<_>>(), [name]);
        let want = 3.92 * (1.0 - 0.98_f64.powi(ticks as i32)) * 0.2;
        assert!((heard[0].1 as f64 - want).abs() < 1.0e-3, "{heard:?} {want}");
    }
}

#[test]
fn bedrock_is_told_of_dives_the_divers_own_too() {
    let mut w = two("pm_dive");
    for y in [-60, -59, -58] {
        w.t.command_setblock([4, y, 0], "water");
    }
    w.go([12.5, -40.0, 0.5], false);
    w.t.players.get_mut(&w.a).unwrap().melee.server_vel = [0.0; 3];
    w.tick(10);
    let told = |rx: &mut Rx| {
        let mut v = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::PlayerSound { name, extra, .. } = *e {
                v.push((name, extra));
            }
        }
        v
    };
    (told(&mut w.own), told(&mut w.other));
    w.go([4.5, -59.9, 0.5], false);
    w.tick(1);
    let (own, other) = (told(&mut w.own), told(&mut w.other));
    assert_eq!(own, other, "the diver hears it as well");
    let speed = 3.92 * (1.0 - 0.98_f64.powi(10)) * 0.2;
    assert!(own[0].0 == "splash" && (own[0].1 as f64 / 16_777_216.0 - speed).abs() < 1.0e-3, "{own:?} {speed}");
    assert_eq!(own[1..], [("ambient.underwater.enter", -1)]);
    w.go([4.5, -58.5, 0.5], false);
    w.tick(1);
    assert_eq!(told(&mut w.other), [("ambient.underwater.exit", -1)]);
}

#[test]
fn gliding_into_a_wall_hurts() {
    let mut w = two("pm_glide");
    for y in -45..-34 {
        for x in -3..4 {
            w.t.command_setblock([x, y, 6], "stone");
        }
    }
    let a = w.a;
    let p = w.t.players.get_mut(&a).unwrap();
    p.inv.slots[inventory::CHEST] = stack("elytra", 1);
    w.go([0.5, -40.0, 0.5], false);
    w.t.player_glide(a, true);
    let p = w.t.players.get_mut(&a).unwrap();
    assert!(p.fall_flying);
    p.melee.server_vel = [0.0, 0.0, 1.5];
    let before = p.health;
    // Straight on (south) for a few blocks, then into the wall.
    w.go([0.5, -40.0, 4.0], false);
    w.tick(1);
    assert_eq!(w.t.players[&a].health, before, "nothing in the way yet");
    let speed = w.vel()[2];
    assert!(speed > 1.4, "gliding keeps its speed: {speed}");
    w.go([0.5, -40.0, 5.5], false);
    w.tick(1);
    let lost = before - w.t.players[&a].health;
    let want = (speed * 10.0 - 3.0) as f32;
    assert!((lost - want).abs() < 0.4, "lost {lost}, not {want}");
    assert!(w.vel()[2].abs() < 1.0e-9, "stopped by the wall");
}

/// What tools/push_bot.py measured on vanilla 26.4.1, somebody standing: harm stops a
/// player short, a hit throws them away from where it comes from, drowning does neither.
#[test]
fn hurts_push_players_or_stop_them_short() {
    const STOP: Option<[f64; 2]> = Some([0.0, -G0]);
    const PUSH: Option<[f64; 2]> = Some([0.4, 0.4 - G0 / 2.0]);
    let mut w = two("pm_hurt");
    let by = *w.t.players.keys().find(|&&id| id != w.a).unwrap();
    // The speed sent, along the ground and up.
    let hit = |w: &mut Two, kind: DamageKind, attacker: Option<i32>, amount: f32| {
        w.t.hurt(w.a, amount, kind, attacker, 0.0);
        w.t.tell_of_players();
        let mut sent = Vec::new();
        while let Ok(e) = w.own.try_recv() {
            if let Event::Velocity(v) = *e {
                sent.push(v);
            }
        }
        assert!(sent.len() <= 1, "{kind:?}: once a tick: {sent:?}");
        sent.pop()
    };
    let rest = |w: &mut Two| {
        let p = w.t.players.get_mut(&w.a).unwrap();
        (p.health, p.invulnerable) = (20.0, 0);
        p.melee.server_vel = [0.0, -G0, 0.0];
    };
    use crate::game::damage::kinds::*;
    for (kind, attacker, want) in [
        (OnFire, None, STOP),
        (Generic, None, STOP),
        (Magic, None, STOP),
        (Starve, None, STOP),
        (Cactus, None, STOP),
        (Fall, None, STOP),
        (Wither, None, STOP),
        (Explosion, None, STOP),
        (Drown, None, None),
        (IndirectMagic, Some(by), PUSH),
        (Thorns, Some(by), PUSH),
        (Arrow, Some(by), PUSH),
        (MobAttack, Some(by), PUSH),
        (MobAttack, None, PUSH),
    ] {
        rest(&mut w);
        let sent = hit(&mut w, kind, attacker, 1.0);
        let got = sent.map(|v| [v[0].hypot(v[2]), v[1]]);
        assert!(got.zip(want).map_or(got == want, |(a, b)| close(a[0], b[0]) && close(a[1], b[1])), "{kind:?} by {attacker:?}: {sent:?}");
        if let (Some(v), Some(_), PUSH) = (sent, attacker, want) {
            assert!(v[0] < 0.0 && v[2] < 0.0, "{kind:?}: away from the other: {v:?}");
        }
        // Within the half second only a harder hit counts, and that throws nobody.
        assert_eq!(hit(&mut w, kind, attacker, 2.0), None, "{kind:?} again");
    }
    // Mojang's Bedrock server sends a push, but leaves whoever was only hurt alone.
    w.t.players.get_mut(&w.a).unwrap().snap.edition = Edition::Bedrock;
    rest(&mut w);
    assert_eq!(hit(&mut w, OnFire, None, 1.0), None);
    rest(&mut w);
    assert!(hit(&mut w, MobAttack, Some(by), 1.0).is_some());
}

/// Who only claims to stand in the air does not jump from there: by then the server's own move
/// found nothing below.
#[test]
fn nobody_jumps_off_the_air() {
    let mut s = sim("motion-air-jump");
    let (id, _rx) = join(&mut s, [0.5, -50.0, 0.5]);
    s.run_tick();
    let at = |y: f64, yaw: f32, on_ground: bool| Pos { x: 0.5, y, z: 0.5, yaw, pitch: 0.0, on_ground };
    for (y, yaw, ground) in [(-50.0, 0.0, true), (-50.0, 10.0, true), (-49.8, 10.0, false)] {
        s.moved(id, at(y, yaw, ground));
        assert!(!s.players[&id].tracker.force, "{y} {ground}");
        s.run_tick();
    }
}

/// Somebody the server moves without a word on their speed goes on as their client last moved
/// them, not as the server's copy fell (`PositionMoveRotation.of`: `getKnownMovement`).
#[test]
fn a_nudge_keeps_the_way_the_client_went() {
    let mut s = sim("motion-nudge");
    let (id, _rx) = join(&mut s, [0.5, -50.0, 0.5]);
    s.run_tick();
    s.moved(id, Pos { x: 0.7, y: -50.0, z: 0.25, yaw: 0.0, pitch: 0.0, on_ground: false });
    s.players.get_mut(&id).unwrap().melee.server_vel = [0.0, -0.9, 0.0];
    s.teleport_ent(id, [3.0, -50.0, 0.5], None);
    let v = s.players[&id].melee.server_vel;
    assert!((v[0] - 0.2).abs() < 1.0e-9 && v[1] == 0.0 && (v[2] + 0.25).abs() < 1.0e-9, "{v:?}");
    // Put somewhere for good they stop.
    s.teleport_ent(id, [3.0, -50.0, 0.5], Some([0.0, 0.0]));
    assert_eq!(s.players[&id].melee.server_vel, [0.0; 3]);
}

/// A jump into a wall is a jump, though the player is put back.
#[test]
fn a_refused_jump_is_told() {
    let mut s = sim("motion-refused");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.set_gamemode(id, 0);
    s.set_block(0, -58, 0, st("stone", &[]), false);
    (0..3).for_each(|_| s.run_tick());
    let at = |y: f64, on_ground: bool| Pos { x: 0.5, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground };
    s.moved(id, at(-60.0, true));
    s.run_tick();
    assert!(s.players[&id].melee.grounded);
    s.moved(id, at(-59.0, false));
    let p = &s.players[&id];
    assert_eq!(p.snap.pos.y, -60.0);
    assert!(p.tracker.force && !p.melee.grounded);
}

/// Who sprints jumps the way they faced before they turned, and only half as high off honey.
#[test]
fn a_jump_goes_where_the_player_looked() {
    let mut w = two("motion-jump-turn");
    w.go([0.5, -60.0, 0.5], true);
    w.t.players.get_mut(&w.a).unwrap().sprinting = true;
    let up = Pos { x: 0.5, y: -59.8, z: 0.5, yaw: 90.0, pitch: 0.0, on_ground: false };
    w.t.moved(w.a, up);
    let v = w.vel();
    assert!(close(v[0], 0.0) && close(v[1], 0.42) && close(v[2], 0.2), "{v:?}");
    w.t.players.get_mut(&w.a).unwrap().sprinting = false;
    w.t.set_block(0, -61, 0, st("honey_block", &[]), false);
    w.go([0.5, -60.0, 0.5], true);
    w.t.players.get_mut(&w.a).unwrap().melee.server_vel = [0.0; 3];
    w.t.moved(w.a, up);
    assert!(close(w.vel()[1], 0.21), "{:?}", w.vel());
}

/// Who sneaks is not shoved over an edge by the server either (`maybeBackOffFromEdge`).
#[test]
fn the_server_keeps_sneakers_on_the_edge() {
    let mut w = two("motion-edge");
    w.t.set_block(0, -51, 0, st("stone", &[]), false);
    let mut went = |sneaking: bool| {
        w.go([0.5, -50.0, 0.5], true);
        w.go([1.1, -50.0, 0.5], true);
        let p = w.t.players.get_mut(&w.a).unwrap();
        (p.env.sneaking, p.melee.server_vel) = (sneaking, [0.4, 0.0, 0.0]);
        w.t.player_server_motion(w.a);
        w.t.players[&w.a].melee.slid[0]
    };
    let (walks, sneaks) = (went(false), went(true));
    assert!(close(walks, 0.4) && sneaks > 0.1 && sneaks <= 0.2, "{walks} {sneaks}");
}

/// A spectator stands on nothing, whatever its client says.
#[test]
fn a_spectator_never_jumps() {
    let mut s = sim("motion-spectator");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.set_gamemode(id, 3);
    s.run_tick();
    let at = |y: f64, on_ground: bool| Pos { x: 0.5, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground };
    s.moved(id, at(-60.0, true));
    s.run_tick();
    s.moved(id, at(-59.6, false));
    assert!(!s.players[&id].tracker.force);
}

/// A move that asks for neither up nor down but climbs a step leaves the fall as it was, unless
/// the player stood on something the last time it went down (`verticalCollision`).
#[test]
fn a_step_climbed_sideways_does_not_stop_a_fall() {
    let mut w = two("motion-step");
    w.go([0.5, -50.0, 0.5], false);
    let mut left = |stood: bool, moved: [f64; 3]| {
        let went = super::player_moves::Went { to: [0.9, -49.5, 0.5], asked: [0.4, 0.0, 0.0], moved, fine: true };
        w.t.players.get_mut(&w.a).unwrap().melee.stopped_below = stood;
        w.t.rebound(&w.t.players[&w.a], [0.1, 0.3, 0.0], &went, [0.5, -50.0, 0.5], 0.08).0[1]
    };
    assert_eq!(left(false, [0.4, 0.5, 0.0]), 0.3);
    assert_eq!(left(true, [0.4, 0.5, 0.0]), 0.3, "it ran into nothing");
    assert_eq!(left(true, [0.2, 0.0, 0.0]), 0.0);
}

/// Others are told how much air a diver has, tick by tick.
#[test]
fn others_hear_of_a_divers_breath() {
    let mut w = two("motion-breath");
    let water = st("water", &[("level", "0")]);
    for y in -60..-57 {
        w.t.set_block(0, y, 0, water, false);
    }
    while w.other.try_recv().is_ok() {}
    let mut short = Vec::new();
    for _ in 0..4 {
        w.t.run_tick();
        while let Ok(e) = w.other.try_recv() {
            if let Event::Look { id, look } = &*e
                && *id == w.a
            {
                short.push(look.breathless);
            }
        }
    }
    assert!(short.len() >= 2 && short.windows(2).all(|s| s[1] == s[0] + 1), "{short:?}");
}

/// A teleport turns the head to where it turns the body. What the client says after that turns
/// the body alone until the player's own turn.
#[test]
fn the_head_stays_where_a_teleport_turned_it() {
    let mut w = two("motion-head");
    w.t.run_tick();
    let at = |yaw: f32| Pos { x: 0.5, y: -60.0, z: 0.5, yaw, pitch: 0.0, on_ground: true };
    let p = w.t.players.get_mut(&w.a).unwrap();
    p.snap.pos = at(30.0);
    p.send(Event::Teleport(at(30.0)));
    w.t.moved(w.a, at(90.0));
    w.t.tell_of_players();
    assert_eq!((w.t.players[&w.a].tracker.facing, w.t.players[&w.a].snap.pos.yaw), (30.0, 90.0));
    w.t.head_follows(w.a);
    assert_eq!(w.t.players[&w.a].tracker.facing, 90.0);
    // `/rotate` after a teleport has the last word.
    let p = w.t.players.get_mut(&w.a).unwrap();
    p.send(Event::Teleport(at(30.0)));
    p.faces([60.0, 0.0]);
    w.t.tell_of_players();
    assert_eq!(w.t.players[&w.a].tracker.facing, 60.0);
}

/// Who steps off an edge is held up by what they left for that one move
/// (`Entity.checkSupportingBlock`), and by nothing after the next.
#[test]
fn an_edge_just_left_still_holds() {
    let mut w = two("motion-edge");
    w.t.set_block(0, -50, 0, st("stone", &[]), false);
    let mut on = |x: f64, on_ground: bool| {
        w.go([x, -49.0, 0.5], on_ground);
        let p = &w.t.players[&w.a];
        w.t.player_support(p.feet(), p.width(), p.footing()).0
    };
    on(1.2, false);
    assert_eq!(on(1.25, true), [0, -50, 0]);
    assert_eq!(on(1.4, true), [0, -50, 0], "it held a moment ago");
    assert_eq!(on(1.45, true)[0], 1, "neither here nor there");
    on(1.2, true);
    assert_eq!(on(1.4, false)[0], 1, "in the air");
}

/// A move from before a teleport moves nobody, but they look where it says
/// (`updateAwaitingTeleport`).
#[test]
fn a_move_out_of_date_still_turns() {
    let mut w = two("motion-stale");
    let was = w.t.players[&w.a].feet();
    w.t.teleport_ent(w.a, was, None);
    let placed = w.t.players[&w.a].placed.load(std::sync::atomic::Ordering::Relaxed).wrapping_sub(1);
    let mut look = |yaw: f32, turns: bool| {
        let pos = Pos { x: 9.0, y: -50.0, z: 9.0, yaw, pitch: 5.0, on_ground: false };
        w.t.handle(ToGame::Move { id: w.a, pos, placed, turns });
        assert_eq!(w.t.players[&w.a].feet(), was);
        w.t.players[&w.a].snap.pos.yaw
    };
    assert_eq!(look(70.0, true), 70.0);
    assert_eq!(look(120.0, false), 70.0);
}

/// Who has yet to answer a teleport clicks on nothing: they hear of the build height, as on
/// vanilla, and get both blocks back.
#[test]
fn a_click_before_the_answer_to_a_teleport_is_refused() {
    let mut w = two("motion-too-soon");
    while w.own.try_recv().is_ok() {}
    let mut click = |x: i32| {
        w.t.handle(ToGame::ClickTooSoon { id: w.a, x, y: -61, z: 0, face: 1, seq: 7 });
        let (mut said, mut blocks) = (0, Vec::new());
        while let Ok(e) = w.own.try_recv() {
            match &*e {
                Event::Message { overlay: true, .. } => said += 1,
                Event::BlockChanged { x, y, z, .. } => blocks.push([*x, *y, *z]),
                _ => {}
            }
        }
        (said, blocks)
    };
    assert_eq!(click(1), (1, vec![[1, -61, 0], [1, -60, 0]]));
    assert_eq!(click(30), (0, vec![]), "out of reach");
}
