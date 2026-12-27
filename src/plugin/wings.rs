//! What plugins' armour looks like when it is worn, and wings on the back of who wears something on the chest
//! (`armour-spec.wings` in the plugin API): the layer `wings` of what is worn, in the resource packs of Java's
//! (`assets/<pack>/equipment/*.json`).
//!
//! Java draws them on everybody by itself. On Bedrock what is worn is an attachable, and wings are the game's
//! own elytra in one: their shape, how they fold and spread, and a picture laid out as on Java. Who wears
//! something that glides sees plain elytra on their own back (`bedrock::item::wings` says why).

use super::content::{Item, JavaFiles, split};
use super::item_uses::{self, Kind, Uses};
use super::{ArmourLook, ArmourPiece, WornLook};
use serde_json::{Map, Value as Json, json};

/// The picture of the game's own elytra, in its packs.
pub const ELYTRA: &str = "textures/models/armor/elytra";

/// Leather that nobody dyed, as vanilla's file has it.
const LEATHER: i32 = -6265536;

/// What draws wings where armour is drawn too, and its file for plugins' items and for looks of packs (which may bring a file
/// of each name once).
const CONTROLLER: &str = "controller.render.flint.wings";
const CONTROLLER_FILE: &str = "render_controllers/flint_wings.render_controllers.json";
pub const LOOKS_CONTROLLER_FILE: &str = "render_controllers/flint_look_wings.render_controllers.json";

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

/// What an armour piece of a plugin's looks like when it is worn, if that is not as the game's own: the equipment asset its
/// `equippable` names, as vanilla writes them, with a picture for each body shape in a folder of the shape's name.
/// `own`: the picture of its wings, if they are not those of the game's elytra.
pub fn java_files(it: &Item, worn: Option<&WornLook>, own: Option<&[u8]>, out: &mut impl JavaFiles) {
    let Some(Uses { kind: Kind::Armour(piece, look), wings, .. }) = &it.uses else { return };
    let (ns, name) = split(&it.id);
    let mut layers = Map::new();
    let mut draw = |layer: &str, png: &[u8]| {
        layers.insert(layer.into(), json!([{ "texture": it.id }]));
        out.file(&format!("assets/{ns}/textures/entity/equipment/{layer}/{name}.png"), png);
    };
    if let Some(w) = worn {
        let on_body = if *piece == ArmourPiece::Leggings { "humanoid_leggings" } else { "humanoid" };
        Some(&w.texture).filter(|png| !png.is_empty()).into_iter().for_each(|png| draw(on_body, png));
        w.baby.iter().for_each(|png| draw("humanoid_baby", png));
    }
    own.iter().for_each(|png| draw("wings", png));
    if let Some(_) = wings {
        if own.is_none() {
            layers.insert("wings".into(), json!([{ "texture": "minecraft:elytra", "use_player_texture": true }]));
        }
        if worn.is_none() {
            let asset = item_uses::armour_asset(*look).0;
            let drawn = match look {
                ArmourLook::Leather => json!([{ "texture": asset, "dyeable": { "color_when_undyed": LEATHER } }, { "texture": format!("{asset}_overlay") }]),
                _ => json!([{ "texture": asset }]),
            };
            ["humanoid", "humanoid_baby"].iter().for_each(|layer| drop(layers.insert(layer.to_string(), drawn.clone())));
        }
    }
    if layers.is_empty() {
        return;
    }
    // (The second is where clients looked before 1.21.4.)
    for folder in ["equipment", "models/equipment"] {
        out.file(&format!("assets/{ns}/{folder}/{name}.json"), json!({ "layers": layers }).to_string().as_bytes());
    }
}

/// The same for Bedrock: an attachable, which any armour has.
pub fn bedrock_files(it: &Item, worn: Option<&WornLook>, own: Option<&[u8]>, out: &mut Vec<(String, Vec<u8>)>) {
    let Some(Uses { kind: Kind::Armour(piece, look), wings, .. }) = &it.uses else { return };
    let mut picture = |path: String, png: &[u8]| {
        out.push((format!("{path}.png"), png.to_vec()));
        path
    };
    let armour = match worn {
        None => Some(item_uses::bedrock_picture(*piece, *look)),
        Some(w) if w.texture.is_empty() => None,
        Some(w) => Some(picture(format!("textures/models/armor/{}", it.icon), &w.texture)),
    };
    let on_back = wings.as_ref().map(|_| own.map_or(ELYTRA.to_string(), |png| picture(format!("textures/models/armor/{}_wings", it.icon), png)));
    if armour.is_some() && on_back.is_some() && !out.iter().any(|(name, _)| name == CONTROLLER_FILE) {
        out.push((CONTROLLER_FILE.into(), controller().to_string().into_bytes()));
    }
    let drawn = attachable(&it.id, *piece, armour.as_deref(), on_back.as_deref());
    out.push((format!("attachables/{}.json", it.icon), drawn.to_string().into_bytes()));
}

#[cfg(test)]
mod tests {
    use super::super::content::{self, Declared, Registry, check, tests as made};
    use super::super::{ArmourSpec, CustomItem, ItemBehaviour, zip};
    use super::*;
    use crate::game::inventory::{CHEST, HEAD};
    use crate::game::sim::elytra::can_glide_using;
    use crate::skin::image::Image;
    use std::collections::BTreeMap;

