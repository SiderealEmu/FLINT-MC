//! What is sixteen times its size goes through the blocks around it section by section
//! (`mob::view::Worth`), and meets what it would if it looked at each.

use super::decor_tests::nbt;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::blocks::{PATH_TYPES, PathType};
use crate::game::mob::path::{Eval, Finder, PathMob};
use crate::game::mob::view::{BlockView, Region};
use crate::game::mob::way::{self, Met, Move, Walker};
use crate::game::mob::{Mob, blocks, motion};

/// The same land, of which nobody says where nothing is.
struct Silent<'a, 'w>(&'a Region<'w>);

impl BlockView for Silent<'_, '_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.0.block(x, y, z)
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        self.0.loaded(x, z)
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.0.light(x, y, z)
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        self.0.height(kind, x, z)
    }
}

#[derive(Default)]
struct Meets(Vec<([i32; 3], u16, bool, bool, bool, i32)>);

impl Walker for Meets {
    fn alive(&self) -> bool {
        true
    }
    fn fallen(&self) -> f64 {
        0.0
    }
    fn minds(&self, state: u16) -> bool {
        blocks::minds_mobs(state)
    }
    fn meet(&mut self, m: &Met) {
        if self.minds(m.state) {
            self.0.push((m.pos, m.state, m.block, m.fluid.is_some(), m.precise, m.step));
        }
    }
}

/// Heaps of all sorts of blocks on flat land, with much air between them.
fn heaps(t: &mut Sim, r: &mut fastrand::Rng, high: i32) {
    let kinds = [st("water", &[]), st("lava", &[]), st("cobweb", &[]), st("fire", &[]), st("stone", &[]), st("powder_snow", &[])];
    for (cx, cz) in (-4..=5).flat_map(|x| (-4..=5).map(move |z| (x, z))) {
        t.world.get_block(cx * 16, 0, cz * 16);
    }
    for _ in 0..40 {
        let (at, what) = ([r.i32(-40..56), r.i32(-60..high), r.i32(-40..56)], kinds[r.usize(..kinds.len())]);
        for _ in 0..12 {
            t.set_block(at[0] + r.i32(0..4), at[1] + r.i32(0..3), at[2] + r.i32(0..4), what, false);
        }
    }
}

#[test]
fn giants_find_the_ways_they_would_block_by_block() {
    let mut t = sim("giants-ways");
    let mut r = fastrand::Rng::with_seed(9);
    heaps(&mut t, &mut r, -50);
    let world = t.world.clone();
    let region = Region::new(&world);
    let (mut reached, mut long) = (0, 0);
    for n in 0..40 {
        let m = PathMob {
            pos: [r.f64() * 60.0 - 24.0, -60.0, r.f64() * 60.0 - 24.0],
            width: [3.6, 5.4, 9.6][n % 3],
            height: [31.0, 27.0, 7.2][n % 3],
            step: 1.0,
            on_ground: true,
            in_water: false,
            in_floatable: false,
            malus: std::array::from_fn::<_, PATH_TYPES, _>(|i| PathType::from_u8(i as u8).malus()),
            can_float: r.bool(),
            can_open_doors: false,
            can_pass_doors: true,
            can_walk_over_fences: false,
            stands_on_lava: false,
            max_fall: 3,
            min_y: -64,
            sea_level: 63,
            home: None,
            flat: false,
            askew: false,
        };
        let eval = || [Eval::Walk, Eval::Fly, Eval::Amphibious { shallow: n % 4 == 0 }][n / 3 % 3];
        let near = |r: &mut fastrand::Rng, c: f64| c as i32 + r.i32(-20..20);
        let to = [near(&mut r, m.pos[0]), if n / 3 % 3 == 1 { r.i32(-60..-40) } else { -60 }, near(&mut r, m.pos[2])];
        let find = |v: &dyn BlockView| {
            let p = Finder::new(v, &m, eval()).find(&[to], 48.0, 1, 40)?;
            Some((p.reached, p.nodes.iter().map(|n| (n.x, n.y, n.z, n.ty as u8)).collect::<Vec<_>>()))
        };
        let (some, all) = (find(&region), find(&Silent(&region)));
        assert_eq!(some, all, "{n}: from {:?} to {to:?}", m.pos);
        if let Some((r, nodes)) = some {
            reached += r as u32;
            long += (nodes.len() > 8) as u32;
        }
    }
    assert!(reached > 3 && long > 10, "{reached} came there, {long} went far");
}

#[test]
fn giants_meet_what_they_would_block_by_block() {
    let mut t = sim("giants");
    let mut r = fastrand::Rng::with_seed(7);
    heaps(&mut t, &mut r, 20);
    let ids = [("ghast", 16.0), ("giant", 9.0), ("ravager", 16.0), ("cow", 16.0)].map(|(kind, scale)| {
        let data = format!("{{NoAI:1b,attributes:[{{id:\"minecraft:scale\",base:{scale}d}}]}}");
        t.summon_nbt(kind, [8.5, -60.0, 8.5], &nbt(&data)).unwrap()
    });
    let world = t.world.clone();
    let region = Region::new(&world);
    let (mut wet, mut met) = (0, 0);
    for n in 0..60 {
        let mut one: Mob = *t.mobs.list[&ids[n % ids.len()]].clone();
        assert!(one.width() > 14.0, "{} is {} wide", one.t.name, one.width());
        one.pos = [r.f64() * 16.0, -60.0 + (r.f64() * 60.0 - 20.0).max(0.0), r.f64() * 16.0];
        one.vel = std::array::from_fn(|_| if r.bool() { r.f64() * 0.8 - 0.4 } else { 0.0 });
        one.on_ground = r.bool();
        let mut other = one.clone();
        motion::fluid_contact(&mut one, &region, false, true, &mut |_| ());
        motion::fluid_contact(&mut other, &Silent(&region), false, true, &mut |_| ());
        let of = |m: &Mob| [&m.water, &m.lava].map(|c| (c.height.to_bits(), c.eyes, c.near, c.pos));
        assert_eq!((of(&one), one.vel), (of(&other), other.vel), "{} at {:?}", one.t.name, one.pos);
        wet += (one.water.height > 0.0 || one.lava.height > 0.0) as u32;

        let to = std::array::from_fn(|a| one.pos[a] + one.vel[a]);
        let moves = [Move { from: one.pos, to, asked: r.bool().then_some(one.vel) }];
        let (mut some, mut all) = (Meets::default(), Meets::default());
        way::walk(&region, &moves, [one.width(), one.height()], &mut some);
        way::walk(&Silent(&region), &moves, [one.width(), one.height()], &mut all);
        assert_eq!(some.0, all.0, "{} goes from {:?} to {to:?}", one.t.name, one.pos);
        met += some.0.len();
    }
    assert!(wet > 15 && met > 200, "{wet} were wet, {met} blocks met");
}
