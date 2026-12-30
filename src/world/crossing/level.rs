//! What a Bedrock world is by itself: its seed, its rules, its spawn, the time and the weather.

use crate::bedrock::le;
use crate::data::blocks::registry;
use crate::game::rules::Rules;
use crate::game::time::Time;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Reader;
use crate::world::building::bedrock as told;
use crate::world::{GenOptions, update_level_dat};
use serde_json::{Value, json};
use std::io;
use std::path::Path;

pub fn read(dir: &Path) -> io::Result<Compound> {
    let wrong = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {what}", dir.join("level.dat").display()));
    let of = |name: &str| -> io::Result<Compound> {
        let raw = std::fs::read(dir.join(name))?;
        le::read_root(&mut Reader::new(raw.get(8..).unwrap_or(&[]))).map_err(|_| wrong("this is no level.dat of a Bedrock world"))
    };
    // (The one before it is kept as well.)
    of("level.dat").or_else(|e| of("level.dat_old").map_err(|_| e))
}

/// Bedrock's rules by Java's names; what they are if nobody ever changed them, where the two differ.
pub const RULES: [(&str, &str); 31] = [
    ("commandblockoutput", "command_block_output"),
    ("commandblocksenabled", "command_blocks_work"),
    ("dodaylightcycle", "advance_time"),
    ("doentitydrops", "entity_drops"),
    ("doimmediaterespawn", "immediate_respawn"),
    ("doinsomnia", "spawn_phantoms"),
    ("dolimitedcrafting", "limited_crafting"),
    ("domobloot", "mob_drops"),
    ("domobspawning", "spawn_mobs"),
    ("dotiledrops", "block_drops"),
    ("doweathercycle", "advance_weather"),
    ("drowningdamage", "drowning_damage"),
    ("falldamage", "fall_damage"),
    ("firedamage", "fire_damage"),
    ("freezedamage", "freeze_damage"),
    ("keepinventory", "keep_inventory"),
    ("locatorbar", "locator_bar"),
    ("maxcommandchainlength", "max_command_sequence_length"),
    ("mobgriefing", "mob_griefing"),
    ("naturalregeneration", "natural_health_regeneration"),
    ("playerssleepingpercentage", "players_sleeping_percentage"),
    ("projectilescanbreakblocks", "projectiles_can_break_blocks"),
    ("pvp", "pvp"),
    ("sendcommandfeedback", "send_command_feedback"),
    ("showdeathmessages", "show_death_messages"),
    ("spawnradius", "respawn_radius"),
    ("tntexplodes", "tnt_explodes"),
    ("tntexplosiondropdecay", "tnt_explosion_drop_decay"),
    ("dofiretick", "fire_spread_radius_around_player"),
    ("randomtickspeed", "random_tick_speed"),
    ("showrecipemessages", ""),
];

/// The world is made from a seed, not of layers.
pub fn grows(l: &Compound) -> bool {
    !matches!(l.int("Generator"), Some(2 | 5))
}

/// How new land in it is made.
pub fn options(l: &Compound, news: &mut Vec<String>) -> GenOptions {
    let seed = l.long("RandomSeed").unwrap_or(0).to_string();
    let flat = !grows(l);
    GenOptions { level_type: if flat { "flat" } else { "normal" }.into(), seed, structures: true, generator_settings: flat.then(|| layers(l, news)), ..GenOptions::flat() }
}

/// The layers of a superflat world as Java's settings have them.
fn layers(l: &Compound, news: &mut Vec<String>) -> Value {
    if l.int("Generator") == Some(5) {
        return json!({"layers": [{"block": "minecraft:air", "height": 1}], "biome": "minecraft:the_void", "structure_overrides": []});
    }
    let told: Value = l.str("FlatWorldLayers").and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
    let mut out = Vec::new();
    // Until 1.18 the ground began at 0.
    if told.get("world_version").and_then(Value::as_str).is_none_or(|v| !v.contains("1_18")) {
        out.push(json!({"block": "minecraft:air", "height": 64}));
    }
    let usual = json!([{"block_name": "minecraft:bedrock", "count": 1}, {"block_name": "minecraft:dirt", "count": 2}, {"block_name": "minecraft:grass_block", "count": 1}]);
    for one in told.get("block_layers").unwrap_or(&usual).as_array().into_iter().flatten() {
        let mut c = Compound::new();
        let name = one.get("block_name").and_then(Value::as_str).unwrap_or("minecraft:air");
        c.insert("name", Tag::String(name.into()));
        let block = match told::state(&c) {
            Ok(s) => registry().block_of(s).name,
            Err(_) => {
                news.push(format!("The superflat world has a layer of {name}, which Java does not have: new land has air there."));
                "air"
            }
        };
        out.push(json!({"block": format!("minecraft:{block}"), "height": one.get("count").and_then(Value::as_u64).unwrap_or(1)}));
    }
    json!({"layers": out, "biome": "minecraft:plains", "features": false, "lakes": false})
}

