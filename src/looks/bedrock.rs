//! Java's look for Bedrock players: what goes into the pack, and how the server talks to it.
//!
//! - The attack indicator, Java's own pictures: `ui/flint_sword.json` draws it, and the server
//!   says how full it is with a tip text (`sword_text`). (The idea of the tip text is
//!   GeyserMC's; so are the particles' names for what Java shows.)
//! - The sweep of a sword, the dark hearts of a good hit and the sparkles of an enchanted one,
//!   which Bedrock does not have: particles of the pack's own with Java's pictures, sizes and
//!   speeds (`particle` names them).
//! - What holds item displays, and block displays that are turned (`crate::bedrock::hand`).
//! - Armor stands in any pose, the illusioner, the killer rabbit and the spectral arrow
//!   (`mobs`), the world border (`border`) and the sounds of a blow (`sounds`).
//!
//! `src/assets/looks/java_on_bedrock` holds the files as they are, without the pictures.

pub mod border;
mod mobs;
pub mod sounds;

use crate::game::combat::Meter;
use crate::plugin::content::BedrockPack;
use crate::skin::image::Image;
use serde_json::json;

/// Files of a pack: their names and what is in them.
type Files = Vec<(String, Vec<u8>)>;

/// Where what is Mojang's comes from: the PNG behind a texture id, a definition of Bedrock's
/// own pack by its path, and a sound by its name and SHA-1 (`vanilla::client`,
/// `vanilla::bedrock`).
pub struct Sources<'a> {
    pub texture: &'a dyn Fn(&str) -> Result<Vec<u8>, String>,
    pub sample: &'a dyn Fn(&str) -> Result<serde_json::Value, String>,
    pub sound: &'a dyn Fn(&str, &str) -> Result<Vec<u8>, String>,
}

/// What is in the pack that the server has to know of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Parts {
    pub stands: bool,
    pub border: bool,
    pub sounds: bool,
}

/// Files that go in as they are, but for their lines of comment.
const FILES: [(&str, &str); 3] = [
    ("ui/_ui_defs.json", include_str!("../assets/looks/java_on_bedrock/ui/_ui_defs.json")),
    ("ui/flint_sword.json", include_str!("../assets/looks/java_on_bedrock/ui/flint_sword.json")),
    ("ui/hud_screen.json", include_str!("../assets/looks/java_on_bedrock/ui/hud_screen.json")),
];

/// The indicator's pictures: Java's names, the same in the pack.
const SWORD: [&str; 5] = [
    "crosshair_attack_indicator_background",
    "crosshair_attack_indicator_progress",
    "crosshair_attack_indicator_full",
    "hotbar_attack_indicator_background",
    "hotbar_attack_indicator_progress",
];

/// What Bedrock shows in the empty slot of the off hand: a shield. Where anything goes in there
/// (`[combat] bedrock_offhand`), a hand says so better.
const OFFHAND_SLOT: &str = "textures/ui/empty_armor_slot_shield.png";

/// An open left hand, in the lines and the colour of Bedrock's other empty slots.
fn hand() -> Image {
    const LINES: [&str; 16] = [
        "................",
        "......##........",
        "...###..###.....",
        "..#..#..#..#....",
        "..#..#..#..#.#..",
        "..#..#..#..##.#.",
        "..#..#..#..#..#.",
        "..#..#..#..#..#.",
        "..#...........#.",
        "..#...........#.",
        "..#..........#..",
        "..#.........#...",
        "...#.......#....",
        "....#.....#.....",
        "....#######.....",
        "................",
    ];
    let mut img = Image::new(16, 16);
    for (y, line) in LINES.iter().enumerate() {
        for (x, _) in line.bytes().enumerate().filter(|c| c.1 == b'#') {
            img.set(x as u32, y as u32, [25, 32, 34, 255]);
        }
    }
    img
}

/// How many pictures the sweep runs through.
const SWEEP: usize = 8;

/// The pack's particle for one of Java's, where it has one.
pub fn particle(ty: u16) -> Option<&'static str> {
    match crate::game::particle::name(ty) {
        "sweep_attack" => Some("flint:sweep_attack"),
        "damage_indicator" => Some("flint:damage_indicator"),
        "enchanted_hit" => Some("flint:enchanted_hit"),
        _ => None,
    }
}

