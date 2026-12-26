//! What plugins have to play and to hang up: songs for jukeboxes, calls for goat horns and
//! paintings (`content.songs`, `content.horns` and `content.paintings` in the plugin API).
//!
//! The game reads all three from data packs, so a plugin's become files of its pack, as its
//! enchantments do. From there on they are what any data pack's are: Java clients are told of
//! them as they join, and have the paintings' pictures from the resource pack.
//!
//! Bedrock's game knows its own discs, horns and paintings only. It is sent the sound by its
//! name in the pack (`Fx::Record`), and a painting there is the largest of its own that fits,
//! with an actor over it that wears the picture (`bedrock::conn::decor`): the painting takes
//! the clicks and blows, the picture is what players see.

use super::content::{self, JavaFiles, name_problem, split};
use super::item_looks::shape::{self, Files};
use super::languages::Names;
use super::{CustomHorn, CustomPainting, CustomSong, CustomSound};
use crate::game::blockfx::tables;
use crate::game::item::ItemStack;
use crate::nbt::Tag;
use crate::text::Text;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The most of each kind one plugin can have.
const MOST: usize = 256;
const MAX_PICTURE_BYTES: usize = 2 << 20;
const MAX_PICTURE_SIDE: u32 = 1024;
const MAX_BLOCKS: u8 = 16;
/// How far a jukebox is heard.
pub const JUKEBOX_RANGE: u32 = 64;
/// The paintings' numbers among Bedrock's kinds of actors, above those of mobs' shapes.
const FIRST_RID: i32 = 16_384;

/// One painting of a plugin's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Painting {
    /// `gems:dawn`.
    pub id: String,
    /// The actor that shows it to Bedrock players.
    pub actor: String,
    pub rid: i32,
    /// In blocks.
    pub size: (u8, u8),
    /// The game's own painting items turn into it too.
    pub common: bool,
    /// A data pack hangs it up, and Java's game has the picture from a pack that goes with it.
    of_pack: bool,
    picture: Vec<u8>,
}

impl Painting {
    /// Once its picture is in the packs.
    pub fn packed(&mut self) {
        self.picture = Vec::new();
    }
}

/// What one plugin declares of all three.
#[derive(Default)]
pub struct Arts {
    pub songs: Vec<CustomSong>,
    pub horns: Vec<CustomHorn>,
    pub paintings: Vec<CustomPainting>,
}

impl Arts {
    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.horns.is_empty() && self.paintings.is_empty()
    }
}

/// What becomes of them.
#[derive(Default)]
pub struct Made {
    /// The data pack files, by their paths.
    pub files: Vec<(String, Value)>,
    pub paintings: Vec<Painting>,
    /// How far away plugins' sounds are heard as songs and calls, in blocks, by their ids.
    pub far: BTreeMap<String, u32>,
}

/// How long plugins' sounds take, in seconds: the longest recording of each, by its id.
pub fn lengths(plugin: &str, sounds: &[CustomSound], out: &mut BTreeMap<String, f32>) {
    for s in sounds {
        if let Some(longest) = s.files.iter().filter_map(|f| length(f)).reduce(f32::max) {
            out.entry(format!("{plugin}:{}", s.name)).or_insert(longest);
        }
    }
}

/// How long an Ogg Vorbis recording takes, in seconds: its last page says how many samples have
/// gone by, its first how many there are to a second.
fn length(file: &[u8]) -> Option<f32> {
    let head = file.windows(7).position(|w| w == b"\x01vorbis")?;
    let rate = u32::from_le_bytes(file.get(head + 12..head + 16)?.try_into().ok()?);
    let last = file.windows(4).rposition(|w| w == b"OggS")?;
    let samples = i64::from_le_bytes(file.get(last + 6..last + 14)?.try_into().ok()?);
    (rate > 0 && samples > 0).then(|| (samples as f64 / rate as f64) as f32)
}

