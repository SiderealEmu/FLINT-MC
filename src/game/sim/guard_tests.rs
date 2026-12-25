//! The anti-cheat (guard.rs): a client that plays by the game's physics is never touched, and
//! those that do not are put back. tools/anticheat_bot.py does the same over the network, and
//! docs/anti-cheat.md says how it was held against the real game.

use super::environment_tests::join;
use super::interact_tests::survival;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::guard::{Act, Rules, Wrong};
use crate::game::effect;
use crate::game::mob::motion;
use crate::game::mob::types_gen::attr;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A client with legs: `LocalPlayer.aiStep` and `LivingEntity.travel` on land.
pub(super) struct Client {
    pub(super) t: TestSim,
    pub(super) p: i32,
    pub(super) rx: Rx,
    pub(super) at: [f64; 3],
    vel: [f64; 3],
    ground: bool,
    yaw: f32,
    /// Forward, sprinting, jumping, sneaking.
    keys: (f64, bool, bool, bool),
    /// Puts back so far.
    pub(super) back: usize,
    tick: u32,
    /// Its ticks come as fast as they can. (Else there is time enough, whatever the test's clock says.)
    hurries: bool,
    /// Java before 1.21.2: nothing is heard of its ticks but its moves.
    old: bool,
}

fn stack(name: &str) -> ItemStack {
    ItemStack::new(crate::data::items::item_id(name).unwrap(), 1)
}

const FLOOR: f64 = -60.0;

pub(super) fn client(name: &str) -> Client {
    of(sim(name))
}

/// The same in a world that is there.
pub(super) fn of(mut t: TestSim) -> Client {
    (t.s.guard, t.s.fall_damage) = (Rules::ON, true);
    let (p, rx) = join(&mut t, [0.5, FLOOR, 0.5]);
    survival(&mut t, p);
    let me = t.players.get_mut(&p).unwrap();
    (me.age, me.spawn_protection) = (100, 0);
    t.guard_tick();
    let mut c = Client { t, p, rx, at: [0.5, FLOOR, 0.5], vel: [0.0; 3], ground: true, yaw: 0.0, keys: (0.0, false, false, false), back: 0, tick: 0, hurries: false, old: false };
    c.hear();
    c.says(c.at, true);
    c
}

impl Client {
    pub(super) fn me(&mut self) -> &mut Player {
        self.t.players.get_mut(&self.p).unwrap()
    }

    fn put(&mut self, at: [i32; 3], block: &str) {
        self.t.set_block_flags(at, st(block, &[]), 2);
    }

