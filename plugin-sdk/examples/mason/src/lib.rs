//! Mason: a small world editor, for those who may build much at once (operators, and whoever is
//! given `mason.build`).
//!
//! - `/mason wand`: an axe that marks a box: hit one corner, use it on the other. `/mason 1` and
//!   `/mason 2` mark the block at your feet instead. You see the box in the world, and nobody else
//!   does; `/mason none` forgets it.
//! - `/mason size`: how large the box is, and what it is made of.
//! - `/mason set <block>`, `/mason walls <block>`, `/mason replace <block> <new>`
//! - `/mason copy`, then `/mason paste [right|left|around] [noair]`: it comes to lie before you
//!   as it did when you copied it.
//! - `/mason load <file>` takes a building from a file as if it had been copied, `/mason save <file>`
//!   puts what was copied into one, `/mason files` lists them. They are in the `buildings` folder of
//!   the plugin's folder: `.schem` (WorldEdit), `.litematic` (Litematica), `.nbt` (Java's structure
//!   blocks), `.mcstructure` (Bedrock's) and, to load, `.schematic` (from before 1.13).
//! - `/mason undo` and `/mason redo`, twenty steps back.
//!
//! Hundreds of thousands of blocks take their time even at once, so a box is worked on in pieces,
//! some of them each tick, and nobody else notices. A piece is read before it is changed
//! (`BlockArea::read`), and undo puts it back (`BlockArea::place`).

use flint_plugin::color::{GRAY, GREEN, RED};
use flint_plugin::prelude::*;
use std::collections::{HashMap, VecDeque};

const MAY: &str = "mason.build";
/// Pieces are at most this wide, high and deep.
const PIECE: i32 = 32;
/// So many blocks are looked at in a tick.
const A_TICK: usize = 65_536;
/// The largest box, and how much is kept for undo.
const LARGEST: u64 = 4_000_000;
const STEPS: usize = 20;
const KEPT: usize = 24_000_000;

/// Blocks as they were, with where they were.
type Step = Vec<(BlockPos, BlockArea)>;

/// What to do with a piece of the world.
enum Change {
    /// Have this in it.
    Put(Building, AreaPlacing),
    Fill(String),
    /// The four sides of a box, given by its corners.
    Walls(String, BlockPos, BlockPos),
    Replace(String, String),
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    New,
    Undo,
    Redo,
}

struct Work {
    /// Whose it is: their UUID.
    who: String,
    pieces: VecDeque<(BlockPos, BlockPos, Change)>,
    before: Step,
    changed: u64,
    way: Way,
}

/// What a player has at hand.
#[derive(Default)]
struct Bench {
    corners: [Option<BlockPos>; 2],
    /// What was copied, and how far its lowest corner was from the feet.
    copied: Option<(Building, [i32; 3])>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

#[derive(Default)]
struct Mason {
    benches: HashMap<String, Bench>,
    work: VecDeque<Work>,
    /// Whether the timer runs.
    busy: bool,
}

/// The lowest and the highest corner.
fn sorted(a: BlockPos, b: BlockPos) -> (BlockPos, BlockPos) {
    (BlockPos { x: a.x.min(b.x), y: a.y.min(b.y), z: a.z.min(b.z), ..a }, BlockPos { x: a.x.max(b.x), y: a.y.max(b.y), z: a.z.max(b.z), ..a })
}

fn size(lo: BlockPos, hi: BlockPos) -> [u64; 3] {
    [(lo.x, hi.x), (lo.y, hi.y), (lo.z, hi.z)].map(|(a, b)| a.abs_diff(b) as u64 + 1)
}

/// A box cut along the lines between chunks, so that no chunk is sent twice.
fn pieces(lo: BlockPos, hi: BlockPos) -> Vec<(BlockPos, BlockPos)> {
    let cut = |from: i32, to: i32| (from.div_euclid(PIECE)..=to.div_euclid(PIECE)).map(move |i| (from.max(i * PIECE), to.min(i * PIECE + PIECE - 1)));
    let mut out = Vec::new();
    for (z0, z1) in cut(lo.z, hi.z) {
        for (x0, x1) in cut(lo.x, hi.x) {
            for (y0, y1) in cut(lo.y, hi.y) {
                out.push((BlockPos { x: x0, y: y0, z: z0, ..lo }, BlockPos { x: x1, y: y1, z: z1, ..lo }));
            }
        }
    }
    out
}

/// Blocks with commas between the thousands.
fn blocks(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + if n == 1 { " block" } else { " blocks" }
}

impl Mason {
    fn bench(&mut self, p: &Player) -> &mut Bench {
        self.benches.entry(p.uuid.clone()).or_default()
    }