/// Make one plugin's. `notes` gets a line for each one that is left out.
pub fn make(plugin: &str, arts: Arts, lengths: &BTreeMap<String, f32>, names: &Names, notes: &mut Vec<String>) -> Made {
    let mut made = Made::default();
    // The paths of what is there, for whatever is declared twice.
    let mut there = std::collections::BTreeSet::new();
    let mut leave_out = |kind: &str, count: usize, name: &str, path: &str, why: Option<String>| {
        let why = why
            .or_else(|| (count >= MOST).then(|| format!("a plugin has at most {MOST}")))
            .or_else(|| there.contains(path).then(|| "there is another one of that name".to_string()));
        match why {
            Some(why) => notes.push(format!("the {kind} {plugin}:{name} is left out: {why}")),
            None => {
                there.insert(path.to_string());
                return false;
            }
        }
        true
    };
    for (i, s) in arts.songs.into_iter().enumerate() {
        let path = format!("{plugin}/jukebox_song/{}.json", s.name);
        let sound = own_id(plugin, &s.sound);
        let seconds = s.seconds.or_else(|| lengths.get(&sound).copied());
        let why = name_problem(&s.name).or_else(|| title_problem(&s.title)).or_else(|| match seconds {
            None => Some(format!("it does not say how long it is, and Flint cannot tell of {sound}")),
            Some(n) => (!(n > 0.0 && n <= 86_400.0)).then(|| format!("{n} is no number of seconds it could play")),
        });
        let why = why.or_else(|| sound_problem(&sound));
        if leave_out("song", i, &s.name, &path, why) {
            continue;
        }
        let title = names.shown_json("song", &format!("{plugin}:{}", s.name), &s.title);
        let file = json!({"sound_event": {"sound_id": sound}, "description": title, "length_in_seconds": seconds, "comparator_output": s.comparator.min(15)});
        made.files.push((path, file));
        carries(&mut made.far, sound, JUKEBOX_RANGE);
    }
    for (i, h) in arts.horns.into_iter().enumerate() {
        let path = format!("{plugin}/instrument/{}.json", h.name);
        let sound = own_id(plugin, &h.sound);
        let why = name_problem(&h.name).or_else(|| title_problem(&h.title)).or_else(|| sound_problem(&sound)).or_else(|| {
            let bad =
                |what: &str, n: f32, least: f32, most: f32| (!(least..=most).contains(&n)).then(|| format!("its {what} of {n} is not from {least} to {most}"));
            bad("seconds", h.seconds, 0.05, 600.0).or_else(|| bad("range", h.range, 1.0, 1024.0))
        });
        if leave_out("horn", i, &h.name, &path, why) {
            continue;
        }
        let title = names.shown_json("horn", &format!("{plugin}:{}", h.name), &h.title);
        made.files.push((path, json!({"sound_event": {"sound_id": sound}, "use_duration": h.seconds, "range": h.range, "description": title})));
        carries(&mut made.far, sound, h.range.ceil() as u32);
    }
    // (Java's creative inventory has a horn for each in this tag. Goats go by others.)
    let horns: Vec<String> =
        made.files.iter().filter_map(|(path, _)| Some(format!("{plugin}:{}", path.split_once("/instrument/")?.1.strip_suffix(".json")?))).collect();
    if !horns.is_empty() {
        made.files.push(("minecraft/tags/instrument/goat_horns.json".into(), json!({"values": horns})));
    }
    let mut common = Vec::new();
    for (i, p) in arts.paintings.into_iter().enumerate() {
        let path = format!("{plugin}/painting_variant/{}.json", p.name);
        if leave_out("painting", i, &p.name, &path, painting_problem(&p)) {
            continue;
        }
        let id = format!("{plugin}:{}", p.name);
        let mut file = json!({"asset_id": id, "width": p.width, "height": p.height});
        // (In the colours the game's have.)
        let line = |text: Value, color: &str| match text {
            Value::Object(mut o) => {
                o.insert("color".into(), color.into());
                Value::Object(o)
            }
            text => json!({"text": text, "color": color}),
        };
        if let Some(title) = p.title.as_ref().filter(|t| !t.is_empty()) {
            file["title"] = line(names.shown_json("painting", &id, title), "yellow");
        }
        if let Some(author) = p.author.as_ref().filter(|a| !a.is_empty()) {
            file["author"] = line(author.as_str().into(), "gray");
        }
        if p.common {
            common.push(id.clone());
        }
        made.files.push((path, file));
        let actor = format!("{plugin}:painting_{}", p.name);
        made.paintings.push(Painting { id, actor, rid: 0, size: (p.width, p.height), common: p.common, of_pack: false, picture: p.picture });
    }
    if !common.is_empty() {
        made.files.push(("minecraft/tags/painting_variant/placeable.json".into(), json!({"values": common})));
    }
    made
}

