//! Realms: worlds whose land this plugin makes itself, chunk by chunk, as far as anybody walks.
//!
//! - `/realm maze [seed]`: a maze of hedges without an end. Here and there a barrel has something
//!   in it.
//! - `/realm islands [seed]`: islands in the sky. The plugin only says where there is stone; the
//!   game puts the ground of each biome on it, and grows its trees and flowers.
//! - `/realm wilds [seed]`: hills with terraces and lakes between them. The game digs its caves
//!   through them, and builds villages and whatever else there is in those biomes.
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
    /// Who goes to which world as soon as there is land, by their id.
    going: Vec<(i32, Dimension)>,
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

/// Where one arrives: x and z. (In the maze that is between hedges.)
const HOME: i32 = 2;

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

/// The shapes of the wilds.
struct Wilds {
    seed: i64,
    hills: Noise,
    rough: Noise,
    trees: Noise,
}

impl Wilds {
    /// The biomes there are, by what `biome` finds.
    const BIOMES: [&str; 4] = ["plains", "forest", "river", "savanna"];
    /// Up to where the lakes are full.
    const SEA: i32 = 63;

    fn new(seed: i64) -> Wilds {
        Wilds { seed, hills: Noise::new(seed, 3), rough: Noise::new(seed + 1, 3), trees: Noise::new(seed + 2, 2) }
    }

    /// The highest stone of a column.
    fn top(&self, x: i32, z: i32) -> i32 {
        let (fx, fz) = (x as f64, z as f64);
        let high = 70.0 + self.hills.at(fx / 260.0, fz / 260.0) * 50.0;
        // Terraces: steps eight blocks high, flat on top.
        let step = (high / 8.0).floor();
        let up = ((high / 8.0 - step) * 3.0 - 2.0).max(0.0);
        ((step + up) * 8.0 + self.rough.at(fx / 30.0, fz / 30.0) * 2.0) as i32
    }

    fn biome(&self, x: i32, z: i32, top: i32) -> usize {
        match self.trees.at(x as f64 / 200.0, z as f64 / 200.0) {
            _ if top < Wilds::SEA => 2,
            n if n > 0.15 => 1,
            n if n < -0.2 => 3,
            _ => 0,
        }
    }
}

fn wilds(chunk: &mut LandChunk) {
    thread_local!(static LAST: std::cell::RefCell<Option<Wilds>> = const { std::cell::RefCell::new(None) });
    LAST.with_borrow_mut(|last| {
        let land = match last {
            Some(l) if l.seed == chunk.seed() => l,
            _ => last.insert(Wilds::new(chunk.seed())),
        };
        let [stone, water] = ["stone", "water"].map(|b| chunk.kind(b));
        for (x, z) in chunk.columns() {
            let top = land.top(x, z);
            chunk.fill(x, z, ..=top, stone);
            if top < Wilds::SEA {
                chunk.fill(x, z, top + 1..Wilds::SEA, water);
            }
            if x % 4 == 0 && z % 4 == 0 {
                chunk.biome(x, z, land.biome(x, z, top));
            }
        }
    });
    chunk.dress();
}

/// The world, with the land asked for where one arrives in it (`on_chunks_ready` goes on then).
fn realm(name: &str, seed: Option<i64>) -> Result<Dimension, String> {
    let called = seed.map_or(name.to_string(), |s| format!("{name}-{s}").replace("--", "-m"));
    let world = match name {
        "maze" => NewWorld::own(&called, name).biomes(&["flower_forest"]),
        "wilds" => NewWorld::own(&called, name).biomes(&Wilds::BIOMES).features().caves().structures(),
        _ => NewWorld::own(&called, name).biomes(&BIOMES).features(),
    };
    let world = world.seed(seed.unwrap_or(2026)).open()?;
    server::hold_chunks(&world.chunks((HOME, HOME), (HOME, HOME)))?;
    Ok(world)
}

impl Plugin for Realms {
    fn enable() -> Result<Self, String> {
        Command::new("realm").description("Go to a world of this plugin's").usage("/realm <maze|islands|wilds|home> [seed]").register()?;
        Ok(Realms { from: HashMap::new(), going: Vec::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("Only players can go there");
            return Outcome::Allow;
        };
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let to = match words[..] {
            ["home"] => {
                match self.from.remove(&p.uuid) {
                    Some(place) => p.teleport(place),
                    None => server::reply(&format!("{RED}You have been nowhere yet")),
                }
                return Outcome::Allow;
            }
            [name @ ("maze" | "islands" | "wilds")] => realm(name, None),
            [name @ ("maze" | "islands" | "wilds"), seed] => match seed.parse() {
                Ok(seed) => realm(name, Some(seed)),
                Err(_) => Err(format!("a seed is a whole number, not {seed}")),
            },
            _ => return Outcome::Cancel,
        };
        match to {
            Ok(world) => {
                self.going.push((p.id, world));
                server::reply(&format!("{GREEN}Off you go. {GRAY}/realm home brings you back"));
            }
            Err(why) => server::reply(&format!("{RED}{why}")),
        }
        Outcome::Allow
    }

    fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) -> Outcome {
        let Some(world) = chunks.first().map(|c| c.dimension) else { return Outcome::Allow };
        // On top of whatever is there: the ground, a lake, or the roof of a house.
        let floor = server::highest_block(world, HOME, HOME).unwrap_or(FLOOR);
        for (id, _) in self.going.extract_if(.., |g| g.1 == world) {
            let Some(p) = server::get_player(id) else { continue };
            if !p.location.dimension.id().starts_with("realms:") {
                self.from.insert(p.uuid.clone(), p.location);
            }
            p.teleport(world.at(HOME as f64 + 0.5, floor as f64 + 1.0, HOME as f64 + 0.5));
        }
        server::release_chunks(&chunks);
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        (args.len() == 1).then(|| ["maze", "islands", "wilds", "home"].map(String::from).to_vec())
    }

    fn make_chunk(chunk: &mut LandChunk) -> Result<(), String> {
        match chunk.land() {
            "maze" => maze(chunk),
            "islands" => islands(chunk),
            "wilds" => wilds(chunk),
            other => return Err(format!("there is no land {other}")),
        }
        Ok(())
    }
}

flint_plugin::export!(Realms);
