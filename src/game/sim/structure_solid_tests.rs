//! Standing on moving structures and bumping into them (plugin API 0.55). On the flat test
//! world (feet at y = -60). Players are clients of a small model of what the official game
//! does (`Client`), which was held to the real one: where that stands, slips or falls, so
//! does the model.

use super::brain_tests::calm;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{self, SpawnReason};
use crate::game::physics::Aabb;
use crate::plugin::{self as pl, Ev, Host};
use std::collections::{BTreeMap, VecDeque};

type P3 = [f64; 3];
type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A shulker as the client has it: one that is solid, or a dead one that lifts as it opens.
struct Shell {
    id: i32,
    cart: i32,
    at: P3,
    size: f64,
    dead: bool,
    down: bool,
    told: u8,
    peek: f32,
}

/// `Shulker.getPhysicalPeek`, with the game's own sine.
fn open(peek: f32) -> f64 {
    (0.5 - mob::sin((0.5 + peek) * std::f32::consts::PI) * 0.5) as f64
}

/// The official Java client, as far as it matters here: `LocalPlayer`, `Entity.move`,
/// `Shulker.tick` and what rides what.
struct Client {
    id: i32,
    rx: Rx,
    /// What is on its way to it, a list for each tick, and for how many ticks it is.
    news: VecDeque<Vec<Arc<Event>>>,
    late: usize,
    pos: P3,
    vel: P3,
    grounded: bool,
    /// Which way it walks, and whether it jumps whenever it can.
    walk: [f64; 2],
    jumps: bool,
    /// It is under water.
    wet: bool,
    /// The blocks of the world near it, as it has them, and those it is yet to hear of.
    blocks: Vec<Aabb>,
    news_of_blocks: VecDeque<Vec<Aabb>>,
    carts: BTreeMap<i32, P3>,
    shells: Vec<Shell>,
    stamps: Vec<u32>,
    /// How often it was put somewhere.
    helped: u32,
    /// The steps it took, and those with ground under the feet.
    steps: u32,
    stood: u32,
}

impl Client {
    fn new(s: &mut Sim, at: P3) -> Client {
        let (id, rx) = join(s, at);
        let news = VecDeque::new();
        Client {
            id,
            rx,
            news,
            late: 0,
            pos: at,
            vel: [0.0; 3],
            grounded: true,
            walk: [0.0; 2],
            jumps: false,
            wet: false,
            blocks: Vec::new(),
            news_of_blocks: VecDeque::new(),
            carts: BTreeMap::new(),
            shells: Vec::new(),
            stamps: Vec::new(),
            helped: 0,
            steps: 0,
            stood: 0,
        }
    }

    fn body(&self) -> Aabb {
        Aabb::at(self.pos, 0.6, 1.8)
    }