/// Which game is played there: 0 survival, 1 creative, 2 adventure.
pub fn mode(l: &Compound) -> i32 {
    match l.int("GameType") {
        Some(n @ 0..=2) => n as i32,
        Some(3 | 4 | 6) => 3,
        _ => 0,
    }
}

/// Puts all that into the new world in `dir`. `grown`: there is land with a spawn in it.
pub fn write(dir: &Path, l: &Compound, name: &str) -> io::Result<()> {
    let mut rules = Rules::load(dir);
    for (theirs, ours) in RULES {
        let Some(v) = l.int(theirs).filter(|_| !ours.is_empty()) else { continue };
        let v = v.clamp(0, i32::MAX as i64) as i32;
        match theirs {
            // On or off there; how far from the players here.
            "dofiretick" if v != 0 => {}
            // One of Bedrock's is as much as three of Java's.
            "randomtickspeed" => rules.set(ours, v.saturating_mul(3)),
            "maxcommandchainlength" if v == 65535 => {}
            _ => rules.set(ours, v),
        }
    }
    rules.save();
    let mut time = Time::load(dir);
    time.clocks[crate::game::time::OVERWORLD].total = l.long("Time").unwrap_or(0).max(0);
    let on = |k: &str| l.float(k).is_some_and(|v| v > 0.0);
    let left = |k: &str| l.int(k).unwrap_or(0).clamp(0, 1_000_000) as i32;
    time.weather.raining = on("rainLevel");
    time.weather.thundering = on("lightningLevel");
    time.weather.rain_time = left("rainTime");
    time.weather.thunder_time = left("lightningTime");
    time.save(dir, l.long("currentTick").unwrap_or(0).max(0), |d| {
        d.insert("GameType", Tag::Int(mode(l)));
        d.insert("LevelName", Tag::String(name.into()));
        d.insert("allowCommands", Tag::Byte(l.flag("commandsEnabled") as i8));
        let mut hard = Compound::new();
        let difficulty = ["peaceful", "easy", "normal", "hard"][l.int("Difficulty").unwrap_or(2).clamp(0, 3) as usize];
        hard.insert("difficulty", Tag::String(difficulty.into()));
        hard.insert("hardcore", Tag::Byte(l.flag("IsHardcore") as i8));
        hard.insert("locked", Tag::Byte(0));
        d.insert("difficulty_settings", Tag::Compound(hard));
    })
}

/// Where new players begin. `ground`: how high the land is there, if there is any.
pub fn spawn(dir: &Path, l: &Compound, ground: impl Fn(i32, i32) -> Option<i32>) -> io::Result<()> {
    let at = |k: &str| l.int(k).unwrap_or(0) as i32;
    let (x, y, z) = (at("SpawnX"), at("SpawnY"), at("SpawnZ"));
    // (32767: on the ground, wherever that is.)
    let y = if (-64..320).contains(&y) { Some(y) } else { ground(x, z) };
    // Without any of it the world finds its spawn at the first start, as a new one does.
    let Some(y) = y.filter(|_| l.int("SpawnX").is_some()) else { return Ok(()) };
    update_level_dat(dir, |d| {
        let mut s = Compound::new();
        s.insert("dimension", Tag::String("minecraft:overworld".into()));
        s.insert("pos", Tag::IntArray(vec![x, y, z]));
        s.insert("yaw", Tag::Float(0.0));
        s.insert("pitch", Tag::Float(0.0));
        d.insert("spawn", Tag::Compound(s));
        d.insert("initialized", Tag::Byte(1));
    })
}