/// The tip text that puts the indicator on the screen (or takes it off): the mark of the
/// pictures meant and how many of their columns or rows are filled. `hotbar`: beside the
/// hotbar and not under the crosshair; there Java shows nothing once the weapon is ready.
pub fn sword_text(meter: Meter, hotbar: bool) -> String {
    match meter {
        Meter::Filling { rows, .. } if hotbar => format!("flint:sword:hotbar:{rows}"),
        Meter::Filling { columns, .. } => format!("flint:sword:crosshair:{columns}"),
        Meter::Ready if !hotbar => "flint:sword:ready:".into(),
        Meter::Ready | Meter::Off => "flint:sword:off".into(),
    }
}

/// A file of this repository without its lines of comment.
fn bare(text: &str) -> String {
    text.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "\n"]).collect()
}

/// The pack as far as it could be made.
pub struct Made {
    pub pack: BedrockPack,
    pub parts: Parts,
    /// What had to be left out, and why.
    pub missing: Vec<(&'static str, String)>,
}

/// The pack, and what is in it. The attack indicator and the particles have to be; of the rest
/// what cannot be made is left out.
pub fn build(from: &Sources, any_offhand: bool) -> Result<Made, String> {
    let texture = from.texture;
    let mut files: Files = FILES.map(|(name, text)| (name.into(), bare(text).into_bytes())).into();
    for name in SWORD {
        files.push((format!("textures/flint/ui/{name}.png"), plain(&texture(&format!("gui/sprites/hud/{name}"))?)?.encode_png()));
    }
    if any_offhand {
        files.push((OFFHAND_SLOT.into(), hand().encode_png()));
    }
    let mut frames = Vec::new();
    for i in 0..SWEEP {
        frames.push(plain(&texture(&format!("particle/sweep_{i}"))?)?);
    }
    let (sheet, side) = strip(&frames)?;
    files.push(("textures/flint/particle/sweep_attack.png".into(), sheet.encode_png()));
    files.push(("particles/flint_sweep_attack.json".into(), text(sweep(side))));
    // `CritParticle.DamageIndicatorProvider`, `CritParticle.MagicProvider`.
    let damage = Spark { name: "damage_indicator", picture: "damage", up: true, ticks: "20", tint: [1.0, 1.0, 1.0] };
    let enchanted = Spark { name: "enchanted_hit", picture: "enchanted_hit", up: false, ticks: "math.max(1, math.floor(6 / math.random(0.6, 1.4)))", tint: [0.3, 0.8, 1.0] };
    for s in [damage, enchanted] {
        let img = plain(&texture(&format!("particle/{}", s.picture))?)?;
        files.push((format!("textures/flint/particle/{}.png", s.name), img.encode_png()));
        files.push((format!("particles/flint_{}.json", s.name), text(s.effect(img.w, img.h))));
    }
    let mut missing = Vec::new();
    let mut add = |what: &'static str, made: Result<Files, String>| {
        let fine = made.is_ok();
        match made {
            Ok(more) => files.extend(more),
            Err(e) => missing.push((what, e)),
        }
        fine
    };
    let parts = Parts {
        stands: add("armor stands", mobs::armor_stand(from)),
        border: add("world border", border::files(from)),
        sounds: add("sounds of a blow", sounds::files(from)),
    };
    add("illusioner", mobs::illusioner(from));
    add("killer rabbit", mobs::killer_rabbit(from));
    add("spectral arrow", mobs::spectral_arrow(from));
    files.extend(crate::bedrock::hand::files().iter().cloned());
    files.push(("pack_icon.png".into(), include_bytes!("../../docs/logo/flint-icon-512.png").to_vec()));
    let pack = BedrockPack::seal("Java's look (Flint)", "Makes the game look as it does on Java Edition, whose rules this server plays by", &files);
    Ok(Made { pack, parts, missing })
}

/// A picture as plain RGBA (some of Mojang's have a palette).
fn plain(png: &[u8]) -> Result<Image, String> {
    Image::decode_png(png)
}

/// Pictures of one size under each other, and that size.
fn strip(frames: &[Image]) -> Result<(Image, u32), String> {
    let side = frames.first().map_or(0, |f| f.w);
    if side == 0 || frames.iter().any(|f| (f.w, f.h) != (side, side)) {
        return Err("the sweep's pictures are not of one size".into());
    }
    let mut sheet = Image::new(side, side * frames.len() as u32);
    for (i, f) in frames.iter().enumerate() {
        sheet.blit(f, [0, 0, side, side], [0, i as u32 * side, side, side], false);
    }
    Ok((sheet, side))
}

fn text(v: serde_json::Value) -> Vec<u8> {
    v.to_string().into_bytes()
}

