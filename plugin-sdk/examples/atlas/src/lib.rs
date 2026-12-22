//! A small map of the land around a player: read from whole chunks, and shown on the
//! screen (Java, with the server's resource pack), on a map in the hand (everyone) and on
//! a web page.
//!
//! - `/atlas` shows the map: on the screen where that works, else as a map item;
//! - `/atlas item` always gives the map item;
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

/// The map is this many blocks (and pixels) wide and high.
const SIZE: i32 = 64;

struct Atlas;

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
        Command::new("atlas").description("Show the land around you").usage("/atlas [item|off]").register()?;
        server::web_page("/", "text/html; charset=utf-8", Some(b"<!doctype html><title>Atlas</title><img src=\"map.bmp\">"))?;
        if let Some(at) = server::web_address() {
            flint_plugin::info!("The atlas is on http://{at}");
        }
        Ok(Atlas)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can do that");
            return Outcome::Allow;
        };
        let what = args.first().map_or("", String::as_str);
        if what == "off" {
            server::hide_picture(p.id, "atlas");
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
