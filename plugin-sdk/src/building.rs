//! Whole buildings: the files of other programs, and pieces of the world with what lives in them.

use crate::{AreaPlacing, BlockArea, BlockPos, Building, BuildingEntity, BuildingFormat, TemplateMirror, TemplateTurn, server};

/// How wide, high and deep a part of something large is at most: chunks and their sections are
/// 16 wide, so no part cuts one in two.
const PART: i32 = 32;

impl BuildingFormat {
    /// By how the name of a file ends: `house.schem`, `.litematic`, `.nbt` or `.mcstructure`.
    pub fn of_file(name: &str) -> Option<BuildingFormat> {
        let ending = name.rsplit_once('.')?.1.to_ascii_lowercase();
        [BuildingFormat::Structure, BuildingFormat::Schematic, BuildingFormat::Litematic, BuildingFormat::Bedrock].into_iter().find(|f| f.ending() == ending)
    }
    /// How the names of such files end.
    pub fn ending(self) -> &'static str {
        match self {
            BuildingFormat::Structure => "nbt",
            BuildingFormat::Schematic => "schem",
            BuildingFormat::Litematic => "litematic",
            BuildingFormat::Bedrock => "mcstructure",
        }
    }
}

/// A building of these blocks.
impl From<BlockArea> for Building {
    fn from(area: BlockArea) -> Building {
        Building { area, entities: Vec::new(), offset: (0, 0, 0), name: String::new(), author: String::new(), unknown: Vec::new() }
    }
}

/// Buildings out of the files of other programs, and into them:
///
/// ```ignore
/// let file = std::fs::read(flint_plugin::data_dir().join("house.schem")).map_err(|e| e.to_string())?;
/// let house = Building::read(&file)?;
/// house.place(corner)?;
/// let bedrocks = house.write(BuildingFormat::Bedrock)?;
/// std::fs::write(flint_plugin::data_dir().join("house.mcstructure"), bedrocks).map_err(|e| e.to_string())?;
/// ```
impl Building {
    /// Read one: `.schem`, `.litematic`, `.schematic`, `.nbt` or `.mcstructure`; Flint sees by itself
    /// which it is.
    pub fn read(file: &[u8]) -> Result<Building, String> {
        server::read_building(file)
    }
    /// The bytes of a file with it.
    pub fn write(&self, format: BuildingFormat) -> Result<Vec<u8>, String> {
        server::write_building(self, format)
    }
    /// A piece of the world, from one corner to the other, with the mobs, item frames and armor
    /// stands in it.
    pub fn copy(from: BlockPos, to: BlockPos) -> Result<Building, String> {
        server::copy_building(from, to, true)
    }
    /// One of the server's templates (see [`template`](crate::template)).
    pub fn of_template(id: &str) -> Result<Building, String> {
        server::template_building(id)
    }
    /// Keep it as the template `<plugin>:<name>`.
    pub fn save(&self, name: &str) -> Result<(), String> {
        server::save_building(name, self)
    }

    /// Put it into the world, its corner with the smallest x, y and z at `at`, and say how many
    /// blocks changed. One of more than [`BlockArea::MOST`] blocks goes in [`parts`](Building::parts).
    pub fn place(&self, at: BlockPos) -> Result<u32, String> {
        self.place_as(at, AreaPlacing::default())
    }
    /// The same, turned, mirrored or with updates.
    pub fn place_as(&self, at: BlockPos, how: AreaPlacing) -> Result<u32, String> {
        server::place_building(at, self, how)
    }

    /// A large one cut into parts to put down over several ticks, so that the game goes on
    /// smoothly: each with the place where its own lowest corner goes when the whole is put down
    /// at `at` like this. Place them all in this order with the same `how`: the last ones hold what
    /// lives in it, which needs its walls.
    pub fn parts(&self, at: BlockPos, how: AreaPlacing) -> Vec<(BlockPos, Building)> {
        let mut out: Vec<(BlockPos, Building)> = Vec::new();
        let mut living: Vec<(BlockPos, Building)> = Vec::new();
        for (to, from, size) in cuts(&self.area, at, how) {
            out.push((to, self.area.part(from, size).into()));
            if from[1] > 0 || self.entities.is_empty() {
                continue;
            }
            // What lives above this piece of its floor. (What hangs over the edge is of the edge.)
            let lies = |v: f64, from: u32, size: u32, whole: u32| (from..from + size).contains(&(v.max(0.0) as u32).min(whole.saturating_sub(1)));
            let here = |e: &&BuildingEntity| lies(e.x, from[0], size[0], self.area.width) && lies(e.z, from[2], size[2], self.area.depth);
            let moved = |e: &BuildingEntity| BuildingEntity { x: e.x - from[0] as f64, z: e.z - from[2] as f64, ..e.clone() };
            let entities: Vec<BuildingEntity> = self.entities.iter().filter(here).map(moved).collect();
            if !entities.is_empty() {
                let nothing = BlockArea::new(size[0], 1, size[2]);
                living.push((BlockPos { y: at.y, ..to }, Building { entities, ..nothing.into() }));
            }
        }
        out.extend(living);
        out
    }
}

