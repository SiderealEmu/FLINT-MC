//! Sit down, lie down, crawl: on Java and on Bedrock alike, and everybody sees it.
//!
//! - A right click with an empty hand on stairs or a slab sits down there.
//! - `/sit` sits down where one stands, `/lay` lies down there, `/crawl` goes on one's belly.
//! - Sneaking gets up again, and so does the same command.
//!
//! What this shows: `sit_at` for a seat anywhere, `set_pose` for the rest, and `on_get_up` and
//! `on_dismount`, which tell that somebody is on their feet again.

use flint_plugin::prelude::*;

#[derive(Default)]
struct Lounge;

/// Where somebody sits on this block, and which way they look: on the lower half of stairs, with the
/// upper one behind them, or on a slab in the lower half of its block. None: on nothing of it.
fn seat_on(pos: BlockPos, block: &str, player: &Player) -> Option<Location> {
    let has = |state: &str| block.contains(state);
    let is = |tag: &str| server::has_tag(TagKind::Block, block, tag);
    let yaw = if settings::toggle("stairs") && is("minecraft:stairs") && has("half=bottom") {
        // Stairs face the way one goes up on them.
        [("facing=north", 0.0), ("facing=east", 90.0), ("facing=south", 180.0), ("facing=west", -90.0)].iter().find(|(state, _)| has(state))?.1
    } else if settings::toggle("slabs") && is("minecraft:slabs") && has("type=bottom") {
        player.location.yaw
    } else {
        return None;
    };
    Some(Location { dimension: pos.dimension, x: pos.x as f64 + 0.5, y: pos.y as f64 + 0.5, z: pos.z as f64 + 0.5, yaw, pitch: 0.0 })
}

/// `/lay` and `/crawl`: down, or up again if they are.
fn hold(player: &Player, pose: BodyPose) -> Result<(), String> {
    let up = player.pose() == Some(pose);
    player.set_pose((!up).then_some(pose))?;
    if !up {
        player.send_action_bar("§7Sneak to get up");
    }
    Ok(())
}

impl Plugin for Lounge {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::toggle("stairs", true, "Whether a right click on stairs sits down on them."),
            Setting::toggle("slabs", true, "Whether a right click on a slab sits down on it."),
        ])
    }

    fn enable() -> Result<Self, String> {
        Command::new("sit").description("Sit down where you stand").form([]).run(|_: &mut Lounge, call| {
            let player = call.me()?;
            match server::vehicle(player.id) {
                Some(_) => _ = server::dismount(player.id),
                None => player.sit_at(Location { pitch: 0.0, ..player.location })?,
            }
            Ok(())
        })?;
        Command::new("lay").alias("lie").description("Lie down where you stand").form([]).run(|_: &mut Lounge, call| hold(call.me()?, BodyPose::Lying))?;
        Command::new("crawl").description("Go on your belly").form([]).run(|_: &mut Lounge, call| hold(call.me()?, BodyPose::Crawling))?;
        Ok(Lounge)
    }

    fn on_interact(&mut self, player: Player, hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        let (Some(pos), Hand::MainHand, None, false) = (block, hand, item, player.sneaking) else { return Outcome::Allow };
        let Some(seat) = seat_on(pos, &server::get_block(pos), &player) else { return Outcome::Allow };
        // Somebody may sit there already. (Their feet are a good half block under what they sit on.)
        if server::entities_near(seat, 0.9).iter().any(|e| e.id != player.id && server::vehicle(e.id).is_some()) {
            player.send_action_bar("§7Somebody sits there");
            return Outcome::Cancel;
        }
        match player.sit_at(seat) {
            Ok(()) => player.send_action_bar("§7Sneak to get up"),
            Err(e) => flint_plugin::warn!("{} cannot sit down: {e}", player.name),
        }
        Outcome::Cancel
    }

    fn on_get_up(&mut self, player: Player, pose: BodyPose) -> Outcome {
        player.send_action_bar(match pose {
            BodyPose::Lying => "§7Well rested",
            BodyPose::Crawling => "§7On your feet again",
        });
        Outcome::Allow
    }
}

flint_plugin::export!(Lounge);
