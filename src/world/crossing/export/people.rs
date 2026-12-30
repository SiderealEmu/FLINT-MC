//! Players and maps as Bedrock keeps them.

use super::beings::number;
use super::land::bytes;
use crate::game::container::read_items;
use crate::game::map;
use crate::nbt::{Compound, Tag};
use crate::world::building::being_there::{active_effects, attribute, gear, most_health, slots};
use crate::world::crossing::leveldb::Maker;
use crate::world::crossing::people::ALONE;
use crate::world::dim::Dim;
use std::io;
use std::path::Path;
use uuid::Uuid;

fn dimension(name: Option<&str>) -> Dim {
    [Dim::Overworld, Dim::Nether, Dim::End].into_iter().find(|d| Some(d.key()) == name).unwrap_or(Dim::Overworld)
}

/// A player as Bedrock saves them. `usual`: the game that is played in the world.
pub fn there(e: &Compound, who: Uuid, usual: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("identifier", Tag::String("minecraft:player".into()));
    c.insert("definitions", Tag::List(8, vec![Tag::String("+minecraft:player".into())]));
    c.insert("format_version", Tag::String("1.12.0".into()));
    c.insert("UniqueID", Tag::Long(number(who)));
    let pos = e.numbers::<3>("Pos").unwrap_or([0.0, 32767.0, 0.0]);
    // (Theirs is where the eyes are.)
    c.insert("Pos", Tag::List(5, [pos[0], pos[1] + 1.62001, pos[2]].map(|v| Tag::Float(v as f32)).to_vec()));
    let turned = e.numbers::<2>("Rotation").unwrap_or_default();
    c.insert("Rotation", Tag::List(5, turned.map(|v| Tag::Float(v as f32)).to_vec()));
    c.insert("Motion", Tag::List(5, vec![Tag::Float(0.0); 3]));
    c.insert("DimensionId", Tag::Int(dimension(e.str("Dimension")).bedrock_id()));
    let float = |k: &str, or: f32| e.float(k).map_or(or, |v| v as f32);
    let most = most_health(e, 20.0);
    let level = e.int("XpLevel").unwrap_or(0).clamp(0, 24_791) as i32;
    let all = vec![
        attribute("minecraft:health", float("Health", most), most, most),
        // (Without it they would run seven times as fast.)
        attribute("minecraft:movement", 0.1, 0.1, f32::MAX),
        attribute("minecraft:player.hunger", float("foodLevel", 20.0), 20.0, 20.0),
        attribute("minecraft:player.saturation", float("foodSaturationLevel", 5.0), 5.0, 20.0),
        attribute("minecraft:player.exhaustion", float("foodExhaustionLevel", 0.0).min(20.0), 0.0, 20.0),
        attribute("minecraft:player.level", level as f32, 0.0, 24_791.0),
        attribute("minecraft:player.experience", float("XpP", 0.0).clamp(0.0, 1.0), 0.0, 1.0),
    ];
    c.insert("Attributes", Tag::List(10, all));
    c.insert("PlayerLevel", Tag::Int(level));
    c.insert("PlayerLevelProgress", Tag::Float(float("XpP", 0.0).clamp(0.0, 1.0)));
    if let Some(seed) = e.int("XpSeed") {
        c.insert("EnchantmentSeed", Tag::Int(seed as i32));
    }
    if let Some(all) = active_effects(e) {
        c.insert("ActiveEffects", all);
    }
    // (5: as the world has it. Spectators are 6 there.)
    let mode = e.int("playerGameType").unwrap_or(usual as i64) as i32;
    let mut may = Compound::new();
    let creative = mode == 1;
    for k in ["attackmobs", "attackplayers", "build", "doorsandswitches", "mine", "opencontainers"] {
        may.insert(k, Tag::Byte((mode != 3) as i8));
    }
    for (k, on) in [("flying", mode == 3), ("instabuild", creative), ("invulnerable", creative || mode == 3), ("mayfly", creative || mode == 3)] {
        may.insert(k, Tag::Byte(on as i8));
    }
    for k in ["lightning", "op", "teleport"] {
        may.insert(k, Tag::Byte(0));
    }
    for (k, v) in [("flySpeed", 0.05), ("verticalFlySpeed", 1.0), ("walkSpeed", 0.1)] {
        may.insert(k, Tag::Float(v));
    }
    c.insert("abilities", Tag::Compound(may));
    c.insert("PlayerGameMode", Tag::Int(if mode == usual { 5 } else if mode == 3 { 6 } else { mode }));
    let items = read_items(e.list("Inventory"), 36);
    let slot = e.int("SelectedItemSlot").unwrap_or(0).clamp(0, 8) as usize;
    c.insert("SelectedInventorySlot", Tag::Int(slot as i32));
    c.insert("SelectedContainerId", Tag::Int(0));
    c.insert("Inventory", slots(&items));
    c.insert("EnderChestInventory", slots(&read_items(e.list("EnderItems"), 27)));
    gear(e, &mut c);
    // What is in the hand lies in the inventory, and is told once more.
    if let Tag::List(_, mut l) = slots(&items[slot..=slot]) {
        if let Some(Tag::Compound(c)) = l.first_mut() {
            c.remove("Slot");
        }
        c.insert("Mainhand", Tag::List(10, l));
    }
    let respawn = e.compound("respawn");
    let bed = respawn.and_then(|r| r.ints::<3>("pos"));
    let at = bed.unwrap_or([i32::MIN; 3]);
    for (k, v) in ["X", "Y", "Z"].into_iter().zip(at) {
        c.insert(format!("Spawn{k}"), Tag::Int(v));
        c.insert(format!("SpawnBlockPosition{k}"), Tag::Int(v));
    }
    let d = if bed.is_some() { dimension(respawn.and_then(|r| r.str("dimension"))).bedrock_id() } else { 3 };
    c.insert("SpawnDimension", Tag::Int(d));
    if let Some(l @ Tag::List(8, t)) = e.get("Tags")
        && !t.is_empty()
    {
        c.insert("Tags", l.clone());
    }
    c.insert("HasSeenCredits", Tag::Byte(e.flag("seenCredits") as i8));
    c.insert("Persistent", Tag::Byte(1));
    c
}

