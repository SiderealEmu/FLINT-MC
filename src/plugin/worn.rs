//! The armour that a mob with a shape of its own wears (`mob-shape.armour` in the plugin API, `shapes`).
//!
//! The game draws armour on a person's limbs: boxes a little larger than the head, the body, the arms and
//! the legs. A shape has such limbs where its bones have their names, those Bedrock's game knows them by.
//! Bedrock clients draw the armour there by themselves (`enable_attachables`).
//!
//! What a Java client sees of a bone is an item in a display (`mob::body`), so that item's model has
//! every armour in it that there is, and two words in the item say which of them is drawn
//! (`custom_model_data`, which clients go by since 1.21.4). So armour costs no entity more, and goes with its
//! bone. It is as large as the bone's own box asks for.
//!
//! The pictures of the game's own armour are the client's: the pack only asks for them to be laid beside
//! those of blocks and items, where models can have them from (`atlas`). So they are as the player's own
//! resource packs draw them.

use super::ArmourPiece;
use super::content::{Item, JavaFiles, split};
use super::item_uses::{Kind, worn_as};
use super::shapes::{Bone, Cube, box_faces, elements};
use crate::game::ItemStack;
use crate::game::mob::slot;
use crate::nbt::Tag;
use serde_json::{Value as Json, json};

/// A person's limbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limb {
    Head,
    Body,
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
}

const LIMBS: [(&str, Limb); 6] = [
    ("head", Limb::Head),
    ("body", Limb::Body),
    ("rightArm", Limb::RightArm),
    ("leftArm", Limb::LeftArm),
    ("rightLeg", Limb::RightLeg),
    ("leftLeg", Limb::LeftLeg),
];

/// The slots armour is worn in.
pub const SLOTS: [usize; 4] = [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET];
/// How far armour is off the body: helmets, chestplates and boots, and the leggings under them.
const OFF: [f32; 2] = [1.0, 0.5];
/// Leather that nobody dyed.
const LEATHER: i32 = 0xa06540;
/// How large the pictures of armour are to its boxes.
const PICTURE: [f32; 2] = [64.0, 32.0];

impl Limb {
    pub fn named(bone: &str) -> Option<Limb> {
        LIMBS.iter().find(|(name, _)| name.eq_ignore_ascii_case(bone)).map(|l| l.1)
    }

    /// The slots of what is drawn on it, by `OFF`.
    fn slots(self) -> [Option<usize>; 2] {
        match self {
            Limb::Head => [Some(slot::HEAD), None],
            Limb::Body => [Some(slot::CHEST), Some(slot::LEGS)],
            Limb::RightArm | Limb::LeftArm => [Some(slot::CHEST), None],
            Limb::RightLeg | Limb::LeftLeg => [Some(slot::FEET), Some(slot::LEGS)],
        }
    }

    /// A person's: from where it turns to its box, how large that is, and where it is in the picture.
    fn usual(self) -> ([f32; 3], [f32; 3], [f32; 2]) {
        match self {
            Limb::Head => ([-4.0, 0.0, -4.0], [8.0; 3], [0.0, 0.0]),
            Limb::Body => ([-4.0, -12.0, -2.0], [8.0, 12.0, 4.0], [16.0, 16.0]),
            Limb::RightArm => ([-3.0, -10.0, -2.0], [4.0, 12.0, 4.0], [40.0, 16.0]),
            Limb::LeftArm => ([-1.0, -10.0, -2.0], [4.0, 12.0, 4.0], [40.0, 16.0]),
            Limb::RightLeg | Limb::LeftLeg => ([-2.0, -12.0, -2.0], [4.0, 12.0, 4.0], [0.0, 16.0]),
        }
    }

