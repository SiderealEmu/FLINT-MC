//! Wings on the back of who wears something on the chest: the layer `wings` of what is worn, in the resource
//! packs of Java's (`assets/<pack>/equipment/*.json`).
//!
//! Java draws them on everybody by itself. On Bedrock what is worn is an attachable, and wings are the game's
//! own elytra in one: their shape, how they fold and spread, and a picture laid out as on Java. Who wears
//! something that glides sees plain elytra on their own back (`bedrock::item::wings` says why).

use super::ArmourPiece;
use serde_json::{Value as Json, json};

/// The picture of the game's own elytra, in its packs.
pub const ELYTRA: &str = "textures/models/armor/elytra";

/// What draws wings where armour is drawn too, and its file.
const CONTROLLER: &str = "controller.render.flint.wings";
pub const CONTROLLER_FILE: &str = "render_controllers/flint_wings.render_controllers.json";

pub fn controller() -> Json {
    json!({
        "format_version": "1.8.0",
        "render_controllers": {
            CONTROLLER: {
                "geometry": "Geometry.wings",
                "materials": [{ "*": "variable.is_enchanted ? Material.wings_enchanted : Material.wings" }],
                "textures": ["Texture.wings", "Texture.wings_enchanted"],
            }
        }
    })
}

/// A Bedrock attachable that draws an armour piece on whoever wears it, with vanilla's armour model and a picture for it, or
/// wings, or both (then the pack needs `controller` too). The pictures by their paths.
pub fn attachable(id: &str, piece: ArmourPiece, armour: Option<&str>, wings: Option<&str>) -> Json {
    let (geometry, visible) = match piece {
        ArmourPiece::Helmet => ("geometry.humanoid.armor.helmet", "variable.helmet_layer_visible = 0.0;"),
        ArmourPiece::Chestplate => ("geometry.humanoid.armor.chestplate", "variable.chest_layer_visible = 0.0;"),
        ArmourPiece::Leggings => ("geometry.humanoid.armor.leggings", "variable.leg_layer_visible = 0.0;"),
        ArmourPiece::Boots => ("geometry.humanoid.armor.boots", "variable.boot_layer_visible = 0.0;"),
    };
    let mut about = json!({
        "identifier": id,
        "materials": {},
        "textures": {},
        "geometry": {},
        "scripts": { "parent_setup": visible },
        "render_controllers": [],
    });
    let mut draw = |name: &str, picture: &str, shimmers: &str, materials: [&str; 2], geometry: &str, controller: &str| {
        // (The game's own controller knows them by these names.)
        let enchanted = if name == "default" { "enchanted".to_string() } else { format!("{name}_enchanted") };
        about["materials"][name] = materials[0].into();
        about["materials"][&enchanted] = materials[1].into();
        about["textures"][name] = picture.into();
        about["textures"][&enchanted] = shimmers.into();
        about["geometry"][name] = geometry.into();
        about["render_controllers"].as_array_mut().expect("a list").push(controller.into());
    };
    const ARMOUR: &str = "controller.render.armor";
    if let Some(picture) = armour {
        draw("default", picture, "textures/misc/enchanted_item_glint", ["armor", "armor_enchanted"], geometry, ARMOUR);
    }
    if let Some(picture) = wings {
        let (name, controller) = if armour.is_some() { ("wings", CONTROLLER) } else { ("default", ARMOUR) };
        draw(name, picture, "textures/misc/enchanted_actor_glint", ["elytra", "elytra_glint"], "geometry.elytra", controller);
        about["animations"] = json!({ "default_controller": "controller.animation.elytra.default" });
        for how in ["default", "gliding", "sneaking", "sleeping", "swimming"] {
            about["animations"][how] = format!("animation.elytra.{how}").into();
        }
        about["scripts"]["animate"] = json!(["default_controller"]);
    }
    json!({ "format_version": "1.10.0", "minecraft:attachable": { "description": about } })
}
