//! Mason: a world editor, for those who may build much at once (operators, and whoever is given
//! `mason.build`).
//!
//! A box is marked first. You see it in the world, and nobody else does:
//! - `/mason wand`: an axe that marks it: hit one corner, use it on the other. `/mason 1` and
//!   `/mason 2` mark the block at your feet instead, `/mason around <radius> [height]` a box
//!   around you. `/mason none` forgets it.
//! - `/mason size`: how large the box is, and what it is made of.
//!
//! Then it is worked on. Where blocks are asked for there may be several (`stone andesite`), and a
//! number says how often one comes (`3 stone 1 andesite`):
//! - `/mason set <blocks>`; `walls`, `ball`, `tube` and `pyramid` fill as much of the box as is
//!   theirs. With `hollow` before the blocks only the outside is built.
//! - `/mason replace <block> <blocks>`
//! - `/mason stack <times>` puts what is in the box beside it again, the way you look, and
//!   `/mason move <how far>` moves it that way. Look up or down for above and below.
//! - `/mason renew` makes the land in it as it was when the world was new.
//! - `/mason copy`, then `/mason paste [right|left|around] [mirrored] [noair]`: it comes to lie
//!   before you as it did when you copied it.
//! - `/mason load <file>` takes a building from a file as if it had been copied, `/mason save <file>`
//!   puts what was copied into one, `/mason files` lists them. They are in the `buildings` folder of
//!   the plugin's folder: `.schem` (WorldEdit), `.litematic` (Litematica), `.nbt` (Java's structure
//!   blocks), `.mcstructure` (Bedrock's) and, to load, `.schematic` (from before 1.13).
//! - `/mason undo` and `/mason redo`, fifty steps back.
//!
//! `/mason brush` gives a brush that works where you look, up to a hundred blocks away: `ball
//! <radius> <blocks>` builds, `paint <radius> <blocks>` changes what is there already, `smooth
//! <radius>` evens out the ground (ground.rs).
//!
//! Hundreds of thousands of blocks take their time even at once, so a box is worked on in pieces,
//! some of them each tick, and nobody else notices. A piece is read before it is changed
//! (`BlockArea::read`), and undo puts it back (`BlockArea::place`).

mod ground;
mod shape;

use flint_plugin::color::{GRAY, GREEN, RED};
use flint_plugin::prelude::*;
use shape::{Mix, Over, Shape};
use std::collections::{HashMap, VecDeque};

const MAY: &str = "mason.build";
/// Pieces are at most this wide, high and deep.
const PIECE: i32 = 32;
/// So many blocks are looked at in a tick.
const A_TICK: usize = 65_536;
/// The largest box, and how much is kept for undo.
const LARGEST: u64 = 4_000_000;
const STEPS: usize = 50;
const KEPT: usize = 24_000_000;
/// How far away a brush works, and how far from its middle at most.
const REACH: f64 = 100.0;
const WIDEST: i32 = 10;

/// Blocks as they were, with where they were.
type Step = Vec<(BlockPos, BlockArea)>;

