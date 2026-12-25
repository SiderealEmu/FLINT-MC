//! What is built, and of what: shapes that fill a box, and blocks that come in turns.

use flint_plugin::block_property;
use flint_plugin::prelude::*;

/// Blocks, and how often each of them comes.
#[derive(Clone)]
pub struct Mix(Vec<(u64, String)>);

impl Mix {
    /// `stone`, `stone andesite` (as much of each) or `3 stone 1 andesite`.
    pub fn read(words: &[&str]) -> Result<Mix, String> {
        let (mut mix, mut often) = (Vec::new(), None);
        for word in words {
            match word.parse::<u64>() {
                Ok(n) => often = Some(n.clamp(1, 1000)),
                Err(_) => mix.push((often.take().unwrap_or(1), word.to_string())),
            }
        }
        match often {
            Some(n) => Err(format!("{n} of what? A number stands before its block: 3 stone 1 andesite")),
            None if mix.is_empty() => Err("Of which blocks?".into()),
            None => Ok(Mix(mix)),
        }
    }

    /// Its blocks as they are numbered in an area.
    pub fn kinds(&self, area: &mut BlockArea) -> Kinds {
        let mut end = 0;
        let share = |(often, block): &(u64, String)| {
            end += often;
            (end, area.kind(block))
        };
        Kinds(self.0.iter().map(share).collect())
    }
}

/// The numbers of a [`Mix`]'s blocks, each with where its share of the dice ends.
pub struct Kinds(Vec<(u64, u16)>);

impl Kinds {
    /// The block at a place in the world: any of them, but the same one each time.
    pub fn at(&self, x: i32, y: i32, z: i32) -> u16 {
        let Some(&(all, last)) = self.0.last() else { return 0 };
        if self.0.len() == 1 {
            return last;
        }
        // (SplitMix64, which makes something else of each neighbour.)
        let mut n = (x as u32 as u64 | (z as u32 as u64) << 32) ^ (y as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        n = (n ^ n >> 31) % all;
        self.0.iter().find(|(end, _)| n < *end).map_or(last, |(_, kind)| *kind)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Box,
    Walls,
    Ball,
    Tube,
    Pyramid,
}

/// A form that fills a box, given by its lowest and its highest corner.
#[derive(Clone, Copy)]
pub struct Shape {
    form: Form,
    lo: BlockPos,
    hi: BlockPos,
    hollow: bool,
}

impl Shape {
    /// What `/mason` calls them.
    pub const NAMES: [&str; 5] = ["set", "walls", "ball", "tube", "pyramid"];

    pub fn new(name: &str, lo: BlockPos, hi: BlockPos, hollow: bool) -> Result<Shape, String> {
        let form = match name {
            "set" => Form::Box,
            "walls" => Form::Walls,
            "ball" => Form::Ball,
            "tube" => Form::Tube,
            "pyramid" => Form::Pyramid,
            _ => return Err(format!("{name} is no shape")),
        };
        Ok(Shape { form, lo, hi, hollow: hollow || form == Form::Walls })
    }

    /// Whether a block belongs to it.
    pub fn has(&self, x: i32, y: i32, z: i32) -> bool {
        let sides = match self.form {
            // These have no floor and no ceiling.
            Form::Walls | Form::Tube => &SIDES[..4],
            _ => &SIDES[..],
        };
        self.fills(x, y, z) && (!self.hollow || sides.iter().any(|(dx, dy, dz)| !self.fills(x + dx, y + dy, z + dz)))
    }

    /// The same, as if it were not hollow.
    fn fills(&self, x: i32, y: i32, z: i32) -> bool {
        let (lo, hi) = (self.lo, self.hi);
        if x < lo.x || x > hi.x || y < lo.y || y > hi.y || z < lo.z || z > hi.z {
            return false;
        }
        // How far it is from the middle to the side: 0 to almost 1.
        let out = |v: i32, lo: i32, hi: i32| ((2 * v - lo - hi) as f64 / (hi - lo + 1) as f64).abs();
        let (across, up, along) = (out(x, lo.x, hi.x), out(y, lo.y, hi.y), out(z, lo.z, hi.z));
        match self.form {
            Form::Box | Form::Walls => true,
            Form::Ball => across * across + up * up + along * along <= 1.0,
            Form::Tube => across * across + along * along <= 1.0,
            Form::Pyramid => across.max(along) < (hi.y - y + 1) as f64 / (hi.y - lo.y + 1) as f64,
        }
    }
}

const SIDES: [(i32, i32, i32); 6] = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0), (0, -1, 0)];

/// Which blocks give way to those that are built.
#[derive(Clone)]
pub enum Over {
    Anything,
    /// All but air.
    Blocks,
    /// This one, however it stands: `oak_stairs`, or only `oak_stairs[facing=east]`.
    This(String),
}

impl Over {
    pub fn gives_way(&self, block: &str) -> bool {
        match self {
            Over::Anything => true,
            Over::Blocks => !block.ends_with("air"),
            Over::This(this) => {
                let (this, wanted) = this.split_once('[').unwrap_or((this, ""));
                let name = block.split('[').next().unwrap_or(block);
                let mut wanted = wanted.trim_end_matches(']').split(',').filter_map(|p| p.split_once('='));
                (name == this || name.strip_prefix("minecraft:") == Some(this)) && wanted.all(|(k, v)| block_property(block, k.trim()) == Some(v.trim()))
            }
        }
    }
}

/// So much of a shape as lies in a box, whose blocks are `now` so.
pub fn build(shape: &Shape, mix: &Mix, over: &Over, lo: BlockPos, now: &BlockArea) -> BlockArea {
    let mut new = BlockArea::new(now.width, now.height, now.depth);
    let kinds = mix.kinds(&mut new);
    let gives_way: Vec<bool> = now.palette.iter().map(|b| over.gives_way(b)).collect();
    let mut old = now.blocks.iter();
    new.fill_with(|x, y, z, nothing| {
        let (x, y, z) = (lo.x + x as i32, lo.y + y as i32, lo.z + z as i32);
        let free = old.next().is_some_and(|b| gives_way[*b as usize]);
        if free && shape.has(x, y, z) { kinds.at(x, y, z) } else { nothing }
    });
    new
}
