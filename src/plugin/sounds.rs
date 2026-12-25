//! Sounds of a plugin's own: recordings that go into the packs Flint builds, under a name
//! that `play-sound`, `/playsound` and `/stopsound` take like any of the game's. A Java
//! client knows them by their id (`gems:chime`) from the pack's `sounds.json`, a Bedrock
//! client by a name with a dot (`gems.chime`) from `sound_definitions.json`.

use super::content::{JavaFiles, json, name_problem, split};
use super::{CustomSound, SoundCategory};
use crate::data::sounds::BlockSounds;

const MAX_SOUNDS: usize = 1024;
/// How many recordings one sound may choose from.
const MAX_FILES: usize = 16;
/// The largest recording, and all of them together: every player downloads them.
const MAX_FILE_BYTES: usize = 4 << 20;
const MAX_ALL_BYTES: usize = 64 << 20;
/// How far away the game's own sounds can be heard, in blocks.
const USUAL_RANGE: u32 = 16;
const MAX_RANGE: u32 = 256;

/// One plugin sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// `gems:chime`.
    pub id: String,
    /// What Bedrock calls it: `gems.chime`.
    pub bedrock: String,
    files: Vec<Vec<u8>>,
    subtitle: Option<String>,
    /// How far away it can be heard at volume 1, in blocks.
    pub range: u32,
    /// How far it is heard as a song or a horn's call, where that is further.
    pub far: Option<u32>,
    pub category: SoundCategory,
    long: bool,
}

impl Sound {
    /// Once its recordings are in the packs.
    pub fn packed(&mut self) {
        self.files = Vec::new();
    }
}

/// What Bedrock calls a sound that is heard further than usual: the distance is a part of the
/// sound there.
pub fn far_name(bedrock: &str) -> String {
    format!("{bedrock}.far")
}

/// The game's number for a category (Java's `SoundSource` order).
pub fn category(c: SoundCategory) -> u8 {
    match c {
        SoundCategory::Master => 0,
        SoundCategory::Music => 1,
        SoundCategory::Record => 2,
        SoundCategory::Weather => 3,
        SoundCategory::Block => 4,
        SoundCategory::Hostile => 5,
        SoundCategory::Neutral => 6,
        SoundCategory::Player => 7,
        SoundCategory::Ambient => 8,
        SoundCategory::Voice => 9,
        SoundCategory::Ui => 10,
    }
}

/// The category with this number.
pub fn numbered(n: u8) -> SoundCategory {
    const ALL: [SoundCategory; 11] = [
        SoundCategory::Master,
        SoundCategory::Music,
        SoundCategory::Record,
        SoundCategory::Weather,
        SoundCategory::Block,
        SoundCategory::Hostile,
        SoundCategory::Neutral,
        SoundCategory::Player,
        SoundCategory::Ambient,
        SoundCategory::Voice,
        SoundCategory::Ui,
    ];
    ALL.get(n as usize).copied().unwrap_or(SoundCategory::Master)
}

/// How many channels an Ogg Vorbis recording has, or why it is not one.
fn channels(file: &[u8]) -> Result<u8, String> {
    if !file.starts_with(b"OggS") {
        return Err("it is not an Ogg file".into());
    }
    // The first page holds the first packet alone, after the page's table of lengths.
    let table = *file.get(26).ok_or("it is cut short")? as usize;
    let head = file.get(27 + table..).unwrap_or_default();
    if head.starts_with(b"OpusHead") {
        return Err("it is an Opus recording, and the games only play Vorbis (ffmpeg -i in.ogg -c:a libvorbis -ac 1 out.ogg)".into());
    }
    if !head.starts_with(b"\x01vorbis") {
        return Err("it is not an Ogg Vorbis recording".into());
    }
    match head.get(11) {
        Some(&n @ 1..=2) => Ok(n),
        Some(n) => Err(format!("it has {n} channels: the games play one or two")),
        None => Err("it is cut short".into()),
    }
}