/// `AttackSweepParticle`: 4 ticks, two blocks wide, somewhere between grey and white, as
/// bright in the dark.
fn sweep(side: u32) -> serde_json::Value {
    let seconds = 0.2;
    effect(
        "sweep_attack",
        "sweep_attack",
        json!({
            "minecraft:emitter_rate_instant": { "num_particles": 1 },
            "minecraft:emitter_lifetime_once": { "active_time": seconds },
            "minecraft:emitter_shape_point": {},
            "minecraft:particle_lifetime_expression": { "max_lifetime": seconds },
            "minecraft:particle_initial_speed": 0,
            "minecraft:particle_motion_dynamic": {},
            "minecraft:particle_appearance_billboard": {
                "size": [1, 1],
                "facing_camera_mode": "rotate_xyz",
                "uv": {
                    "texture_width": side,
                    "texture_height": side * SWEEP as u32,
                    "flipbook": { "base_UV": [0, 0], "size_UV": [side, side], "step_UV": [0, side], "max_frame": SWEEP, "stretch_to_lifetime": true },
                },
            },
            "minecraft:particle_appearance_tinting": {
                "color": { "interpolant": "variable.particle_random_1", "gradient": { "0.0": "#FF666666", "1.0": "#FFFFFFFF" } },
            },
        }),
    )
}

/// One of the sparks that fly off what was hit (`CritParticle`): fast at first, slowed by 0.7
/// a tick, falling a little, redder by the tick.
struct Spark {
    name: &'static str,
    picture: &'static str,
    /// Thrown upwards (the hearts), or any way (the sparkles).
    up: bool,
    /// How long it lives, in ticks (Molang).
    ticks: &'static str,
    tint: [f64; 3],
}

impl Spark {
    fn effect(&self, w: u32, h: u32) -> serde_json::Value {
        // Java: 0.4 blocks a tick for each 1 of speed; 0.02 blocks a tick² down; v x 0.7.
        let (speed, direction) = if self.up { (json!(8), json!(["math.random(-0.2, 0.2)", 1, "math.random(-0.2, 0.2)"])) } else { (json!("math.random(1, 4)"), json!(["math.random(-1, 1)", "math.random(-1, 1)", "math.random(-1, 1)"])) };
        let drag = -(0.7f64.ln()) * 20.0;
        // Between 0.6 and 0.9 grey; green keeps 0.96 of itself each tick, blue 0.9.
        let tint = |c: usize, keeps: f64| format!("(0.6 + 0.3 * variable.particle_random_1) * {} * math.pow({keeps}, variable.particle_age * 20)", self.tint[c]);
        effect(
            self.name,
            self.name,
            json!({
                "minecraft:emitter_rate_instant": { "num_particles": 1 },
                "minecraft:emitter_lifetime_once": { "active_time": 1 },
                "minecraft:emitter_shape_point": { "direction": direction },
                "minecraft:particle_lifetime_expression": { "max_lifetime": format!("({}) / 20", self.ticks) },
                "minecraft:particle_initial_speed": speed,
                "minecraft:particle_motion_dynamic": { "linear_acceleration": [0, -8, 0], "linear_drag_coefficient": (drag * 100.0).round() / 100.0 },
                "minecraft:particle_appearance_billboard": {
                    "size": ["0.075 * (1 + variable.particle_random_2)", "0.075 * (1 + variable.particle_random_2)"],
                    "facing_camera_mode": "rotate_xyz",
                    "uv": { "texture_width": w, "texture_height": h, "uv": [0, 0], "uv_size": [w, h] },
                },
                "minecraft:particle_appearance_lighting": {},
                "minecraft:particle_appearance_tinting": { "color": [tint(0, 1.0), tint(1, 0.96), tint(2, 0.9), 1] },
            }),
        )
    }
}

