//! Survey: a plugin that counts what the ground is made of, block by block, without slowing the
//! game down.
//!
//! - `/survey [chunks]` counts every block of the land around you, up to 32 chunks in each
//!   direction (8 if you say nothing), as far as it has been made. A bar at the top shows how far
//!   it is, then the chat tells which ores there are and what there is most of.
//! - `/survey stop` ends it early.
//!
//! The land is cut into squares, and each is a job of its own (`server::start_job`). Jobs run on
//! other cores of the machine, several at once. Every one of them is a fresh copy of this plugin
//! that only does `run_job`: what it has to know comes in as bytes, and what it found goes out as
//! bytes.

use flint_plugin::color::{AQUA, GOLD, GRAY, RED, WHITE};
use flint_plugin::prelude::*;
use std::collections::BTreeMap;
use std::time::Instant;

/// How many chunks wide a job's square is.
const SQUARE: i32 = 8;
const MOST: i32 = 32;

/// A survey somebody asked for.
struct Count {
    player: i32,
    /// The jobs that are not done yet.
    jobs: Vec<u32>,
    chunks: u32,
    done: u32,
    began: Instant,
    blocks: BTreeMap<String, u64>,
}

struct Survey {
    counts: Vec<Count>,
}

/// What a job has to know: the dimension, and the chunks from one corner up to another.
struct Square {
    dimension: Dimension,
    from: (i32, i32),
    to: (i32, i32),
}

impl Square {
    fn to_bytes(&self) -> Vec<u8> {
        let dimension = match self.dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::TheEnd => 2,
            Dimension::Other(n) => 3 + n as i32,
        };
        [dimension, self.from.0, self.from.1, self.to.0, self.to.1].iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    fn from_bytes(bytes: &[u8]) -> Option<Square> {
        let n: Vec<i32> = bytes.chunks_exact(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let [dimension, x0, z0, x1, z1] = n[..] else { return None };
        let dimension = match dimension {
            0 => Dimension::Overworld,
            1 => Dimension::Nether,
            2 => Dimension::TheEnd,
            n => Dimension::Other((n - 3) as u32),
        };
        Some(Square { dimension, from: (x0, z0), to: (x1, z1) })
    }
}

/// 1234567 as `1,234,567`.
fn number(n: u64) -> String {
    let digits = n.to_string();
    let parts: Vec<&str> = digits.as_bytes().rchunks(3).rev().map(|p| std::str::from_utf8(p).unwrap_or("")).collect();
    parts.join(",")
}

impl Survey {
    fn begin(&mut self, player: &Player, chunks: i32) -> Result<(), String> {
        if self.counts.iter().any(|c| c.player == player.id) {
            return Err("You have a survey under way: /survey stop ends it".into());
        }
        let at = player.location;
        let (x, z) = ((at.x.floor() as i32) >> 4, (at.z.floor() as i32) >> 4);
        let (from, to) = ((x - chunks, z - chunks), (x + chunks, z + chunks));
        let mut jobs = Vec::new();
        for z in (from.1..to.1).step_by(SQUARE as usize) {
            for x in (from.0..to.0).step_by(SQUARE as usize) {
                let square = Square { dimension: at.dimension, from: (x, z), to: ((x + SQUARE).min(to.0), (z + SQUARE).min(to.1)) };
                jobs.push(server::start_job("count", &square.to_bytes())?);
            }
        }
        let count = Count { player: player.id, jobs, chunks: (4 * chunks * chunks) as u32, done: 0, began: Instant::now(), blocks: BTreeMap::new() };
        count.show();
        self.counts.push(count);
        Ok(())
    }

    /// End a survey, done or not.
    fn end(&mut self, i: usize) -> Count {
        let count = self.counts.remove(i);
        for job in &count.jobs {
            server::cancel_job(*job);
        }
        server::remove_boss_bar(count.player, "survey");
        count
    }

    /// Whose job this is.
    fn whose(&mut self, job: u32) -> Option<usize> {
        self.counts.iter().position(|c| c.jobs.contains(&job))
    }
}

impl Count {
    fn show(&self) {
        let bar = BossBar {
            title: format!("Survey: {} of {} chunks", self.done, self.chunks),
            progress: self.done as f32 / self.chunks as f32,
            color: BarColor::Green,
            style: BarStyle::Solid,
        };
        server::set_boss_bar(self.player, "survey", &bar);
    }