/// Where each part of an area goes that is put down at `at`, its lowest corner in the area and its
/// size there.
fn cuts(area: &BlockArea, at: BlockPos, how: AreaPlacing) -> Vec<(BlockPos, [u32; 3], [u32; 3])> {
    let [w, h, d] = area.size_turned(how.turn).map(|v| v as i32);
    let pieces = |from: i32, long: i32| {
        let last = (from + long - 1).div_euclid(PART);
        (from.div_euclid(PART)..=last).map(move |i| {
            let start = (i * PART).max(from);
            (start - from, (i * PART + PART).min(from + long) - start)
        })
    };
    let mut out = Vec::new();
    if area.is_empty() {
        return out;
    }
    let (width, depth) = (area.width as i32, area.depth as i32);
    for (y, tall) in pieces(at.y, h) {
        for (z, long) in pieces(at.z, d) {
            for (x, wide) in pieces(at.x, w) {
                // Back to how it lies in the area: turned first, then mirrored.
                let (fx, fz, fw, fd) = match how.turn {
                    TemplateTurn::None => (x, z, wide, long),
                    TemplateTurn::Right => (z, depth - x - wide, long, wide),
                    TemplateTurn::Around => (width - x - wide, depth - z - long, wide, long),
                    TemplateTurn::Left => (width - z - long, x, long, wide),
                };
                let (fx, fz) = match how.mirror {
                    TemplateMirror::None => (fx, fz),
                    TemplateMirror::LeftRight => (fx, depth - fz - fd),
                    TemplateMirror::FrontBack => (width - fx - fw, fz),
                };
                out.push((at.offset(x, y, z), [fx as u32, y as u32, fz as u32], [fw as u32, tall as u32, fd as u32]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dimension;
    use std::collections::HashMap;

    /// Where a block of an area goes, by the way of the game.
    fn goes(area: &BlockArea, [x, y, z]: [u32; 3], how: AreaPlacing) -> [i32; 3] {
        let (w, d) = (area.width as i32, area.depth as i32);
        let (x, z) = (x as i32, z as i32);
        let (x, z) = match how.mirror {
            TemplateMirror::None => (x, z),
            TemplateMirror::LeftRight => (x, d - 1 - z),
            TemplateMirror::FrontBack => (w - 1 - x, z),
        };
        let (x, z) = match how.turn {
            TemplateTurn::None => (x, z),
            TemplateTurn::Right => (d - 1 - z, x),
            TemplateTurn::Around => (w - 1 - x, d - 1 - z),
            TemplateTurn::Left => (z, w - 1 - x),
        };
        [x, y as i32, z]
    }

    #[test]
    fn parts_lie_where_the_whole_would() {
        let mut area = BlockArea::new(70, 3, 41);
        for i in 0..area.len() {
            let [x, y, z] = area.position(i);
            area.set(x, y, z, &format!("b{}", i % 977));
        }
        area.set_data(69, 2, 40, "{a:1}");
        let mut b: Building = area.into();
        b.entities.push(BuildingEntity { x: 33.5, y: 2.0, z: 40.9, data: "{id:\"cow\"}".into() });
        let at = BlockPos { dimension: Dimension::Overworld, x: -5, y: 31, z: 100 };
        for turn in [TemplateTurn::None, TemplateTurn::Right, TemplateTurn::Around, TemplateTurn::Left] {
            for mirror in [TemplateMirror::None, TemplateMirror::LeftRight, TemplateMirror::FrontBack] {
                let how = AreaPlacing::turned(turn).mirrored(mirror);
                let put = |list: &[(BlockPos, Building)]| {
                    let mut world: HashMap<[i32; 3], (String, Option<String>)> = HashMap::new();
                    for (at, part) in list {
                        for i in 0..part.area.len() {
                            let p = part.area.position(i);
                            let block = part.area.get(p[0], p[1], p[2]);
                            let to = goes(&part.area, p, how);
                            if !block.is_empty() {
                                let there = (block.to_string(), part.area.data(p[0], p[1], p[2]).map(String::from));
                                assert!(world.insert([at.x + to[0], at.y + to[1], at.z + to[2]], there).is_none());
                            }
                        }
                    }
                    world
                };
                let parts = b.parts(at, how);
                assert!(put(&parts) == put(&[(at, b.clone())]), "{turn:?} {mirror:?}");
                assert!(parts.iter().all(|(at, p)| {
                    let [w, h, d] = p.area.size_turned(turn).map(|v| v as i32);
                    [(at.x, w), (at.y, h), (at.z, d)].into_iter().all(|(from, long)| from.div_euclid(PART) == (from + long - 1).div_euclid(PART))
                }));
                // The cow stands in the last one, over the block it stood over.
                let (last, cow) = (parts.last().unwrap(), &parts.last().unwrap().1.entities[0]);
                let cell = goes(&last.1.area, [cow.x as u32, 0, cow.z as u32], how);
                let whole = goes(&b.area, [33, 2, 40], how);
                assert_eq!((last.0.x + cell[0], last.0.y + cow.y as i32, last.0.z + cell[2]), (at.x + whole[0], at.y + 2, at.z + whole[2]));
                assert_eq!(parts.iter().map(|p| p.1.entities.len()).sum::<usize>(), 1);
            }
        }
    }

    #[test]
    fn formats_go_by_the_names_of_files() {
        assert_eq!(BuildingFormat::of_file("big/House.SCHEM"), Some(BuildingFormat::Schematic));
        assert_eq!(BuildingFormat::of_file("a.mcstructure"), Some(BuildingFormat::Bedrock));
        assert_eq!((BuildingFormat::of_file("house"), BuildingFormat::of_file("a.png")), (None, None));
    }
}