    /// What the server told it, which it does at once.
    fn hear(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match &*e {
                Event::Teleport(to) => {
                    (self.at, self.vel, self.back) = ([to.x, to.y, to.z], [0.0; 3], self.back + 1);
                    self.ground = false;
                }
                Event::TeleportBy { pos, .. } => (self.at, self.back, self.ground) = ([pos.x, pos.y, pos.z], self.back + 1, false),
                Event::Velocity(v) => self.vel = *v,
                Event::Impulse(v) => self.vel = [0, 1, 2].map(|a| self.vel[a] + v[a]),
                Event::Fence(n) => self.t.handle(ToGame::Fenced { id: self.p, stamp: *n }),
                _ => {}
            }
        }
    }

    /// Says where it is after one of its ticks, and the server has one.
    pub(super) fn says(&mut self, to: [f64; 3], ground: bool) {
        self.tick += 1;
        self.has_time();
        let placed = self.me().placed.load(Ordering::Relaxed);
        let pos = Pos { x: to[0], y: to[1], z: to[2], yaw: self.yaw, pitch: 0.0, on_ground: ground };
        if !self.old {
            self.t.handle(ToGame::Clock { id: self.p, tick: self.tick.wrapping_sub(1), there: Some(placed) });
        }
        self.t.handle(ToGame::Move { id: self.p, pos, placed, turns: true });
        self.serve();
    }

    fn has_time(&mut self) {
        if !self.hurries {
            self.me().guard.pace = Default::default();
        }
    }

    /// Stands there for so long; all that is heard of it is its clock.
    pub(super) fn waits(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.tick += 1;
            self.has_time();
            let there = Some(self.me().placed.load(Ordering::Relaxed));
            self.t.handle(ToGame::Clock { id: self.p, tick: self.tick, there });
            self.serve();
        }
    }

    fn serve(&mut self) {
        self.t.tick += 1;
        self.t.send_block_changes();
        self.t.guard_tick();
        let me = self.p;
        self.t.player_server_motion(me);
        self.hear();
    }

    /// A tick by the game's rules.
    pub(super) fn plays(&mut self) {
        let (forward, sprint, jump, sneak) = self.keys;
        let v = &mut self.vel;
        if v[0] * v[0] + v[2] * v[2] < 9.0e-6 {
            (v[0], v[2]) = (0.0, 0.0);
        }
        if v[1].abs() < 0.003 {
            v[1] = 0.0;
        }
        let (s, c) = ((self.yaw as f64).to_radians().sin(), (self.yaw as f64).to_radians().cos());
        if jump && self.ground {
            v[1] = 0.42_f32 as f64;
            if sprint {
                (v[0], v[2]) = (v[0] - s * 0.2, v[2] + c * 0.2);
            }
        }
        let under = [self.at[0].floor() as i32, (self.at[1] - 0.500001).floor() as i32, self.at[2].floor() as i32];
        let slip = if self.ground { motion::block_friction(self.t.bs(under)) } else { 1.0 };
        let speed = self.t.players[&self.p].attr(attr::MOVEMENT_SPEED) * if sprint && !self.t.players[&self.p].sprinting { 1.3 } else { 1.0 };
        let a = if !self.ground {
            if sprint { 0.026 } else { 0.02 }
        } else if slip > 0.6 {
            speed * 0.216 / (slip as f64).powi(3)
        } else {
            speed
        } * forward
            * 0.98
            * if sneak { 0.3 } else { 1.0 };
        self.vel = [self.vel[0] - s * a, self.vel[1], self.vel[2] + c * a];
        let (asked, was) = (self.vel, self.ground);
        let moved = {
            let p = &self.t.players[&self.p];
            let bb = Aabb::at(self.at, 0.6, 1.8);
            let walls = self.t.walls_for(p);
            motion::collide_stepping(&bb, asked, 0.6, was, |area, out| walls.boxes(&bb, area, out))
        };
        self.at = [0, 1, 2].map(|i| self.at[i] + moved[i]);
        for i in 0..3 {
            if (asked[i] - moved[i]).abs() > 1.0e-7 {
                self.vel[i] = 0.0;
            }
        }
        if asked[1] != moved[1] && asked[1] < 0.0 && self.t.bs(under) == st("slime_block", &[]) {
            self.vel[1] = -asked[1];
        }
        self.ground = asked[1] != moved[1] && asked[1] < 0.0;
        let f = slip as f64 * 0.91_f32 as f64;
        self.vel = [self.vel[0] * f, (self.vel[1] - 0.08) * 0.98_f32 as f64, self.vel[2] * f];
        let (at, ground) = (self.at, self.ground);
        self.says(at, ground);
    }

    fn debt(&mut self) -> f64 {
        self.me().guard.moves.debt
    }

    /// Plays for a while and is left alone.
    fn plays_well(&mut self, ticks: usize, what: &str) {
        for i in 0..ticks {
            self.plays();
            let (debt, at, back) = (self.debt(), self.at, self.back);
            assert!(debt < 0.05 && back == 0, "{what}: tick {i}, at {at:?}, debt {debt}, put back {back} times");
        }
    }

    pub(super) fn wrong(&self, what: Wrong) -> u32 {
        self.t.guard_tally(self.p, what).count
    }
}