    /// The boxes of its armour round the largest box a bone has, or round a person's.
    fn boxes(self, b: &Bone, off: f32) -> Vec<Cube> {
        let (away, size, at) = self.usual();
        let room = |c: &&Cube| c.size.iter().product::<f32>();
        let own = b.cubes.iter().filter(|c| !c.faces.is_empty()).max_by(|a, b| room(a).total_cmp(&room(b)));
        let (origin, wide, inflate, turn) = match own {
            Some(c) => (c.origin, c.size, c.inflate, c.turn),
            None => ([0, 1, 2].map(|i| b.pivot[i] + away[i]), size, 0.0, None),
        };
        let mirror = matches!(self, Limb::LeftArm | Limb::LeftLeg);
        // (The game has legs a little closer, so that the two do not flicker where they meet.)
        let closer = if matches!(self, Limb::RightLeg | Limb::LeftLeg) { 0.1 } else { 0.0 };
        let one = |at: [f32; 2], off: f32| Cube {
            origin,
            size: wide,
            inflate: inflate + off,
            turn,
            faces: box_faces(at, size, mirror).map(|(f, uv)| (f, uv, 0)).to_vec(),
        };
        let mut out = vec![one(at, off - closer)];
        if self == Limb::Head {
            // What stands out from a helmet.
            out.push(one([32.0, 0.0], off + 0.5));
        }
        out
    }
}

/// How far the armour of a limb is off its bone's own boxes, at most.
pub const FARTHEST: f32 = OFF[0] + 0.5;

/// One armour there is: the equipment asset stacks name, and its pictures, one over the other.
pub struct Look {
    asset: String,
    /// It is leggings.
    under: bool,
    /// By their ids in the pack, and whether they are dyed.
    pictures: Vec<(String, bool)>,
}

/// All the armour there is.
pub struct Looks(Vec<Look>);

/// The game's own, but for a turtle's shell.
const MADE_OF: [&str; 7] = ["leather", "copper", "chainmail", "iron", "gold", "diamond", "netherite"];

/// Which of the client's own pictures are to be there for models: its atlas of blocks, which has those of items too
/// before 26.1.
pub const ATLAS: &str = "assets/minecraft/atlases/blocks.json";

/// That file, with what a plugin's own file of that name says.
pub fn atlas(own: Option<&[u8]>) -> Vec<u8> {
    let own = own.and_then(|own| serde_json::from_slice::<Json>(own).ok()).and_then(|own| own.get("sources")?.as_array().cloned());
    let mut all = own.unwrap_or_default();
    for (picture, _) in Looks::of_the_game().0.iter().flat_map(|l| &l.pictures) {
        all.push(json!({ "type": "minecraft:single", "resource": picture }));
    }
    json!({ "sources": all }).to_string().into_bytes()
}

impl Looks {
    /// The game's own armour.
    pub fn of_the_game() -> Looks {
        let look = |under: bool, name: &str| {
            let picture = |file: &str| format!("minecraft:entity/equipment/humanoid{}/{file}", if under { "_leggings" } else { "" });
            let mut pictures = vec![(picture(name), name == "leather")];
            if name == "leather" {
                pictures.push((picture("leather_overlay"), false));
            }
            Look { asset: format!("minecraft:{name}"), under, pictures }
        };
        let over = MADE_OF.into_iter().chain(["turtle_scute"]).map(|name| look(false, name));
        Looks(over.chain(MADE_OF.into_iter().map(|name| look(true, name))).collect())
    }

    /// A plugin's own, which has this look of its own when worn. The picture goes into the pack.
    pub fn add(&mut self, it: &Item, png: &[u8], out: &mut impl JavaFiles) {
        let Some(Kind::Armour(piece, _)) = it.uses.as_ref().map(|u| u.kind) else { return };
        let (ns, name) = split(&it.id);
        out.file(&format!("assets/{ns}/textures/item/worn/{name}.png"), png);
        let pictures = vec![(format!("{ns}:item/worn/{name}"), false)];
        self.0.push(Look { asset: it.id.clone(), under: piece == ArmourPiece::Leggings, pictures });
    }