/// What to do with a piece of the world.
enum Change {
    /// Have this in it.
    Put(Building, AreaPlacing),
    /// Build as much of a shape as is in it.
    Build(Shape, Mix, Over),
    /// Nothing yet: only remember how it is.
    Look,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    New,
    Undo,
    Redo,
    /// With a brush: it is told above the hotbar.
    Brush,
    /// The land in this box is made new once it was looked at.
    Renew(BlockPos, BlockPos),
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
    /// Land that is being made new, by its number: whose wish it is, and how it was.
    renewing: HashMap<u32, (String, Step)>,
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

/// The part of a box that is in its world, above the lowest block and below the highest.
fn in_world(lo: BlockPos, hi: BlockPos) -> (BlockPos, BlockPos) {
    let world = server::dimensions().into_iter().find(|d| d.dimension == lo.dimension);
    let (lowest, highest) = world.map_or((lo.y, hi.y), |d| (d.lowest, d.highest));
    (BlockPos { y: lo.y.clamp(lowest, highest), ..lo }, BlockPos { y: hi.y.clamp(lowest, highest), ..hi })
}

/// The way a player looks: a level one, unless it is steeply up or down.
fn way(p: &Player) -> Direction {
    match p.location.pitch {
        ..-50.0 => Direction::Up,
        50.0.. => Direction::Down,
        _ => p.facing(),
    }
}

/// So many times one block that way.
fn along(at: BlockPos, way: Direction, times: i32) -> BlockPos {
    let (x, y, z) = way.step();
    at.offset(x * times, y * times, z * times)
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

    fn mark_both(&mut self, p: &Player, lo: BlockPos, hi: BlockPos) {
        self.bench(p).corners[0] = Some(lo);
        self.mark(p, 1, hi);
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
                        if changed > 0 || matches!(work.way, Way::Renew(..)) {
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

    fn finish(&mut self, mut work: Work, mut failed: Option<String>) {
        if let (Way::Renew(lo, hi), None) = (work.way, &failed) {
            match server::renew_land(lo, hi, false) {
                Ok(number) => {
                    self.renewing.insert(number, (work.who, work.before));
                    return;
                }
                Err(why) => failed = Some(why),
            }
        }
        if matches!(work.way, Way::Renew(..)) {
            work.before.clear();
        }
        self.remember(&work.who, work.way, work.before);
        let Some(p) = server::player_by_uuid(&work.who) else { return };
        if let Some(why) = failed {
            p.send_message(&format!("{RED}It stopped there: {why}"));
        }
        let changed = format!("{GREEN}{} changed", blocks(work.changed));
        if work.way == Way::Brush { p.send_action_bar(&changed) } else { p.send_message(&changed) }
    }

    /// Keep how it was, for undo and redo.
    fn remember(&mut self, who: &str, way: Way, before: Step) {
        let bench = self.benches.entry(who.to_string()).or_default();
        let steps = if way == Way::Undo { &mut bench.redo } else { &mut bench.undo };
        if !before.is_empty() {
            steps.push(before);
        }
        // Not without end: the oldest steps are forgotten.
        let weight = |s: &Step| s.iter().map(|(_, a)| a.len()).sum::<usize>();
        while steps.len() > STEPS || steps.len() > 1 && steps.iter().map(weight).sum::<usize>() > KEPT {
            steps.remove(0);
        }
        if !matches!(way, Way::Undo | Way::Redo) {
            bench.redo.clear();
        }
    }

    /// Build in a box.
    fn build(&mut self, p: &Player, way: Way, (lo, hi): (BlockPos, BlockPos), shape: Shape, mix: &Mix, over: &Over) {
        let (lo, hi) = in_world(lo, hi);
        self.start(p, way, pieces(lo, hi).into_iter().map(|(a, b)| (a, b, Change::Build(shape, mix.clone(), over.clone()))));
    }

    /// Do what a brush does, where its player looks.
    fn brush(&mut self, p: &Player, brush: &str) -> Result<(), String> {
        let words: Vec<&str> = brush.split(' ').collect();
        let [what, radius, ref mix @ ..] = words[..] else { return Err("This brush does nothing".into()) };
        let radius = radius.parse::<i32>().ok().filter(|r| (1..=WIDEST).contains(r)).ok_or_else(|| format!("A brush has a radius of 1 to {WIDEST}"))?;
        let Some(at) = p.target_block(REACH).map(|b| b.pos) else {
            p.send_action_bar(&format!("{GRAY}There is nothing in reach"));
            return Ok(());
        };
        if what == "smooth" {
            let (lo, hi) = ground::around(at, radius);
            let (lo, hi) = in_world(lo, hi);
            let new = ground::smooth(&BlockArea::read(lo, hi)?, radius, at.y - lo.y);
            self.start(p, Way::Brush, [(lo, hi, Change::Put(new.into(), AreaPlacing::default()))]);
        } else {
            let (lo, hi) = (at.offset(-radius, -radius, -radius), at.offset(radius, radius, radius));
            let over = if what == "paint" { Over::Blocks } else { Over::Anything };
            self.build(p, Way::Brush, (lo, hi), Shape::new("ball", lo, hi, false)?, &Mix::read(mix)?, &over);
        }
        Ok(())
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
            ["around", radius, ref height @ ..] => {
                let number = |word: &str, most: i32| {
                    word.parse::<i32>().ok().filter(|n| (0..=most).contains(n)).ok_or_else(|| format!("{word}? A number from 0 to {most}"))
                };
                let (radius, feet) = (number(radius, 200)?, p.location.block());
                let (down, up) = match height {
                    [] => (radius, radius),
                    [height, ..] => (0, number(height, 4096)?.max(1) - 1),
                };
                let (lo, hi) = in_world(feet.offset(-radius, -down, -radius), feet.offset(radius, up, radius));
                self.mark_both(p, lo, hi);
            }
            ["replace", old, ref new @ ..] => {
                let (lo, hi) = self.marked(p)?;
                self.build(p, Way::New, (lo, hi), Shape::new("set", lo, hi, false)?, &Mix::read(new)?, &Over::This(old.into()));
            }
            [shape, ref mix @ ..] if Shape::NAMES.contains(&shape) => {
                let (lo, hi) = self.marked(p)?;
                let (hollow, mix) = match mix {
                    ["hollow", mix @ ..] => (true, mix),
                    mix => (false, mix),
                };
                self.build(p, Way::New, (lo, hi), Shape::new(shape, lo, hi, hollow)?, &Mix::read(mix)?, &Over::Anything);
            }
            [how @ ("stack" | "move"), times] => {
                let times = times.parse::<i32>().ok().filter(|n| (1..=1000).contains(n)).ok_or("How often, or how far? A number from 1 to 1000")?;
                let ((lo, hi), way) = (self.marked(p)?, way(p));
                let [w, h, d] = size(lo, hi);
                if how == "stack" && w * h * d * times as u64 > LARGEST {
                    return Err(format!("{} are too many: at most {}", blocks(w * h * d * times as u64), blocks(LARGEST)));
                }
                let mut building = Building::copy(lo, hi)?;
                // Only blocks: whoever lives there is there once.
                building.entities.clear();
                let long = match way {
                    Direction::Down | Direction::Up => h,
                    Direction::North | Direction::South => d,
                    Direction::West | Direction::East => w,
                } as i32;
                let steps: Vec<i32> = if how == "stack" { (1..=times).map(|n| n * long).collect() } else { vec![times] };
                let put = |by: i32| {
                    building
                        .parts(along(lo, way, by), AreaPlacing::default())
                        .into_iter()
                        .map(|(at, part)| (at, far_corner(at, part.area.size_turned(TemplateTurn::None)), Change::Put(part, AreaPlacing::default())))
                };
                let mut work: Vec<_> = steps.into_iter().flat_map(put).collect();
                if how == "move" {
                    // What it leaves behind is as long as it goes, or all of it.
                    let left = long.min(times) - 1;
                    let (from, to) = match way {
                        Direction::Up | Direction::South | Direction::East => (lo, along(hi, way.opposite(), long - 1 - left)),
                        _ => (along(lo, way.opposite(), long - 1 - left), hi),
                    };
                    let (air, all) = (Mix::read(&["air"])?, Shape::new("set", from, to, false)?);
                    work.extend(pieces(from, to).into_iter().map(|(a, b)| (a, b, Change::Build(all, air.clone(), Over::Anything))));
                    self.mark_both(p, along(lo, way, times), along(hi, way, times));
                }
                self.start(p, Way::New, work);
            }
            ["renew"] => {
                let (lo, hi) = self.marked(p)?;
                self.start(p, Way::Renew(lo, hi), pieces(lo, hi).into_iter().map(|(a, b)| (a, b, Change::Look)));
            }
            ["brush", what @ ("ball" | "paint" | "smooth"), radius, ref mix @ ..] => {
                if what != "smooth" {
                    Mix::read(mix)?;
                }
                let does = [&[what, radius], mix].concat().join(" ");
                let brush = ItemStack::new("minecraft:brush", 1).named(&format!("§6Mason's brush: {does}")).lore("§7Use it on what you look at, near or far");
                server::give_item(p.id, &brush.components(&format!("{{\"minecraft:custom_data\":{{mason_brush:\"{does}\"}}}}")))?;
            }
            ["copy"] => {
                let (lo, hi) = self.marked(p)?;
                let (building, feet) = (Building::copy(lo, hi)?, p.location.block());
                server::reply(&format!("{GREEN}{} copied", blocks(building.area.len() as u64)));
                self.bench(p).copied = Some((building, [lo.x - feet.x, lo.y - feet.y, lo.z - feet.z]));
            }
            ["files"] => {
                let names = files();
                server::reply(&if names.is_empty() { "There are none yet".into() } else { format!("{GREEN}{}", names.join(", ")) });
            }
            ["load", ..] => {
                let name = &words[1..].join(" ");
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
            ["save", ..] => {
                let name = &words[1..].join(" ");
                let format = BuildingFormat::of_file(plain(name)?).ok_or("The name ends in .schem, .litematic, .nbt or .mcstructure")?;
                let Some((building, from)) = &self.bench(p).copied else { return Err("Copy something first".into()) };
                let building = Building { offset: (*from).into(), author: p.name.clone(), ..building.clone() };
                let file = building.write(format)?;
                let kept = std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(folder().join(name), &file));
                kept.map_err(|e| format!("It could not be written: {e}"))?;
                server::reply(&format!("{GREEN}{name}: {} bytes", file.len()));
            }
            ["paste", ref how @ ..] => {
                let (mut turn, mut air, mut mirror) = (TemplateTurn::None, true, TemplateMirror::None);
                for word in how {
                    match *word {
                        "right" => turn = TemplateTurn::Right,
                        "left" => turn = TemplateTurn::Left,
                        "around" => turn = TemplateTurn::Around,
                        "noair" => air = false,
                        // What was to the left of the way they look comes to the right.
                        "mirrored" if matches!(p.facing(), Direction::North | Direction::South) => mirror = TemplateMirror::FrontBack,
                        "mirrored" => mirror = TemplateMirror::LeftRight,
                        other => return Err(format!("{other}? right, left, around, mirrored or noair")),
                    }
                }
                let Some((mut building, [x, y, z])) = self.bench(p).copied.clone() else { return Err("Copy something first".into()) };
                let area = &mut building.area;
                if !air {
                    // No name: what is there stays.
                    area.palette.iter_mut().filter(|b| b.as_str() == "minecraft:air").for_each(|b| b.clear());
                }
                let (w, d) = (area.width as i32, area.depth as i32);
                let (x, z) = match mirror {
                    TemplateMirror::None => (x, z),
                    TemplateMirror::FrontBack => (1 - x - w, z),
                    TemplateMirror::LeftRight => (x, 1 - z - d),
                };
                // It turns round whoever pastes it.
                let (x, z) = match turn {
                    TemplateTurn::None => (x, z),
                    TemplateTurn::Right => (1 - z - d, x),
                    TemplateTurn::Around => (1 - x - w, 1 - z - d),
                    TemplateTurn::Left => (z, 1 - x - w),
                };
                let lo = p.location.block().offset(x, y, z);
                let how = AreaPlacing::turned(turn).mirrored(mirror);
                let parts = building.parts(lo, how).into_iter().map(|(at, part)| (at, far_corner(at, part.area.size_turned(turn)), Change::Put(part, how)));
                self.start(p, Way::New, parts);
            }
            [way @ ("undo" | "redo")] => {
                let bench = self.bench(p);
                let step = if way == "undo" { bench.undo.pop() } else { bench.redo.pop() }.ok_or_else(|| format!("There is nothing left to {way}"))?;
                let way = if way == "undo" { Way::Undo } else { Way::Redo };
                let back = step
                    .into_iter()
                    .rev()
                    .map(|(at, area)| (at, far_corner(at, area.size_turned(TemplateTurn::None)), Change::Put(area.into(), AreaPlacing::default())));
                self.start(p, way, back);
            }
            _ => return Err("That is not how it is written".into()),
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

fn files() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder()).into_iter().flatten().filter_map(|f| f.ok()?.file_name().into_string().ok()).collect();
    names.sort();
    names
}

/// The name of a file in that folder, not of one somewhere else.
fn plain(name: &str) -> Result<&str, String> {
    if name.contains(['/', '\\']) || name.starts_with('.') { Err(format!("{name} is no name of a file")) } else { Ok(name) }
}

/// Change one piece: how it was, and how many blocks changed.
fn one(lo: BlockPos, hi: BlockPos, change: Change) -> Result<(BlockArea, u32), String> {
    let before = BlockArea::read(lo, hi)?;
    let changed = match change {
        Change::Put(building, how) => building.place_as(lo, how)?,
        Change::Build(shape, mix, over) => shape::build(&shape, &mix, &over, lo, &before).place(lo)?,
        Change::Look => 0,
    };
    Ok((before, changed))
}

fn in_hand(p: &Player) -> Option<ItemStack> {
    server::inventory(p.id).into_iter().nth(p.held_slot() as usize)?
}

fn is_wand(item: &ItemStack) -> bool {
    item.id == "minecraft:wooden_axe" && item.components.as_ref().is_some_and(|c| c.contains("mason:1b"))
}

/// What a brush does: `ball 3 stone`.
fn brush_of(item: &ItemStack) -> Option<&str> {
    Some(item.components.as_ref()?.split_once("mason_brush:\"")?.1.split_once('"')?.0)
}

impl Plugin for Mason {
    fn enable() -> Result<Self, String> {
        permission::declare(MAY, "Change many blocks at once", 2)?;
        let blocks = || part::rest("blocks");
        let radius = |most| part::whole("radius", 0..=most);
        Command::new("mason")
            .description("Change many blocks at once")
            .permission(MAY)
            .op_level(2)
            .form([part::choice("do", &["wand", "none", "size", "renew", "copy", "files", "undo", "redo"])])
            .form([part::whole("corner", 1..=2)])
            .form([part::word("around"), radius(200)])
            .form([part::word("around"), radius(200), part::whole("height", 1..=4096)])
            .form([part::choice("shape", &Shape::NAMES), blocks()])
            .form([part::word("replace"), part::block("block"), blocks()])
            .form([part::word("stack"), part::whole("times", 1..=1000)])
            .form([part::word("move"), part::whole("far", 1..=1000)])
            .form([part::word("paste")])
            .form([part::word("paste"), part::rest("how")])
            .form([part::choice("file", &["load", "save"]), part::rest("name")])
            .form([part::word("brush"), part::choice("does", &["ball", "paint"]), radius(WIDEST), blocks()])
            .form([part::word("brush"), part::word("smooth"), radius(WIDEST)])
            .register()?;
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
            server::refuse(&why);
        }
        Outcome::Allow
    }

    fn on_complete(&mut self, _sender: CommandSender, _command: String, args: Vec<String>) -> Option<Vec<String>> {
        let list: Vec<String> = match args.first().map(String::as_str)? {
            "paste" => ["right", "left", "around", "mirrored", "noair"].map(String::from).into(),
            "load" => files(),
            _ if args.len() == 2 => ["hollow", "air", "stone", "glass", "oak_planks", "water"].map(String::from).into(),
            _ => ["air", "stone", "glass", "oak_planks", "water"].map(String::from).into(),
        };
        Some(list)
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
        if let Some(brush) = item.as_ref().and_then(brush_of).filter(|_| player.has_permission(MAY)) {
            if let Err(why) = self.brush(&player, brush) {
                player.send_action_bar(&format!("{RED}{why}"));
            }
            return Outcome::Cancel;
        }
        Outcome::Allow
    }

    fn on_land_renewed(&mut self, number: u32, changed: Result<u32, String>) -> Outcome {
        let Some((who, before)) = self.renewing.remove(&number) else { return Outcome::Allow };
        self.remember(&who, Way::New, before);
        if let Some(p) = server::player_by_uuid(&who) {
            p.send_message(&match changed {
                Ok(n) => format!("{GREEN}{} changed", blocks(n as u64)),
                Err(why) => format!("{RED}It stopped there: {why}"),
            });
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
