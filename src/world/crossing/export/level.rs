//! What a world of Bedrock's says of itself: `level.dat` and what the database keeps for the whole world.

use super::land::bytes;
use crate::data::bedrock_states;
use crate::data::blocks::registry;
use crate::game::rules::Rules;
use crate::game::time::{OVERWORLD, Time};
use crate::nbt::{Compound, Tag};
use crate::world::crossing::level::RULES;
use crate::world::dim::Dim;
use serde_json::json;
use std::io;
use std::path::Path;

/// The game these worlds are of, and its number on the network.
const GAME: [i32; 5] = [1, 26, 60, 0, 0];
const NETWORK: i32 = 2225;
/// The form of the file and of the storage.
const FORM: u32 = 10;
const STORAGE: i32 = 10;

/// The part of `level.dat` that most is read from.
pub fn data(world: &Path) -> io::Result<Compound> {
    let c = crate::world::read_gzip_nbt(&world.join("level.dat"))?;
    c.compound("Data").cloned().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("{} is no world of Flint's", world.display())))
}

pub fn mode(l: &Compound) -> i32 {
    l.int("GameType").unwrap_or(0) as i32
}

/// Superflat layers as Bedrock writes them, if the world is made of them; Err if they are of a kind it does not have.
fn layers(generator: Option<&Compound>) -> Option<Result<String, String>> {
    let g = generator?;
    if g.str("type") != Some("minecraft:flat") {
        return None;
    }
    let mut all = Vec::new();
    for l in g.compound("settings").and_then(|s| s.list("layers")).unwrap_or(&[]).iter().filter_map(Tag::as_compound) {
        let name = l.str("block").unwrap_or("minecraft:air");
        let state = registry().block(name.trim_start_matches("minecraft:")).map(|b| b.default);
        let Some(there) = state.and_then(bedrock_states::named) else { return Some(Err(name.to_string())) };
        all.push(json!({"block_name": there.str("name").unwrap_or("minecraft:air"), "count": l.int("height").unwrap_or(1)}));
    }
    let told = json!({"biome_id": 1, "block_layers": all, "encoding_version": 6, "structure_options": null, "world_version": "version.post_1_18"});
    Some(Ok(told.to_string()))
}