    fn hear(&mut self, ev: &Event) {
        match ev {
            Event::Together(all) => all.iter().for_each(|e| self.hear(e)),
            Event::MobsShown(l) => {
                for m in l.iter() {
                    if m.ty == ty::INTERACTION {
                        self.carts.insert(m.id, m.pos);
                    } else if m.ty == ty::SHULKER {
                        let size = m.attrs.iter().find(|a| a.0 == attr::SCALE).map_or(1.0, |a| a.1);
                        let dead = m.data.get(meta::LIVING_ENTITY_HEALTH).as_float() == 0.0;
                        self.shells.push(Shell { id: m.id, cart: m.vehicle.unwrap(), at: m.pos, size, dead, down: false, told: 0, peek: 0.0 });
                    }
                }
            }
            Event::MobsHidden(l) => {
                self.carts.retain(|id, _| !l.contains(id));
                self.shells.retain(|s| !l.contains(&s.id));
            }
            Event::MobUpdates(l) => {
                for u in l.iter() {
                    match u {
                        MobUpdate::Move { id, to, .. } => _ = self.carts.get_mut(id).map(|c| *c = *to),
                        MobUpdate::Data { id, data, .. } => {
                            if let Some(s) = self.shells.iter_mut().find(|s| s.id == *id) {
                                s.told = data.get(meta::SHULKER_PEEK).as_byte();
                                s.down = data.get(meta::SHULKER_ATTACH_FACE).as_int() == 1;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::Impulse(v) => (0..3).for_each(|i| self.vel[i] += v[i]),
            Event::Stamp(n) => self.stamps.push(*n),
            Event::TeleportBy { by, .. } => {
                (0..3).for_each(|i| self.pos[i] += [by.x, by.y, by.z][i]);
                self.helped += 1;
            }
            _ => {}
        }
    }

    /// `Entity.move`: as far as the earth and what is solid let it.
    fn go(&mut self, d: P3) {
        let mut to = d;
        let solid: Vec<Aabb> = self.shells.iter().filter(|s| !s.dead).map(|s| Aabb::at(s.at, s.size, s.size)).collect();
        let earth = Aabb { min: [-1e3, -64.0, -1e3], max: [1e3, -60.0, 1e3] };
        for i in [1, 0, 2] {
            let b = self.body();
            for o in solid.iter().chain(&self.blocks).chain([&earth]) {
                if (0..3).any(|k| k != i && (o.max[k] <= b.min[k] + 1e-7 || o.min[k] >= b.max[k] - 1e-7)) {
                    continue;
                }
                if to[i] > 0.0 && o.min[i] >= b.max[i] - 1e-7 {
                    to[i] = to[i].min(o.min[i] - b.max[i]);
                } else if to[i] < 0.0 && o.max[i] <= b.min[i] + 1e-7 {
                    to[i] = to[i].max(o.max[i] - b.min[i]);
                }
            }
            self.pos[i] += to[i];
        }
        let hit = [0, 1, 2].map(|i| (to[i] - d[i]).abs() > 1e-7);
        self.grounded = hit[1] && d[1] < 0.0;
        (0..3).filter(|&i| hit[i]).for_each(|i| self.vel[i] = 0.0);
    }

    /// A tick of it: the news, the player, everything else in the order it came, and what
    /// it says then.
    fn tick(&mut self, s: &mut Sim) {
        let mut heard = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            heard.push(ev);
        }
        self.news.push_back(heard);
        while self.news.len() > self.late {
            self.news.pop_front().unwrap().iter().for_each(|ev| self.hear(ev));
        }
        let near = [0, 1, 2].map(|i| self.pos[i].floor() as i32);
        let near = (-4..=4).flat_map(|y| (-1..=1).flat_map(move |x| (-1..=1).map(move |z| [near[0] + x, near[1] + y, near[2] + z])));
        let full = near.filter(|p| s.world.get_block(p[0], p[1], p[2]) != 0).map(|p| Aabb::at([p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], 1.0, 1.0));
        self.news_of_blocks.push_back(full.collect());
        while self.news_of_blocks.len() > self.late
            && let Some(b) = self.news_of_blocks.pop_front()
        {
            self.blocks = b;
        }
        for stamp in std::mem::take(&mut self.stamps) {
            s.handle(ToGame::Stamp { id: self.id, stamp });
        }
        if self.vel[0].powi(2) + self.vel[2].powi(2) < 9.0e-6 {
            (self.vel[0], self.vel[2]) = (0.0, 0.0);
        }
        if self.vel[1].abs() < 0.003 {
            self.vel[1] = 0.0;
        }
        if self.jumps && self.grounded {
            self.vel[1] = 0.42;
        }
        let (push, keeps) = match (self.wet, self.grounded) {
            (true, _) => (0.0196, 0.8),
            (_, true) => (0.098, 0.546),
            _ => (0.0196, 0.91),
        };
        (self.vel[0], self.vel[2]) = (self.vel[0] + self.walk[0] * push, self.vel[2] + self.walk[1] * push);
        self.go(self.vel);
        let falls = if self.wet { self.vel[1] * 0.8 - 0.005 } else { (self.vel[1] - 0.08) * 0.98 };
        self.vel = [self.vel[0] * keeps, falls, self.vel[2] * keeps];
        for i in 0..self.shells.len() {
            let body = self.body();
            let j = &mut self.shells[i];
            let (was, to) = (j.peek, j.told as f32 * 0.01);
            j.peek = if was < to { (was + 0.05).min(to) } else { (was - 0.05).max(to) };
            let (from, up) = (open(was) * j.size, open(j.peek) * j.size);
            let (at, size, down) = (j.at, j.size, j.down);
            // (It goes after what it rides only now, and closes when that is another block.)
            j.at = self.carts[&j.cart];
            if j.at.map(f64::floor) != at.map(f64::floor) {
                j.told = 0;
            }
            if up > from {
                let mut slab = Aabb::at(at, size, size);
                (slab.min[1], slab.max[1]) = if down { (at[1] - up, at[1] - from) } else { (at[1] + size + from, at[1] + size + up) };
                if slab.intersects(&body) {
                    self.go([0.0, if down { from - up } else { up - from }, 0.0]);
                }
            }
        }
        self.steps += 1;
        self.stood += self.grounded as u32;
        let [x, y, z] = self.pos;
        s.moved(self.id, Pos { x, y, z, yaw: 0.0, pitch: 0.0, on_ground: self.grounded });
        s.handle(ToGame::Stepped { id: self.id });
    }

    /// Whether it is on a structure for the server, and where on that.
    fn on(&self, s: &Sim) -> Option<P3> {
        s.mobs.solids.feet.get(&self.id)?.on.map(|o| o.place())
    }
}

fn block(x: i32, y: i32, z: i32, b: &str) -> pl::StructureBlock {
    pl::StructureBlock { x, y, z, block: format!("minecraft:{b}") }
}

fn vec3(x: f64, y: f64, z: f64) -> pl::Vec3 {
    pl::Vec3 { x, y, z }
}

/// A raft of planks, `r` blocks to each side of the middle, with a wall two blocks high at its
/// east end. Its floor is half a block above its place.
pub(super) fn raft(s: &mut Sim, at: P3, r: i32) -> i32 {
    let mut b: Vec<pl::StructureBlock> = (-r..=r).flat_map(|x| (-r..=r).map(move |z| block(x, 0, z, "oak_planks"))).collect();
    b.extend((-1..=1).flat_map(|z| [block(r, 1, z, "stone_bricks"), block(r, 2, z, "stone_bricks")]));
    let id = s.spawn_structure(&b, pl::Location { dimension: pl::Dimension::Overworld, x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0 }).unwrap();
    s.set_structure_solid(id, true).unwrap();
    id
}

fn go(s: &mut Sim, id: i32, v: P3, degrees: f64) {
    s.drive_structure(id, pl::StructureMotion { velocity: vec3(v[0], v[1], v[2]), axis: vec3(0.0, 1.0, 0.0), degrees }).unwrap();
}

fn tick(s: &mut Sim) {
    s.tick += 1;
    s.structures_tick();
    s.track_mobs();
}

fn run(s: &mut Sim, c: &mut Client, ticks: u32) {
    for _ in 0..ticks {
        tick(s);
        c.tick(s);
    }
}

fn world(name: &str) -> TestSim {
    let mut s = sim(name);
    calm(&mut s);
    s
}

/// Whatever way a structure goes, those on it go along: they stay where they stand on it, with
/// ground under the feet, also when the news takes a while, and under water.
#[test]
fn players_go_along() {
    let mut s = world("solid_along");
    let ways: [(P3, f64); 13] = [
        ([0.0, -0.05, 0.0], 0.0),
        ([0.002, 0.0, 0.0], 0.0),
        ([0.0, 0.0, 0.004], 0.0),
        ([0.0; 3], 0.1),
        ([0.5, 0.0, 0.0], 0.0),
        ([0.0, 0.1, 0.0], 0.0),
        ([0.0, 0.3, 0.0], 0.0),
        ([0.0, 0.5, 0.0], 0.0),
        ([0.0, -0.3, 0.0], 0.0),
        ([0.0; 3], 5.0),
        ([0.2, 0.1, 0.0], 2.0),
        ([0.0, 0.2, 0.0], 5.0),
        ([0.2, -0.2, 0.2], 3.0),
    ];
    for (late, wet) in (0..3).flat_map(|late| [(late, false), (late, true)]) {
        for (v, degrees) in ways {
            let start = [0.5, if v[1] < 0.0 { -20.5 } else { -57.5 }, 0.5];
            let raft = raft(&mut s, start, 3);
            let mut c = Client::new(&mut s, [0.5, start[1] + 0.5, 1.5]);
            c.wet = wet;
            s.players.get_mut(&c.id).unwrap().env.in_water = wet;
            run(&mut s, &mut c, 12);
            c.late = late;
            assert_eq!((c.on(&s), c.pos), (Some([0.0, 0.5, 1.0]), [0.5, start[1] + 0.5, 1.5]));
            assert_eq!(s.structure_standing(raft), [c.id]);
            go(&mut s, raft, v, degrees);
            (c.steps, c.stood) = (0, 0);
            run(&mut s, &mut c, 60);
            let what = format!("{v:?} and {degrees} degrees, {late} ticks late, {}", if wet { "wet" } else { "dry" });
            let on = c.on(&s).unwrap_or_else(|| panic!("fell off: {what}"));
            assert!((on[0].abs() + (on[2] - 1.0).abs()) < 0.05 && (on[1] - 0.5).abs() < 0.03, "{on:?}: {what}");
            assert!(c.stood > 40, "{} of 60: {what}", c.stood);
            assert_eq!(c.helped, 0, "{what}");
            // Where the raft was when what the client has heard of was sent.
            go(&mut s, raft, [0.0; 3], 0.0);
            run(&mut s, &mut c, if wet { 24 } else { 12 });
            let on = c.on(&s).unwrap_or_else(|| panic!("fell off as it stopped: {what}"));
            assert!((on[0].abs() + (on[2] - 1.0).abs()) < 0.05, "{on:?} as it stopped: {what}");
            let floor = s.mobs.list[&raft].pos[1] + 0.5;
            // (Its own floor is lower by what is too little to be lifted by.)
            assert!((c.pos[1] - floor).abs() < 0.025 && c.grounded, "{:?} on {floor}: {what}", c.pos);
            assert!(Host::remove_entity(&mut *s, raft));
            s.players.remove(&c.id);
            tick(&mut s);
        }
    }
}

/// They walk on it as fast as on the earth, jump and land where they were, and walk off.
#[test]
fn players_walk_and_jump_on_it() {
    let mut s = world("solid_walk");
    for (v, degrees) in [([0.0; 3], 0.0), ([0.3, 0.0, 0.0], 0.0), ([0.0, 0.15, 0.0], 0.0), ([0.0, 0.0, 0.0], 3.0)] {
        let raft = raft(&mut s, [0.5, -57.5, 0.5], 6);
        let mut c = Client::new(&mut s, [0.5, -57.0, 0.5]);
        run(&mut s, &mut c, 12);
        go(&mut s, raft, v, degrees);
        run(&mut s, &mut c, 10);
        c.walk = [0.0, -1.0];
        run(&mut s, &mut c, 8);
        let a = c.on(&s).unwrap();
        run(&mut s, &mut c, 10);
        let b = c.on(&s).unwrap();
        let fast = ((b[0] - a[0]).powi(2) + (b[2] - a[2]).powi(2)).sqrt() / 10.0;
        // (Now and then a lift has them in the air for a tick.)
        assert!((fast - 0.2159).abs() < if v[1] > 0.0 { 0.04 } else { 0.005 }, "{fast} a tick on {v:?} {degrees}");
        c.walk = [0.0; 2];
        run(&mut s, &mut c, 15);
        let a = c.on(&s).unwrap();
        c.jumps = true;
        let mut high = 0.0f64;
        for _ in 0..12 {
            run(&mut s, &mut c, 1);
            high = high.max(c.on(&s).expect("in the air it goes along")[1] - 0.5);
        }
        assert!((0.9..1.3).contains(&high), "{high} high from {v:?} {degrees}");
        c.jumps = false;
        run(&mut s, &mut c, 20);
        let b = c.on(&s).unwrap();
        assert!((a[0] - b[0]).abs() + (a[2] - b[2]).abs() < 0.2 && (b[1] - 0.5).abs() < 0.03, "{a:?} {b:?} {v:?} {degrees}");
        // Off the edge: nothing takes them along any more.
        c.walk = [0.0, 1.0];
        run(&mut s, &mut c, 90);
        assert_eq!((c.on(&s), c.helped), (None, 0));
        assert!(s.structure_standing(raft).is_empty());
        assert!(Host::remove_entity(&mut *s, raft));
        s.players.remove(&c.id);
        tick(&mut s);
    }
}

/// A raft that comes up from below takes a player along, and a wall pushes.
#[test]
fn rafts_pick_players_up_and_push_them() {
    let mut s = world("solid_push");
    for late in 0..3 {
        for up in [0.05, 0.2, 0.5] {
            let raft = raft(&mut s, [0.5, -63.4, 0.5], 3);
            let mut c = Client::new(&mut s, [0.5, -60.0, 1.5]);
            run(&mut s, &mut c, 12);
            c.late = late;
            assert_eq!(c.on(&s), None);
            go(&mut s, raft, [0.0, up, 0.0], 0.0);
            run(&mut s, &mut c, (2.9 / up) as u32 + 40);
            go(&mut s, raft, [0.0; 3], 0.0);
            run(&mut s, &mut c, 20);
            let floor = s.mobs.list[&raft].pos[1] + 0.5;
            assert!((c.pos[1] - floor).abs() < 0.025 && c.pos[1] > -59.0 && c.helped == 0, "{:?} on {floor}, {up} up, {late} late", c.pos);
            assert!(Host::remove_entity(&mut *s, raft));
            s.players.remove(&c.id);
            tick(&mut s);
        }
        let raft = raft(&mut s, [0.5, -60.5, 0.5], 3);
        let mut c = Client::new(&mut s, [6.5, -60.0, 0.5]);
        run(&mut s, &mut c, 12);
        c.late = late;
        go(&mut s, raft, [0.4, 0.0, 0.0], 0.0);
        run(&mut s, &mut c, 40);
        go(&mut s, raft, [0.0; 3], 0.0);
        run(&mut s, &mut c, 10);
        let wall = s.mobs.list[&raft].pos[0] + 3.5;
        assert!((0.25..1.5).contains(&(c.pos[0] - wall)), "{:?} before a wall at {wall}, {late} late", c.pos);
        // Nor can they walk through it.
        c.walk = [-1.0, 0.0];
        run(&mut s, &mut c, 20);
        assert!((c.pos[0] - wall - 0.3).abs() < 0.01, "{:?} at a wall at {wall}", c.pos);
        assert!(Host::remove_entity(&mut *s, raft));
        s.players.remove(&c.id);
        tick(&mut s);
    }
}

/// One tick of everything that is no player.
fn all(s: &mut Sim) {
    let g = s.world.game_time() + 1;
    s.world.set_game_time(g);
    s.tick += 1;
    s.tick_entities();
    s.tick_mobs();
    s.track_mobs();
}

/// Mobs and items land on it, stand there and go along; it pushes those in its way.
#[test]
fn mobs_and_items_go_along() {
    let mut s = world("solid_mobs");
    let (_watcher, _rx) = join(&mut s, [0.5, -60.0, -12.5]);
    let raft = raft(&mut s, [0.5, -55.5, 0.5], 3);
    let [stand, before] = [[0.5, -54.0, 2.5], [6.5, -55.0, 0.5]].map(|at| s.spawn_mob(ty::ARMOR_STAND, at, SpawnReason::Command, Some(0.0)));
    s.mobs.list.get_mut(&before).unwrap().set_no_gravity(true);
    s.spawn_entity([-1.5, -54.5, 0.5], [0.0; 3], Body::Item { stack: ItemStack::new(1, 1), pickup_delay: 10 });
    let item = *s.entities.keys().max().unwrap();
    (0..30).for_each(|_| all(&mut s));
    let place = |s: &Sim, id: i32| {
        s.entities.get(&id).map(|e| e.pos).or_else(|| s.mobs.list.get(&id).map(|m| m.pos)).unwrap_or_else(|| panic!("{id} of {stand} {item} {before} is gone"))
    };
    assert!((place(&s, stand)[1] + 55.0).abs() < 0.01 && (place(&s, item)[1] + 55.0).abs() < 0.01, "{:?} {:?}", place(&s, stand), place(&s, item));
    assert_eq!(s.structure_standing(raft), {
        let mut l = vec![stand, item];
        l.sort_unstable();
        l
    });
    for (v, degrees) in [([0.0, 0.2, 0.0], 0.0), ([0.0, -0.2, 0.0], 0.0), ([0.3, 0.0, 0.0], 0.0), ([0.0; 3], 4.5), ([0.1, 0.1, 0.1], -4.5)] {
        let had = [stand, item].map(|e| place(&s, e));
        let was = s.mobs.list[&raft].pos;
        go(&mut s, raft, v, degrees);
        (0..20).for_each(|_| all(&mut s));
        go(&mut s, raft, [0.0; 3], 0.0);
        (0..2).for_each(|_| all(&mut s));
        let now = s.mobs.list[&raft].pos;
        for (e, had) in [stand, item].into_iter().zip(had) {
            let d = [had[0] - was[0], had[1] - was[1], had[2] - was[2]];
            // (A quarter turn, or none.)
            let d = match degrees {
                0.0 => d,
                t if t > 0.0 => [d[2], d[1], -d[0]],
                _ => [-d[2], d[1], d[0]],
            };
            let at = place(&s, e);
            assert!((0..3).all(|i| (at[i] - now[i] - d[i]).abs() < 0.05), "{at:?}, not {d:?} from {now:?} after {v:?} {degrees}");
        }
    }
    assert!(place(&s, before)[0] > 6.9, "the wall took it along: {:?}", place(&s, before));
}

/// A click on what a player bumps into is one on the block of the structure they look at. A
/// structure that is not solid any more lets everyone through.
#[test]
fn clicks_reach_its_blocks() {
    let mut s = world("solid_clicks");
    s.plugins.want(Ev::StructureClick);
    let raft = raft(&mut s, [0.5, -57.5, 0.5], 3);
    let mut c = Client::new(&mut s, [0.5, -57.0, 0.5]);
    run(&mut s, &mut c, 5);
    s.players.get_mut(&c.id).unwrap().snap.pos.pitch = 60.0;
    let shell = c.shells.iter().find(|b| !b.dead).unwrap().id;
    assert!(s.grip_clicked(c.id, shell, 0, false), "it is nothing else");
    let (r, at) = s.mobs.solids.block_of(c.id, shell).unwrap();
    assert_eq!(r, raft);
    s.tick += 1;
    assert!(s.structure_click(c.id, r, at, true, false).is_none(), "its blocks take no clicks");
    s.set_structure_clicks(raft, &pl::StructureClicks::All).unwrap();
    let hit = s.structure_click(c.id, r, at, true, true).unwrap();
    // The eyes are 1.62 over the floor: 60 degrees down is 0.94 to the south.
    assert_eq!((hit.pos.structure, hit.pos.x, hit.pos.y, hit.pos.z), (raft, 0, 0, 1));
    assert!((hit.at.y + 57.0).abs() < 1e-6 && (hit.at.z - 1.435).abs() < 0.01, "{:?}", hit.at);
    let jack = c.shells.iter().find(|b| b.dead).unwrap().id;
    s.tick += 1;
    let (r, at) = s.mobs.solids.block_of(c.id, jack).unwrap();
    assert_eq!(s.structure_click(c.id, r, at, true, true).unwrap().pos.z, 1);
    s.set_structure_solid(raft, false).unwrap();
    run(&mut s, &mut c, 40);
    assert!(c.shells.is_empty() && c.carts.is_empty() && c.on(&s).is_none(), "nothing holds them");
    assert_eq!(c.pos[1], -60.0);
}

/// A Bedrock client. The floor it sees is that of two ticks ago, and so is what it hears.
struct Bedrock {
    id: i32,
    raft: i32,
    rx: Rx,
    pos: P3,
    vel: P3,
    grounded: bool,
    floor: f64,
    /// What is under way: the floor, the speeds and the questions of a tick.
    news: VecDeque<(f64, Vec<P3>, Vec<u32>)>,
    /// It says what it has seen.
    answers: bool,
    aboard: Option<bool>,
}

impl Bedrock {
    fn new(s: &mut Sim, raft: i32, at: P3) -> Bedrock {
        let (id, rx) = join(s, at);
        s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
        let news = (0..2).map(|_| (at[1], vec![], vec![])).collect();
        Bedrock { id, raft, rx, pos: at, vel: [0.0; 3], grounded: true, floor: at[1], news, answers: true, aboard: None }
    }

    /// One tick, in which it hears of so many of the server's.
    fn step(&mut self, s: &mut Sim, walk: f64, jump: bool, hears: usize) -> Option<(P3, u32)> {
        use crate::game::mob::vehicle::boat::key;
        let keys = if jump { key::JUMP } else { 0 } | if walk < 0.0 { key::DOWN } else { 0 };
        s.players.get_mut(&self.id).unwrap().ride_keys = keys;
        tick(s);
        let (mut heard, mut asked) = (Vec::new(), Vec::new());
        while let Ok(ev) = self.rx.try_recv() {
            match &*ev {
                Event::Impulse(v) => heard.push(*v),
                Event::Stamp(n) => asked.push(*n),
                Event::StandsAboard { id, on } if *id == self.id => self.aboard = Some(*on),
                Event::MobsShown(l) => assert!(l.iter().all(|m| m.ty != ty::SHULKER), "crates are for Java"),
                _ => {}
            }
        }
        self.news.push_back((s.mobs.list[&self.raft].pos[1] + 0.5, heard, asked));
        for _ in 0..hears.min(self.news.len()) {
            let (floor, heard, asked) = self.news.pop_front().unwrap();
            self.floor = floor;
            if let Some(v) = heard.last() {
                self.vel = *v;
            }
            asked.into_iter().filter(|_| self.answers).for_each(|n| s.saw_tick(self.id, n));
        }
        let (pos, vel) = (&mut self.pos, &mut self.vel);
        if jump && self.grounded {
            vel[1] = 0.42;
        }
        vel[2] += walk * if self.grounded { 0.098 } else { 0.0196 };
        (0..3).for_each(|i| pos[i] += vel[i]);
        self.grounded = pos[1] <= self.floor && vel[1] <= 0.0 || pos[1] < self.floor;
        if self.grounded {
            (pos[1], vel[1]) = (self.floor, 0.0);
        }
        let keeps = if self.grounded { 0.546 } else { 0.91 };
        *vel = [vel[0] * keeps, (vel[1] - 0.08) * 0.98, vel[2] * keeps];
        let at = Pos { x: pos[0], y: pos[1], z: pos[2], yaw: 0.0, pitch: 0.0, on_ground: self.grounded };
        s.moved(self.id, at);
        s.mobs.solids.feet.get(&self.id).and_then(|f| f.on).map(|o| (o.place(), o.air))
    }
}

/// A Bedrock client gets the blocks as solid as boats and is told how fast its player goes:
/// they stay where they stand on it, or nearly, and can walk and jump.
#[test]
fn bedrock_players_go_along() {
    let mut s = world("solid_bedrock");
    let ways = [([0.3, 0.0, 0.0], 0.0), ([0.0, 0.2, 0.0], 0.0), ([0.0, -0.2, 0.0], 0.0), ([0.0; 3], 3.0), ([0.1, 0.1, 0.1], 0.0)];
    // (Those who share a screen are not asked what they have seen.)
    for ((v, degrees), answers) in ways.into_iter().flat_map(|w| [(w, true), (w, false)]) {
        let start = [0.5, if v[1] < 0.0 { -20.5 } else { -57.5 }, 0.5];
        let raft = raft(&mut s, start, 6);
        let mut c = Bedrock::new(&mut s, raft, [0.5, start[1] + 0.5, 1.5]);
        c.answers = answers;
        let what = format!("{v:?} and {degrees} degrees, answers: {answers}");
        (0..10).for_each(|_| _ = c.step(&mut s, 0.0, false, 1));
        assert_eq!(s.structure_standing(raft), [c.id]);
        assert_ne!(c.aboard, Some(true), "it does not move yet");
        go(&mut s, raft, v, degrees);
        let (early, _) = (0..20).map(|_| c.step(&mut s, 0.0, false, 1)).last().unwrap().unwrap();
        let on = (0..40).map(|_| c.step(&mut s, 0.0, false, 1)).last().unwrap();
        let (at, air) = on.unwrap_or_else(|| panic!("fell off: {what}"));
        // (Without answers they are on it where it was when they last heard.)
        let near = if answers { 0.1 } else { 1.3 };
        assert!(at[0].abs() < near && (at[2] - 1.0).abs() < near.min(0.6) && air == 0, "{at:?} {air}: {what}");
        // (One that turns has turned on when they hear of it: they slip outwards.)
        assert!((at[0] - early[0]).abs() + (at[2] - early[2]).abs() < if degrees != 0.0 { 0.4 } else { 0.1 }, "{early:?} {at:?}: {what}");
        assert_eq!(c.aboard == Some(true), v[0] != 0.0 || degrees != 0.0, "legs: {what}");
        if v[1] == 0.0 && degrees == 0.0 {
            let (a, _) = (0..10).map(|_| c.step(&mut s, -1.0, false, 1)).last().unwrap().unwrap();
            assert_eq!(c.aboard, Some(false), "they walk");
            let (b, _) = (0..10).map(|_| c.step(&mut s, -1.0, false, 1)).last().unwrap().unwrap();
            assert!((a[2] - b[2] - 2.159).abs() < 0.3, "{a:?} {b:?}: {what}");
            (0..10).for_each(|_| _ = c.step(&mut s, 0.0, false, 1));
            assert_eq!(c.aboard, Some(true), "they stand again");
            let high = (0..12).filter_map(|i| c.step(&mut s, 0.0, i == 0, 1)).map(|o| o.0[1]).fold(0.0, f64::max);
            assert!((1.5..2.0).contains(&high), "{high}: {what}");
        }
        assert!(Host::remove_entity(&mut *s, raft));
        s.players.remove(&c.id);
        tick(&mut s);
    }
}

/// Of two speeds that come at once a Bedrock client keeps the last: who holds no key is brought back to
/// their place each time, and stays there when the ship stops.
#[test]
fn bedrock_players_do_not_slide_to_the_back() {
    let mut s = world("solid_bedrock_slide");
    for (n, (v, degrees)) in [([0.3, 0.0, 0.0], 0.0), ([0.15, 0.0, 0.1], 0.0), ([0.2, 0.0, 0.0], 1.0)].into_iter().enumerate() {
        let start = [0.5, -57.5, 0.5];
        let raft = raft(&mut s, start, 6);
        let mut c = Bedrock::new(&mut s, raft, [0.5, -57.0, 1.5]);
        (0..10).for_each(|_| _ = c.step(&mut s, 0.0, false, 1));
        let what = format!("{v:?} and {degrees} degrees");
        let place = |s: &Sim, c: &Bedrock| {
            let m = &s.mobs.list[&raft];
            let d = [0, 1, 2].map(|i| c.pos[i] - m.pos[i]);
            crate::game::turn::turned(crate::game::turn::undone(crate::game::mob::decor::moving::of(m).unwrap().turn), d)
        };
        let was = place(&s, &c);
        go(&mut s, raft, v, degrees);
        let (mut far, mut sum) = (0.0f64, 0.0);
        let mut seed = 7u32 + n as u32;
        for i in 0..600 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            // Now none, now all there is.
            let hears = if (seed >> 16) % 4 == 0 { 0 } else { c.news.len() - 1 };
            let (at, _) = c.step(&mut s, 0.0, false, hears).unwrap_or_else(|| panic!("fell off after {i}: {what}"));
            if i > 20 {
                let off = (at[0] - was[0]).hypot(at[2] - was[2]);
                (far, sum) = (far.max(off), sum + off);
            }
        }
        // (What they miss of a speed they have back within a few ticks. It used to add up.)
        assert!(far < 1.6 && sum / 580.0 < 0.4, "{far} away from where they stood, {} on average: {what}", sum / 580.0);
        go(&mut s, raft, [0.0; 3], 0.0);
        (0..60).for_each(|_| _ = c.step(&mut s, 0.0, false, 1));
        let at = place(&s, &c);
        assert!((at[0] - was[0]).hypot(at[2] - was[2]) < 0.05, "{was:?} {at:?}: {what}");
        assert_eq!(c.aboard, Some(false), "it has stopped");
        let still = c.pos;
        (0..20).for_each(|_| _ = c.step(&mut s, 0.0, false, 1));
        assert_eq!([0, 2].map(|i| (still[i] * 1e3) as i64), [0, 2].map(|i| (c.pos[i] * 1e3) as i64), "at rest");
        assert!(Host::remove_entity(&mut *s, raft));
        s.players.remove(&c.id);
        tick(&mut s);
    }
}

/// The very blocks that a player stands on become a lift and are blocks again at the end: they
/// feel nothing of that.
#[test]
fn blocks_become_a_lift_and_blocks_again() {
    let mut s = world("solid_lift");
    let gold = registry().block("gold_block").unwrap().default;
    // (`off`: how far from the grid it is put down. The last ones hear of two ticks at once,
    // every other tick.)
    let rides = [(40, 5.0, 0.0), (25, 5.0, 0.0), (12, 5.0, 0.0), (30, -1.0, 0.0), (40, 2.0, -0.4), (40, 2.0, 0.3)];
    for ((ticks, up, off), late) in rides.into_iter().flat_map(|r| (0..4).map(move |l| (r, l))) {
        let what = format!("{up} up in {ticks} ticks, {off} off, {late} late");
        let platform: Vec<[i32; 3]> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| [x, -55, z])).collect();
        platform.iter().for_each(|p| _ = s.world.set_block(p[0], p[1], p[2], gold));
        let mut c = Client::new(&mut s, [0.5, -54.0, 0.5]);
        run(&mut s, &mut c, 5);
        c.late = late.min(2);
        run(&mut s, &mut c, 5);
        let pos = |p: &[i32; 3]| pl::BlockPos { dimension: pl::Dimension::Overworld, x: p[0], y: p[1], z: p[2] };
        let id = Host::lift_structure(&mut *s, &platform.iter().map(pos).collect::<Vec<_>>(), pos(&[0, -55, 0])).unwrap();
        s.set_structure_solid(id, true).unwrap();
        assert_eq!(s.structure_standing(id), [c.id], "at once");
        Host::move_structure(&mut *s, id, vec3(0.5, -54.5 + up + off, 0.5), pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, ticks).unwrap();
        let mut behind = 0.0f64;
        for i in 0..ticks + 5 {
            if late == 3 {
                c.late = 1 + (i % 2) as usize;
            }
            run(&mut s, &mut c, 1);
            let floor = s.mobs.list[&id].pos[1] + 0.5;
            behind = behind.max(floor - c.pos[1]);
            assert!(up < 0.0 || c.pos[1] < floor + if late == 3 { 0.5 } else { 0.05 }, "{} over {floor}, {what}", c.pos[1]);
        }
        assert!(late == 3 || behind < 0.3 + up.max(0.0) / ticks as f64 * (c.late + 3) as f64, "{behind} behind, {what}");
        Host::land_structure(&mut *s, id).unwrap();
        run(&mut s, &mut c, 10);
        assert_eq!((c.pos, c.grounded, c.on(&s)), ([0.5, -54.0 + up, 0.5], true, None), "{what}, raised {} times", c.helped);
        assert!(c.shells.is_empty());
        for y in -58..-45 {
            platform.iter().for_each(|p| _ = s.world.set_block(p[0], y, p[2], 0));
        }
        s.players.remove(&c.id);
        tick(&mut s);
    }
}

/// A jump on a floor that sinks is no deeper a fall than one on the earth, but who jumps off it is
/// hurt by all of theirs.
#[test]
fn jumps_on_a_floor_that_sinks_do_no_harm() {
    let mut s = world("solid_jumps");
    for late in 0..3 {
        for sinks in [0.1, 0.2, 0.3] {
            let lift = raft(&mut s, [0.5, 100.5, 0.5], 3);
            let mut c = Client::new(&mut s, [0.5, 101.0, 0.5]);
            super::interact_tests::survival(&mut s, c.id);
            let me = s.players.get_mut(&c.id).unwrap();
            (me.age, me.spawn_protection) = (100, 0);
            run(&mut s, &mut c, 12);
            c.late = late;
            go(&mut s, lift, [0.0, -sinks, 0.0], 0.0);
            c.jumps = true;
            let mut high = 0.0f64;
            for _ in 0..100 {
                run(&mut s, &mut c, 1);
                let on = c.on(&s).unwrap_or_else(|| panic!("{:?} left one that sinks by {sinks}, {late} ticks late, {high}", c.pos));
                high = high.max(on[1] - 0.5);
            }
            assert!(high > 0.9, "{high} high on one that sinks by {sinks}");
            assert_eq!(s.players[&c.id].health, 20.0, "on one that sinks by {sinks}, {late} ticks late");
            // Down from its edge, onto one that waits seven blocks below.
            go(&mut s, lift, [0.0; 3], 0.0);
            c.jumps = false;
            run(&mut s, &mut c, 40);
            let at = s.mobs.list[&lift].pos;
            let other = raft(&mut s, [at[0], at[1] - 7.0, at[2] + 6.0], 3);
            c.walk = [0.0, 1.0];
            run(&mut s, &mut c, 40);
            assert!((14.0..18.0).contains(&s.players[&c.id].health), "{} after seven blocks", s.players[&c.id].health);
            for gone in [lift, other] {
                assert!(Host::remove_entity(&mut *s, gone));
            }
            s.players.remove(&c.id);
            tick(&mut s);
        }
    }
}

/// Who falls onto one stands on it, however it goes and however late the news is.
#[test]
fn players_fall_onto_it() {
    let mut s = world("solid_fall");
    let mut through = Vec::new();
    for late in 0..4 {
        for up in [0.0, 0.1, 0.2, 0.4, -0.2] {
            for high in [3.0, 9.0, 20.0] {
                if (late, up, high) == (3, 0.4, 3.0) {
                    // (They meet before their client has heard of it.)
                    continue;
                }
                let start = [0.5, if up < 0.0 { 0.5 } else { -57.5 }, 0.5];
                let raft = raft(&mut s, start, 3);
                go(&mut s, raft, [0.0, up, 0.0], 0.0);
                let mut c = Client::new(&mut s, [0.5, start[1] + 0.5 + high, 1.5]);
                (c.late, c.grounded) = (late, false);
                super::interact_tests::survival(&mut s, c.id);
                let me = s.players.get_mut(&c.id).unwrap();
                (me.age, me.spawn_protection) = (100, 0);
                s.s.fall_damage = high < 20.0;
                run(&mut s, &mut c, 60);
                let health = s.players[&c.id].health;
                assert!(high != 9.0 || (5.0..20.0).contains(&health), "{high} blocks onto one that goes {up}, {late} late, and has {health}");
                let floor = s.mobs.list[&raft].pos[1] + 0.5;
                if (c.pos[1] - floor).abs() > 0.3 + up.abs() * (late + 1) as f64 {
                    through.push((late, up, high, c.pos[1] - floor));
                }
                assert!(Host::remove_entity(&mut *s, raft));
                s.players.remove(&c.id);
                tick(&mut s);
            }
        }
    }
    assert!(through.is_empty(), "{through:?}");
}
