//! Which moves of a Java client the server believes (player_moves.rs), as vanilla's does
//! (tools/through_bot.py runs the same against either).

use super::environment_tests::join;
use super::interact_tests::survival;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use std::time::Instant;

struct One {
    t: TestSim,
    p: i32,
    rx: tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>,
}

/// The flat test world (grass top at y = -60) with a player standing at (0.5, 0.5).
fn one(name: &str) -> One {
    let mut t = sim(name);
    let (p, rx) = join(&mut t, [0.5, -60.0, 0.5]);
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

    /// Standing at `at`, as after a teleport the client knows of.
    fn at(&mut self, at: [f64; 3]) {
        let me = self.me();
        me.snap.pos = Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground: true };
        (me.melee.server_vel, me.melee.grounded, me.env) = ([0.0; 3], true, Default::default());
        while self.rx.try_recv().is_ok() {}
    }

    /// The client says it is at `to` a tick later; whether that is taken from it.
    fn goes(&mut self, to: [f64; 3]) -> bool {
        self.t.tick += 1;
        self.says(to)
    }

    fn says(&mut self, to: [f64; 3]) -> bool {
        let on_ground = to[1] == -60.0;
        self.t.moved(self.p, Pos { x: to[0], y: to[1], z: to[2], yaw: 30.0, pitch: 0.0, on_ground });
        let mut back = false;
        while let Ok(e) = self.rx.try_recv() {
            back |= matches!(&*e, Event::Teleport(_));
        }
        let at = self.me().feet();
        assert_eq!(at == to, !back, "at {at:?} after {to:?}, put back: {back}");
        !back
    }
}

#[test]
fn nobody_walks_into_a_block() {
    let mut w = one("moves-walls");
    w.put([2, -60, 0], "stone", &[]);
    w.put([2, -59, 0], "stone", &[]);
    assert!(w.goes([1.69, -60.0, 0.5]), "up to the wall");
    assert!(!w.goes([1.9, -60.0, 0.5]), "a little into it");
    assert_eq!(w.me().snap.pos.yaw, 30.0, "but it may turn");
    assert!(!w.goes([4.0, -60.0, 0.5]), "through it");
    assert!(w.goes([1.69, -60.0, 1.5]) && w.goes([4.0, -60.0, 1.5]), "around it");
    // Who is in a block already gets out, and about in it.
    w.at([2.5, -60.0, 0.5]);
    assert!(w.goes([2.6, -60.0, 0.5]) && w.goes([3.4, -60.0, 0.5]));
    // Up a slab without a jump, but not half up a whole block.
    w.put([2, -59, 0], "air", &[]);
    w.put([2, -60, 0], "smooth_stone_slab", &[("type", "bottom")]);
    w.at([1.7, -60.0, 0.5]);
    assert!(w.goes([2.0, -59.5, 0.5]));
    w.put([2, -60, 0], "stone", &[]);
    w.at([1.69, -60.0, 0.5]);
    assert!(!w.goes([2.1, -59.5, 0.5]));
    // (All the way up in one go is a jump: up comes before across.)
    assert!(w.goes([2.1, -59.0, 0.5]));
    // Spectators go anywhere, creative players not.
    w.at([1.7, -60.0, 0.5]);
    w.me().gamemode = 1;
    assert!(!w.goes([2.0, -60.0, 0.5]));
    w.me().gamemode = 3;
    assert!(w.goes([2.0, -60.0, 0.5]));
}

/// Powder snow stops who fell far, but clients pass it all the same: beside it there is no
/// room to stand up then.
#[test]
fn falling_past_powder_snow_one_makes_oneself_small() {
    let mut w = one("moves-snow");
    w.put([0, -56, 0], "powder_snow", &[]);
    w.at([1.25, -54.6, 0.5]);
    w.me().fall_distance = 8.5;
    w.me().melee.grounded = false;
    let mut seen = Vec::new();
    for y in [-55.7, -56.8, -58.0, -59.2] {
        assert!(w.goes([1.25, y, 0.5]));
        w.t.player_environment(w.p);
        w.t.stance_tick(w.p);
        seen.push((w.me().env.frozen, w.me().height() < 1.0));
    }
    assert_eq!(seen, [(1, false), (2, true), (0, false), (0, false)]);
}

#[test]
fn cobwebs_hold_the_fast() {
    let mut w = one("moves-webs");
    w.put([1, -60, 0], "cobweb", &[]);
    assert!(w.goes([1.5, -60.0, 0.5]));
    w.t.player_environment(w.p);
    // A quarter of the way is all there is: a step of 0.3 comes out 0.225 off, one of 0.4 0.3.
    assert!(w.goes([1.8, -60.0, 0.5]));
    w.t.player_environment(w.p);
    assert!(!w.goes([2.2, -60.0, 0.5]));
    w.t.player_environment(w.p);
    // Creative players on foot are held too, but believed.
    w.me().gamemode = 1;
    assert!(w.goes([2.2, -60.0, 0.5]));
}

