//! Realms: worlds whose land this plugin makes itself, chunk by chunk, as far as anybody walks.
//!
//! - `/realm maze [seed]`: a maze of hedges without an end. Here and there a barrel has something
//!   in it.
//! - `/realm islands [seed]`: islands in the sky. The plugin only says where there is stone; the
//!   game puts the ground of each biome on it, and grows its trees and flowers.
//! - `/realm home`: back to where you came from.
//!
//! The game asks for a chunk when somebody comes near it (`make_chunk`), on several cores at once,
//! and saves it like any other. So a chunk has to come from the seed and its place alone: a piece of
//! the maze is made anew for each of the four chunks it is in, with dice that always fall the same
//! way there.

use flint_plugin::color::{GRAY, GREEN, RED};
use flint_plugin::prelude::*;
use std::collections::HashMap;

struct Realms {
    /// Where players were before they went to one of the realms, by their UUID.
    from: HashMap<String, Location>,
}

/// The floor of the maze, and how high its hedges are.
const FLOOR: i32 = 64;
const HEDGE: i32 = 4;
/// A cell of the maze is three blocks wide, and one more for the hedge north and west of it.
const CELL: i32 = 4;
/// The maze goes on for ever, so it is made of pieces this many cells wide.
const PIECE: i32 = 8;

/// A piece of the maze: which of its cells are open to the north, and which to the west.
struct Piece {
    north: [[bool; PIECE as usize]; PIECE as usize],
    west: [[bool; PIECE as usize]; PIECE as usize],
}

impl Piece {
    /// Each piece is a maze of its own with a way from every cell to every other, and has one
    /// opening to the piece north of it and one to the west: so there is a way to all of them.
    fn new(seed: i64, x: i32, z: i32) -> Piece {
        let mut p = Piece { north: Default::default(), west: Default::default() };
        let mut dice = Dice::at(seed, x, z, 1);
        let mut been = [[false; PIECE as usize]; PIECE as usize];
        let mut way = vec![(0usize, 0usize)];
        been[0][0] = true;
        // Go on to a neighbour nobody has been to, as long as there is one, else a step back.
        while let Some(&(cx, cz)) = way.last() {
            let near = [(cx.wrapping_sub(1), cz), (cx + 1, cz), (cx, cz.wrapping_sub(1)), (cx, cz + 1)];
            let free: Vec<_> = near.into_iter().filter(|&(x, z)| been.get(z).and_then(|row| row.get(x)) == Some(&false)).collect();
            if free.is_empty() {
                way.pop();
                continue;
            }
            let (nx, nz) = *dice.pick(&free);
            if nz == cz {
                p.west[cz][cx.max(nx)] = true;
            } else {
                p.north[cz.max(nz)][cx] = true;
            }
            been[nz][nx] = true;
            way.push((nx, nz));
        }
        p.north[0][dice.below(PIECE as u32) as usize] = true;
        p.west[dice.below(PIECE as u32) as usize][0] = true;
        p
    }
}

fn maze(chunk: &mut LandChunk) {
    let seed = chunk.seed();
    let [bedrock, dirt, grass, path] = ["bedrock", "dirt", "grass_block", "dirt_path"].map(|b| chunk.kind(b));
    let leaves = ["oak_leaves[persistent=true]", "azalea_leaves[persistent=true]", "flowering_azalea_leaves[persistent=true]"].map(|b| chunk.kind(b));
    let lantern = chunk.kind("lantern");
    let barrel = chunk.kind("barrel[facing=up]{LootTable:\"minecraft:chests/simple_dungeon\"}");
    // (A chunk is four cells wide: it lies in one piece, whole.)
    let wide = CELL * PIECE / 16;
    let piece = Piece::new(seed, chunk.x().div_euclid(wide), chunk.z().div_euclid(wide));
    for (x, z) in chunk.columns() {
        chunk.set(x, FLOOR - 4, z, bedrock);
        chunk.fill(x, z, FLOOR - 3..FLOOR, dirt);
        let (cell, at) = ((x.div_euclid(CELL), z.div_euclid(CELL)), (x.rem_euclid(CELL), z.rem_euclid(CELL)));
        let (px, pz) = (cell.0.rem_euclid(PIECE) as usize, cell.1.rem_euclid(PIECE) as usize);
        let hedge = match at {
            (0, 0) => true,
            (_, 0) => !piece.north[pz][px],
            (0, _) => !piece.west[pz][px],
            _ => false,
        };
        let mut dice = Dice::at(seed, x, z, 2);
        chunk.set(x, FLOOR, z, if hedge || dice.chance(0.4) { grass } else { path });
        if hedge {
            for y in FLOOR + 1..=FLOOR + HEDGE {
                let leaf = *dice.pick(&[leaves[0], leaves[0], leaves[0], leaves[1], leaves[1], leaves[2]]);
                chunk.set(x, y, z, leaf);
            }
        }
        if at == (0, 0) && Dice::at(seed, cell.0, cell.1, 3).chance(0.2) {
            chunk.set(x, FLOOR + HEDGE + 1, z, lantern);
        }
        // (Not where people arrive.)
        if at == (2, 2) && cell != (0, 0) && Dice::at(seed, cell.0, cell.1, 4).chance(0.05) {
            chunk.set(x, FLOOR + 1, z, barrel);
        }
    }
}