    fn tell(&self) {
        let Some(player) = server::get_player(self.player) else { return };
        let language = player.language();
        let name = |id: &str| server::name_of(Named::Block, id, &language);
        let all: u64 = self.blocks.values().sum();
        player.send_message(&format!("{GOLD}{} blocks in {} chunks, counted in {:.1} s", number(all), self.chunks, self.began.elapsed().as_secs_f32()));
        let is_ore = |id: &str| id.ends_with("_ore") || id == "minecraft:ancient_debris";
        let (mut ores, mut rest): (Vec<_>, Vec<_>) = self.blocks.iter().partition(|(id, _)| is_ore(id));
        for (title, list, most) in [("Ores", &mut ores, 12), ("Most of it", &mut rest, 5)] {
            list.sort_by(|a, b| b.1.cmp(a.1));
            if !list.is_empty() {
                let list: Vec<String> = list.iter().take(most).map(|(id, n)| format!("{WHITE}{} {AQUA}{}", name(id), number(**n))).collect();
                player.send_message(&format!("{GRAY}{title}: {}", list.join(&format!("{GRAY}, "))));
            }
        }
    }
}

impl Plugin for Survey {
    fn enable() -> Result<Self, String> {
        Command::new("survey").description("Count what the ground around you is made of").usage("/survey [chunks | stop]").register()?;
        Ok(Survey { counts: Vec::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(player) = sender else {
            server::reply("Only players stand anywhere");
            return Outcome::Allow;
        };
        if args.first().is_some_and(|a| a == "stop") {
            match self.counts.iter().position(|c| c.player == player.id) {
                Some(i) => {
                    let count = self.end(i);
                    server::reply(&format!("{GRAY}Stopped after {} of {} chunks", count.done, count.chunks));
                }
                None => server::reply(&format!("{RED}You have no survey under way")),
            }
            return Outcome::Allow;
        }
        let chunks = match args.first().map(|a| a.parse::<i32>()) {
            None => 8,
            Some(Ok(n)) if (1..=MOST).contains(&n) => n,
            Some(_) => return Outcome::Cancel,
        };
        if let Err(e) = self.begin(&player, chunks) {
            server::reply(&format!("{RED}{e}"));
        }
        Outcome::Allow
    }

    /// This runs on another core, in a copy of the plugin of its own: there is no `self`, and no
    /// player to talk to, but the world can be read.
    fn run_job(_name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
        let Square { dimension, from, to } = Square::from_bytes(&input).ok_or("not a square")?;
        let mut blocks: BTreeMap<String, u64> = BTreeMap::new();
        for z in from.1..to.1 {
            for x in from.0..to.0 {
                let Some(chunk) = server::read_chunk(ChunkPos { dimension, x, z }) else { continue };
                let mut here = vec![0u64; chunk.palette.len()];
                chunk.blocks.iter().for_each(|&b| here[b as usize] += 1);
                for (state, n) in chunk.palette.iter().zip(here) {
                    let id = state.split('[').next().unwrap_or(state);
                    if !id.ends_with("air") {
                        *blocks.entry(id.to_string()).or_default() += n;
                    }
                }
            }
            server::job_progress(&(to.0 - from.0).to_le_bytes())?;
        }
        let lines: Vec<String> = blocks.iter().map(|(id, n)| format!("{id} {n}")).collect();
        Ok(lines.join("\n").into_bytes())
    }

    fn on_job_progress(&mut self, job: u32, _name: String, data: Vec<u8>) -> Outcome {
        if let (Some(i), Ok(chunks)) = (self.whose(job), data.try_into()) {
            self.counts[i].done += u32::from_le_bytes(chunks);
            self.counts[i].show();
        }
        Outcome::Allow
    }

    fn on_job_done(&mut self, job: u32, _name: String, end: Result<Vec<u8>, String>) -> Outcome {
        let Some(i) = self.whose(job) else { return Outcome::Allow };
        let count = &mut self.counts[i];
        count.jobs.retain(|j| *j != job);
        match end {
            Ok(found) => {
                for line in String::from_utf8_lossy(&found).lines() {
                    if let Some((id, n)) = line.split_once(' ') {
                        *count.blocks.entry(id.to_string()).or_default() += n.parse::<u64>().unwrap_or(0);
                    }
                }
                if count.jobs.is_empty() {
                    self.end(i).tell();
                }
            }
            Err(why) => {
                let count = self.end(i);
                server::send_message(count.player, &format!("{RED}The survey failed: {why}"));
            }
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        if let Some(i) = self.counts.iter().position(|c| c.player == player.id) {
            self.end(i);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Survey);