/// A sound's or a song's id as the plugin means it: a name alone is one of its own.
pub fn own_id(plugin: &str, name: &str) -> String {
    if name.contains(':') { name.to_string() } else { format!("{plugin}:{name}") }
}

fn sound_problem(id: &str) -> Option<String> {
    let of = |s: &str, more: &str| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b) || more.as_bytes().contains(&b))
    };
    let good = id.split_once(':').is_some_and(|(space, name)| of(space, "") && of(name, "/"));
    (!good).then(|| format!("\"{id}\" is no sound's id"))
}

fn title_problem(title: &str) -> Option<String> {
    let good = !title.trim().is_empty() && title.chars().count() <= 128 && !title.chars().any(char::is_control);
    (!good).then(|| "its title must be 1 to 128 characters on one line".into())
}

fn painting_problem(p: &CustomPainting) -> Option<String> {
    let blocks = 1..=MAX_BLOCKS;
    if let Some(why) = name_problem(&p.name).or_else(|| [&p.title, &p.author].into_iter().flatten().filter(|t| !t.is_empty()).find_map(|t| title_problem(t))) {
        return Some(why);
    }
    if !blocks.contains(&p.width) || !blocks.contains(&p.height) {
        return Some(format!("it is {} by {} blocks: each must be 1 to {MAX_BLOCKS}", p.width, p.height));
    }
    if p.picture.len() > MAX_PICTURE_BYTES {
        return Some(format!("its picture is larger than {} MiB", MAX_PICTURE_BYTES >> 20));
    }
    let Ok(picture) = crate::skin::image::Image::decode_png(&p.picture) else {
        return Some(format!("its picture is not a PNG file that can be read, of up to {MAX_PICTURE_SIDE} pixels on a side"));
    };
    let (w, h) = (picture.w, picture.h);
    (w * p.height as u32 != h * p.width as u32).then(|| format!("its picture is {w}x{h}, which does not have the shape of {} by {} blocks", p.width, p.height))
}

/// A sound has to be heard that far.
fn carries(far: &mut BTreeMap<String, u32>, sound: String, blocks: u32) {
    let most = far.entry(sound).or_default();
    *most = blocks.max(*most);
}

/// Paintings that data packs bring, if a resource pack among the plugins has their pictures. To Java's game that is all it takes;
/// for Bedrock's they are made here like plugins' own. `java`: the files of Java's pack.
pub fn of_packs(java: &BTreeMap<String, Vec<u8>>) -> Vec<Painting> {
    if !java.keys().any(|path| path.split('/').nth(3) == Some("painting")) {
        return Vec::new();
    }
    let files = Files::of(java, &|_| None);
    let all = crate::data::java_registry("painting_variant").iter();
    all.filter_map(|id| of_pack(id, &super::coats::of_a_pack("painting_variant", id, &["asset_id", "width", "height"])?, &files)).collect()
}

/// One of them, by its data pack's file.
fn of_pack(id: &str, about: &Value, files: &Files) -> Option<Painting> {
    let asset = shape::full(about["asset_id"].as_str()?);
    let (space, path) = asset.split_once(':')?;
    let blocks = |side: &str| about[side].as_u64().and_then(|n| u8::try_from(n).ok()).filter(|n| (1..=MAX_BLOCKS).contains(n));
    let size = (blocks("width")?, blocks("height")?);
    let picture = files.picture(&format!("{space}:painting/{path}"))?.encode_png();
    let (ns, name) = id.split_once(':').unwrap_or(("flint", id));
    let actor = format!("{ns}:painting_{}", name.replace('/', "__"));
    // (Taken off the wall it is an item like any other painting, as in Java.)
    Some(Painting { id: id.to_string(), actor, rid: 0, size, common: true, of_pack: true, picture })
}

