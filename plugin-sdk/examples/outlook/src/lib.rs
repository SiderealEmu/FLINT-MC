//! Land nobody has been to yet, seen from far away: for a mod in the player's game that draws it, and
//! for everybody else in the chat.
//!
//! - A mod asks on the channel `outlook:land` with the x and z of a chunk (two numbers of four
//!   bytes, the highest byte first). It gets the same two numbers back and the height of the land
//!   in the chunk's 256 columns (two bytes each, by x + z * 16), or nothing after the numbers when
//!   there is none to see.
//! - `/outlook` says what lies 100 chunks away to all four sides.
//!
//! The land comes from `server::look_from_afar`, which takes a moment, so jobs on other cores ask for it.

use flint_plugin::prelude::*;
use std::collections::HashMap;

const CHANNEL: &str = "outlook:land";
/// How far `/outlook` looks, in chunks.
const FAR: i32 = 100;

struct Outlook {
    /// Who waits for each job, and whether their mod does.
    waiting: HashMap<u32, (i32, bool)>,
}

/// The chunk that a mod's message or a job's input names.
fn chunk(data: &[u8]) -> Option<ChunkPos> {
    let (x, z) = (data.first_chunk()?, data.get(4..)?.try_into().ok()?);
    Some(ChunkPos { dimension: Dimension::Overworld, x: i32::from_be_bytes(*x), z: i32::from_be_bytes(z) })
}

fn bytes(x: i32, z: i32) -> Vec<u8> {
    [x.to_be_bytes(), z.to_be_bytes()].concat()
}

impl Plugin for Outlook {
    fn enable() -> Result<Self, String> {
        server::open_mod_channel(CHANNEL)?;
        Command::new("outlook").description("What lies far away").register()?;
        Ok(Outlook { waiting: HashMap::new() })
    }

    fn on_mod_message(&mut self, player: Player, _channel: String, data: Vec<u8>) -> Outcome {
        // What comes from a game may be anything, and as often as it likes.
        let busy = self.waiting.values().filter(|(p, _)| *p == player.id).count() >= 16;
        if busy || chunk(&data).is_none() {
            return Outcome::Allow;
        }
        if let Ok(job) = server::start_job("heights", &data) {
            self.waiting.insert(job, (player.id, true));
        }
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can do that");
            return Outcome::Allow;
        };
        match server::start_job("words", &bytes(p.location.x.floor() as i32 >> 4, p.location.z.floor() as i32 >> 4)) {
            Ok(job) => _ = self.waiting.insert(job, (p.id, false)),
            Err(why) => server::reply(&format!("§c{why}")),
        }
        Outcome::Allow
    }

    fn run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
        let at = chunk(&input).ok_or("not a chunk")?;
        if name == "heights" {
            let mut answer = bytes(at.x, at.z);
            if let Ok(land) = server::look_from_afar(&[at]) {
                answer.extend(land[0].surface.iter().flat_map(|y| (*y as i16).to_be_bytes()));
            }
            return Ok(answer);
        }
        let sides = [("North", 0, -FAR), ("East", FAR, 0), ("South", 0, FAR), ("West", -FAR, 0)];
        let there: Vec<ChunkPos> = sides.iter().map(|(_, x, z)| ChunkPos { x: at.x + x, z: at.z + z, ..at }).collect();
        let land = server::look_from_afar(&there)?;
        let lines = land.iter().zip(sides).map(|(land, (side, ..))| {
            let y = land.surface[0];
            let biome = &land.biomes[land.surface_biomes[0] as usize];
            format!("{side}: {biome}, {} at y {y}", land.block(0, y, 0))
        });
        Ok(lines.collect::<Vec<_>>().join("\n").into_bytes())
    }

    fn on_job_done(&mut self, job: u32, _name: String, end: Result<Vec<u8>, String>) -> Outcome {
        let Some((player, their_mod)) = self.waiting.remove(&job) else { return Outcome::Unhandled };
        match end {
            Ok(land) if their_mod => _ = server::send_to_mod(player, CHANNEL, &land),
            Ok(words) => String::from_utf8_lossy(&words).lines().for_each(|l| server::send_message(player, l)),
            Err(why) if !their_mod => server::send_message(player, &format!("§c{why}")),
            Err(why) => flint_plugin::warn!("a mod asked for land: {why}"),
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Outlook);