#[test]
fn honest_legs_go_anywhere() {
    let mut c = client("guard-honest");
    c.keys = (1.0, false, false, false);
    c.plays_well(30, "walking");
    c.keys.1 = true;
    c.plays_well(30, "sprinting");
    c.keys.2 = true;
    c.plays_well(80, "sprinting and jumping");
    for i in 0..60 {
        c.yaw += if i % 7 == 0 { 160.0 } else { 9.0 };
        c.plays_well(1, "turning about");
    }
    // Ice, then off it, then a roof just above the head.
    let from = c.at[2] as i32;
    c.yaw = 0.0;
    let x = c.at[0].floor() as i32;
    for z in from - 3..from + 90 {
        for x in x - 3..=x + 3 {
            c.put([x, -61, z], if z < from + 40 { "blue_ice" } else { "stone" });
            if z > from + 50 {
                c.put([x, -58, z], "stone");
            }
        }
    }
    c.plays_well(160, "ice and a low roof");
    assert!(c.at[2] > from as f64 + 60.0, "{:?}", c.at);
    // Running, on and off ice at every step.
    c.keys.2 = false;
    let from = c.at[2] as i32;
    for z in from - 3..from + 90 {
        for x in x - 3..=x + 3 {
            c.put([x, -61, z], if z / 3 % 2 == 0 { "blue_ice" } else { "stone" });
            c.put([x, -58, z], "air");
        }
    }
    c.plays_well(120, "strips of ice");
}

#[test]
fn ice_is_no_licence_to_run_faster() {
    // The step off ice has the glide of the ice and the grip of the stone: not every step.
    let mut c = client("guard-ice");
    for z in -3..120 {
        for x in -3..=3 {
            c.put([x, -61, z], "blue_ice");
        }
    }
    let mut v = 0.0;
    for _ in 0..60 {
        v = v * 0.9 + 0.12;
        let to = [c.at[0], c.at[1], c.at[2] + v];
        c.at = to;
        c.says(to, true);
    }
    assert!(c.back > 0, "{:?}", c.at);
}

#[test]
fn honest_falls_and_bounces() {
    let mut c = client("guard-falls");
    let slab = st("smooth_stone_slab", &[("type", "bottom")]);
    // Up steps of half a block, and down from the top.
    for i in 0..12 {
        for x in -2..3 {
            c.t.set_block_flags([x, -60 + i / 2, 2 + i], if i % 2 == 0 { slab } else { st("stone", &[]) }, 2);
        }
    }
    c.keys = (1.0, true, false, false);
    c.plays_well(75, "up the steps and down again");
    assert_eq!(c.at[1], FLOOR);
    for x in -3..4 {
        for z in -3..4 {
            c.put([x, -61, z], "slime_block");
        }
    }
    let me = c.p;
    (c.at, c.vel, c.ground) = ([0.5, -52.0, 0.5], [0.0; 3], false);
    c.t.teleport_ent(me, [0.5, -52.0, 0.5], None);
    c.hear();
    (c.back, c.keys) = (0, (0.0, false, false, false));
    c.plays_well(120, "bouncing");
}

#[test]
fn thrown_players_fly_as_far_as_they_are_thrown() {
    let mut c = client("guard-thrown");
    c.keys = (0.0, false, false, false);
    c.plays_well(10, "standing");
    c.me().thrown([0.9, 0.7, 0.4]);
    c.me().tell_speed();
    c.hear();
    c.plays_well(60, "knocked away");
    // A blast on top of the speed there is.
    c.keys = (1.0, true, true, false);
    c.plays_well(15, "running");
    c.me().send(Event::Impulse([-1.2, 0.9, 0.3]));
    c.hear();
    c.plays_well(60, "blown up");
}

#[test]
fn a_lagging_client_still_stands_on_what_is_gone() {
    let mut c = client("guard-lag");
    for x in -3..4 {
        for z in -3..4 {
            c.put([x, -55, z], "stone");
        }
    }
    let me = c.p;
    c.t.teleport_ent(me, [0.5, -54.0, 0.5], None);
    c.hear();
    c.back = 0;
    c.plays_well(10, "standing up there");
    // Somebody takes the floor away, and the client hears of it half a second later.
    for x in -3..4 {
        for z in -3..4 {
            c.put([x, -55, z], "air");
        }
    }
    for i in 0..10 {
        let at = c.at;
        c.says([at[0] + 0.1, at[1], at[2]], true);
        assert!(c.debt() < 0.5 && c.back == 0, "tick {i}: {}", c.debt());
    }
}