    /// The box a player marked, if it is not too large.
    fn marked(&mut self, p: &Player) -> Result<(BlockPos, BlockPos), String> {
        let [Some(a), Some(b)] = self.bench(p).corners else {
            return Err("Mark two corners first: /mason wand, or /mason 1 and /mason 2".into());
        };
        if a.dimension != b.dimension {
            return Err("The corners are in two dimensions".into());
        }
        let (lo, hi) = sorted(a, b);
        let count: u64 = size(lo, hi).iter().product();
        if count > LARGEST {
            return Err(format!("{} are too many: at most {}", blocks(count), blocks(LARGEST)));
        }
        Ok((lo, hi))
    }

    fn mark(&mut self, p: &Player, which: usize, at: BlockPos) {
        let bench = self.bench(p);
        bench.corners[which] = Some(at);
        let far = match bench.corners {
            [Some(a), Some(b)] if a.dimension == b.dimension => format!(" {GRAY}({})", blocks(size(a, b).iter().product())),
            _ => String::new(),
        };
        p.send_action_bar(&format!("{GREEN}Corner {}: {} {} {}{far}", which + 1, at.x, at.y, at.z));
        self.show(p);
    }

    /// Draw what is marked for whoever marked it: the box in gold, and each corner in a colour of its own.
    fn show(&mut self, p: &Player) {
        let corners = self.bench(p).corners;
        let named = [("first", 0xff5555), ("second", 0x5555ff)].into_iter().zip(corners);
        let mut all: Vec<Drawing> = named.filter_map(|((name, color), at)| Some(Drawing::blocks(name, at?, at?).color(color).through_blocks())).collect();
        if let [Some(a), Some(b)] = corners
            && a.dimension == b.dimension
        {
            all.push(Drawing::blocks("box", a, b).color(0xffaa00).through_blocks());
        } else {
            p.erase(&["box"]);
        }
        if let Err(why) = p.draw(&all) {
            // (A box that is far too large, for one.)
            p.send_message(&format!("{RED}{why}"));
        }
    }

    fn start(&mut self, p: &Player, way: Way, pieces: impl IntoIterator<Item = (BlockPos, BlockPos, Change)>) {
        self.work.push_back(Work { who: p.uuid.clone(), pieces: pieces.into_iter().collect(), before: Vec::new(), changed: 0, way });
        self.go_on();
    }

    /// Work for one tick.
    fn go_on(&mut self) {
        let mut looked_at = 0;
        while looked_at < A_TICK {
            let Some(work) = self.work.front_mut() else { break };
            let mut failed = None;
            if let Some((lo, hi, change)) = work.pieces.pop_front() {
                match one(lo, hi, change) {
                    Ok((before, changed)) => {
                        looked_at += before.len();
                        if changed > 0 {
                            work.before.push((lo, before));
                            work.changed += changed as u64;
                        }
                    }
                    Err(why) => failed = Some(why),
                }
            }
            if failed.is_some() || work.pieces.is_empty() {
                let work = self.work.pop_front().expect("it was there");
                self.finish(work, failed);
            }
        }
        if !self.busy && !self.work.is_empty() {
            self.busy = true;
            server::schedule(1, 1);
        }
    }