/// What is wrong with a sound a plugin declared, if anything.
fn problem(s: &CustomSound) -> Option<String> {
    if let Some(why) = name_problem(&s.name) {
        return Some(why);
    }
    if s.files.is_empty() || s.files.len() > MAX_FILES {
        return Some(format!("it has {} recordings: it must have 1 to {MAX_FILES}", s.files.len()));
    }
    s.files.iter().enumerate().find_map(|(i, f)| {
        let why = if f.len() > MAX_FILE_BYTES { Some(format!("it is larger than {} MiB", MAX_FILE_BYTES >> 20)) } else { channels(f).err() };
        why.map(|why| format!("recording {}: {why}", i + 1))
    })
}

/// The sounds with nothing wrong, by id. What there is no room for goes into `left_out`.
pub fn check(declared: Vec<(String, CustomSound)>, left_out: &mut Vec<String>) -> Vec<Sound> {
    let mut good: Vec<Sound> = Vec::new();
    let mut bytes = 0;
    for (plugin, s) in declared {
        let id = format!("{plugin}:{}", s.name);
        let size: usize = s.files.iter().map(Vec::len).sum();
        if let Some(why) = problem(&s) {
            log::error!("plugin {plugin}: sound \"{}\" is left out: {why}", s.name);
        } else if good.iter().any(|o| o.id == id) {
            log::error!("plugin {plugin}: sound \"{}\" is declared twice; the first one counts", s.name);
        } else if good.len() >= MAX_SOUNDS || bytes + size > MAX_ALL_BYTES {
            left_out.push(format!(
                "the sound {id} is left out: the server holds at most {MAX_SOUNDS} plugin sounds of {} MiB, all plugins together",
                MAX_ALL_BYTES >> 20
            ));
        } else {
            if !s.long && s.files.iter().any(|f| channels(f) == Ok(2)) {
                log::warn!("plugin {plugin}: sound \"{}\" has two channels, so it is as loud from anywhere: use one", s.name);
            }
            bytes += size;
            good.push(Sound {
                bedrock: format!("{plugin}.{}", s.name),
                id,
                files: s.files,
                subtitle: s.subtitle.filter(|t| !t.is_empty()),
                range: s.range.unwrap_or(USUAL_RANGE).clamp(1, MAX_RANGE),
                far: None,
                category: s.category,
                long: s.long,
            });
        }
    }
    good.sort_by(|a, b| a.id.cmp(&b.id));
    good
}

/// A sound's recordings in a pack, without the ending: `gems/chime/1`.
fn paths(s: &Sound) -> impl Iterator<Item = (String, &Vec<u8>)> {
    let (ns, name) = split(&s.id);
    s.files.iter().enumerate().map(move |(i, f)| (format!("{ns}/{name}/{}", i + 1), f))
}

/// The sounds' part of the Java pack: one `sounds.json` for each plugin, and the recordings.
pub fn java_files(sounds: &[Sound], out: &mut impl JavaFiles) {
    for of_plugin in sounds.chunk_by(|a, b| split(&a.id).0 == split(&b.id).0) {
        let ns = split(&of_plugin[0].id).0;
        let mut list = serde_json::Map::new();
        for s in of_plugin {
            let (_, name) = split(&s.id);
            let choices: Vec<serde_json::Value> = (1..=s.files.len())
                .map(|i| serde_json::json!({ "name": format!("{ns}:{name}/{i}"), "attenuation_distance": s.range, "stream": s.long }))
                .collect();
            let mut entry = serde_json::json!({ "sounds": choices });
            if let Some(t) = &s.subtitle {
                // (A key no language has is shown as it is.)
                entry["subtitle"] = t.as_str().into();
            }
            list.insert(name.into(), entry);
            for (i, f) in s.files.iter().enumerate() {
                out.file(&format!("assets/{ns}/sounds/{name}/{}.ogg", i + 1), f);
            }
        }
        out.file(&format!("assets/{ns}/sounds.json"), &json(list.into()));
    }
}