/// Writes `level.dat` and `levelname.txt`. What does not fit is told in `remarks`.
pub fn write(world: &Path, to: &Path, l: &Compound, now: i64, remarks: &mut Vec<String>) -> io::Result<()> {
    let mut c = Compound::new();
    let mut put = |k: &str, v: Tag| c.insert(k, v);
    let version = || Tag::List(3, GAME.map(Tag::Int).to_vec());
    let name = l.str("LevelName").unwrap_or("world").to_string();
    put("LevelName", Tag::String(name.clone()));
    put("StorageVersion", Tag::Int(STORAGE));
    put("NetworkVersion", Tag::Int(NETWORK));
    put("WorldVersion", Tag::Int(1));
    put("lastOpenedWithVersion", version());
    put("MinimumCompatibleClientVersion", version());
    put("InventoryVersion", Tag::String("1.26.60".into()));
    put("baseGameVersion", Tag::String("*".into()));
    put("Platform", Tag::Int(2));
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    put("LastPlayed", Tag::Long(seconds));
    put("worldStartCount", Tag::Long(0xffff_ffff));
    put("currentTick", Tag::Long(now));

    let settings = crate::world::gen_settings_of(world).unwrap_or_default();
    put("RandomSeed", Tag::Long(settings.long("seed").unwrap_or(0)));
    let generator = settings.compound("dimensions").and_then(|d| d.compound("minecraft:overworld")).and_then(|d| d.compound("generator"));
    let (mut kind, mut flat) = (1, String::new());
    match layers(generator) {
        Some(Ok(text)) => (kind, flat) = (2, text),
        Some(Err(block)) => {
            kind = 2;
            remarks.push(format!("The superflat world has a layer of {block}, which Bedrock does not have: new land there has the usual layers."));
        }
        None => {
            let usual = generator.and_then(|g| g.str("settings")).unwrap_or("minecraft:overworld");
            if usual != "minecraft:overworld" {
                remarks.push(format!("New land will be Bedrock's usual one: it has none like {}.", usual.trim_start_matches("minecraft:")));
            }
        }
    }
    put("Generator", Tag::Int(kind));
    put("FlatWorldLayers", Tag::String(flat));
    put("NetherScale", Tag::Int(8));

    let spawn = l.compound("spawn").filter(|s| s.str("dimension").is_none_or(|d| d == Dim::Overworld.key())).and_then(|s| s.ints::<3>("pos"));
    for (k, v) in ["SpawnX", "SpawnY", "SpawnZ"].into_iter().zip(spawn.unwrap_or([0, 32767, 0])) {
        put(k, Tag::Int(v));
    }
    let hard = l.compound("difficulty_settings").cloned().unwrap_or_default();
    let difficulty = ["peaceful", "easy", "normal", "hard"].iter().position(|d| hard.str("difficulty") == Some(d)).unwrap_or(2);
    put("Difficulty", Tag::Int(difficulty as i32));
    put("IsHardcore", Tag::Byte(hard.flag("hardcore") as i8));
    let mode = mode(l);
    put("GameType", Tag::Int(if mode == 3 { 6 } else { mode }));
    put("ForceGameType", Tag::Byte(0));
    // (Whoever used commands gets no achievements there.)
    let cheats = Tag::Byte(l.flag("allowCommands") as i8);
    put("commandsEnabled", cheats.clone());
    put("cheatsEnabled", cheats);
    put("hasBeenLoadedInCreative", Tag::Byte((mode == 1) as i8));

    let time = Time::load(world);
    put("Time", Tag::Long(time.clocks[OVERWORLD].total.max(0)));
    let w = &time.weather;
    for (on, level, left, key) in [(w.raining, "rainLevel", w.rain_time, "rainTime"), (w.thundering, "lightningLevel", w.thunder_time, "lightningTime")] {
        put(level, Tag::Float(on as i8 as f32));
        put(key, Tag::Int(left.max(1)));
    }
    let rules = Rules::load(world);
    for (theirs, ours) in RULES {
        let v = if ours.is_empty() { 1 } else { rules.get(ours) };
        put(
            theirs,
            match theirs {
                "spawnradius" | "playerssleepingpercentage" => Tag::Int(v),
                "maxcommandchainlength" => Tag::Int(v.min(65_535)),
                // One of Bedrock's is as much as three of Java's.
                "randomtickspeed" => Tag::Int(if v == 0 { 0 } else { (v / 3).max(1) }),
                _ => Tag::Byte((v != 0) as i8),
            },
        );
    }
    for (k, v) in [
        ("functioncommandlimit", Tag::Int(10_000)),
        ("spawnMobs", Tag::Byte(1)),
        ("showtags", Tag::Byte(1)),
        ("showcoordinates", Tag::Byte(1)),
        ("showbordereffect", Tag::Byte(1)),
        ("respawnblocksexplode", Tag::Byte(1)),
        ("recipesunlock", Tag::Byte(1)),
        ("showdaysplayed", Tag::Byte(0)),
        ("MultiplayerGame", Tag::Byte(1)),
        ("MultiplayerGameIntent", Tag::Byte(1)),
        ("LANBroadcast", Tag::Byte(1)),
        ("LANBroadcastIntent", Tag::Byte(1)),
        ("XBLBroadcastIntent", Tag::Int(3)),
        ("PlatformBroadcastIntent", Tag::Int(3)),
        ("eduOffer", Tag::Int(0)),
        ("educationFeaturesEnabled", Tag::Byte(0)),
        ("bonusChestEnabled", Tag::Byte(0)),
        ("bonusChestSpawned", Tag::Byte(1)),
        ("texturePacksRequired", Tag::Byte(0)),
        ("useMsaGamertagsOnly", Tag::Byte(0)),
        ("immutableWorld", Tag::Byte(0)),
        ("startWithMapEnabled", Tag::Byte(0)),
        ("SpawnV1Villagers", Tag::Byte(0)),
        ("serverChunkTickRange", Tag::Int(4)),
        ("permissionsLevel", Tag::Int(0)),
        ("playerPermissionsLevel", Tag::Int(1)),
        ("experiments", Tag::Compound(Compound::new())),
        ("world_policies", Tag::Compound(Compound::new())),
    ] {
        put(k, v);
    }
    let mut can = Compound::new();
    for k in ["attackmobs", "attackplayers", "build", "mine", "doorsandswitches", "opencontainers"] {
        can.insert(k, Tag::Byte(1));
    }
    for k in ["flying", "instabuild", "invulnerable", "lightning", "mayfly", "op", "teleport"] {
        can.insert(k, Tag::Byte(0));
    }
    for (k, v) in [("flySpeed", 0.05), ("walkSpeed", 0.1), ("verticalFlySpeed", 1.0)] {
        can.insert(k, Tag::Float(v));
    }
    can.insert("permissionsLevel", Tag::Int(0));
    can.insert("playerPermissionsLevel", Tag::Int(1));
    put("abilities", Tag::Compound(can));
    let raw = bytes(&c);
    std::fs::write(to.join("level.dat"), [&FORM.to_le_bytes()[..], &(raw.len() as u32).to_le_bytes(), &raw].concat())?;
    std::fs::write(to.join("levelname.txt"), name)
}

