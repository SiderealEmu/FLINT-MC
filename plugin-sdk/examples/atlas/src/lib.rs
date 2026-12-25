//! A small map of the land around a player: read from whole chunks, and shown on the
//! screen (Java, with the server's resource pack), on a map in the hand (everyone) and on
//! a web page.
//!
//! - `/atlas` shows the map: on the screen where that works, else as a map item;
//! - `/atlas item` always gives the map item;
//! - `/atlas full` fills the screen with it (`show_full_picture`): the movement keys or the stick
//!   move the map while the player stands still, and there is a way out for everyone, whatever
//!   they play on: sneaking, jumping, or another slot of the hotbar. The game's buttons may be
//!   hard to see under a picture, so any of them does, and dying or going elsewhere does too;
//! - `/atlas off` takes the picture off the screen.
//!
//! The last map drawn is also at `/map.bmp` of the plugin's web site, if the owner gives it
//! an address in flint.toml:
//!
//! ```toml
//! [plugins.web]
//! atlas = "0.0.0.0:8123"
//! ```

use flint_plugin::prelude::*;
use flint_plugin::storage;
use std::collections::{BTreeMap, HashMap};

/// The map is this many blocks (and pixels) wide and high.
const SIZE: i32 = 64;

/// The map that fills the screen: pixels of two by two, one for each block.
const WIDE: i32 = 240;
const HIGH: i32 = 120;
/// It moves this many blocks each time, which is every `EVERY` ticks. (Each time the whole picture
/// goes to the player. Those on a slow line are shown fewer of them by the server.)
const STEP: i32 = 6;
const EVERY: u64 = 2;

#[derive(Default)]
struct Atlas {
    /// The players who look over the land, by the task that moves their map.
    looks: BTreeMap<u32, Look>,
    /// What the chunks they have seen look like from above, by dimension, x and z.
    seen: HashMap<(Dimension, i32, i32), Box<[u32]>>,
}

/// Where somebody's map has its middle.
struct Look {
    player: i32,
    dimension: Dimension,
    x: i32,
    z: i32,
}

impl Atlas {
    fn open(&mut self, p: &Player) -> Result<(), String> {
        if self.looks.values().any(|l| l.player == p.id) {
            return Ok(());
        }
        let look = Look { player: p.id, dimension: p.location.dimension, x: p.location.x.floor() as i32, z: p.location.z.floor() as i32 };
        self.show(&look)?;
        p.hold_still(true);
        self.looks.insert(server::schedule(1, 1), look);
        server::reply("Walk to move the map; sneak or jump to close it");
        Ok(())
    }

    fn close(&mut self, player: i32) {
        let Some(task) = self.looks.iter().find(|(_, l)| l.player == player).map(|(task, _)| *task) else { return };
        self.looks.remove(&task);
        server::cancel_task(task);
        server::hide_full_picture(player);
        server::hold_still(player, false);
        if self.looks.is_empty() {
            // The land changes, and all this is some megabytes.
            self.seen.clear();
        }
    }

    fn show(&mut self, look: &Look) -> Result<(), String> {
        let (x0, z0) = (look.x - WIDE / 2, look.z - HIGH / 2);
        let mut pixels = vec![0x10_1418; (WIDE * HIGH) as usize];
        for cz in z0 >> 4..=(z0 + HIGH - 1) >> 4 {
            for cx in x0 >> 4..=(x0 + WIDE - 1) >> 4 {
                let at = (look.dimension, cx, cz);
                if !self.seen.contains_key(&at) {
                    let Some(chunk) = server::read_chunk(ChunkPos { dimension: look.dimension, x: cx, z: cz }) else { continue };
                    self.seen.insert(at, (0..256).map(|i| top_color(&chunk, i % 16, i / 16) & 0xff_ffff).collect());
                }
                let colors = &self.seen[&at];
                for z in (cz * 16).max(z0)..(cz * 16 + 16).min(z0 + HIGH) {
                    let (from, to) = ((cx * 16).max(x0), (cx * 16 + 16).min(x0 + WIDE));
                    let (row, theirs) = ((z - z0) * WIDE - x0, (z & 15) * 16 - cx * 16);
                    pixels[(row + from) as usize..(row + to) as usize].copy_from_slice(&colors[(theirs + from) as usize..(theirs + to) as usize]);
                }
            }
        }
        // The middle, which is where the player stood.
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            pixels[((HIGH / 2 + dz) * WIDE + WIDE / 2 + dx) as usize] = 0xff_ffff;
        }
        server::show_full_picture(look.player, &FullPicture { width: WIDE as u16, height: HIGH as u16, scale: 2, pixels })
    }
}

/// The land around a player from above, 0xAARRGGBB; see-through where nothing was made yet.
fn draw(p: &Player) -> Vec<u32> {
    let (x0, z0) = (p.location.x.floor() as i32 - SIZE / 2, p.location.z.floor() as i32 - SIZE / 2);
    let mut out = vec![0u32; (SIZE * SIZE) as usize];
    for cz in z0 >> 4..=(z0 + SIZE - 1) >> 4 {
        for cx in x0 >> 4..=(x0 + SIZE - 1) >> 4 {
            let Some(chunk) = server::read_chunk(ChunkPos { dimension: p.location.dimension, x: cx, z: cz }) else { continue };
            for i in 0..256 {
                let (x, z) = (cx * 16 + i % 16 - x0, cz * 16 + i / 16 - z0);
                if (0..SIZE).contains(&x) && (0..SIZE).contains(&z) {
                    out[(z * SIZE + x) as usize] = top_color(&chunk, i as usize % 16, i as usize / 16);
                }
            }
        }
    }
    // The player, in the middle.
    for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
        out[((SIZE / 2 + dz) * SIZE + SIZE / 2 + dx) as usize] = 0xffff_ffff;
    }
    out
}