/// The sounds' part of the Bedrock pack.
pub fn bedrock_files(sounds: &[Sound], out: &mut Vec<(String, Vec<u8>)>) {
    if sounds.is_empty() {
        return;
    }
    let mut list = serde_json::Map::new();
    for s in sounds {
        // (As on Java, a recording with two channels does not come from a place.)
        let choice = |(path, f): (String, &Vec<u8>)| serde_json::json!({ "name": format!("sounds/{path}"), "stream": s.long, "is3D": channels(f) != Ok(2) });
        let choices: Vec<serde_json::Value> = paths(s).map(choice).collect();
        // (Alone, the distance is where the sound fades to nothing, evenly on the way.)
        let heard = |blocks: u32| serde_json::json!({ "category": bedrock_category(s.category), "max_distance": blocks as f32, "sounds": choices });
        list.insert(s.bedrock.clone(), heard(s.range));
        list.extend(s.far.map(|far| (far_name(&s.bedrock), heard(far))));
        out.extend(paths(s).map(|(path, f)| (format!("sounds/{path}.ogg"), f.clone())));
    }
    out.push(("sounds/sound_definitions.json".into(), json(serde_json::json!({ "format_version": "1.14.0", "sound_definitions": list }))));
}

/// What blocks with sounds of their own sound like on Bedrock, for the pack's `sounds.json`: the
/// block's id, which `blocks.json` names, with a sound for each thing its game plays one for by
/// itself, as loud and as high as Java's plays them. None without any.
pub fn bedrock_blocks<'a>(blocks: impl Iterator<Item = (&'a str, BlockSounds)>, added: &[Sound]) -> Option<serde_json::Value> {
    let (mut done, mut walked) = (serde_json::Map::new(), serde_json::Map::new());
    for (id, set) in blocks {
        let sound = |java: &str, volume: f32, pitch: f32| {
            let (name, high, loud) = match added.iter().find(|s| s.id == java) {
                Some(own) => (own.bedrock.as_str(), 1.0, 1.0),
                None if java.is_empty() => return serde_json::json!(""),
                None => crate::bedrock::sounds::bedrock(java),
            };
            serde_json::json!({ "sound": name, "volume": volume * loud, "pitch": pitch * high })
        };
        let (v, p) = (set.volume, set.pitch);
        let events = [
            ("break", sound(set.break_sound, (v + 1.0) / 2.0, p * 0.8)),
            ("hit", sound(set.hit, (v + 1.0) / 8.0, p * 0.5)),
            ("place", sound(set.place, (v + 1.0) / 2.0, p * 0.8)),
            ("default", sound(set.step, v * 0.15, p)),
        ];
        done.insert(
            id.into(),
            serde_json::json!({ "volume": 1.0, "pitch": 1.0, "events": serde_json::Map::from_iter(events.map(|(k, s)| (k.to_string(), s))) }),
        );
        let events = [
            ("step", sound(set.step, v * 0.15, p)),
            ("jump", sound(set.step, v * 0.15, p)),
            ("land", sound(set.step, v * 0.15, p)),
            ("fall", sound(set.fall, v * 0.5, p * 0.75)),
            ("default", sound(set.step, v * 0.15, p)),
        ];
        walked.insert(
            id.into(),
            serde_json::json!({ "volume": 1.0, "pitch": 1.0, "events": serde_json::Map::from_iter(events.map(|(k, s)| (k.to_string(), s))) }),
        );
    }
    (!done.is_empty()).then(|| serde_json::json!({ "block_sounds": done, "interactive_sounds": { "block_sounds": walked } }))
}

