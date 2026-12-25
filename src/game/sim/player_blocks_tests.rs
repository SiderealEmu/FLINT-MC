//! What blocks do to players on their way (player_blocks.rs). The numbers are the vanilla
//! server's (tools/through_bot.py plays the same against either).

use super::environment_tests::join;
use super::interact_tests::survival;
use super::redstone_tests::{TestSim, sim, st};
use super::*;

const G0: f64 = -0.08 * 0.98_f32 as f64;

struct One {
    t: TestSim,
    p: i32,
    rx: tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>,
}

/// The flat test world (grass top at y = -60) with a player in the air over (0, 0).
fn one(name: &str) -> One {
    let mut t = sim(name);
    let (p, rx) = join(&mut t, [0.5, -50.0, 0.5]);
    survival(&mut t, p);
    One { t, p, rx }
}

impl One {
    fn me(&mut self) -> &mut Player {
        self.t.players.get_mut(&self.p).unwrap()
    }

    fn put(&mut self, at: [i32; 3], block: &str, props: &[(&str, &str)]) {
        self.t.set_block_flags(at, st(block, props), 2);
    }

    /// Healthy, still, at `at`, as after a teleport.
    fn at(&mut self, at: [f64; 3]) {
        let me = self.me();
        (me.health, me.invulnerable, me.fall_distance) = (20.0, 0, 0.0);
        me.snap.pos = Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground: false };
        me.melee.server_vel = [0.0; 3];
        me.melee.grounded = false;
        me.env = Default::default();
    }

    fn go(&mut self, at: [f64; 3], on_ground: bool) {
        self.t.moved(self.p, Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground });
    }

    fn tick(&mut self) {
        self.t.tick += 1;
        self.t.player_environment(self.p);
    }

    /// Falls to the ground in steps of up to three blocks; what that costs.
    fn fall(&mut self, x: f64, from: f64) -> f32 {
        self.at([x, from, 0.5]);
        let mut y = from;
        while y > -60.0 {
            y = (y - 2.9).max(-60.0);
            self.go([x, y, 0.5], y == -60.0);
            self.tick();
        }
        20.0 - self.me().health
    }
}

#[test]
fn what_is_on_the_way_breaks_a_fall() {
    let mut w = one("through-falls");
    assert_eq!(w.fall(0.5, -50.0), 7.0, "ten blocks, three of them free");
    // Between two moves of the client: only its way goes through the block.
    for block in ["cobweb", "sweet_berry_bush", "ladder", "vine"] {
        w.put([0, -57, 0], block, &[]);
        // From -56 up everything is forgotten; the last step is the one through the block.
        assert_eq!(w.fall(0.5, -50.0), 0.0, "{block}");
        w.put([0, -57, 0], "air", &[]);
    }
    w.put([0, -55, 0], "water", &[("level", "0")]);
    assert_eq!(w.fall(0.5, -50.0), 0.0, "water");
    w.put([0, -55, 0], "air", &[]);
    // The feet have to go through it, and past water it is the body that counts.
    w.put([1, -57, 0], "cobweb", &[]);
    assert_eq!(w.fall(0.6, -50.0), 7.0, "a cobweb that only the shoulder touches");
    w.put([1, -57, 0], "air", &[]);
}

/// While the game stands still (or without `player_movement_check`) a client may come down any
/// height in one move, and vanilla counts all of it.
#[test]
fn a_fall_in_one_move_counts_from_any_height() {
    let mut w = one("one-long-step");
    w.t.rules.set("player_movement_check", 0);
    for (from, water, harm) in [(-50.0, false, 7.0), (45.0, false, 102.0), (500.0, false, 557.0), (500.0, true, 0.0)] {
        w.put([0, -58, 0], if water { "water" } else { "air" }, &[]);
        w.at([0.5, from, 0.5]);
        w.me().attrs = vec![attribute::Attr { id: attribute::MAX_HEALTH, base: 1000.0, mods: Vec::new() }];
        w.me().health = 1000.0;
        w.go([0.5, -60.0, 0.5], true);
        assert_eq!(1000.0 - w.me().health, harm, "from {from}, water {water}");
    }
}

#[test]
fn portals_end_falls_when_they_work_at_once() {
    let mut w = one("through-portals");
    w.put([0, -57, 0], "nether_portal", &[]);
    assert_eq!(w.fall(0.5, -50.0), 7.0);
    w.t.rules.set("players_nether_portal_default_delay", 0);
    w.me().portal.cooldown = 1000;
    assert_eq!(w.fall(0.5, -50.0), 0.0);
}

