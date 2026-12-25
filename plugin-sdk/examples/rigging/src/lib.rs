//! Rigging: things that hang and things one climbs on.
//!
//! - **Rope** is a chain players can climb (`CustomBlock::chain`, `climbable`). Use one on a rope that
//!   hangs and it is let down by a block; cut it, and what hung below comes down. It creaks: its
//!   sounds are the plugin's own.
//! - An **iron ladder** is a ladder in every way, which takes longer to break.
//! - An **ember lantern** stands and hangs, and is dimmer than the game's.
//! - A **gauge** hangs on a chest, a barrel or anything else that holds items, and shows how full it
//!   is (`CustomBlock::panel`).
//! - A **brass button** rings a bell when somebody presses it (`CustomBlock::button`), and a **belaying
//!   pin** is a lever (`CustomBlock::lever`). Both give redstone power as the game's do.
//! - A **signal light** is a torch (`CustomBlock::torch`) that one puts out and lights again with a
//!   click: a property of its own says which it is. It flickers while it burns, and ropes creak now
//!   and then: `server::set_block_effects`.
//! - A **hammock** is a bed (`CustomBlock::bed`) with a model of its own, for the watch below.

use flint_plugin::prelude::*;
use flint_plugin::storage;

const ROPE: &str = "rigging:rope";
const GAUGE: &str = "rigging:gauge";
const BUTTON: &str = "rigging:brass_button";
const LIGHT: &str = "rigging:signal_light";

/// How far down a rope is let.
const LONGEST: i32 = 64;

/// How often the gauges are read, in ticks.
const READ_EVERY: u32 = 10;

const LEVELS: [&str; 4] = ["empty", "some", "most", "full"];

struct Rigging {
    /// Where there are gauges. (They are in the plugin's storage too, for the next start.)
    gauges: Vec<BlockPos>,
    /// Ropes somebody dug, whose rest is to come down once they are gone.
    cut: Vec<BlockPos>,
}

fn is(block: &str, id: &str) -> bool {
    block.split('[').next() == Some(id)
}

fn hangs(block: &str) -> bool {
    is(block, ROPE) && block_property(block, "axis") == Some("y")
}

fn key(at: BlockPos) -> String {
    format!("gauge/{} {} {} {}", at.dimension.id(), at.x, at.y, at.z)
}

fn at(key: &str) -> Option<BlockPos> {
    let mut place = key.strip_prefix("gauge/")?.split(' ');
    let dimension = Dimension::named(place.next()?)?;
    let mut number = || place.next()?.parse::<i32>().ok();
    Some(BlockPos::in_dimension(dimension, number()?, number()?, number()?))
}

/// How many slots of the block at `pos` have something in them, of how many. None if it holds no
/// items.
fn fullness(pos: BlockPos) -> Option<(usize, usize)> {
    let slots = server::container(pos)?;
    Some((slots.iter().flatten().count(), slots.len()))
}

impl Rigging {
    /// What the gauge at `pos` hangs on. None if there is no gauge any more.
    fn behind(pos: BlockPos) -> Option<BlockPos> {
        let block = server::get_block(pos);
        is(&block, GAUGE).then(|| Direction::facing(&block).map(|front| pos.next(front.opposite())))?
    }

    /// Has the gauge at `pos` show what it hangs on. False if there is none any more.
    fn read(pos: BlockPos) -> bool {
        let Some(chest) = Rigging::behind(pos) else { return false };
        let level = match fullness(chest) {
            None | Some((0, _)) => 0,
            Some((used, slots)) if used == slots => 3,
            Some((used, slots)) => 1 + (used * 2 >= slots) as usize,
        };
        if block_property(&server::get_block(pos), "level") != Some(LEVELS[level]) {
            _ = server::set_block_property(pos, "level", LEVELS[level]);
        }
        true
    }