    fn finish(&mut self, work: Work, failed: Option<String>) {
        let Some(bench) = self.benches.get_mut(&work.who) else { return };
        let steps = if work.way == Way::Undo { &mut bench.redo } else { &mut bench.undo };
        if !work.before.is_empty() {
            steps.push(work.before);
        }
        // Not without end: the oldest steps are forgotten.
        let weight = |s: &Step| s.iter().map(|(_, a)| a.len()).sum::<usize>();
        while steps.len() > STEPS || steps.len() > 1 && steps.iter().map(weight).sum::<usize>() > KEPT {
            steps.remove(0);
        }
        if work.way == Way::New {
            bench.redo.clear();
        }
        if let Some(p) = server::player_by_uuid(&work.who) {
            if let Some(why) = failed {
                p.send_message(&format!("{RED}It stopped there: {why}"));
            }
            p.send_message(&format!("{GREEN}{} changed", blocks(work.changed)));
        }
    }

    fn run(&mut self, p: &Player, words: &[&str]) -> Result<(), String> {
        match *words {
            ["wand"] => {
                let axe = ItemStack::new("minecraft:wooden_axe", 1).named("§6Mason's axe").lore("§7Hit one corner, use it on the other");
                server::give_item(p.id, &axe.components("{\"minecraft:custom_data\":{mason:1b}}"))?;
            }
            [n @ ("1" | "2")] => self.mark(p, (n == "2") as usize, p.location.block()),
            ["none"] => {
                self.bench(p).corners = [None; 2];
                p.erase_all();
            }
            ["size"] => {
                let (lo, hi) = self.marked(p)?;
                let [w, h, d] = size(lo, hi);
                let mut sums: HashMap<String, usize> = HashMap::new();
                for (a, b) in pieces(lo, hi) {
                    BlockArea::read(a, b)?.count().into_iter().for_each(|(name, n)| *sums.entry(name).or_default() += n);
                }
                let mut most: Vec<_> = sums.into_iter().collect();
                most.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let most: Vec<String> = most.iter().take(4).map(|(name, n)| format!("{} {n}", name.trim_start_matches("minecraft:"))).collect();
                server::reply(&format!("{GREEN}{w} x {h} x {d}: {GRAY}{}", most.join(", ")));
            }
            ["set", block] => {
                let (lo, hi) = self.marked(p)?;
                self.start(p, Way::New, pieces(lo, hi).into_iter().map(|(a, b)| (a, b, Change::Fill(block.into()))));
            }
            ["walls", block] => {
                let (lo, hi) = self.marked(p)?;
                self.start(p, Way::New, pieces(lo, hi).into_iter().map(|(a, b)| (a, b, Change::Walls(block.into(), lo, hi))));
            }
            ["replace", old, new] => {
                let (lo, hi) = self.marked(p)?;
                self.start(p, Way::New, pieces(lo, hi).into_iter().map(|(a, b)| (a, b, Change::Replace(old.into(), new.into()))));
            }
            ["copy"] => {
                let (lo, hi) = self.marked(p)?;
                let (building, feet) = (Building::copy(lo, hi)?, p.location.block());
                server::reply(&format!("{GREEN}{} copied", blocks(building.area.len() as u64)));
                self.bench(p).copied = Some((building, [lo.x - feet.x, lo.y - feet.y, lo.z - feet.z]));
            }
            ["files"] => {
                let mut names: Vec<String> = std::fs::read_dir(folder()).into_iter().flatten().filter_map(|f| f.ok()?.file_name().into_string().ok()).collect();
                names.sort();
                server::reply(&if names.is_empty() { "There are none yet".into() } else { format!("{GREEN}{}", names.join(", ")) });
            }
            ["load", name] => {
                let file = std::fs::read(folder().join(plain(name)?)).map_err(|_| format!("There is no file {name}: /mason files"))?;
                let building = Building::read(&file)?;
                let [w, h, d] = building.area.size_turned(TemplateTurn::None);
                let count = building.area.len() as u64;
                if count > LARGEST {
                    return Err(format!("{} are too many: at most {}", blocks(count), blocks(LARGEST)));
                }
                server::reply(&format!("{GREEN}{w} x {h} x {d} with {} living in it: /mason paste", building.entities.len()));
                if !building.unknown.is_empty() {
                    let unknown: Vec<String> = building.unknown.iter().take(5).map(|(name, n)| format!("{name} {n}")).collect();
                    server::reply(&format!("{RED}Unknown blocks left out: {GRAY}{}", unknown.join(", ")));
                }
                // A file that does not say where it was copied from comes to lie before one's feet.
                let from = building.offset.into();
                self.bench(p).copied = Some((building, if from == [0, 0, 0] { [1, 0, 1] } else { from }));
            }
            ["save", name] => {
                let format = BuildingFormat::of_file(plain(name)?).ok_or("The name ends in .schem, .litematic, .nbt or .mcstructure")?;
                let Some((building, from)) = &self.bench(p).copied else { return Err("Copy something first".into()) };
                let building = Building { offset: (*from).into(), author: p.name.clone(), ..building.clone() };
                let file = building.write(format)?;
                let kept = std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(folder().join(name), &file));
                kept.map_err(|e| format!("It could not be written: {e}"))?;
                server::reply(&format!("{GREEN}{name}: {} bytes", file.len()));
            }
            ["paste", ref how @ ..] => {
                let (mut turn, mut air) = (TemplateTurn::None, true);
                for word in how {
                    match *word {
                        "right" => turn = TemplateTurn::Right,
                        "left" => turn = TemplateTurn::Left,
                        "around" => turn = TemplateTurn::Around,
                        "noair" => air = false,
                        other => return Err(format!("{other}? right, left, around or noair")),
                    }
                }
                let Some((mut building, [x, y, z])) = self.bench(p).copied.clone() else { return Err("Copy something first".into()) };
                let area = &mut building.area;
                if !air {
                    // No name: what is there stays.
                    area.palette.iter_mut().filter(|b| b.as_str() == "minecraft:air").for_each(|b| b.clear());
                }
                let (w, d) = (area.width as i32, area.depth as i32);
                // It turns round whoever pastes it.
                let (x, z) = match turn {
                    TemplateTurn::None => (x, z),
                    TemplateTurn::Right => (1 - z - d, x),
                    TemplateTurn::Around => (1 - x - w, 1 - z - d),
                    TemplateTurn::Left => (z, 1 - x - w),
                };
                let lo = p.location.block().offset(x, y, z);
                let how = AreaPlacing::turned(turn);
                let parts = building.parts(lo, how).into_iter().map(|(at, part)| (at, far_corner(at, part.area.size_turned(turn)), Change::Put(part, how)));
                self.start(p, Way::New, parts);
            }
            [way @ ("undo" | "redo")] => {
                let bench = self.bench(p);
                let (way, steps) = if way == "undo" { (Way::Undo, &mut bench.undo) } else { (Way::Redo, &mut bench.redo) };
                let step = steps.pop().ok_or("There is nothing left to do again")?;
                let back = step
                    .into_iter()
                    .rev()
                    .map(|(at, area)| (at, far_corner(at, area.size_turned(TemplateTurn::None)), Change::Put(area.into(), AreaPlacing::default())));
                self.start(p, way, back);
            }
            _ => return Err("/mason wand, 1, 2, none, size, set, walls, replace, copy, paste, load, save, files, undo or redo".into()),
        }
        Ok(())
    }
}