/// All plugins' paintings, by id, with a kind of actor for each. `taken`: whether something else
/// goes by a name.
pub fn settle(mut paintings: Vec<Painting>, taken: impl Fn(&str) -> bool) -> Vec<Painting> {
    paintings.sort_by(|a, b| a.id.cmp(&b.id));
    for (k, p) in paintings.iter_mut().enumerate() {
        p.rid = FIRST_RID + k as i32;
        while taken(&p.actor) {
            p.actor.push('_');
        }
    }
    paintings
}

impl Painting {
    /// The item that becomes this painting and no other.
    pub fn stack(&self) -> ItemStack {
        let mut s = ItemStack::new(crate::data::items::item_id("painting").unwrap_or(0), 1);
        s.set_component("painting/variant", Tag::String(self.id.clone()));
        s
    }
}

/// The paintings' part of the Java pack.
pub fn java_files(paintings: &[Painting], out: &mut impl JavaFiles) {
    for p in paintings.iter().filter(|p| !p.of_pack) {
        let (ns, name) = split(&p.id);
        out.file(&format!("assets/{ns}/textures/painting/{name}.png"), &p.picture);
    }
}

/// The paintings' part of the Bedrock pack: an actor for each, a flat box with the picture on
/// its front and the picture's edge round its sides. It is a little larger all round than the
/// game's painting behind it, which it hides.
pub fn bedrock_files(paintings: &[Painting], files: &mut Vec<(String, Vec<u8>)>) {
    for p in paintings {
        // (A pack may call its own like the game's, `minecraft:dawn`, which is `dawn` here.)
        let (ns, name) = p.id.split_once(':').unwrap_or(("flint", &p.id));
        let name = name.replace('/', "__");
        let (file, geometry) = (format!("{ns}_{name}"), format!("geometry.flint.painting.{ns}.{name}"));
        let (w, h) = (p.size.0 as f32 * 16.0, p.size.1 as f32 * 16.0);
        let edge = |uv: [f32; 2], size: [f32; 2]| json!({"uv": uv, "uv_size": size});
        let geo = json!({
            "format_version": "1.12.0",
            "minecraft:geometry": [{
                "description": {
                    "identifier": geometry,
                    "texture_width": w,
                    "texture_height": h,
                    "visible_bounds_width": w.max(h) / 16.0 + 2.0,
                    "visible_bounds_height": h / 16.0 + 2.0,
                    "visible_bounds_offset": [0, h / 32.0, 0],
                },
                "bones": [{
                    "name": "painting",
                    "pivot": [0, 0, 0],
                    "cubes": [{
                        "origin": [-w / 2.0, 0, -0.5],
                        "size": [w, h, 1],
                        "inflate": 0.1,
                        "uv": {
                            "north": edge([0.0, 0.0], [w, h]),
                            "east": edge([0.0, 0.0], [1.0, h]),
                            "west": edge([w - 1.0, 0.0], [1.0, h]),
                            "up": edge([0.0, 0.0], [w, 1.0]),
                            "down": edge([0.0, h - 1.0], [w, 1.0]),
                        },
                    }],
                }],
            }],
        });
        let entity = json!({
            "format_version": "1.10.0",
            "minecraft:client_entity": {
                "description": {
                    "identifier": p.actor,
                    "materials": { "default": "entity_alphatest" },
                    "textures": { "default": format!("textures/painting/flint/{file}") },
                    "geometry": { "default": geometry },
                    "render_controllers": ["controller.render.default"],
                }
            }
        });
        let bytes = |v: &Value| serde_json::to_vec(v).unwrap_or_default();
        files.push((format!("textures/painting/flint/{file}.png"), p.picture.clone()));
        files.push((format!("models/entity/flint_painting_{file}.geo.json"), bytes(&geo)));
        files.push((format!("entity/flint_painting_{file}.entity.json"), bytes(&entity)));
    }
}