const BIOMES: [&str; 5] = ["plains", "forest", "cherry_grove", "meadow", "birch_forest"];

/// The shapes of the islands. Making them takes a moment, and one chunk after another needs them.
struct Islands {
    seed: i64,
    where_: Noise,
    high: Noise,
    below: Noise,
    biome: Noise,
}

impl Islands {
    fn new(seed: i64) -> Islands {
        Islands { seed, where_: Noise::new(seed, 3), high: Noise::new(seed + 1, 3), below: Noise::new(seed + 2, 4), biome: Noise::new(seed + 3, 1) }
    }

    /// The lowest and the highest stone of a column.
    fn column(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let (fx, fz) = (x as f64, z as f64);
        // There is one where people arrive, whatever the seed says.
        let home = 0.6 - (fx * fx + fz * fz).sqrt() / 60.0;
        let much = self.where_.at(fx / 110.0, fz / 110.0).max(home) - 0.12;
        if much <= 0.0 {
            return None;
        }
        let top = 100.0 + self.high.at(fx / 140.0, fz / 140.0) * 30.0;
        // Thin at the edge and deep in the middle, with stone hanging down.
        let deep = 2.0 + much.sqrt() * 40.0 * (0.6 + 0.5 * self.below.at(fx / 24.0, fz / 24.0));
        Some(((top - deep) as i32, top as i32))
    }

    fn biome(&self, x: i32, z: i32) -> usize {
        let n = (self.biome.at(x as f64 / 300.0, z as f64 / 300.0) + 0.6) / 1.2 * BIOMES.len() as f64;
        (n.max(0.0) as usize).min(BIOMES.len() - 1)
    }
}

fn islands(chunk: &mut LandChunk) {
    thread_local!(static LAST: std::cell::RefCell<Option<Islands>> = const { std::cell::RefCell::new(None) });
    LAST.with_borrow_mut(|last| {
        let land = match last {
            Some(l) if l.seed == chunk.seed() => l,
            _ => last.insert(Islands::new(chunk.seed())),
        };
        let stone = chunk.kind("stone");
        for (x, z) in chunk.columns() {
            if let Some((low, high)) = land.column(x, z) {
                chunk.fill(x, z, low..=high, stone);
            }
            if x % 4 == 0 && z % 4 == 0 {
                chunk.biome(x, z, land.biome(x, z));
            }
        }
    });
    chunk.dress();
}

/// The world and where one arrives in it.
fn realm(name: &str, seed: Option<i64>) -> Result<Location, String> {
    let called = seed.map_or(name.to_string(), |s| format!("{name}-{s}").replace("--", "-m"));
    let world = match name {
        "maze" => NewWorld::own(&called, name).biomes(&["flower_forest"]),
        _ => NewWorld::own(&called, name).biomes(&BIOMES).features(),
    };
    let seed = seed.unwrap_or(2026);
    let world = world.seed(seed).open()?;
    // (The same as `make_chunk` finds, so there is no need to wait for the chunk and look.)
    let (x, z, floor) = if name == "maze" { (2, 2, FLOOR) } else { (0, 0, Islands::new(seed).column(0, 0).map_or(100, |c| c.1)) };
    Ok(world.at(x as f64 + 0.5, floor as f64 + 1.0, z as f64 + 0.5))
}

impl Plugin for Realms {
    fn enable() -> Result<Self, String> {
        Command::new("realm").description("Go to a world of this plugin's").usage("/realm <maze|islands|home> [seed]").register()?;
        Ok(Realms { from: HashMap::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("Only players can go there");
            return Outcome::Allow;
        };
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let to = match words[..] {
            ["home"] => match self.from.remove(&p.uuid) {
                Some(place) => Ok(place),
                None => Err("You have been nowhere yet".into()),
            },
            [name @ ("maze" | "islands")] => realm(name, None),
            [name @ ("maze" | "islands"), seed] => match seed.parse() {
                Ok(seed) => realm(name, Some(seed)),
                Err(_) => Err(format!("a seed is a whole number, not {seed}")),
            },
            _ => return Outcome::Cancel,
        };
        match to {
            Ok(to) if words == ["home"] => p.teleport(to),
            Ok(to) => {
                if !p.location.dimension.id().starts_with("realms:") {
                    self.from.insert(p.uuid.clone(), p.location);
                }
                p.teleport(to);
                server::reply(&format!("{GREEN}Off you go. {GRAY}/realm home brings you back"));
            }
            Err(why) => server::reply(&format!("{RED}{why}")),
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        (args.len() == 1).then(|| ["maze", "islands", "home"].map(String::from).to_vec())
    }

    fn make_chunk(chunk: &mut LandChunk) -> Result<(), String> {
        match chunk.land() {
            "maze" => maze(chunk),
            "islands" => islands(chunk),
            other => return Err(format!("there is no land {other}")),
        }
        Ok(())
    }
}

flint_plugin::export!(Realms);
