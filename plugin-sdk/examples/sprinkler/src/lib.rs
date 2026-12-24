//! Sprinklers: a machine that keeps the field around it wet, and has something grow now and then.
//! Click it to turn it on or off.
//!
//! The plugin follows its own blocks (`server::follow_blocks`), so it knows every sprinkler in the
//! land that is in play, however it got there: placed by a player, by `/setblock` or `/fill`, with a
//! building or by another plugin, pushed by a piston, there since last year. It keeps no list of its
//! own in a file, and none that could be wrong.
//!
//! - `/sprinklers`: how many there are, and how many of them run.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

const SPRINKLER: &str = "sprinkler:sprinkler";
/// How far the water goes, and how often it rains.
const REACH: i32 = 4;
const EVERY: u32 = 40;

#[derive(Default)]
struct Sprinklers {
    /// All in the land that is in play, and whether each is on.
    all: HashMap<BlockPos, bool>,
    /// Counts the rains, which each grow something else.
    rains: u32,
}

fn is_on(block: &str) -> bool {
    block_property(block, "on") == Some("true")
}

/// Wet the field around a sprinkler. One plant grows a little, each time another one.
fn rain(at: BlockPos, rains: u32) {
    for (x, z) in (-REACH..=REACH).flat_map(|x| (-REACH..=REACH).map(move |z| (x, z))) {
        let ground = at.offset(x, -1, z);
        let block = server::get_block(ground);
        if block.starts_with("minecraft:farmland") && block_property(&block, "moisture") != Some("7") {
            let _ = server::set_block(ground, "minecraft:farmland[moisture=7]");
        }
    }
    let side = (2 * REACH + 1) as u32;
    let place = rains.wrapping_mul(31) % (side * side);
    let plant = at.offset((place % side) as i32 - REACH, 0, (place / side) as i32 - REACH);
    if server::has_tag(TagKind::Block, &server::get_block(plant), "minecraft:crops") {
        plant.bone_meal();
    }
    let over = Location { dimension: at.dimension, x: at.x as f64 + 0.5, y: at.y as f64 + 1.2, z: at.z as f64 + 0.5, yaw: 0.0, pitch: 0.0 };
    let _ = server::spawn_particle("minecraft:splash", over, 60, Vec3 { x: 1.8, y: 0.3, z: 1.8 }, 0.1, None);
}

impl Plugin for Sprinklers {
    fn content() -> Content {
        let top = include_bytes!("../assets/top.png");
        let wet = include_bytes!("../assets/top_on.png");
        Content::new().block(
            CustomBlock::new("sprinkler", "Sprinkler", include_bytes!("../assets/side.png"))
                .top(top)
                .hardness(2.0)
                .property("on", [BlockValue::new("true").top(wet), BlockValue::new("false")]),
        )
    }

    fn enable() -> Result<Self, String> {
        Command::new("sprinklers").description("How many sprinklers there are, and how many run").register()?;
        // Of those that are there already the next tick tells.
        server::follow_blocks(&[SPRINKLER], true)?;
        server::schedule(EVERY, EVERY);
        Ok(Sprinklers::default())
    }

    fn on_followed_blocks(&mut self, blocks: Vec<FollowedBlock>) -> Outcome {
        for b in blocks {
            match b.news {
                BlockNews::Here | BlockNews::Turned => _ = self.all.insert(b.pos, is_on(&b.block)),
                BlockNews::Gone | BlockNews::Away => _ = self.all.remove(&b.pos),
            }
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        self.rains += 1;
        self.all.iter().filter(|(_, on)| **on).for_each(|(at, _)| rain(*at, self.rains));
        Outcome::Allow
    }

    fn on_interact(&mut self, player: Player, hand: Hand, _item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        let Some((at, on)) = block.and_then(|at| Some((at, *self.all.get(&at)?))) else { return Outcome::Allow };
        if player.sneaking || hand != Hand::MainHand {
            return Outcome::Allow;
        }
        // (`on_followed_blocks` tells that it turned, as if somebody else had done it.)
        let _ = server::set_block_property(at, "on", if on { "false" } else { "true" });
        Outcome::Cancel
    }

    fn on_command(&mut self, _sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let on = self.all.values().filter(|on| **on).count();
        server::reply(&format!("{}Sprinklers: {}, running: {on}", color::AQUA, self.all.len()));
        Outcome::Allow
    }
}

flint_plugin::export!(Sprinklers);