#[test]
fn old_clients_say_twice_where_they_are_when_they_use_an_item() {
    let mut c = client("guard-old");
    (c.old, c.me().guard.counts, c.keys) = (true, false, (1.0, true, false, false));
    for i in 0..60 {
        c.keys.2 = i > 30;
        c.plays_well(3, "running and eating");
        let (at, ground) = (c.at, c.ground);
        c.says(at, ground);
    }
    // But nobody hangs in the air by that.
    let mut c = client("guard-old-hover");
    (c.old, c.me().guard.counts) = (true, false);
    let at = c.at;
    for _ in 0..100 {
        c.says([at[0], FLOOR + 1.0, at[2]], false);
    }
    assert!(c.back > 0 && c.wrong(Wrong::Flight) > 0, "put back {} times", c.back);
}

#[test]
fn nobody_flies() {
    let mut c = client("guard-flight");
    c.plays_well(5, "standing");
    // Up like a jump, and then on and on.
    let mut most: f64 = FLOOR;
    for i in 0..100 {
        let at = c.at;
        let up = if i % 25 < 3 { 0.4 } else { 0.0 };
        let (to, back) = ([at[0] + 0.1, at[1] + up, at[2]], c.back);
        c.says(to, false);
        if c.back == back {
            c.at = to;
        }
        most = most.max(c.at[1]);
    }
    assert!(c.back > 2 && c.wrong(Wrong::Flight) > 2, "put back {} times", c.back);
    let y = c.me().feet()[1];
    assert!(y < FLOOR + 0.6, "it is down again: {y}, was up at {most}");
}

#[test]
fn bedrock_players_are_only_watched_unless_asked() {
    for (bedrock, act) in [(Act::Off, false), (Act::Watch, false), (Act::Correct, true)] {
        let mut c = client("guard-bedrock");
        assert_eq!(c.t.s.guard.bedrock, Act::Watch);
        c.t.s.guard.bedrock = bedrock;
        c.me().snap.edition = Edition::Bedrock;
        for i in 0..150 {
            let to = [0.5, FLOOR + 5.0, 0.5 + i as f64 * 0.8];
            c.at = to;
            c.says(to, false);
        }
        let seen = c.wrong(Wrong::Speed) + c.wrong(Wrong::Flight);
        assert!((c.back > 0) == act && (seen > 0) == (bedrock != Act::Off), "{bedrock:?}: put back {}, seen {seen}", c.back);
    }
}

/// However little is asked of Bedrock players, nobody is on the other side of the world at once.
#[test]
fn bedrock_players_go_no_further_than_one_can() {
    for (far, back) in [(200.0, false), (400.0, true), (2.9e7, true)] {
        let mut c = client("guard-bedrock-far");
        c.t.s.guard.bedrock = Act::Off;
        c.me().snap.edition = Edition::Bedrock;
        let from = c.me().feet();
        c.at = [0.5, FLOOR, 0.5 + far];
        c.says(c.at, true);
        assert_eq!(c.back > 0, back, "{far}");
        assert_eq!(c.me().feet() == from, back, "{far}");
    }
}

#[test]
fn a_hovering_client_that_says_nothing_comes_down() {
    let mut c = client("guard-hover");
    let me = c.p;
    c.t.teleport_ent(me, [0.5, -50.0, 0.5], None);
    c.hear();
    (c.back, c.at) = (0, [0.5, -50.0, 0.5]);
    c.says(c.at, false);
    // Only its clock is heard.
    c.waits(120);
    assert!(c.back > 0);
    let y = c.me().feet()[1];
    assert!(y < -55.0, "{y}");
}

