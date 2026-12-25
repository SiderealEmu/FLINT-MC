//! Hills and holes made smoother.

use flint_plugin::prelude::*;
use std::collections::BTreeMap;

/// How many blocks around a column count for its height.
const AROUND: i32 = 2;

/// The box that is looked at to smooth a circle of ground.
pub fn around(middle: BlockPos, radius: i32) -> (BlockPos, BlockPos) {
    let (side, up) = (radius + AROUND, radius + 6);
    (middle.offset(-side, -up, -side), middle.offset(side, up, side))
}

/// Give each column within `radius` of the middle the height that those around it have on
/// average. The area is the box of [`around`], and its middle `start` blocks above its floor. What is
/// returned holds only what changes.
pub fn smooth(area: &BlockArea, radius: i32, start: i32) -> BlockArea {
    let land = Land { area, ground: area.palette.iter().map(|b| is_ground(b)).collect() };
    let (side, middle) = (area.width as i32, area.width as i32 / 2);
    let columns = (0..side).flat_map(|x| (0..side).map(move |z| (x, z)));
    let tops: BTreeMap<(i32, i32), i32> = columns.filter_map(|(x, z)| Some(((x, z), land.top(x, z, start)?))).collect();
    let mut new = BlockArea::new(area.width, area.height, area.depth);
    for (&(x, z), &top) in &tops {
        if (x - middle).pow(2) + (z - middle).pow(2) > radius * radius + radius {
            continue;
        }
        // Those nearer count more.
        let (mut sum, mut all) = (0, 0);
        for (&(nx, nz), near) in tops.range((x - AROUND, 0)..=(x + AROUND, side)).filter(|((_, nz), _)| (nz - z).abs() <= AROUND) {
            let counts = (AROUND + 1 - (nx - x).abs()) * (AROUND + 1 - (nz - z).abs());
            sum += near * counts;
            all += counts;
        }
        let to = (2 * sum + all).div_euclid(2 * all);
        if to != top {
            land.shift(&mut new, x, z, top, to);
        }
    }
    new
}

struct Land<'a> {
    area: &'a BlockArea,
    /// Which kinds of blocks in it are ground.
    ground: Vec<bool>,
}

impl<'a> Land<'a> {
    fn kind(&self, x: i32, y: i32, z: i32) -> usize {
        let i = x + (z + y * self.area.depth as i32) * self.area.width as i32;
        self.area.blocks[i as usize] as usize
    }
    fn block(&self, x: i32, y: i32, z: i32) -> &'a str {
        &self.area.palette[self.kind(x, y, z)]
    }

    /// The top of the ground nearest to the height of the middle; none where the box ends before it.
    fn top(&self, x: i32, z: i32, start: i32) -> Option<i32> {
        let high = self.area.height as i32;
        let ground = |y: i32| self.ground[self.kind(x, y, z)];
        if ground(start) { (start..high - 1).find(|y| !ground(y + 1)) } else { (1..start).rev().find(|y| ground(*y)) }
    }

    /// Move the top of a column to another height, with what grows on it.
    fn shift(&self, new: &mut BlockArea, x: i32, z: i32, from: i32, to: i32) {
        let high = self.area.height as i32;
        let mut set = |y: i32, block: &str| new.set(x as u32, y as u32, z as u32, block);
        let grows = |y: &i32| !self.ground[self.kind(x, *y, z)] && !is_empty(self.block(x, *y, z));
        let grown = (from + 1..high).take_while(grows).count() as i32;
        // What is above it comes down with it: water, or air.
        let above = if from + grown + 1 < high { self.block(x, from + grown + 1, z) } else { "minecraft:air" };
        for y in to + grown + 1..=from + grown {
            set(y, if above.starts_with("minecraft:water") { "minecraft:water" } else { "minecraft:air" });
        }
        // Earth under the grass, however high it is raised.
        let under = if self.ground[self.kind(x, from - 1, z)] { from - 1 } else { from };
        for y in from..to {
            set(y, self.block(x, under, z));
        }
        for i in 0..=grown {
            set(to + i, self.block(x, from + i, z));
        }
    }
}

fn is_empty(block: &str) -> bool {
    matches!(block, "minecraft:air" | "minecraft:cave_air") || block.starts_with("minecraft:water")
}

/// Whether it is part of the land, and no tree on it.
fn is_ground(block: &str) -> bool {
    let name = block.split('[').next().unwrap_or(block);
    let tree = ["_log", "_wood", "_stem", "_leaves", "mushroom_block"].iter().any(|end| name.ends_with(end));
    !tree && server::get_block_info(block).is_some_and(|i| i.solid && i.full_cube)
}