    /// Lets the rope at `pos` down by a block, if there is room below it.
    fn let_down(&self, player: &Player, pos: BlockPos) {
        let end = (1..LONGEST).map(|down| pos.offset(0, -down, 0)).find(|&at| !hangs(&server::get_block(at)));
        let Some(end) = end else { return };
        let there = server::get_block(end);
        let water = there == "minecraft:water[level=0]";
        if !(water || ["minecraft:air", "minecraft:cave_air"].contains(&there.as_str()))
            || server::set_block(end, &format!("{ROPE}[axis=y,waterlogged={water}]")).is_err()
        {
            return;
        }
        if player.game_mode != GameMode::Creative {
            server::take_item(player.id, ROPE, 1);
        }
        server::play_sound("rigging:creak", end.center(), 1.0, 1.2, None);
    }
}

impl Plugin for Rigging {
    fn content() -> Content {
        let creak = BlockSounds::new().breaks("rigging:creak").places("rigging:creak");
        let level = |name, picture: &[u8]| BlockValue::new(name).front(picture);
        let canvas = include_bytes!("../assets/canvas.png");
        Content::new()
            .model(
                CustomModel::new("hammock", include_str!("../assets/hammock.json"))
                    .texture("cloth", canvas)
                    .texture("post", include_bytes!("../assets/belaying_pin_rail.png")),
            )
            .sound(CustomSound::new("creak", include_bytes!("../assets/creak.ogg")).subtitle("Rope creaks"))
            .block(
                CustomBlock::chain("rope", "Rope", include_bytes!("../assets/rope.png")).material(BlockMaterial::Wool).hardness(0.4).climbable().sounds(creak),
            )
            .block(CustomBlock::ladder("iron_ladder", "Iron Ladder", include_bytes!("../assets/iron_ladder.png")).material(BlockMaterial::Metal).hardness(3.0))
            .block(
                CustomBlock::lantern("ember_lantern", "Ember Lantern", include_bytes!("../assets/ember_lantern.png"))
                    .light(9)
                    .sounds(BlockSounds::new().breaks("minecraft:block.fire.extinguish").pitch(1.4)),
            )
            .block(CustomBlock::panel("gauge", "Gauge", include_bytes!("../assets/gauge_empty.png")).material(BlockMaterial::Metal).property(
                "level",
                [
                    BlockValue::new("empty"),
                    level("some", include_bytes!("../assets/gauge_some.png")),
                    level("most", include_bytes!("../assets/gauge_most.png")),
                    level("full", include_bytes!("../assets/gauge_full.png")),
                ],
            ))
            .block(CustomBlock::button("brass_button", "Brass Button", include_bytes!("../assets/brass_button.png")).material(BlockMaterial::Metal))
            .block(CustomBlock::lever(
                "belaying_pin",
                "Belaying Pin",
                include_bytes!("../assets/belaying_pin.png"),
                include_bytes!("../assets/belaying_pin_rail.png"),
            ))
            .block(
                CustomBlock::torch("signal_light", "Signal Light", include_bytes!("../assets/signal_light.png"))
                    .property("lit", [BlockValue::new("true"), BlockValue::new("false").texture(include_bytes!("../assets/signal_light_out.png")).light(0)]),
            )
            // (The two pictures say what Bedrock's players see while somebody is in it: a bed of the nearest colour.)
            .block(CustomBlock::bed("hammock", "Hammock", canvas, canvas).model("hammock").material(BlockMaterial::Wool))
            .recipe(CustomRecipe::shaped("hammock", &["S S", "WWW"]).key('S', "minecraft:stick").key('W', "#minecraft:wool").makes("rigging:hammock", 1))
            .recipe(CustomRecipe::shaped("rope", &["S", "S", "S"]).key('S', "minecraft:string").makes(ROPE, 3))
            .recipe(CustomRecipe::shaped("iron_ladder", &["I I", "III", "I I"]).key('I', "minecraft:iron_ingot").makes("rigging:iron_ladder", 16))
            .recipe(
                CustomRecipe::shaped("ember_lantern", &["N", "M", "N"])
                    .key('N', "minecraft:nether_brick")
                    .key('M', "minecraft:magma_cream")
                    .makes("rigging:ember_lantern", 1),
            )
            .recipe(
                CustomRecipe::shaped("gauge", &["I", "G", "C"])
                    .key('I', "minecraft:iron_ingot")
                    .key('G', "minecraft:glass_pane")
                    .key('C', "minecraft:comparator")
                    .makes(GAUGE, 1),
            )
            .recipe(CustomRecipe::shapeless("brass_button", &["minecraft:copper_ingot", "minecraft:gold_nugget"]).makes(BUTTON, 1))
            .recipe(
                CustomRecipe::shaped("belaying_pin", &["S", "P"]).key('S', "minecraft:stick").key('P', "#minecraft:planks").makes("rigging:belaying_pin", 1),
            )
            .recipe(
                CustomRecipe::shaped("signal_light", &["C", "L", "S"])
                    .key('C', "minecraft:coal")
                    .key('L', "minecraft:lapis_lazuli")
                    .key('S', "minecraft:stick")
                    .makes(LIGHT, 4),
            )
    }

