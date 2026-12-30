//! Boxes of blocks that are read and put down all at once.

use crate::{AreaPlacing, BlockArea, BlockPos, Error, TemplateMirror, TemplateTurn, server};
use std::borrow::Cow;
use std::collections::HashMap;

/// `stone` and `minecraft:stone` are the same.
fn full(block: &str) -> Cow<'_, str> {
    if block.is_empty() || block.contains(':') { block.into() } else { format!("minecraft:{block}").into() }
}

/// As it is, and nobody hears of it.
impl Default for AreaPlacing {
    fn default() -> AreaPlacing {
        AreaPlacing { turn: TemplateTurn::None, mirror: TemplateMirror::None, updates: false }
    }
}

impl AreaPlacing {
    pub fn turned(turn: TemplateTurn) -> AreaPlacing {
        AreaPlacing { turn, ..Default::default() }
    }
    /// Before it is turned.
    pub fn mirrored(mut self, mirror: TemplateMirror) -> AreaPlacing {
        self.mirror = mirror;
        self
    }
    /// The blocks hear of each other, and those around them too: water flows, sand falls. It
    /// takes many times as long.
    pub fn with_updates(mut self) -> AreaPlacing {
        self.updates = true;
        self
    }
}

/// Blocks to read from the world, to change, and to put (back) into it, thousands at a time:
///
/// ```ignore
/// let before = BlockArea::read(corner, other_corner)?;
/// let mut after = before.clone();
/// after.replace("minecraft:dirt", "stone");
/// after.place(corner)?;
/// // and back:
/// before.place(corner)?;
/// ```
///
/// Places are counted from its own corner with the smallest x, y and z.
impl BlockArea {
    /// The most blocks that go at a time: 1,048,576.
    pub const MOST: usize = 1 << 20;

    /// An area in which no block is said yet: put down like this it changes nothing.
    pub fn new(width: u32, height: u32, depth: u32) -> BlockArea {
        let count = width as usize * height as usize * depth as usize;
        BlockArea { width, height, depth, palette: vec![String::new()], blocks: vec![0; count], data: Vec::new() }
    }
    /// All the blocks from one corner to the other, with what is in the chests there.
    pub fn read(from: BlockPos, to: BlockPos) -> Result<BlockArea, Error> {
        server::read_blocks(from, to)
    }