#[test]
fn ten_blocks_a_tick_are_the_most() {
    let mut w = one("moves-fast");
    assert!(w.goes([10.4, -60.0, 0.5]));
    assert!(!w.goes([20.5, -60.0, 0.5]));
    // Two moves in a tick (a slow connection) may come further than one.
    assert!(w.goes([19.9, -60.0, 0.5]) && w.says([24.4, -60.0, 0.5]));
    assert!(!w.says([40.0, -60.0, 0.5]));
    // Thrown by a blast it goes faster.
    w.at([0.5, -60.0, 0.5]);
    w.me().melee.server_vel = [5.0, 0.0, 0.0];
    assert!(w.goes([11.5, -60.0, 0.5]));
    w.at([0.5, -60.0, 0.5]);
    w.t.rules.set("player_movement_check", 0);
    assert!(w.goes([20.5, -60.0, 0.5]), "the rule turns it off");
}

/// After a slow frame Minecraft makes up to ten moves at once: 10.9 blocks in fast flight.
#[test]
fn moves_made_up_after_a_slow_frame_are_believed() {
    let mut w = one("moves-made-up");
    w.me().gamemode = 1;
    w.t.tick += 1;
    for i in 1..=10 {
        assert!(w.says([0.5 + 1.09 * i as f64, -60.0, 0.5]), "move {i}");
    }
    // Each has to be a possible one.
    assert!(!w.says([22.0, -60.0, 0.5]));
    // Without the time for them it is as in vanilla: more than five count as one.
    w.at([0.5, -60.0, 0.5]);
    w.t.tick += 1;
    let (mut n, mut x) = (0, 0.5);
    while w.says([x + 1.09, -60.0, 0.5]) {
        (n, x) = (n + 1, x + 1.09);
        assert!(n < 40, "no end of moves");
    }
    assert!(n >= 20, "{n}");
}

#[test]
fn moves_are_paid_for_with_time() {
    use player_moves::Budget;
    use std::time::{Duration, Instant};
    let (mut b, mut now) = (Budget::default(), Instant::now());
    // A game that runs as it should never runs out, whatever its hitches of up to 5 seconds.
    for i in 0..2000 {
        let hitch = [1, 1, 12, 1, 1, 95, 1][i % 7];
        now += Duration::from_millis(50) * hitch;
        for _ in 0..hitch {
            assert!(b.spend(now), "{i}");
        }
    }
    // One that runs at twice the speed does, even after a rest.
    now += Duration::from_secs(60);
    let had = (0..400).take_while(|_| {
        now += Duration::from_millis(25);
        b.spend(now)
    });
    let had = had.count();
    assert!((150..250).contains(&had), "{had}");
}

#[test]
fn sneaking_ends_at_the_edge() {
    let mut w = one("moves-edge");
    for x in 0..=1 {
        w.put([x, -50, 0], "stone", &[]);
    }
    w.at([1.5, -49.0, 0.5]);
    w.me().env.sneaking = true;
    // The box still stands on the block until x = 2.3.
    assert!(w.goes([2.2, -49.0, 0.5]));
    w.me().melee.grounded = true;
    assert!(!w.goes([2.6, -49.0, 0.5]), "over the edge");
    w.me().env.sneaking = false;
    w.me().melee.grounded = true;
    assert!(w.goes([2.6, -49.0, 0.5]));
}

#[test]
fn a_leap_across_the_world_takes_no_time_to_judge() {
    let mut w = one("moves-leap");
    w.put([0, -50, 0], "stone", &[]);
    for sneaking in [false, true] {
        for to in [[3.0e7, -49.0, 0.5], [-3.0e7, -60.0, 3.0e7], [31.0, -49.0, 31.0], [0.5, 2.0e7, 0.5], [3.0e7, -50.0, 3.0e7]] {
            w.at([0.5, -49.0, 0.5]);
            w.me().env.sneaking = sneaking;
            w.me().melee.grounded = true;
            let start = Instant::now();
            w.goes(to);
            assert!(start.elapsed() < Duration::from_secs(1), "{to:?}: {:?}", start.elapsed());
        }
    }
}

#[test]
fn boats_are_in_the_way() {
    let mut w = one("moves-boats");
    let boat = w.t.summon("oak_boat", [3.0, -60.0, 0.5]);
    assert!(boat.is_some());
    // 1.375 wide: from x = 2.3125 on.
    assert!(w.goes([2.0, -60.0, 0.5]));
    assert!(!w.goes([2.5, -60.0, 0.5]));
    // Its top is as high as a step.
    assert!(w.goes([2.5, -59.4375, 0.5]));
}

#[test]
fn a_refused_landing_still_hurts() {
    let mut w = one("moves-landing");
    w.at([0.5, -50.0, 0.5]);
    w.me().melee.grounded = false;
    let mut y = -50.0;
    while y > -58.0 {
        y -= 2.0;
        assert!(w.goes([0.5, y, 0.5]));
    }
    assert_eq!(w.me().fall_distance, 8.0);
    w.put([0, -60, 0], "stone", &[]);
    assert!(!w.goes([0.5, -60.0, 0.5]), "into the stone");
    assert_eq!(w.me().health, 15.0, "it says it stands: eight blocks, three of them free");
}

#[test]
fn leaving_spectator_mode_near_the_ground_lands() {
    let mut w = one("moves-land");
    for (y, flies) in [(-59.5, false), (-58.5, true)] {
        w.t.set_gamemode(w.p, 3);
        w.at([0.5, y, 0.5]);
        assert!(w.me().is_flying());
        w.t.set_gamemode(w.p, 1);
        assert_eq!(w.me().is_flying(), flies, "at {y}");
    }
}