/// Writes a player down as the one who plays the world alone.
pub fn alone(db: &Maker, c: &Compound) -> io::Result<()> {
    db.put(ALONE.to_vec(), bytes(c))
}

/// Writes a player down so that a server finds them by their Xbox account.
pub fn known(db: &Maker, who: Uuid, c: &Compound) -> io::Result<()> {
    let server = format!("player_server_{}", Uuid::new_v3(&Uuid::NAMESPACE_OID, format!("bedrock-player:{who}").as_bytes()));
    let mut names = Compound::new();
    names.insert("MsaId", Tag::String(who.to_string()));
    names.insert("SelfSignedId", Tag::String(Uuid::new_v3(&Uuid::NAMESPACE_OID, format!("bedrock-self:{who}").as_bytes()).to_string()));
    names.insert("ServerId", Tag::String(server.clone()));
    db.put(format!("player_{who}").into_bytes(), bytes(&names))?;
    db.put(server.into_bytes(), bytes(c))
}

/// Takes the maps over; they keep their numbers. Answers how many.
pub fn maps(world: &Path, db: &Maker) -> io::Result<u64> {
    let mut n = 0;
    for f in std::fs::read_dir(world.join("data/minecraft/maps")).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".dat").and_then(|n| n.parse::<i64>().ok()) else { continue };
        let Some(m) = crate::game::player::read_file(&f.path()) else { continue };
        let Some(m) = m.compound("data") else { continue };
        db.put(format!("map_{id}").into_bytes(), bytes(&one(id, m)))?;
        n += 1;
    }
    Ok(n)
}

fn one(id: i64, m: &Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("mapId", Tag::Long(id));
    c.insert("parentMapId", Tag::Long(-1));
    c.insert("dimension", Tag::Byte(dimension(m.str("dimension")).bedrock_id() as i8));
    for k in ["xCenter", "zCenter"] {
        c.insert(k, Tag::Int(m.int(k).unwrap_or(0) as i32));
    }
    c.insert("scale", Tag::Byte(m.int("scale").unwrap_or(0) as i8));
    c.insert("width", Tag::Short(128));
    c.insert("height", Tag::Short(128));
    c.insert("mapLocked", Tag::Byte(m.flag("locked") as i8));
    c.insert("unlimitedTracking", Tag::Byte(m.flag("unlimitedTracking") as i8));
    c.insert("fullyExplored", Tag::Byte(0));
    c.insert("decorations", Tag::List(10, Vec::new()));
    let mut rgba = vec![0; 128 * 128 * 4];
    for (to, from) in rgba.chunks_exact_mut(4).zip(m.byte_array("colors").unwrap_or(&[])) {
        if let Some([r, g, b]) = map::rgb(*from) {
            to.copy_from_slice(&[r, g, b, 255]);
        }
    }
    c.insert("colors", Tag::ByteArray(rgba));
    c
}