    /// What a limb's item shows on top of the bone itself, and the models for that by their ids. The
    /// bone's models are `at`, with something after it.
    pub fn java_models(&self, at: &str, limb: Limb, bone: &Bone) -> (Vec<Json>, Vec<(String, Json)>) {
        let (mut shown, mut models) = (Vec::new(), Vec::new());
        for (i, _) in limb.slots().iter().enumerate().filter(|(_, s)| s.is_some()) {
            let boxes = limb.boxes(bone, OFF[i]);
            let mut cases = Vec::new();
            for look in self.0.iter().filter(|l| l.under == (i == 1)) {
                let id = format!("{at}/{}_{}", if look.under { "under" } else { "over" }, look.asset.replace(':', "_"));
                let mut textures = serde_json::Map::new();
                let mut all = Vec::new();
                for (k, (picture, dyed)) in look.pictures.iter().enumerate() {
                    textures.insert(k.to_string(), json!(picture));
                    all.extend(elements(&boxes, bone, PICTURE, &format!("#{k}"), dyed.then_some(0)));
                }
                textures.insert("particle".into(), json!(look.pictures[0].0));
                models.push((id.clone(), json!({ "textures": textures, "elements": all })));
                let dye = json!([{ "type": "minecraft:custom_model_data", "index": 1 + i, "default": LEATHER }]);
                let mut model = json!({ "type": "minecraft:model", "model": id });
                if look.pictures.iter().any(|p| p.1) {
                    model["tints"] = dye;
                }
                cases.push(json!({ "when": look.asset, "model": model }));
            }
            if !cases.is_empty() {
                let nothing = json!({ "type": "minecraft:empty" });
                shown.push(json!({ "type": "minecraft:select", "property": "minecraft:custom_model_data", "index": i, "cases": cases, "fallback": nothing }));
            }
        }
        (shown, models)
    }
}

/// What a stack looks like on somebody who has it in that slot: its equipment asset, and its color.
fn worn(stack: &ItemStack, at: usize) -> Option<(String, i32)> {
    if stack.is_empty() {
        return None;
    }
    let color = stack.component("dyed_color").and_then(Tag::as_i64).map_or(LEATHER, |c| c as i32 & 0xffffff);
    if let Some((piece, asset)) = worn_as(stack) {
        let its_own = match piece {
            ArmourPiece::Helmet => slot::HEAD,
            ArmourPiece::Chestplate => slot::CHEST,
            ArmourPiece::Leggings => slot::LEGS,
            ArmourPiece::Boots => slot::FEET,
        };
        return (its_own == at).then_some((asset, color));
    }
    let equippable = stack.whole("equippable")?;
    let Tag::Compound(c) = &*equippable else { return None };
    let named = [(slot::HEAD, "head"), (slot::CHEST, "chest"), (slot::LEGS, "legs"), (slot::FEET, "feet")].iter().find(|s| s.0 == at)?.1;
    if c.get("slot").and_then(Tag::as_str) != Some(named) {
        return None;
    }
    let asset = c.get("asset_id").and_then(Tag::as_str)?;
    Some((if asset.contains(':') { asset.to_string() } else { format!("minecraft:{asset}") }, color))
}