#[test]
fn fast_players_do_not_skip_thin_blocks() {
    let mut w = one("through-fast");
    for x in [-2, 2] {
        w.put([x, -60, 0], "tripwire", &[]);
    }
    // Two and a half blocks in a tick, past a string and a fire in between.
    w.put([4, -60, 0], "fire", &[]);
    w.at([0.5, -60.0, 0.5]);
    w.go([3.0, -60.0, 0.5], true);
    w.tick();
    assert_eq!(w.t.bs([2, -60, 0]), st("tripwire", &[("powered", "true")]), "went through the string");
    assert_eq!(w.me().env.fire, -20);
    w.go([5.7, -60.0, 0.5], true);
    w.tick();
    assert!(w.me().env.fire > -20 && w.me().health < 20.0, "went through the fire");
    // Put there, it did not pass anything.
    w.at([-0.5, -60.0, 0.5]);
    w.me().send(Event::Teleport(Pos { x: -3.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }));
    w.me().snap.pos.x = -3.5;
    w.tick();
    assert_eq!(w.t.bs([-2, -60, 0]), st("tripwire", &[]));
}

/// The server's own copy of a player: slow in a cobweb, lifted by bubbles, pushed by currents.
#[test]
fn the_servers_copy_is_held_lifted_and_pushed() {
    let mut w = one("through-copy");
    let near = |a: f64, b: f64| (a - b).abs() < 1.0e-6;
    w.put([0, -50, 0], "cobweb", &[]);
    w.at([0.5, -49.5, 0.5]);
    w.me().melee.server_vel = [0.0, -1.0, 0.0];
    w.tick();
    assert_eq!(w.me().env.held, [0.25, 0.05_f32 as f64, 0.25], "stuck from the next move on");
    w.tick();
    let vy = w.me().melee.server_vel[1];
    assert!(near(vy, G0), "what holds it takes its speed: {vy}");
    assert_eq!(w.me().fall_distance, 0.0);
    w.put([0, -50, 0], "air", &[]);
    // Bubbles below more bubbles, then at the surface.
    for y in -60..-56 {
        w.put([0, y, 0], "bubble_column", &[("drag", "false")]);
    }
    w.at([0.5, -60.0, 0.5]);
    for _ in 0..40 {
        w.tick();
    }
    let vy = w.me().melee.server_vel[1];
    assert!(vy > 0.2 && vy <= 0.7, "lifted: {vy}");
    for y in -60..-56 {
        w.put([0, y, 0], "air", &[]);
    }
    // A stream to the east.
    for (x, level) in [(0, "0"), (1, "1"), (2, "2")] {
        w.put([x, -60, 0], "water", &[("level", level)]);
    }
    w.at([1.5, -60.0, 0.5]);
    w.tick();
    let v = w.me().melee.server_vel;
    assert!(v[0] > 0.004 && v[0] < 0.014, "pushed along: {v:?}");
}

/// Who hangs on the side of honey slides, as heard and seen by others.
#[test]
fn honey_slows_the_servers_copy() {
    let mut w = one("through-honey");
    for y in -60..-44 {
        w.put([1, y, 0], "honey_block", &[]);
    }
    w.at([0.75, -46.0, 0.5]);
    let mut drops = 0;
    for i in 1..90 {
        w.go([0.75, -46.0 - 0.13 * i as f64, 0.5], false);
        w.tick();
        while let Ok(e) = w.rx.try_recv() {
            drops += matches!(*e, Event::HoneyDrops { landed: false, .. }) as i32;
        }
    }
    assert!((w.me().melee.server_vel[1] - (-0.13 * 0.98_f32 as f64)).abs() < 1.0e-9, "{:?}", w.me().melee.server_vel);
    assert!(w.me().fall_distance < 0.14, "no fall: {}", w.me().fall_distance);
    assert!(drops > 3, "drops of honey: {drops}");
}

/// Soul sand slows a push down, unless the boots are enchanted for it.
#[test]
fn soul_sand_slows_a_push() {
    let mut w = one("through-soul");
    let push = |w: &mut One, under: &str| {
        for x in -2..=2 {
            w.put([x, -61, 0], under, &[]);
        }
        w.at([0.5, -60.0, 0.5]);
        w.me().melee.grounded = true;
        w.me().melee.server_vel = [0.4, 0.0, 0.0];
        w.tick();
        w.me().melee.server_vel[0]
    };
    let (stone, honey) = (push(&mut w, "stone"), push(&mut w, "honey_block"));
    assert!((honey / stone - 0.4).abs() < 0.001, "{stone} {honey}");
}
