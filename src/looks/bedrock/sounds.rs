//! Java's sounds of a blow. Bedrock's game has some of them (it plays one alike for nearly every
//! hit), but not that of a sweep and of a sprinting blow; those come from Mojang. The game's
//! own hit sounds are silenced, because the server lets each player hear what Java plays.

use super::{Files, Sources, text};
use serde_json::{Map, Value, json};

/// The sounds that go into the pack, and the SHA-1 each goes by at Mojang.
const FILES: [(&str, &str); 11] = [
    ("knockback1", "75d437919fe1cbd8b594762778abe50262adddf6"),
    ("knockback2", "9c20f972468b42ef0e91d36f163059b8cad93677"),
    ("knockback3", "3083ff465e1d177eebb73788a43a1855b9ec64ed"),
    ("knockback4", "93c50c20f4eb2d3f6116f8b354fb5d5090e78712"),
    ("sweep1", "89741b2005ca27c98454e0cc000afe33b5af86fb"),
    ("sweep2", "5350ba0ce6e2d5deeb53849704ce4702c0ee4a85"),
    ("sweep3", "8740a15ba2100a68975842c571d40edf970f5bef"),
    ("sweep4", "98dfc1ea33b18d387dfbed5cbdc919250538c42e"),
    ("sweep5", "bf3558e6fb0cacdf87d0d35f1a470acbe5842af4"),
    ("sweep6", "2b9277d2e4542d106bca65e63092c6fcaadf40ea"),
    ("sweep7", "dcbf16528e0835b5638c782cede362aa8743fccd"),
];

/// Java's sounds: after `entity.player.attack.`, the recordings, how many, and the volumes.
const BLOWS: [(&str, &str, &[f64]); 6] = [
    ("crit", "crit", &[0.7; 3]),
    ("knockback", "knockback", &[0.7; 4]),
    ("nodamage", "weak", &[0.7; 4]),
    ("strong", "strong", &[0.6, 0.6, 0.6, 0.6, 0.7, 0.7]),
    ("sweep", "sweep", &[0.7; 7]),
    ("weak", "weak", &[0.7; 4]),
];

/// The pack's sound for one of Java's, by its Java id.
pub fn sound(java: &str) -> Option<String> {
    let blow = java.strip_prefix("minecraft:").unwrap_or(java).strip_prefix("entity.player.attack.")?;
    BLOWS.iter().any(|b| b.0 == blow).then(|| format!("flint.player.attack.{blow}"))
}

pub fn files(from: &Sources) -> Result<Files, String> {
    let mut files = Files::new();
    let folder = "sounds/flint/player/attack";
    for (name, sha1) in FILES {
        files.push((format!("{folder}/{name}.ogg"), (from.sound)(&format!("entity/player/attack/{name}"), sha1)?));
    }
    let mut all = Map::new();
    for (blow, recording, volumes) in BLOWS {
        // What Bedrock has itself lies in its own folder.
        let own = FILES.iter().any(|(n, _)| n.trim_end_matches(|c: char| c.is_ascii_digit()) == recording);
        let folder = if own { folder } else { "sounds/mob/player/attack" };
        let sounds: Vec<Value> = volumes.iter().enumerate().map(|(i, v)| json!({ "name": format!("{folder}/{recording}{}", i + 1), "volume": v })).collect();
        all.insert(format!("flint.player.attack.{blow}"), json!({ "category": "player", "sounds": sounds }));
    }
    for quiet in ["critical", "nodamage", "strong"] {
        all.insert(format!("game.player.attack.{quiet}"), json!({ "category": "player", "sounds": [{ "name": "sounds/mob/player/attack/weak1", "volume": 0.0 }] }));
    }
    files.push(("sounds/sound_definitions.json".into(), text(json!({ "format_version": "1.14.0", "sound_definitions": all }))));
    Ok(files)
}
