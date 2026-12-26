//! Trims on plugins' armour, as its icon shows them.
//!
//! Worn, both games draw a trim by themselves. Bedrock's game lays it over an icon, too, on whatever has the tag
//! `minecraft:trimmable_armors`. Java's game has a model for each material instead: the piece's own picture and over it
//! the game's picture of a trim, in the material's colour. (Which pattern it is no icon tells.)

use serde_json::{Value as Json, json};

use super::ArmourPiece;

/// The materials the game has colours for.
pub const MATERIALS: [&str; 11] = ["amethyst", "copper", "diamond", "emerald", "gold", "iron", "lapis", "netherite", "quartz", "redstone", "resin"];

/// The definition of the piece of armour `id` (`gems:ruby_helmet`) that is drawn as `plain` as long as it has no trim.
/// `file` puts a model into the pack: its name and what is in it.
pub fn java_item(piece: ArmourPiece, id: &str, plain: Json, mut file: impl FnMut(&str, Json)) -> Json {
    let (ns, name) = id.split_once(':').unwrap_or(("minecraft", id));
    let over = match piece {
        ArmourPiece::Helmet => "helmet",
        ArmourPiece::Chestplate => "chestplate",
        ArmourPiece::Leggings => "leggings",
        ArmourPiece::Boots => "boots",
    };
    let cases = MATERIALS.map(|material| {
        let at = format!("item/trim/{name}_{material}");
        let textures = json!({ "layer0": format!("{ns}:item/{name}"), "layer1": format!("minecraft:trims/items/{over}_trim_{material}") });
        file(&at, json!({ "parent": "minecraft:item/generated", "textures": textures }));
        json!({ "when": format!("minecraft:{material}"), "model": { "type": "minecraft:model", "model": format!("{ns}:{at}") } })
    });
    json!({ "type": "minecraft:select", "property": "minecraft:trim_material", "cases": cases, "fallback": plain })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_of_the_game_has_a_colour() {
        let files = crate::vanilla::datapack().names();
        let mut all: Vec<&str> = files.filter_map(|n| n.strip_prefix("trim_material/")).collect();
        all.sort();
        assert_eq!(all, MATERIALS);
    }
}