/// The volume slider a sound goes by on Bedrock, which has fewer of them.
fn bedrock_category(c: SoundCategory) -> &'static str {
    match c {
        SoundCategory::Music => "music",
        SoundCategory::Record => "record",
        SoundCategory::Weather => "weather",
        SoundCategory::Block => "block",
        SoundCategory::Hostile => "hostile",
        SoundCategory::Master | SoundCategory::Neutral => "neutral",
        SoundCategory::Player | SoundCategory::Voice => "player",
        SoundCategory::Ambient => "ambient",
        SoundCategory::Ui => "ui",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// The start of a recording, which is all that is looked at.
    pub fn ogg(channels: u8) -> Vec<u8> {
        let mut f = b"OggS".to_vec();
        f.extend([0, 2]);
        f.extend([0; 20]);
        f.extend([1, 30]);
        f.extend(b"\x01vorbis\0\0\0\0");
        f.push(channels);
        f.extend(44_100u32.to_le_bytes());
        f.extend([0; 14]);
        f
    }

    fn sound(name: &str, files: Vec<Vec<u8>>) -> CustomSound {
        CustomSound { name: name.into(), files, subtitle: None, range: None, category: SoundCategory::Block, long: false }
    }

    #[test]
    fn what_is_no_recording_is_told_apart() {
        assert_eq!(channels(&ogg(1)), Ok(1));
        assert_eq!(channels(&ogg(2)), Ok(2));
        let mut opus = ogg(1);
        opus.splice(28.., *b"OpusHead\x01\x01");
        assert!(channels(&opus).unwrap_err().contains("Opus"));
        assert!(channels(b"RIFF....WAVE").unwrap_err().contains("not an Ogg file"));
        assert!(channels(b"OggS").unwrap_err().contains("cut short"));
        assert!(channels(&ogg(6)).unwrap_err().contains("6 channels"));
    }

    #[test]
    fn sounds_go_into_both_packs() {
        let declared = vec![
            ("gems".to_string(), CustomSound { subtitle: Some("A gem rings".into()), range: Some(40), ..sound("chime", vec![ogg(1), ogg(1)]) }),
            ("gems".to_string(), sound("chime", vec![ogg(1)])),
            ("gems".to_string(), sound("Bad name", vec![ogg(1)])),
            ("gems".to_string(), sound("nothing", vec![])),
            ("gems".to_string(), sound("wav", vec![b"RIFF".to_vec()])),
            ("disco".to_string(), CustomSound { category: SoundCategory::Record, long: true, range: Some(9999), ..sound("tune", vec![ogg(2)]) }),
        ];
        let mut left_out = Vec::new();
        let good = check(declared, &mut left_out);
        assert_eq!(
            good.iter().map(|s| (s.id.as_str(), s.bedrock.as_str(), s.range)).collect::<Vec<_>>(),
            [("disco:tune", "disco.tune", 256), ("gems:chime", "gems.chime", 40)]
        );
        assert!(left_out.is_empty());

        #[derive(Default)]
        struct Files(BTreeMap<String, Vec<u8>>);
        impl JavaFiles for Files {
            fn file(&mut self, name: &str, data: &[u8]) {
                assert!(self.0.insert(name.into(), data.to_vec()).is_none(), "{name} twice");
            }
        }
        let mut java = Files::default();
        java_files(&good, &mut java);
        assert_eq!(
            java.0.keys().collect::<Vec<_>>(),
            [
                "assets/disco/sounds.json",
                "assets/disco/sounds/tune/1.ogg",
                "assets/gems/sounds.json",
                "assets/gems/sounds/chime/1.ogg",
                "assets/gems/sounds/chime/2.ogg"
            ]
        );
        let list: serde_json::Value = serde_json::from_slice(&java.0["assets/gems/sounds.json"]).unwrap();
        assert_eq!(
            list,
            serde_json::json!({ "chime": { "subtitle": "A gem rings", "sounds": [
                { "name": "gems:chime/1", "attenuation_distance": 40, "stream": false },
                { "name": "gems:chime/2", "attenuation_distance": 40, "stream": false },
            ] } })
        );
        let mut bedrock = Vec::new();
        bedrock_files(&good, &mut bedrock);
        let names: Vec<&str> = bedrock.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["sounds/disco/tune/1.ogg", "sounds/gems/chime/1.ogg", "sounds/gems/chime/2.ogg", "sounds/sound_definitions.json"]);
        let list: serde_json::Value = serde_json::from_slice(&bedrock[3].1).unwrap();
        let tune = &list["sound_definitions"]["disco.tune"];
        assert_eq!(tune["category"], "record");
        assert_eq!(tune["sounds"][0], serde_json::json!({ "name": "sounds/disco/tune/1", "stream": true, "is3D": false }));
        assert!(String::from_utf8_lossy(&bedrock[3].1).contains("\"max_distance\":40.0"), "Bedrock wants the point");
    }
}