fn in_data(k: &str, v: Compound) -> Compound {
    Compound::of(vec![("data".into(), Tag::Compound(Compound::of(vec![(k.into(), Tag::Compound(v))])))])
}

/// Where the fight with the dragon stands.
pub fn dragon(world: &Path) -> Option<Compound> {
    let f = crate::world::read_gzip_nbt(&Dim::End.folder(world).join("data/minecraft/ender_dragon_fight.dat")).ok()?;
    let f = f.compound("data").unwrap_or(&f);
    let mut c = Compound::new();
    let killed = f.flag("dragon_killed");
    c.insert("DragonFightVersion", Tag::Byte(1));
    c.insert("DragonKilled", Tag::Byte(killed as i8));
    c.insert("DragonSpawned", Tag::Byte(!killed as i8));
    c.insert("PreviouslyKilled", Tag::Byte(f.flag("previously_killed") as i8));
    c.insert("IsRespawning", Tag::Byte(0));
    c.insert("LastCrystalSpawnedAgeInTicks", Tag::Int(0));
    c.insert("DragonUUID", Tag::Long(f.get("dragon_uuid").and_then(crate::game::mob::save::uuid_of).filter(|_| !killed).map_or(-1, super::beings::number)));
    if let Some(at) = f.ints::<3>("exit_portal_location") {
        let at = ["X", "Y", "Z"].into_iter().zip(at).map(|(k, v)| (k.to_string(), Tag::Int(v)));
        c.insert("ExitPortalLocation", Tag::Compound(Compound::of(at.collect())));
    }
    let left = f.list("gateways").map(<[Tag]>::to_vec).unwrap_or_default();
    c.insert("Gateways", Tag::List(3, left));
    Some(in_data("DragonFight", c))
}

/// The portals to and from the Nether: Bedrock finds them by a list. `cells`: every block of them, and whether it
/// lies along x.
pub fn portals(mut cells: Vec<(Dim, [i32; 3], bool)>) -> Option<Compound> {
    cells.sort_unstable();
    let is = |d: Dim, at: [i32; 3], x: bool| cells.binary_search(&(d, at, x)).is_ok();
    let mut all = Vec::new();
    for &(d, at, x) in &cells {
        let step = |n: i32, up: i32| [at[0] + if x { n } else { 0 }, at[1] + up, at[2] + if x { 0 } else { n }];
        // Its lowest corner speaks for all of it.
        if is(d, step(0, -1), x) || is(d, step(-1, 0), x) {
            continue;
        }
        let span = (1..21).find(|n| !is(d, step(*n, 0), x)).unwrap_or(21);
        let mut c = Compound::new();
        c.insert("DimId", Tag::Int(d.bedrock_id()));
        c.insert("Span", Tag::Byte(span as i8));
        for (k, v) in ["TpX", "TpY", "TpZ"].into_iter().zip(at) {
            c.insert(k, Tag::Int(v));
        }
        c.insert("Xa", Tag::Byte(x as i8));
        c.insert("Za", Tag::Byte(!x as i8));
        all.push(Tag::Compound(c));
    }
    if all.is_empty() {
        return None;
    }
    let mut c = Compound::new();
    c.insert("PortalRecords", Tag::List(10, all));
    Some(Compound::of(vec![("data".into(), Tag::Compound(c))]))
}