#[test]
fn nobody_runs_faster_than_they_can() {
    for (by, caught) in [(0.27, false), (0.33, true), (0.6, true), (3.0, true)] {
        let mut c = client("guard-speed");
        c.keys = (1.0, true, false, false);
        c.plays_well(10, "sprinting");
        for _ in 0..120 {
            let at = c.at;
            c.at = [at[0], at[1], at[2] + by];
            c.says(c.at, true);
        }
        assert_eq!(c.back > 0, caught, "{by} blocks a tick");
        assert_eq!(c.wrong(Wrong::Speed) > 0, caught);
    }
    // Watching only tells.
    let mut c = client("guard-watch");
    c.t.s.guard.movement = Act::Watch;
    for _ in 0..60 {
        c.at[2] += 0.7;
        c.says(c.at, true);
    }
    assert!(c.back == 0 && c.wrong(Wrong::Speed) > 3);
}

#[test]
fn a_potion_that_ends_ends_when_the_client_knows() {
    let mut c = client("guard-potion");
    let me = c.p;
    c.t.add_effect(me, effect::Effect::new(effect::SPEED, 200, 3));
    c.keys = (1.0, true, false, false);
    c.serve();
    c.plays_well(20, "fast");
    let fast = c.t.players[&me].attr(attr::MOVEMENT_SPEED);
    c.t.remove_effect(me, effect::SPEED);
    assert!(c.t.players[&me].attr(attr::MOVEMENT_SPEED) < fast);
    // The answer to the question after that is late.
    let step = c.at;
    for _ in 0..8 {
        c.at[2] += 0.44;
        let (at, tick) = (c.at, c.tick);
        c.tick = tick + 1;
        let placed = c.me().placed.load(Ordering::Relaxed);
        c.t.handle(ToGame::Move { id: me, pos: Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground: true }, placed, turns: true });
        c.t.tick += 1;
        c.t.guard_tick();
    }
    let debt = c.debt();
    assert!(c.at[2] > step[2] + 3.0 && debt < 0.05, "{debt}");
}

#[test]
fn no_landing_in_the_middle_of_a_fall() {
    let mut c = client("guard-nofall");
    let me = c.p;
    c.t.teleport_ent(me, [0.5, -40.0, 0.5], None);
    c.hear();
    c.plays_well_without_back(3);
    // It falls as it should but says that it stands.
    while c.at[1] > FLOOR {
        let (at, vel) = (c.at, c.vel);
        c.vel[1] = (vel[1] - 0.08) * 0.98;
        c.at[1] = (at[1] + c.vel[1]).max(FLOOR);
        c.says(c.at, true);
    }
    assert!(c.wrong(Wrong::Landing) > 0);
    let health = c.me().health;
    assert!(health < 8.0, "twenty blocks hurt: {health}");
}

#[test]
fn a_faster_clock_gets_nobody_further() {
    let mut c = client("guard-timer");
    (c.keys, c.hurries) = ((1.0, true, false, false), true);
    // (All of it at once: there is no time at all for it.)
    for _ in 0..200 {
        c.plays();
    }
    assert!(c.back > 0 && c.wrong(Wrong::Pace) > 0);
}

impl Client {
    fn plays_well_without_back(&mut self, ticks: usize) {
        self.back = 0;
        self.plays_well(ticks, "after a teleport");
    }

    /// Another player there, who has stood there for a while.
    pub(super) fn other(&mut self, at: [f64; 3]) -> (i32, Rx) {
        let (o, rx) = join(&mut self.t, at);
        survival(&mut self.t, o);
        let p = self.t.players.get_mut(&o).unwrap();
        p.spawn_protection = 0;
        self.waits(45);
        (o, rx)
    }

    pub(super) fn hits(&mut self, whom: i32) -> bool {
        let me = self.p;
        self.t.guard_blow(me, whom)
    }
}