/// Which armour is drawn on a limb of who wears this: by `OFF`, its asset (or nothing) and color.
/// `wears`: what is in the slots of `SLOTS`.
pub fn on(limb: Limb, wears: &[ItemStack]) -> [(String, i32); 2] {
    let one = |s: usize| worn(wears.get(SLOTS.iter().position(|o| *o == s)?)?, s);
    limb.slots().map(|s| s.and_then(one).unwrap_or((String::new(), LEATHER)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::Compound;
    use crate::plugin::shapes::{read, tests as shapes};
    use std::collections::BTreeMap;

    fn stack(id: &str) -> ItemStack {
        ItemStack::new(crate::data::items::item_id(id).unwrap(), 1)
    }

    #[test]
    fn a_limb_has_every_armour_in_its_model() {
        let s = read("zoo:knight", &shapes::knight(), 0).unwrap();
        // (The arm that has no box is drawn too, for its armour.)
        assert_eq!((s.drawn.len(), s.limbs.len()), (6, 5));
        assert_eq!((s.limb(3), s.limb(4), s.limb(5)), (Some(Limb::LeftArm), Some(Limb::RightLeg), None));
        let looks = Looks::of_the_game();
        let mut files = shapes::Files(BTreeMap::new());
        s.java_files(&looks, &mut files);
        let json = |p: &str| -> Json { serde_json::from_slice(&files.0[&format!("assets/zoo/{p}.json")]).unwrap() };

        let leg = json("items/mob/knight/4")["model"].clone();
        assert_eq!((leg["type"].as_str(), leg["models"][0]["model"].as_str()), (Some("minecraft:composite"), Some("zoo:mob/knight/4")));
        let cases = |of: &Json| of["cases"].as_array().unwrap().iter().map(|c| c["when"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let [boots, leggings] = [1, 2].map(|i| leg["models"][i].clone());
        assert_eq!((boots["index"].clone(), leggings["index"].clone(), boots["fallback"]["type"].as_str()), (json!(0), json!(1), Some("minecraft:empty")));
        assert_eq!((cases(&boots).len(), cases(&leggings).len()), (8, 7));
        assert!(cases(&boots).contains(&"minecraft:turtle_scute".to_string()));
        // Only leather is dyed, and of that only what lies under its seams.
        assert_eq!(boots["cases"][0]["model"]["tints"][0]["index"], 1);
        assert_eq!(leggings["cases"][0]["model"]["tints"][0]["index"], 2);
        assert!(boots["cases"][3]["model"].get("tints").is_none());
        let leather = json("models/mob/knight/4/over_minecraft_leather");
        let tint = |k: usize| leather["elements"][k]["faces"]["up"].get("tintindex").cloned();
        assert_eq!((tint(0), tint(1), leather["textures"]["1"].as_str()), (Some(json!(0)), None, Some("minecraft:entity/equipment/humanoid/leather_overlay")));

        // Iron on a head of eight wide, one off on each side, and what stands out half of one more. All of it
        // is in reach of a model that is as large as the bone is drawn.
        let helmet = json("models/mob/knight/1/over_minecraft_iron");
        let wide = |k: usize| {
            let at = |s: &str| helmet["elements"][k][s][0].as_f64().unwrap();
            (at("to") - at("from")) * s.grow(1) as f64
        };
        assert!((wide(0) - 10.0).abs() < 1e-3 && (wide(1) - 11.0).abs() < 1e-3);
        // Its front is in the picture where a person's is.
        assert_eq!(helmet["elements"][0]["faces"]["south"]["uv"], json!([2.0, 4.0, 4.0, 8.0]));

        // The arm without a box has armour of a person's size, and nothing else.
        let arm = json("items/mob/knight/3")["model"].clone();
        assert_eq!((arm["models"].as_array().unwrap().len(), arm["models"][0]["type"].as_str()), (1, Some("minecraft:select")));
        let sleeve = json("models/mob/knight/3/over_minecraft_iron")["elements"][0].clone();
        let tall = (sleeve["to"][1].as_f64().unwrap() - sleeve["from"][1].as_f64().unwrap()) * s.grow(3) as f64;
        assert!((tall - 14.0).abs() < 1e-3, "{tall}");
        // What is no limb is as ever.
        assert_eq!(json("items/mob/knight/5")["model"]["type"], "minecraft:model");
    }

    #[test]
    fn clients_lay_out_the_pictures_of_armour() {
        let sources = |own: Option<&[u8]>| serde_json::from_slice::<Json>(&atlas(own)).unwrap()["sources"].as_array().unwrap().clone();
        let all = sources(None);
        assert_eq!(all.len(), 9 + 8);
        assert_eq!(all[0], json!({ "type": "minecraft:single", "resource": "minecraft:entity/equipment/humanoid/leather" }));
        // What a plugin's own file asks for is there too.
        let own = json!({ "sources": [{ "type": "minecraft:single", "resource": "zoo:bell" }] }).to_string();
        assert_eq!((sources(Some(own.as_bytes())).len(), sources(Some(b"{")).len()), (18, 17));
    }

    #[test]
    fn stacks_are_worn_where_they_belong() {
        let mut coat = stack("leather_chestplate");
        coat.set_component("dyed_color", Tag::Int(0x112233));
        let wears = [stack("diamond_helmet"), coat, stack("iron_leggings"), stack("carved_pumpkin")];
        let name = |l: Limb| on(l, &wears).map(|(a, _)| a);
        assert_eq!(name(Limb::Head), ["minecraft:diamond", ""]);
        assert_eq!(name(Limb::Body), ["minecraft:leather", "minecraft:iron"]);
        assert_eq!(on(Limb::LeftArm, &wears), [("minecraft:leather".into(), 0x112233), (String::new(), LEATHER)]);
        // (A pumpkin is no boot.)
        assert_eq!(name(Limb::RightLeg), ["", "minecraft:iron"]);
        assert_eq!(on(Limb::Head, &[]), [(String::new(), LEATHER), (String::new(), LEATHER)]);
        // What a stack says itself goes first.
        let mut c = Compound::new();
        c.insert("slot", Tag::String("head".into()));
        c.insert("asset_id", Tag::String("gold".into()));
        let mut hat = stack("stick");
        hat.set_component("equippable", Tag::Compound(c));
        assert_eq!(on(Limb::Head, &[hat])[0].0, "minecraft:gold");
    }
}