/// A particle file around its components.
fn effect(name: &str, picture: &str, components: serde_json::Value) -> serde_json::Value {
    json!({
        "format_version": "1.10.0",
        "particle_effect": {
            "description": {
                "identifier": format!("flint:{name}"),
                "basic_render_parameters": { "material": "particles_alpha", "texture": format!("textures/flint/particle/{picture}") },
            },
            "components": components,
        },
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A pack with made-up pictures of the right sizes.
    pub fn pack() -> BedrockPack {
        let texture = |id: &str| {
            let (w, h) = match id {
                "misc/forcefield" => (16, 16),
                _ if id.starts_with("particle/sweep") => (32, 32),
                _ if id.starts_with("particle/") => (8, 8),
                _ if id.contains("hotbar") => (18, 18),
                _ if id.ends_with("full") => (16, 16),
                _ => (16, 4),
            };
            let mut img = Image::new(w, h);
            img.set(0, 0, [id.len() as u8, 9, 9, 255]);
            Ok(img.encode_png())
        };
        let made = build(&Sources { texture: &texture, sample: &sample, sound: &|name, _| Ok(name.as_bytes().to_vec()) }, true).unwrap();
        assert_eq!(made.parts, Parts { stands: true, border: true, sounds: true });
        assert_eq!(made.missing, []);
        made.pack
    }

    /// As much of Mojang's definitions as is looked at.
    fn sample(path: &str) -> Result<serde_json::Value, String> {
        let entity = |id: &str, more: serde_json::Value| {
            let mut about = json!({ "identifier": id, "textures": {}, "geometry": {}, "animations": {}, "render_controllers": ["controller.render.own"] });
            for (k, v) in more.as_object().unwrap() {
                about[k] = v.clone();
            }
            json!({ "format_version": "1.10.0", "minecraft:client_entity": { "description": about } })
        };
        Ok(match path.strip_prefix("resource_pack/").unwrap() {
            "entity/arrow.entity.json" => entity("minecraft:arrow", json!({})),
            "entity/rabbit.entity.json" => entity("minecraft:rabbit", json!({})),
            "entity/evocation_illager.entity.json" => entity("minecraft:evocation_illager", json!({ "scripts": { "animate": ["controller_general", "controller_move"] } })),
            "models/entity/evoker.geo.json" => json!({ "format_version": "1.8.0", "geometry.evoker.v1.8": { "bones": [{ "name": "head" }] } }),
            "models/entity/armor_stand.geo.json" => json!({ "format_version": "1.12.0", "minecraft:geometry": [{ "bones": [{ "name": "baseplate" }, { "name": "waist", "parent": "baseplate" }] }] }),
            other => return Err(format!("no {other}")),
        })
    }

    #[test]
    fn entities_are_mojangs_with_a_second_look() {
        let files = crate::plugin::zip::read(&pack().zip);
        for (path, controller) in [("arrow", "spectral_arrow"), ("rabbit", "killer_rabbit"), ("evocation_illager", "illusioner")] {
            let v = json_of(&files, &format!("entity/{path}.entity.json"));
            let about = &v["minecraft:client_entity"]["description"];
            let own = format!("controller.render.flint.{controller}");
            assert_eq!(about["render_controllers"], json!([{ "controller.render.own": "!query.is_bribed" }, { &own: "query.is_bribed" }]));
            // Every picture its controller asks for is named by the entity, and in the pack.
            let drawn = json_of(&files, &format!("render_controllers/flint_{controller}.json"))["render_controllers"][&own].to_string();
            let textures = about["textures"].as_object().unwrap();
            assert_eq!(drawn.matches("Texture.").count(), textures.len(), "{drawn}");
            for (name, picture) in textures {
                assert!(drawn.contains(&format!("Texture.{name}")), "{name}");
                file(&files, &format!("{}.png", picture.as_str().unwrap()));
            }
        }
        let evoker = json_of(&files, "entity/evocation_illager.entity.json");
        assert_eq!(evoker["minecraft:client_entity"]["description"]["scripts"]["animate"], json!([{ "controller_general": "!query.is_bribed" }, "controller_move", { "flint_general": "query.is_bribed" }]));
        let stand = json_of(&files, "models/entity/armor_stand.geo.json");
        assert!(stand["minecraft:geometry"][0]["bones"][1].get("parent").is_none());
    }

    /// The empty slot shows a hand only where anything goes into it.
    #[test]
    fn the_off_hands_slot_shows_a_hand() {
        let slot = Image::decode_png(file(&crate::plugin::zip::read(&pack().zip), OFFHAND_SLOT)).unwrap();
        assert_eq!((slot.w, slot.h), (16, 16));
    }

    #[test]
    fn what_cannot_be_fetched_is_left_out() {
        let png = Image::new(32, 32).encode_png();
        let texture = |id: &str| if id.starts_with("misc") || id.starts_with("entity") { Err("gone".into()) } else { Ok(png.clone()) };
        let made = build(&Sources { texture: &texture, sample: &|_| Err("gone".into()), sound: &|_, _| Err("gone".into()) }, false).unwrap();
        assert_eq!(made.parts, Parts::default());
        // Each is named with the reason, for the log and to be asked for again.
        assert_eq!(made.missing.len(), 6);
        assert!(made.missing.contains(&("killer rabbit", "gone".into())), "{:?}", made.missing);
        assert!(crate::plugin::zip::read(&made.pack.zip).iter().all(|(n, _)| !n.starts_with("entity") && !n.contains("border") && !n.contains("sound") && n != OFFHAND_SLOT));
    }

    #[test]
    fn the_borders_pieces_and_the_blows_sounds_are_in_it() {
        let files = crate::plugin::zip::read(&pack().zip);
        for moves in [border::Moves::Still, border::Moves::Grows, border::Moves::Shrinks] {
            for (axis, slim) in [(0, false), (2, true)] {
                let id = border::piece(moves, axis, 3, slim);
                assert_eq!(json_of(&files, &format!("particles/{}.json", id.replace(':', "_")))["particle_effect"]["description"]["identifier"], id);
            }
        }
        let sounds = json_of(&files, "sounds/sound_definitions.json");
        let own = sounds::sound("minecraft:entity.player.attack.sweep").unwrap();
        for s in sounds["sound_definitions"][&own]["sounds"].as_array().unwrap() {
            file(&files, &format!("{}.ogg", s["name"].as_str().unwrap()));
        }
        assert_eq!(sounds["sound_definitions"][&own]["sounds"].as_array().unwrap().len(), 7);
        assert_eq!(sounds["sound_definitions"]["game.player.attack.strong"]["sounds"][0]["volume"], 0.0);
        assert_eq!(sounds::sound("entity.player.hurt"), None);
    }

    fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
        &files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1
    }

    fn json_of(files: &[(String, Vec<u8>)], name: &str) -> serde_json::Value {
        serde_json::from_slice(file(files, name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn the_pack_holds_what_its_files_name() {
        let pack = pack();
        let files = crate::plugin::zip::read(&pack.zip);
        assert_eq!(json_of(&files, "manifest.json")["header"]["uuid"], pack.id.to_string());
        // Every picture that a file asks for is there.
        let mut asked = 0;
        for (name, data) in files.iter().filter(|(n, _)| n.ends_with(".json")) {
            let v: serde_json::Value = serde_json::from_slice(data).unwrap_or_else(|e| panic!("{name}: {e}"));
            let mut todo = vec![&v];
            while let Some(v) = todo.pop() {
                match v {
                    serde_json::Value::Object(o) => {
                        if let Some(t) = o.get("texture").and_then(|t| t.as_str()) {
                            assert!(file(&files, &format!("{t}.png")).starts_with(b"\x89PNG"), "{name}: {t}");
                            asked += 1;
                        }
                        todo.extend(o.values());
                    }
                    serde_json::Value::Array(a) => todo.extend(a),
                    _ => {}
                }
            }
        }
        assert_eq!(asked, SWORD.len() + 3 + 3 * 2 * 5 * 2);
        // The files the game's own list must be told of.
        for f in json_of(&files, "ui/_ui_defs.json")["ui_defs"].as_array().unwrap() {
            file(&files, f.as_str().unwrap());
        }
        let sheet = Image::decode_png(file(&files, "textures/flint/particle/sweep_attack.png")).unwrap();
        assert_eq!((sheet.w, sheet.h), (32, 32 * 8));
        assert_eq!(sheet.get(0, 32)[1], 9, "the second picture stands under the first");
        // The same pictures give the same pack, so nobody downloads it twice.
        assert_eq!(self::pack().sha256, pack.sha256);
    }

    #[test]
    fn particles_the_pack_adds_are_in_it() {
        let files = crate::plugin::zip::read(&pack().zip);
        let mut named = 0;
        for ty in 0..crate::game::particle::NAMES.len() as u16 {
            let Some(id) = particle(ty) else { continue };
            named += 1;
            let v = json_of(&files, &format!("particles/{}.json", id.replace(':', "_")));
            assert_eq!(v["particle_effect"]["description"]["identifier"], id);
        }
        assert_eq!(named, 3);
    }

    #[test]
    fn the_indicators_texts_carry_the_marks_its_file_looks_for() {
        let ui = FILES[1].1;
        let filling = Meter::Filling { columns: 7, rows: 8 };
        for (meter, hotbar, mark, steps) in [(filling, false, "flint:sword:crosshair:", "7"), (filling, true, "flint:sword:hotbar:", "8"), (Meter::Ready, false, "flint:sword:ready:", "")] {
            assert!(ui.contains(&format!("\"$mark\": \"{mark}\"")), "{mark}");
            assert_eq!(sword_text(meter, hotbar).strip_prefix(mark), Some(steps));
        }
        for text in [sword_text(Meter::Off, false), sword_text(Meter::Ready, true)] {
            assert!(!["crosshair:", "hotbar:", "ready:"].iter().any(|m| text.contains(m)), "{text}");
        }
    }
}