#[test]
fn arms_are_as_long_as_they_are() {
    let mut c = client("guard-reach");
    c.me().ping = Some(50);
    let (near, _a) = c.other([0.5, FLOOR, 3.7]);
    let (far, _b) = c.other([0.5, FLOOR, -3.8]);
    assert!(c.hits(near), "2.9 blocks");
    c.waits(1);
    assert!(!c.hits(far), "4 blocks");
    assert_eq!(c.wrong(Wrong::Reach), 1);
    // It was nearer a moment ago, when the client saw it.
    let o = c.t.players.get_mut(&far).unwrap();
    o.guard.trail.push_front([0.5, FLOOR, -2.0]);
    o.guard.trail.push_front([0.5, FLOOR, -3.8]);
    assert!(c.hits(far));
    // Two at once.
    assert!(!c.hits(near));
    assert_eq!(c.wrong(Wrong::ManyAtOnce), 1);
    // A wall between them.
    for x in -3..5 {
        for y in -60..-56 {
            c.put([x, y, 2], "stone");
        }
    }
    c.waits(150);
    assert!(!c.hits(near));
    assert_eq!(c.wrong(Wrong::ThroughWall), 1);
    c.waits(1);
    c.put([0, -59, 2], "air");
    assert!(c.hits(near), "a window");
}

#[test]
fn digging_takes_its_time() {
    let mut c = client("guard-dig");
    let me = c.p;
    // Stone by hand takes 150 ticks. The server's own clock says it was dug for long enough.
    let stone = st("stone", &[]);
    let dig = |c: &mut Client, x: i32, ticks: u32| {
        c.put([x, -60, 2], "stone");
        c.me().inv.set(0, stack("iron_pickaxe"));
        assert!(c.t.guard_dig(me, Dig::Start, [x, -60, 2], stone));
        c.waits(ticks);
        c.t.guard_too_soon(me, [x, -60, 2], stone)
    };
    // (With an iron pickaxe 8.)
    assert!((0..20).all(|i| !dig(&mut c, i % 3, 7)));
    let fast: Vec<bool> = (0..20).map(|i| dig(&mut c, i % 3, 2)).collect();
    assert!(!fast[0] && !fast[1] && fast[10..].iter().all(|f| *f), "{fast:?}");
    // What is behind other blocks cannot be pointed at.
    for d in [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
        c.put([d[0], -58 + d[1], 5 + d[2]], "stone");
    }
    c.waits(150);
    assert!(!c.t.guard_dig(me, Dig::Start, [0, -58, 5], stone));
    assert!(c.t.guard_dig(me, Dig::Start, [0, -58, 4], stone));
    // The side that is turned away, too.
    assert!(!c.t.guard_click(me, [0, -58, 4], 3) && c.t.guard_click(me, [0, -58, 4], 2));
    // Many flowers at once.
    let flower = st("dandelion", &[]);
    let taken = (0..10).filter(|i| c.t.guard_dig(me, Dig::Start, [i % 5, -60, -2], flower)).count();
    assert_eq!(taken, 3);
}

/// What a plugin shows one player alone is there for their client: they walk on it.
#[test]
fn a_floor_that_only_one_sees_carries_them() {
    use crate::plugin::{BlockPos, Dimension, ShownBlock};
    let put_back = |name: &str, shown: bool| {
        let mut c = client(name);
        let me = c.p;
        let glass = |x, z| ShownBlock { pos: BlockPos { dimension: Dimension::Overworld, x, y: -51, z }, block: Some("glass".into()) };
        let floor: Vec<_> = (-2..3).flat_map(|x| (-2..14).map(move |z| glass(x, z))).collect();
        if shown {
            c.t.plug_show_blocks(me, &floor).unwrap();
        }
        c.t.teleport_ent(me, [0.5, -50.0, 0.5], None);
        c.hear();
        c.back = 0;
        for i in 0..100 {
            c.says([0.5, -50.0, 0.5 + i as f64 * 0.1], true);
        }
        c.back
    };
    assert_eq!(put_back("guard-mirage", true), 0);
    assert!(put_back("guard-no-mirage", false) > 0);
}
