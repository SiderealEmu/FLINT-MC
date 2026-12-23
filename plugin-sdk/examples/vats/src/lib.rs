//! Vats: liquids of a plugin's own (`CustomBlock::fluid`), with buckets to carry them in.
//!
//! - **Honey** is slow and does not come far. It holds on to whoever is in it and heals them a
//!   little, and sets where it meets water.
//! - **Acid** is quick and glows. It hurts everybody in it and dissolves what is thrown in, but for
//!   raw ore, which comes out as twice as many ingots.
//!
//! What they do to whoever is in them is all in `on_fluid_touch`; how they flow, what buckets and
//! dispensers do with them and how one swims in them is up to the server.

use flint_plugin::prelude::*;
use flint_plugin::warn;

const HONEY: &str = "vats:honey";
const ACID: &str = "vats:acid";

/// What acid makes of an item, twice, if it does not just eat it.
fn refined(item: &ItemStack) -> Option<ItemStack> {
    let metal = match item.id.as_str() {
        "minecraft:raw_iron" => "iron",
        "minecraft:raw_gold" => "gold",
        "minecraft:raw_copper" => "copper",
        _ => return None,
    };
    Some(ItemStack::new(&format!("minecraft:{metal}_ingot"), item.count))
}

struct Vats;

impl Vats {
    /// Something lies in the acid.
    fn dissolve(&self, entity: &Entity, item: &ItemStack) {
        // (What it has made already, and what fire cannot hurt either, it leaves alone.)
        if item.id.ends_with("_ingot") || item.id.contains("netherite") {
            return;
        }
        entity.remove();
        server::play_sound("minecraft:block.fire.extinguish", entity.location, 0.4, 1.6, None);
        for made in refined(item).iter().flat_map(|made| [made, made]) {
            if let Err(why) = server::drop_item(made, entity.location) {
                warn!("the acid keeps what it made: {why}");
            }
        }
    }
}

impl Plugin for Vats {
    fn content() -> Content {
        Content::new()
            .block(
                CustomBlock::fluid("honey", "Honey", include_bytes!("../assets/honey.png"))
                    .pace(20)
                    .reach(3)
                    .hardens("minecraft:water", "minecraft:honeycomb_block")
                    .hardens("minecraft:lava", "minecraft:magma_block"),
            )
            .block(
                CustomBlock::fluid("acid", "Acid", include_bytes!("../assets/acid.png"))
                    .bucket_name("Bucket of Acid")
                    .reach(5)
                    .light(7)
                    .hardens(HONEY, "minecraft:slime_block"),
            )
            .recipe(CustomRecipe::shapeless("honey", &["minecraft:bucket", "minecraft:honey_block"]).makes(HONEY, 1))
            .recipe(CustomRecipe::shapeless("acid", &["minecraft:bucket", "minecraft:gunpowder", "minecraft:slime_ball"]).makes(ACID, 1))
    }

    fn enable() -> Result<Self, String> {
        Ok(Vats)
    }

    fn on_fluid_touch(&mut self, entity: Entity, _pos: BlockPos, fluid: String, eyes: bool) -> Outcome {
        match (fluid.as_str(), &entity.item) {
            (ACID, Some(item)) => self.dissolve(&entity, item),
            // Twice as bad for who is in over their head.
            (ACID, None) => _ = entity.damage(if eyes { 4.0 } else { 2.0 }),
            (HONEY, None) => {
                // (A little longer than it takes to be told of them again.)
                for (effect, amplifier) in [("minecraft:slowness", 2), ("minecraft:regeneration", 0)] {
                    server::add_effect(entity.id, &Effect { id: effect.into(), amplifier, duration: 60, particles: false });
                }
            }
            _ => {}
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Vats);