fn far_corner(at: BlockPos, [w, h, d]: [u32; 3]) -> BlockPos {
    at.offset(w as i32 - 1, h as i32 - 1, d as i32 - 1)
}

/// Where the files with buildings are.
fn folder() -> std::path::PathBuf {
    flint_plugin::data_dir().join("buildings")
}

/// The name of a file in that folder, not of one somewhere else.
fn plain(name: &str) -> Result<&str, String> {
    if name.contains(['/', '\\']) || name.starts_with('.') { Err(format!("{name} is no name of a file")) } else { Ok(name) }
}

/// Change one piece: how it was, and how many blocks changed.
fn one(lo: BlockPos, hi: BlockPos, change: Change) -> Result<(BlockArea, u32), String> {
    let before = BlockArea::read(lo, hi)?;
    let (area, how) = match change {
        Change::Put(building, how) => return Ok((before, building.place_as(lo, how)?)),
        Change::Fill(block) => {
            let mut area = BlockArea::new(before.width, before.height, before.depth);
            area.fill(&block);
            (area, AreaPlacing::default())
        }
        Change::Walls(block, from, to) => {
            let mut area = BlockArea::new(before.width, before.height, before.depth);
            let wall = area.kind(&block);
            area.fill_with(|x, _, z, nothing| {
                let (x, z) = (lo.x + x as i32, lo.z + z as i32);
                if x == from.x || x == to.x || z == from.z || z == to.z { wall } else { nothing }
            });
            (area, AreaPlacing::default())
        }
        Change::Replace(old, new) => {
            let mut area = before.clone();
            if area.replace(&old, &new) == 0 {
                return Ok((before, 0));
            }
            (area, AreaPlacing::default())
        }
    };
    let changed = area.place_as(lo, how)?;
    Ok((before, changed))
}