    /// How many blocks it has.
    pub fn len(&self) -> usize {
        self.blocks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
    fn place_of(&self, x: u32, y: u32, z: u32) -> Option<usize> {
        let inside = x < self.width && y < self.height && z < self.depth;
        inside.then(|| x as usize + (z as usize + y as usize * self.depth as usize) * self.width as usize)
    }
    /// The place of block `i` of `blocks`: its x, y and z.
    pub fn position(&self, i: usize) -> [u32; 3] {
        let (w, d) = (self.width.max(1) as usize, self.depth.max(1) as usize);
        [(i % w) as u32, (i / (w * d)) as u32, (i / w % d) as u32]
    }

    /// The number a block has in it, for [`fill_with`](BlockArea::fill_with): looking up a
    /// name takes longer than putting down a number.
    pub fn kind(&mut self, block: &str) -> u16 {
        let name = full(block);
        match self.palette.iter().position(|p| *p == name) {
            Some(i) => i as u16,
            None => {
                self.palette.push(name.into_owned());
                (self.palette.len() - 1) as u16
            }
        }
    }
    /// The block at a place, an empty name where none is said or outside.
    pub fn get(&self, x: u32, y: u32, z: u32) -> &str {
        self.place_of(x, y, z).and_then(|i| self.palette.get(self.blocks[i] as usize)).map_or("", String::as_str)
    }
    /// Put a block at a place: `stone`, `oak_stairs[facing=east]`. `""` leaves what the world has
    /// there. Nothing happens outside the area.
    pub fn set(&mut self, x: u32, y: u32, z: u32, block: &str) {
        if let Some(i) = self.place_of(x, y, z) {
            self.blocks[i] = self.kind(block);
            self.data.retain(|d| d.0 != i as u32);
        }
    }
    /// Say every block anew: `block` gets x, y and z, and the number the block has now, and says the
    /// new one (see [`kind`](BlockArea::kind)).
    pub fn fill_with(&mut self, mut block: impl FnMut(u32, u32, u32, u16) -> u16) {
        let mut changed = vec![false; if self.data.is_empty() { 0 } else { self.blocks.len() }];
        let mut i = 0;
        for y in 0..self.height {
            for z in 0..self.depth {
                for x in 0..self.width {
                    let new = block(x, y, z, self.blocks[i]);
                    if let Some(c) = changed.get_mut(i) {
                        *c = new != self.blocks[i];
                    }
                    self.blocks[i] = new;
                    i += 1;
                }
            }
        }
        self.data.retain(|d| !changed.get(d.0 as usize).copied().unwrap_or(true));
    }
    /// Make one block of all.
    pub fn fill(&mut self, block: &str) {
        let n = self.kind(block);
        self.fill_with(|_, _, _, _| n);
    }
    /// Put another block in the place of some. `old` names them all (`minecraft:oak_stairs`) or
    /// only those that are just so (`minecraft:oak_stairs[facing=east,half=bottom,...]`). Says how
    /// many there were.
    pub fn replace(&mut self, old: &str, new: &str) -> usize {
        let (old, exact) = (full(old), old.contains('['));
        let is = |p: &String| if exact { *p == old } else { p.split('[').next() == Some(&*old) };
        let olds: Vec<bool> = self.palette.iter().map(is).collect();
        if !olds.contains(&true) {
            return 0;
        }
        let n = self.kind(new);
        let mut count = 0;
        self.fill_with(|_, _, _, b| {
            let hit = olds.get(b as usize) == Some(&true);
            count += hit as usize;
            if hit { n } else { b }
        });
        count
    }
    /// How many there are of each block, by its name without its properties, the most first.
    pub fn count(&self) -> Vec<(String, usize)> {
        let mut each = vec![0usize; self.palette.len()];
        self.blocks.iter().for_each(|b| each[*b as usize] += 1);
        let mut sums: HashMap<&str, usize> = HashMap::new();
        for (name, n) in self.palette.iter().zip(each).filter(|(name, n)| *n > 0 && !name.is_empty()) {
            *sums.entry(name.split('[').next().unwrap_or(name)).or_default() += n;
        }
        let mut list: Vec<(String, usize)> = sums.into_iter().map(|(name, n)| (name.to_string(), n)).collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }

    /// What a chest holds, a sign says and the like, as SNBT.
    pub fn data(&self, x: u32, y: u32, z: u32) -> Option<&str> {
        let i = self.place_of(x, y, z)? as u32;
        self.data.iter().find(|d| d.0 == i).map(|d| d.1.as_str())
    }
    /// Say what is in the chest at a place, as SNBT: `{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}`.
    pub fn set_data(&mut self, x: u32, y: u32, z: u32, data: &str) {
        if let Some(i) = self.place_of(x, y, z) {
            self.data.retain(|d| d.0 != i as u32);
            self.data.push((i as u32, data.to_string()));
        }
    }

    /// A piece of it, from a corner of so many blocks along x, y and z. What would be outside is left
    /// out.
    pub fn part(&self, from: [u32; 3], size: [u32; 3]) -> BlockArea {
        let whole = [self.width, self.height, self.depth];
        let [width, height, depth] = std::array::from_fn(|i| size[i].min(whole[i].saturating_sub(from[i])));
        let mut out = BlockArea {
            width,
            height,
            depth,
            palette: Vec::new(),
            blocks: Vec::with_capacity(width as usize * height as usize * depth as usize),
            data: Vec::new(),
        };
        // Only the names it needs, each with its new number.
        let mut number: Vec<Option<u16>> = vec![None; self.palette.len()];
        for y in 0..height {
            for z in 0..depth {
                let row = (from[0] + (from[2] + z + (from[1] + y) * self.depth) * self.width) as usize;
                for b in &self.blocks[row..row + width as usize] {
                    let n = *number[*b as usize].get_or_insert_with(|| {
                        out.palette.push(self.palette[*b as usize].clone());
                        out.palette.len() as u16 - 1
                    });
                    out.blocks.push(n);
                }
            }
        }
        for (i, data) in &self.data {
            let at = self.position(*i as usize);
            if (0..3).all(|k| at[k] >= from[k]) {
                if let Some(i) = out.place_of(at[0] - from[0], at[1] - from[1], at[2] - from[2]) {
                    out.data.push((i as u32, data.clone()));
                }
            }
        }
        out
    }

    /// Put it into the world, its corner with the smallest x, y and z at `at`, and say how many
    /// blocks changed. All stays just as it was put (water does not flow) until something touches
    /// it.
    pub fn place(&self, at: BlockPos) -> Result<u32, Error> {
        self.place_as(at, AreaPlacing::default())
    }
    /// The same, turned, mirrored or with updates.
    pub fn place_as(&self, at: BlockPos, how: AreaPlacing) -> Result<u32, Error> {
        server::set_blocks(at, self, how)
    }
    /// How far it goes along x, y and z once it is turned.
    pub fn size_turned(&self, turn: TemplateTurn) -> [u32; 3] {
        match turn {
            TemplateTurn::Right | TemplateTurn::Left => [self.depth, self.height, self.width],
            _ => [self.width, self.height, self.depth],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_go_where_they_are_said() {
        let mut a = BlockArea::new(3, 2, 4);
        assert_eq!((a.len(), a.get(0, 0, 0), a.get(9, 0, 0)), (24, "", ""));
        a.set(2, 1, 3, "stone");
        a.set(3, 0, 0, "dirt");
        assert_eq!((a.blocks[23], a.get(2, 1, 3), a.position(23)), (1, "minecraft:stone", [2, 1, 3]));
        assert_eq!(a.palette, ["", "minecraft:stone"], "what is outside is nothing");
        a.set_data(1, 0, 0, "{a:1}");
        a.set_data(1, 0, 0, "{a:2}");
        assert_eq!((a.data(1, 0, 0), a.data.len()), (Some("{a:2}"), 1));
        let air = a.kind("air");
        a.fill_with(|x, _, _, now| if x == 1 { now } else { air });
        assert_eq!((a.data(1, 0, 0), a.get(1, 0, 0), a.get(0, 0, 0)), (Some("{a:2}"), "", "minecraft:air"), "what stays keeps its data");
        a.fill("minecraft:stone");
        assert!(a.data.is_empty() && a.count() == [("minecraft:stone".to_string(), 24)]);
        assert_eq!(a.size_turned(TemplateTurn::Left), [4, 2, 3]);
    }

    #[test]
    fn blocks_are_replaced_by_their_names() {
        let mut a = BlockArea::new(4, 1, 1);
        for (x, b) in ["minecraft:oak_stairs[facing=east]", "minecraft:oak_stairs[facing=west]", "minecraft:oak_planks", ""].iter().enumerate() {
            a.set(x as u32, 0, 0, b);
        }
        let mut b = a.clone();
        assert_eq!(a.replace("oak_stairs", "stone"), 2);
        assert_eq!((a.get(0, 0, 0), a.get(1, 0, 0), a.get(2, 0, 0)), ("minecraft:stone", "minecraft:stone", "minecraft:oak_planks"));
        assert_eq!(b.replace("oak_stairs[facing=west]", "stone"), 1);
        assert_eq!((b.get(0, 0, 0), b.get(1, 0, 0)), ("minecraft:oak_stairs[facing=east]", "minecraft:stone"));
        assert_eq!((b.replace("glass", "stone"), b.replace("stone", "dirt"), b.palette.len()), (0, 1, 6));
    }
}
