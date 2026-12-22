//! Entities in Java's look where Bedrock has another or none: armor stands in any pose
//! (`bedrock::stand` says how each is held), the illusioner, the killer rabbit and the
//! spectral arrow.
//!
//! A pack can only replace an entity's definition as a whole, so each of these is Mojang's own
//! (`vanilla::bedrock::sample`) with a little added; the server marks what is to look other
//! than Bedrock has it as bribed. The rest are files of this repository.

use super::{Files, Sources, plain, text};
use serde_json::{Value, json};

const ILLUSIONER: [(&str, &str); 2] = [
    ("animations/flint_illusioner.json", include_str!("../../../assets/looks/java_on_bedrock/animations/flint_illusioner.json")),
    ("animation_controllers/flint_illusioner.json", include_str!("../../../assets/looks/java_on_bedrock/animation_controllers/flint_illusioner.json")),
];
const STAND: [(&str, &str); 2] = [
    ("animations/flint_stand.json", include_str!("../../../assets/looks/java_on_bedrock/animations/flint_stand.json")),
    ("render_controllers/flint_stand.json", include_str!("../../../assets/looks/java_on_bedrock/render_controllers/flint_stand.json")),
];
const RENDER: &str = include_str!("../../../assets/looks/java_on_bedrock/render_controllers/flint_mobs.json");

/// The controllers of `flint_mobs.json` alone, so that a part that is left out names nothing.
fn render(name: &str) -> Result<(String, Vec<u8>), String> {
    let id = format!("controller.render.flint.{name}");
    let all: Value = serde_json::from_str(&super::bare(RENDER)).map_err(|e| e.to_string())?;
    let mut one = json!({ "format_version": all["format_version"], "render_controllers": {} });
    one["render_controllers"][&id] = all["render_controllers"][&id].clone();
    Ok((format!("render_controllers/flint_{name}.json"), text(one)))
}

/// An entity's definition, and the part of it that says how it looks.
struct Entity {
    path: &'static str,
    file: Value,
}

impl Entity {
    fn read(from: &Sources, path: &'static str, id: &str) -> Result<Entity, String> {
        let file = (from.sample)(&format!("resource_pack/{path}"))?;
        let has = &file["minecraft:client_entity"]["description"];
        if has["identifier"] != id || !has["textures"].is_object() || !has["render_controllers"].is_array() {
            return Err(format!("Mojang's {path} is not as expected"));
        }
        Ok(Entity { path, file })
    }

    fn about(&mut self) -> &mut Value {
        &mut self.file["minecraft:client_entity"]["description"]
    }

    /// One marked as bribed is drawn by another controller, with a picture of Java's.
    fn bribed(&mut self, from: &Sources, files: &mut Files, controller: &str, pictures: &[(&str, &str)]) -> Result<(), String> {
        for (name, java) in pictures {
            let path = format!("textures/flint/entity/{name}");
            files.push((format!("{path}.png"), plain(&(from.texture)(java)?)?.encode_png()));
            self.about()["textures"][name] = json!(path);
        }
        files.push(render(controller)?);
        let own = format!("controller.render.flint.{controller}");
        let old = self.about()["render_controllers"].as_array().cloned().unwrap_or_default();
        let mut new: Vec<Value> = Vec::new();
        for c in old {
            let name = c.as_str().ok_or_else(|| format!("{} has controllers of a kind not expected", self.path))?;
            new.push(json!({ name: "!query.is_bribed" }));
        }
        new.push(json!({ own: "query.is_bribed" }));
        self.about()["render_controllers"] = new.into();
        Ok(())
    }

    fn done(self, files: &mut Files) {
        files.push((self.path.into(), text(self.file)));
    }
}

pub fn spectral_arrow(from: &Sources) -> Result<Files, String> {
    let mut files = Files::new();
    let mut e = Entity::read(from, "entity/arrow.entity.json", "minecraft:arrow")?;
    e.bribed(from, &mut files, "spectral_arrow", &[("flint_spectral", "entity/projectiles/arrow_spectral")])?;
    e.done(&mut files);
    Ok(files)
}

pub fn killer_rabbit(from: &Sources) -> Result<Files, String> {
    let mut files = Files::new();
    let mut e = Entity::read(from, "entity/rabbit.entity.json", "minecraft:rabbit")?;
    e.bribed(from, &mut files, "killer_rabbit", &[("flint_killer", "entity/rabbit/rabbit_caerbannog"), ("flint_killer_baby", "entity/rabbit/rabbit_caerbannog_baby")])?;
    e.done(&mut files);
    Ok(files)
}

/// The evoker with a hood, its own face, and a bow it draws.
pub fn illusioner(from: &Sources) -> Result<Files, String> {
    let mut files: Files = ILLUSIONER.map(|(n, t)| (n.into(), super::bare(t).into_bytes())).into();
    let mut e = Entity::read(from, "entity/evocation_illager.entity.json", "minecraft:evocation_illager")?;
    e.bribed(from, &mut files, "illusioner", &[("flint_illusioner", "entity/illager/illusioner")])?;
    let about = e.about();
    about["geometry"]["flint_illusioner"] = json!("geometry.flint.illusioner");
    about["animations"]["flint_bow"] = json!("animation.flint.illusioner.bow");
    about["animations"]["flint_general"] = json!("controller.animation.flint.illusioner");
    about["enable_attachables"] = json!(true);
    let playing = about["scripts"]["animate"].as_array_mut().ok_or("the evoker plays no animations")?;
    let general = playing.iter_mut().find(|a| **a == "controller_general").ok_or("the evoker's own animations have another name")?;
    *general = json!({ "controller_general": "!query.is_bribed" });
    playing.push(json!({ "flint_general": "query.is_bribed" }));
    e.done(&mut files);
    // `IllagerModel`: the hood is a second, larger box around the head.
    let from = (from.sample)("resource_pack/models/entity/evoker.geo.json")?;
    let mut model = from["geometry.evoker.v1.8"].clone();
    let bones = model["bones"].as_array_mut().ok_or("the evoker's model has no bones")?;
    bones.push(json!({
        "name": "hat",
        "parent": "head",
        "pivot": [0, 24, 0],
        "cubes": [{ "origin": [-4, 22, -4], "size": [8, 12, 8], "uv": [32, 0], "inflate": 0.45 }],
    }));
    files.push(("models/entity/flint_illusioner.geo.json".into(), text(json!({ "format_version": from["format_version"], "geometry.flint.illusioner": model }))));
    Ok(files)
}

/// Armor stands: the pack's animation holds them, and their plate does not turn with them.
pub fn armor_stand(from: &Sources) -> Result<Files, String> {
    let mut files: Files = STAND.map(|(n, t)| (n.into(), super::bare(t).into_bytes())).into();
    let mut model = (from.sample)("resource_pack/models/entity/armor_stand.geo.json")?;
    let bones = model["minecraft:geometry"][0]["bones"].as_array_mut().ok_or("the armor stand's model has no bones")?;
    let waist = bones.iter_mut().find(|b| b["name"] == "waist" && b["parent"] == "baseplate").ok_or("the armor stand's model stands otherwise than expected")?;
    waist.as_object_mut().map(|w| w.remove("parent"));
    files.push(("models/entity/armor_stand.geo.json".into(), text(model)));
    Ok(files)
}