    fn enable() -> Result<Self, String> {
        server::schedule(READ_EVERY, READ_EVERY);
        let flame = |particle| BlockEffect::particles(particle).at(0.5, 0.7, 0.5).every(12);
        server::set_block_effects("rigging:signal_light[lit=true]", &[flame("minecraft:soul_fire_flame"), flame("minecraft:smoke")])?;
        server::set_block_effects(ROPE, &[BlockEffect::sound("rigging:creak").volume(0.4).every(6000)])?;
        Ok(Rigging { gauges: storage::keys("gauge/").iter().filter_map(|key| at(key)).collect(), cut: Vec::new() })
    }

    fn on_block_place(&mut self, _player: Player, pos: BlockPos, block: String, _face: Direction) -> Outcome {
        // (It is there once everybody has agreed. If it is not, the next reading forgets it.)
        if is(&block, GAUGE) && !self.gauges.contains(&pos) {
            self.gauges.push(pos);
            _ = storage::set(&key(pos), "");
        }
        Outcome::Allow
    }

    fn on_block_break(&mut self, _player: Player, pos: BlockPos, block: String) -> Outcome {
        if hangs(&block) {
            self.cut.push(pos);
            server::schedule(1, 0);
        }
        Outcome::Allow
    }

    fn on_interact(&mut self, player: Player, hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        let Some(pos) = block else { return Outcome::Allow };
        let there = server::get_block(pos);
        // (Who sneaks places it against the rope, as any other block.)
        if !player.sneaking && hangs(&there) && item.is_some_and(|item| item.id == ROPE) {
            self.let_down(&player, pos);
            return Outcome::Cancel;
        }
        if is(&there, LIGHT) && !player.sneaking {
            if hand == Hand::MainHand {
                let lit = block_property(&there, "lit") == Some("true");
                _ = server::set_block_property(pos, "lit", if lit { "false" } else { "true" });
                let sound = if lit { "minecraft:block.fire.extinguish" } else { "minecraft:item.flintandsteel.use" };
                server::play_sound(sound, pos.center(), 0.6, 1.4, None);
            }
            return Outcome::Cancel;
        }
        // (It is a button all the same: it goes in and gives power by itself.)
        if is(&there, BUTTON) && hand == Hand::MainHand && block_property(&there, "powered") == Some("false") {
            server::play_sound("minecraft:block.bell.use", pos.center(), 1.0, 1.0, None);
        }
        if hand == Hand::MainHand
            && let Some((used, slots)) = Rigging::behind(pos).and_then(fullness)
        {
            player.send_action_bar(&format!("{used} of {slots} slots are in use"));
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        for pos in std::mem::take(&mut self.cut) {
            if hangs(&server::get_block(pos)) {
                continue; // Somebody would not have it cut.
            }
            let below = (1..LONGEST).map(|down| pos.offset(0, -down, 0)).take_while(|&at| hangs(&server::get_block(at)));
            for rope in below.collect::<Vec<_>>() {
                server::break_block(rope, true);
            }
        }
        self.gauges.retain(|&gauge| {
            // (What is not loaded is read once it is.)
            let there = !server::is_loaded(gauge) || Rigging::read(gauge);
            if !there {
                storage::delete(&key(gauge));
            }
            there
        });
        Outcome::Allow
    }
}

flint_plugin::export!(Rigging);