/// The colour of the highest block of a column that maps show.
fn top_color(chunk: &ChunkBlocks, x: usize, z: usize) -> u32 {
    let mut y = chunk.surface[z * 16 + x];
    while let Some(block) = chunk.at(x, y, z) {
        match chunk.map_colors[block as usize] {
            0 => y -= 1,
            color => return 0xff00_0000 | color,
        }
    }
    0
}

/// The map this plugin draws on, made once and used ever after.
fn map_id() -> Result<i32, String> {
    if let Some(id) = storage::get("map").and_then(|id| id.parse().ok()) {
        return Ok(id);
    }
    let id = server::new_map()?;
    let _ = storage::set("map", &id.to_string());
    Ok(id)
}

fn give_map(p: &Player, pixels: &[u32]) -> Result<(), String> {
    let id = map_id()?;
    // Every block is two pixels wide on the map.
    let big: Vec<u32> = (0..128 * 128).map(|i| pixels[(i / 256 * SIZE + i % 128 / 2) as usize]).collect();
    server::draw_map(id, 0, 0, 128, 128, &big)?;
    let me = MapMarker { icon: "minecraft:player".into(), x: 64.0, y: 64.0, rotation: p.location.yaw, label: None };
    server::set_map_markers(id, &[me])?;
    let item = ItemStack::new("minecraft:filled_map", 1).named("§fAtlas").components(&format!("{{\"minecraft:map_id\":{id}}}"));
    server::give_item(p.id, &item)
}

/// A picture file every browser reads.
fn bmp(pixels: &[u32]) -> Vec<u8> {
    let mut out = b"BM".to_vec();
    // The file's size, a gap, where the pixels start; then the size of this header, the
    // width, the height (negative: top row first), one plane of 32 bits, plain.
    for v in [54 + pixels.len() as i32 * 4, 0, 54, 40, SIZE, -SIZE, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(pixels.iter().flat_map(|p| p.to_le_bytes()));
    out
}

impl Plugin for Atlas {
    fn content() -> Content {
        Content::new().pictures()
    }

    fn enable() -> Result<Self, String> {
        Command::new("atlas").description("Show the land around you").usage("/atlas [item|full|off]").register()?;
        server::web_page("/", "text/html; charset=utf-8", Some(b"<!doctype html><title>Atlas</title><img src=\"map.bmp\">"))?;
        if let Some(at) = server::web_address() {
            flint_plugin::info!("The atlas is on http://{at}");
        }
        Ok(Atlas::default())
    }

    /// The map goes where the keys say. (They are looked at in each tick: a short press is over in
    /// the next.)
    fn on_timer(&mut self, task: u32) -> Outcome {
        let Some(look) = self.looks.get(&task) else { return Outcome::Allow };
        let player = look.player;
        let Some(keys) = server::held_keys(player) else { return Outcome::Allow };
        let way = |plus: bool, minus: bool| (plus as i32 - minus as i32) * STEP;
        let (dx, dz) = (way(keys.right, keys.left), way(keys.backward, keys.forward));
        let next = Look { player, dimension: look.dimension, x: look.x + dx, z: look.z + dz };
        if keys.jump {
            self.close(player);
        } else if (dx, dz) != (0, 0) && server::current_tick().is_multiple_of(EVERY) {
            if self.show(&next).is_err() {
                self.close(player);
            } else {
                self.looks.insert(task, next);
            }
        }
        Outcome::Allow
    }

    fn on_toggle_sneak(&mut self, player: Player, sneaking: bool) -> Outcome {
        if sneaking {
            self.close(player.id);
        }
        Outcome::Allow
    }

    fn on_hold_slot(&mut self, player: Player, _slot: u32, _was: u32) -> Outcome {
        self.close(player.id);
        Outcome::Allow
    }

    fn on_death(&mut self, player: Player, _message: String) -> Outcome {
        self.close(player.id);
        Outcome::Allow
    }

    fn on_change_dimension(&mut self, player: Player, _from: Dimension) -> Outcome {
        self.close(player.id);
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.close(player.id);
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can do that");
            return Outcome::Allow;
        };
        let what = args.first().map_or("", String::as_str);
        if what == "off" {
            server::hide_picture(p.id, "atlas");
            self.close(p.id);
            return Outcome::Allow;
        }
        if what == "full" {
            if let Err(e) = self.open(&p) {
                server::reply(&format!("§c{e}"));
            }
            return Outcome::Allow;
        }
        let pixels = draw(&p);
        let _ = server::web_page("/map.bmp", "image/bmp", Some(&bmp(&pixels)));
        let shown = if what != "item" && server::can_show_pictures(p.id) {
            let picture = ScreenPicture { width: SIZE as u8, height: SIZE as u8, pixels, corner: ScreenCorner::TopRight, x: 4, y: 4 };
            server::show_picture(p.id, "atlas", &picture)
        } else {
            give_map(&p, &pixels)
        };
        if let Err(e) = shown {
            server::reply(&format!("§c{e}"));
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Atlas);