    fn piece(name: &str, glides: bool, worn: Option<&[u8]>, wings: Option<&[u8]>) -> CustomItem {
        let worn = worn.map(|w| WornLook { texture: w.to_vec(), baby: None });
        let spec = ArmourSpec {
            piece: if name == "hat" { ArmourPiece::Helmet } else { ArmourPiece::Chestplate },
            look: ArmourLook::Leather,
            protection: None,
            toughness: None,
            knockback_resistance: None,
            durability: Some(3),
            worn,
            view: None,
            shades: true,
            glides,
            wings: wings.map(<[u8]>::to_vec),
        };
        CustomItem { behaviour: ItemBehaviour::Armour(spec), ..made::item(name, name) }
    }

    #[test]
    fn a_chestplate_that_glides_and_one_with_wings() {
        let (picture, square) = (Image::new(64, 32).encode_png(), Image::new(64, 64).encode_png());
        let items = [
            piece("cape", true, None, None),
            piece("fairy", true, Some(&[]), Some(&picture)),
            piece("angel", false, Some(&picture), Some(&picture)),
            piece("plain", false, None, None),
            // Refused: no chestplate, no wings to see alone, wings of another shape.
            piece("hat", true, None, None),
            piece("bare", false, Some(&[]), None),
            piece("square", true, None, Some(&square)),
        ];
        let items = items.into_iter().map(|i| ("sky".to_string(), i)).collect();
        let _content = made::with_content(Registry::build(check(Declared { items, ..Default::default() }), 900).unwrap());
        let content = content::get().unwrap();
        let ids: Vec<&str> = content.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["sky:angel", "sky:cape", "sky:fairy", "sky:plain"]);
        let own = |name: &str| content.stack(content.item(&format!("sky:{name}")).unwrap(), 1);
        // They glide until the next point of wear would break them, and Java's players are told so.
        assert_eq!(["angel", "cape", "fairy", "plain"].map(|n| can_glide_using(&own(n), CHEST)), [false, true, true, false]);
        let mut worn_out = own("cape");
        worn_out.set_damage(2);
        assert!(!can_glide_using(&worn_out, CHEST) && !can_glide_using(&own("cape"), HEAD));
        let glider = crate::data::items::COMPONENT_TYPES.iter().position(|c| *c == "glider").unwrap() as u16;
        let told = |name: &str| content.item(&format!("sky:{name}")).unwrap().uses.as_ref().unwrap().java().iter().any(|c| c.0 == glider);
        assert_eq!((told("cape"), told("angel")), (true, false));
        // For Bedrock's game they are elytra on the player's own chest.
        assert!(crate::bedrock::is_shown_as(&own("fairy")) && !crate::bedrock::is_shown_as(&own("angel")));

        let java = BTreeMap::from_iter(zip::read(&content.java_pack().unwrap().zip));
        let layers = |name: &str| java.get(&format!("assets/sky/equipment/{name}.json")).map(|f| serde_json::from_slice::<Json>(f).unwrap()["layers"].clone());
        let of_elytra = json!([{ "texture": "minecraft:elytra", "use_player_texture": true }]);
        let cape = serde_json::from_slice::<Json>(&java["babies/assets/sky/equipment/cape.json"]).unwrap()["layers"].clone();
        assert_eq!(
            (&cape["wings"], &cape["humanoid"][1]["texture"], &cape["humanoid_baby"]),
            (&of_elytra, &json!("minecraft:leather_overlay"), &cape["humanoid"])
        );
        assert_eq!(layers("fairy"), Some(json!({ "wings": [{ "texture": "sky:fairy" }] })));
        assert_eq!(layers("angel"), Some(json!({ "humanoid": [{ "texture": "sky:angel" }], "wings": [{ "texture": "sky:angel" }] })));
        assert_eq!(layers("plain"), None);
        assert_eq!(java["assets/sky/textures/entity/equipment/wings/fairy.png"], picture);

        let bedrock = BTreeMap::from_iter(zip::read(&content.bedrock_pack().unwrap().zip));
        let about = |name: &str| {
            serde_json::from_slice::<Json>(&bedrock[&format!("attachables/flint_sky_{name}.json")]).unwrap()["minecraft:attachable"]["description"].clone()
        };
        let pictures = |name: &str| ["default", "wings"].map(|k| about(name)["textures"][k].as_str().map(str::to_string));
        let (leather, own_wings) = ("textures/models/armor/leather_1".to_string(), |n: &str| format!("textures/models/armor/flint_sky_{n}_wings"));
        assert_eq!(pictures("cape"), [Some(leather.clone()), Some(ELYTRA.into())]);
        assert_eq!(pictures("fairy"), [Some(own_wings("fairy")), None]);
        assert_eq!(pictures("angel"), [Some("textures/models/armor/flint_sky_angel".into()), Some(own_wings("angel"))]);
        assert_eq!(pictures("plain"), [Some(leather), None]);
        assert_eq!(
            (&about("fairy")["geometry"], about("fairy")["animations"]["gliding"].as_str()),
            (&json!({ "default": "geometry.elytra" }), Some("animation.elytra.gliding"))
        );
        assert_eq!(about("cape")["render_controllers"], json!(["controller.render.armor", CONTROLLER]));
        assert!(
            bedrock.contains_key(CONTROLLER_FILE) && bedrock.contains_key(&format!("{}.png", own_wings("angel"))) && about("plain").get("animations").is_none()
        );
    }
}