/// What Bedrock players read under the name of a painting, a horn or a disc that their game does
/// not know. Java's game says the same by itself.
pub fn bedrock_lines(s: &ItemStack) -> Vec<String> {
    let grey = |text: &Text| format!("§r§7{}", text.to_bedrock());
    let mut lines = Vec::new();
    let of_its_own = s.component("jukebox_playable").is_some() || content::get().and_then(|c| c.of(s)).is_some();
    if let Some(song) = of_its_own.then(|| tables::song(tables::song_of(s)?)).flatten() {
        lines.push(match &song.title {
            Some(title) => grey(title),
            None => format!("§r§7{}", song.bedrock_name()),
        });
    }
    match s.info().name {
        "goat_horn" => lines.extend(tables::horn_of(s).and_then(|h| h.title.as_ref().map(grey))),
        "painting" => {
            // (The game's own say nothing of themselves there either.)
            let Some(id) = s.component("painting/variant").and_then(Tag::as_str).map(|id| id.strip_prefix("minecraft:").unwrap_or(id)) else {
                return lines;
            };
            let Some(file) = super::coats::of_a_pack("painting_variant", id, &["asset_id", "width", "height"]) else { return lines };
            let text = |key: &str| file.get(key).map(|t| Text(crate::game::predicate::json_tag(t)));
            // (Which have their colours in the file.)
            lines.extend(["title", "author"].into_iter().filter_map(text).map(|t| format!("§r{}", t.to_bedrock())));
            lines.push(format!("§r{}x{}", file["width"], file["height"]));
        }
        _ => {}
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::image::Image;

    fn png(w: u32, h: u32) -> Vec<u8> {
        Image::new(w, h).encode_png()
    }

    fn song(name: &str, sound: &str, seconds: Option<f32>) -> CustomSong {
        CustomSong { name: name.into(), sound: sound.into(), title: "Flint - Hum".into(), seconds, comparator: 20 }
    }

    fn painting(name: &str, (w, h): (u32, u32), (width, height): (u8, u8)) -> CustomPainting {
        CustomPainting { name: name.into(), picture: png(w, h), width, height, title: Some("Dawn".into()), author: None, common: name == "spark" }
    }

    #[test]
    fn a_recording_says_how_long_it_is() {
        let waltz = include_bytes!("../../plugin-sdk/examples/gallery/assets/waltz.ogg");
        assert!((length(waltz).unwrap() - 18.68).abs() < 0.01);
        assert_eq!(length(b"OggS and no more"), None);
        let mut all = BTreeMap::new();
        let sound = |files| CustomSound { name: "hum".into(), files, subtitle: None, range: None, category: super::super::SoundCategory::Record, long: true };
        lengths("fl", &[sound(vec![include_bytes!("../../plugin-sdk/examples/gallery/assets/muster.ogg").to_vec(), waltz.to_vec()])], &mut all);
        assert!((all["fl:hum"] - 18.68).abs() < 0.01, "the longest one");
    }

    /// Songs, horns and paintings become a data pack's files; those with something wrong are
    /// left out and the owner is told.
    #[test]
    fn they_become_a_data_packs_files() {
        let horn =
            |name: &str, seconds: f32| CustomHorn { name: name.into(), sound: "minecraft:entity.wolf.howl".into(), title: "Call".into(), seconds, range: 99.5 };
        let arts = Arts {
            songs: vec![
                song("hum", "hum", None),
                song("cat", "minecraft:music_disc.cat", Some(9.5)),
                song("lost", "minecraft:music_disc.cat", None),
                song("hum", "hum", None),
            ],
            horns: vec![horn("call", 2.0), horn("never", 0.0)],
            paintings: vec![
                painting("dawn", (64, 32), (4, 2)),
                painting("spark", (16, 16), (1, 1)),
                painting("odd", (32, 32), (4, 2)),
                painting("huge", (16, 16), (17, 17)),
            ],
        };
        let texts = super::super::languages::read(
            "fl",
            vec![super::super::LanguageTexts { language: "de_de".into(), texts: r#"{"song.hum": "Summen"}"#.into() }],
            &mut Vec::new(),
        );
        let names = Names::new(vec![("fl".into(), std::sync::Arc::new(texts))]);
        let mut notes = Vec::new();
        let made = make("fl", arts, &BTreeMap::from([("fl:hum".to_string(), 12.5)]), &names, &mut notes);
        let files: BTreeMap<&str, &Value> = made.files.iter().map(|(p, v)| (p.as_str(), v)).collect();
        let hum = json!({"sound_event": {"sound_id": "fl:hum"}, "description": {"translate": "song.fl.hum", "fallback": "Flint - Hum"}, "length_in_seconds": 12.5, "comparator_output": 15});
        assert_eq!(files["fl/jukebox_song/hum.json"], &hum);
        assert_eq!(files["fl/jukebox_song/cat.json"]["length_in_seconds"], 9.5);
        assert_eq!(
            files["fl/instrument/call.json"],
            &json!({"sound_event": {"sound_id": "minecraft:entity.wolf.howl"}, "use_duration": 2.0, "range": 99.5, "description": "Call"})
        );
        assert_eq!(
            files["fl/painting_variant/dawn.json"],
            &json!({"asset_id": "fl:dawn", "width": 4, "height": 2, "title": {"text": "Dawn", "color": "yellow"}})
        );
        assert_eq!(files["minecraft/tags/painting_variant/placeable.json"], &json!({"values": ["fl:spark"]}));
        assert_eq!(files["minecraft/tags/instrument/goat_horns.json"], &json!({"values": ["fl:call"]}));
        assert_eq!(files.len(), 7, "{:?}", files.keys());
        assert_eq!(made.far, BTreeMap::from([("fl:hum".into(), 64), ("minecraft:music_disc.cat".into(), 64), ("minecraft:entity.wolf.howl".into(), 100)]));
        let left_out: Vec<&str> = notes.iter().map(|n| n.split(" is left out").next().unwrap()).collect();
        assert_eq!(left_out, ["the song fl:lost", "the song fl:hum", "the horn fl:never", "the painting fl:odd", "the painting fl:huge"]);

        // Each has a kind of actor of its own on Bedrock.
        let settled = settle(made.paintings, |name| name == "fl:painting_dawn");
        let kinds: Vec<_> = settled.iter().map(|p| (p.id.as_str(), p.actor.as_str(), p.rid)).collect();
        assert_eq!(kinds, [("fl:dawn", "fl:painting_dawn_", FIRST_RID), ("fl:spark", "fl:painting_spark", FIRST_RID + 1)]);
        let mut files = Vec::new();
        bedrock_files(&settled, &mut files);
        let geo: Value = serde_json::from_slice(&files.iter().find(|(p, _)| p == "models/entity/flint_painting_fl_dawn.geo.json").unwrap().1).unwrap();
        let cube = &geo["minecraft:geometry"][0]["bones"][0]["cubes"][0];
        assert_eq!((&cube["origin"], &cube["size"]), (&json!([-32.0, 0, -0.5]), &json!([64.0, 32.0, 1])));
    }

    #[test]
    fn a_data_packs_painting_has_its_picture_from_the_pack_beside_it() {
        // (Java lays a picture of any shape over the whole of it.)
        let java = BTreeMap::from([("assets/fl/textures/painting/sea/calm.png".to_string(), png(64, 64))]);
        let files = Files::of(&java, &|_| None);
        let about = json!({"asset_id": "fl:sea/calm", "width": 4, "height": 2});
        let calm = of_pack("fl:sea/calm", &about, &files).unwrap();
        assert_eq!((calm.actor.as_str(), calm.size, calm.common), ("fl:painting_sea__calm", (4, 2), true));
        for wrong in [json!({"asset_id": "fl:calm", "width": 4, "height": 2}), json!({"asset_id": "fl:sea/calm", "width": 0, "height": 2}), json!({})] {
            assert!(of_pack("fl:calm", &wrong, &files).is_none(), "{wrong}");
        }
        // Bedrock's pack gets all of it, Java's has the picture already.
        struct NoFile;
        impl JavaFiles for NoFile {
            fn file(&mut self, name: &str, _: &[u8]) {
                panic!("{name}");
            }
        }
        let (settled, mut files) = (settle(vec![calm], |_| false), Vec::new());
        bedrock_files(&settled, &mut files);
        java_files(&settled, &mut NoFile);
        let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "textures/painting/flint/fl_sea__calm.png",
                "models/entity/flint_painting_fl_sea__calm.geo.json",
                "entity/flint_painting_fl_sea__calm.entity.json"
            ]
        );
    }
}
