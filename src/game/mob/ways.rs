//! What mobs that look for a way make of moving structures that are solid (`decor::solid`).
//!
//! Ways are found on a grid, and a structure is mostly not on the world's: it stands between two
//! blocks, is turned a little, and goes on while a mob walks. So there are two pictures of the same
//! place. For who stands on land it is the world with every structure's blocks put in where
//! they are nearest to (`Ways`): good enough to come aboard, or to walk round it. Who
//! stands on a structure has that one as it was built, and the world put in around it (`Aboard`):
//! their way is one over its own blocks (`path::Deck`), and stays right wherever it goes.
//!
//! Only looking for ways goes by these. All else a mob does with blocks (eat grass, sit on a chest,
//! break a door) it does with the world's, as nobody can change a structure's that way.

use super::blocks::PathType;
use super::decor::solid::Ship;
use super::path::{self, PathMob};
use super::view::BlockView;
use crate::game::physics::Aabb;
use crate::world::border::Edges;

/// The world with the blocks of its solid structures in it.
pub struct Ways<'a> {
    world: &'a dyn BlockView,
    ships: &'a [Ship],
}

impl<'a> Ways<'a> {
    pub fn new(world: &'a dyn BlockView, ships: &'a [Ship]) -> Ways<'a> {
        Ways { world, ships }
    }

    /// The same, or only the world while there is nothing else.
    pub fn view(&self) -> &dyn BlockView {
        if self.ships.is_empty() { self.world } else { self }
    }

    /// Whether a structure may have to do with what this place is.
    fn is_near(&self, x: i32, y: i32, z: i32) -> bool {
        let at = [x, y, z].map(|v| v as f64 + 0.5);
        self.ships.iter().any(|s| s.reaches(at, 1.5))
    }

    /// How far the floor of a structure is above the block's floor, for who is put there: at most
    /// half a block, or `Ways` had it a block higher.
    pub fn lift(&self, p: [i32; 3], width: f64) -> f64 {
        let (from, r) = (p.map(|v| v as f64), width / 2.0);
        let area = Aabb { min: [from[0] + 0.5 - r, from[1], from[2] + 0.5 - r], max: [from[0] + 0.5 + r, from[1] + 0.55, from[2] + 0.5 + r] };
        let mut boxes = Vec::new();
        self.ships.iter().for_each(|s| s.boxes(&area, &mut boxes));
        boxes.iter().map(|b| b.max[1] - from[1]).filter(|&h| h <= 0.55).fold(0.0, f64::max)
    }
}

impl BlockView for Ways<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        let at = [x, y, z].map(|v| v as f64 + 0.5);
        self.ships.iter().filter(|s| s.reaches(at, 0.0)).find_map(|s| s.shape.state(s.cell(at))).unwrap_or_else(|| self.world.block(x, y, z))
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        self.world.loaded(x, z)
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.world.light(x, y, z)
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        self.world.height(kind, x, z)
    }
    fn biome(&self, x: i32, y: i32, z: i32) -> u8 {
        self.world.biome(x, y, z)
    }
    fn lids(&self, f: &mut dyn FnMut(Aabb)) {
        self.world.lids(f)
    }
    fn movers(&self, area: &Aabb, f: &mut dyn FnMut([i32; 3], Aabb)) {
        self.world.movers(area, f)
    }
    // (`may_have` stays at "maybe".)
    fn border(&self) -> Edges {
        self.world.border()
    }
    fn structure_piece_at(&self, p: [i32; 3], defs: &[usize]) -> bool {
        self.world.structure_piece_at(p, defs)
    }
    fn inhabited(&self, x: i32, z: i32) -> i64 {
        self.world.inhabited(x, z)
    }
    // What the world remembers of its places holds where no structure is.
    fn walk_type(&self, x: i32, y: i32, z: i32, min_y: i32) -> PathType {
        if self.is_near(x, y, z) { path::walk_type_of(self, x, y, z, min_y) } else { self.world.walk_type(x, y, z, min_y) }
    }
    fn danger_around(&self, x: i32, y: i32, z: i32) -> Option<PathType> {
        if self.is_near(x, y, z) { path::danger_around_of(self, x, y, z) } else { self.world.danger_around(x, y, z) }
    }
}

/// A structure as it was built, and the world put in around it.
pub struct Aboard<'a> {
    ship: &'a Ship,
    ways: &'a Ways<'a>,
}

impl<'a> Aboard<'a> {
    pub fn new(ship: &'a Ship, ways: &'a Ways<'a>) -> Aboard<'a> {
        Aboard { ship, ways }
    }

    /// Where a height of the world is here.
    pub fn level(&self, y: i32) -> i32 {
        y - self.ship.pos[1].floor() as i32
    }

    /// The mob as it stands on the structure.
    pub fn takes(&self, m: &mut PathMob) {
        m.pos = self.ship.inside(m.pos);
        m.width = self.ship.girth(m.width);
        m.home = m.home.map(|h| self.ship.cell(h.map(|v| v as f64 + 0.5)));
        (m.min_y, m.sea_level) = (self.level(m.min_y), self.level(m.sea_level));
    }

    fn out(&self, x: i32, y: i32, z: i32) -> [i32; 3] {
        self.ship.block_at([x, y, z])
    }
}

impl BlockView for Aboard<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.ship.shape.state([x, y, z]).unwrap_or_else(|| {
            let [x, y, z] = self.out(x, y, z);
            self.ways.block(x, y, z)
        })
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        let [x, _, z] = self.out(x, 0, z);
        self.ways.loaded(x, z)
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let [x, y, z] = self.out(x, y, z);
        self.ways.light(x, y, z)
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        let [x, _, z] = self.out(x, 0, z);
        self.level(self.ways.height(kind, x, z))
    }
}