fn in_hand(p: &Player) -> Option<ItemStack> {
    server::inventory(p.id).into_iter().nth(p.held_slot() as usize)?
}

fn is_wand(item: &ItemStack) -> bool {
    item.id == "minecraft:wooden_axe" && item.components.as_ref().is_some_and(|c| c.contains("mason:1b"))
}

impl Plugin for Mason {
    fn enable() -> Result<Self, String> {
        permission::declare(MAY, "Change many blocks at once", 2)?;
        Command::new("mason").description("Change many blocks at once").usage("/mason <wand|set|copy|...>").permission(MAY).op_level(2).register()?;
        Ok(Mason::default())
    }

    /// What they had marked is still marked: they see it again.
    fn on_join(&mut self, player: Player) -> Outcome {
        if self.benches.contains_key(&player.uuid) {
            self.show(&player);
        }
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(p) = sender else {
            server::reply("Only players can build");
            return Outcome::Allow;
        };
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Err(why) = self.run(&p, &words) {
            server::reply(&format!("{RED}{why}"));
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        let list: &[&str] = match args.first().map(String::as_str) {
            Some(_) if args.len() == 1 => &["wand", "1", "2", "none", "size", "set", "walls", "replace", "copy", "paste", "undo", "redo"],
            Some("paste") => &["right", "left", "around", "noair"],
            Some("set" | "walls" | "replace") => &["air", "stone", "glass", "oak_planks", "water"],
            _ => return None,
        };
        Some(list.iter().map(|s| s.to_string()).collect())
    }

    fn on_block_hit(&mut self, player: Player, pos: BlockPos, _block: String, _face: Direction) -> Outcome {
        if in_hand(&player).as_ref().is_some_and(is_wand) && player.has_permission(MAY) {
            self.mark(&player, 0, pos);
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_interact(&mut self, player: Player, _hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        if let Some(pos) = block.filter(|_| item.as_ref().is_some_and(is_wand) && player.has_permission(MAY)) {
            self.mark(&player, 1, pos);
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        self.go_on();
        if self.work.is_empty() {
            self.busy = false;
            server::cancel_task(task);
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        // What is being worked on is finished, and what was done stays for when they come back; the
        // copy goes.
        if let Some(bench) = self.benches.get_mut(&player.uuid) {
            bench.copied = None;
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Mason);
