//! The players of a Bedrock world, and its maps.

use super::chunks::{ints, renumber};
use super::land;
use super::leveldb::{Cache, Db};
use crate::bedrock::{item_from_disk, map_number};
use crate::data::generated::DATA_VERSION;
use crate::game::{ItemStack, map, player};
use crate::nbt::{Compound, Tag};
use crate::world::building::being;
use crate::world::dim::Dim;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Who played a world alone is called by no name in it.
pub const ALONE: &[u8] = b"~local_player";

pub struct Person {
    /// None: the one who played alone.
    pub who: Option<Uuid>,
    /// Their number among the world's things, which their animals know them by.
    pub id: Option<i64>,
    pub told: Compound,
}

/// What `keys` (those that begin with `player_`, and the one of who played alone) say of the players.
pub fn all(db: &Db, keys: &[Vec<u8>]) -> Vec<Person> {
    let mut cache = Cache::default();
    let mut read = |k: &[u8]| land::compounds(&db.get(k, &mut cache).ok()??).into_iter().next();
    // Which of a player's names belongs to which record.
    let mut names: HashMap<String, Uuid> = HashMap::new();
    let mut found = Vec::new();
    for k in keys {
        let Some(c) = read(k) else { continue };
        let key = String::from_utf8_lossy(k).into_owned();
        if let Some(server) = c.str("ServerId") {
            // (Who is signed in is known by that; others by what their game made up.)
            let known = ["MsaId", "SelfSignedId"].iter().find_map(|id| c.str(id).and_then(|s| Uuid::parse_str(s).ok()));
            if let Some(id) = known {
                names.insert(server.to_string(), id);
            }
        } else if c.list("Pos").is_some() {
            found.push((key, c));
        }
    }
    let person = |(key, told): (String, Compound)| {
        let own = || Uuid::parse_str(key.trim_start_matches("player_").trim_start_matches("server_")).ok();
        let who = if key.as_bytes() == ALONE { None } else { Some(names.get(&key).copied().or_else(own)?) };
        Some(Person { who, id: told.long("UniqueID"), told })
    };
    let mut all: Vec<Person> = found.into_iter().filter_map(person).collect();
    // (A world that Flint wrote has its owner twice: as who plays it alone, and by name.)
    let named: Vec<i64> = all.iter().filter(|p| p.who.is_some()).filter_map(|p| p.id).collect();
    all.retain(|p| p.who.is_some() || !p.id.is_some_and(|id| named.contains(&id)));
    all
}

/// A player as Java saves them.
pub fn java(e: &Compound, who: Option<Uuid>, maps: &HashMap<i32, i32>, usual_mode: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("DataVersion", Tag::Int(DATA_VERSION));
    let dim = |n: i64| [Dim::Overworld, Dim::Nether, Dim::End].into_iter().find(|d| d.bedrock_id() as i64 == n);
    if let Some(p) = e.list("Pos").filter(|p| p.len() == 3) {
        let p: Vec<f64> = p.iter().filter_map(Tag::as_f64).collect();
        // (Theirs is where the eyes are.)
        c.insert("Pos", Tag::List(6, vec![Tag::Double(p[0]), Tag::Double(p[1] - 1.62001), Tag::Double(p[2])]));
    }
    if let Some(r @ Tag::List(5, l)) = e.get("Rotation")
        && l.len() == 2
    {
        c.insert("Rotation", r.clone());
    }
    c.insert("Dimension", Tag::String(dim(e.int("DimensionId").unwrap_or(0)).unwrap_or(Dim::Overworld).key().into()));
    if let Some(who) = who {
        c.insert("UUID", ints(who));
    }
    being::body(e, &mut c);
    let attribute = |name: &str| {
        let all = e.list("Attributes")?.iter().filter_map(Tag::as_compound);
        all.filter(|a| a.str("Name") == Some(name)).find_map(|a| a.float("Current")).map(|v| v as f32)
    };
    if let Some(v) = attribute("minecraft:player.hunger") {
        c.insert("foodLevel", Tag::Int(v.clamp(0.0, 20.0) as i32));
    }
    for (from, to, most) in [("saturation", "foodSaturationLevel", 20.0), ("exhaustion", "foodExhaustionLevel", 40.0)] {
        if let Some(v) = attribute(&format!("minecraft:player.{from}")) {
            c.insert(to, Tag::Float(v.clamp(0.0, most)));
        }
    }
    let level = e.int("PlayerLevel").map(|l| l as f32).or_else(|| attribute("minecraft:player.level"));
    c.insert("XpLevel", Tag::Int(level.unwrap_or(0.0) as i32));
    let along = e.float("PlayerLevelProgress").map(|p| p as f32).or_else(|| attribute("minecraft:player.experience"));
    c.insert("XpP", Tag::Float(along.unwrap_or(0.0).clamp(0.0, 1.0)));
    if let Some(seed) = e.int("EnchantmentSeed") {
        c.insert("XpSeed", Tag::Int(seed as i32));
    }
    // (5: as the world has it, which Java has no number for.)
    let mode = match e.int("PlayerGameMode") {
        Some(n @ 0..=2) => n as i32,
        Some(3 | 4 | 6) => 3,
        _ => usual_mode,
    };
    c.insert("playerGameType", Tag::Int(mode));
    c.insert("SelectedItemSlot", Tag::Int(e.int("SelectedInventorySlot").unwrap_or(0).clamp(0, 8) as i32));
    let stacks = |key: &str| e.list(key).unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(|c| (c.int("Slot").unwrap_or(0), item_from_disk(c)));
    let list = |key: &str, slots: i64| {
        let one = |(slot, s): (i64, ItemStack)| {
            let mut c = s.to_nbt();
            c.insert("Slot", Tag::Byte(slot as i8));
            Tag::Compound(c)
        };
        Tag::List(10, stacks(key).filter(|(slot, s)| (0..slots).contains(slot) && !s.is_empty()).map(one).collect())
    };
    c.insert("Inventory", list("Inventory", 36));
    c.insert("EnderItems", list("EnderChestInventory", 27));
    // (What is in the hand lies in the inventory.)
    let mut gear = being::gear(e);
    gear.remove("mainhand");
    gear.remove("body");
    if !gear.0.is_empty() {
        c.insert("equipment", Tag::Compound(gear));
    }
    // The bed, or where it was if that is all there is.
    let bed = ["", "Block"].iter().rev().find_map(|part| {
        let at = |axis: &str| {
            let key = if part.is_empty() { format!("Spawn{axis}") } else { format!("Spawn{part}Position{axis}") };
            e.int(&key).filter(|v| v.abs() < 30_000_000).map(|v| v as i32)
        };
        Some([at("X")?, at("Y").filter(|y| (-64..320).contains(y))?, at("Z")?])
    });
    if let (Some(at), Some(d)) = (bed, dim(e.int("SpawnDimension").unwrap_or(0))) {
        let mut r = Compound::new();
        r.insert("dimension", Tag::String(d.key().into()));
        r.insert("pos", Tag::IntArray(at.to_vec()));
        r.insert("yaw", Tag::Float(0.0));
        r.insert("pitch", Tag::Float(0.0));
        c.insert("respawn", Tag::Compound(r));
    }
    if let Some(l @ Tag::List(8, t)) = e.get("Tags")
        && !t.is_empty()
    {
        c.insert("Tags", l.clone());
    }
    c.insert("seenCredits", Tag::Byte(e.flag("HasSeenCredits") as i8));
    renumber(&mut c, maps);
    c
}

fn waiting(world: &Path) -> PathBuf {
    world.join("players/bedrock_owner.dat")
}

/// Keeps who played the world alone until they come: `name`, or the first operator who was never here.
pub fn keep(world: &Path, told: Compound, name: Option<&str>) -> std::io::Result<()> {
    let mut c = Compound::new();
    if let Some(n) = name {
        c.insert("name", Tag::String(n.into()));
    }
    c.insert("player", Tag::Compound(told));
    player::write_file(&waiting(world), &c)
}

/// What such a player has, if this one is them. They have it only once.
pub fn claim(world: &Path, name: &str, operator: bool) -> Option<Compound> {
    let path = waiting(world);
    if !path.exists() {
        return None;
    }
    let mut c = player::read_file(&path)?;
    if !c.str("name").map_or(operator, |n| n.eq_ignore_ascii_case(name)) {
        return None;
    }
    let Some(Tag::Compound(told)) = c.remove("player") else { return None };
    if let Err(e) = std::fs::rename(&path, path.with_extension("dat_taken")) {
        log::warn!("{name} can't have what the owner of the Bedrock world had: {}: {e}", path.display());
        return None;
    }
    log::info!("{name} goes on as the one who played the Bedrock world alone");
    Some(told)
}

/// Takes the maps over; answers which number each has now, by `map_number`.
pub fn maps(db: &Db, ids: &mut Vec<i64>, world: &Path) -> std::io::Result<HashMap<i32, i32>> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    // (They count down from -1.)
    ids.sort_unstable_by_key(|id| std::cmp::Reverse(*id));
    ids.dedup();
    let dir = world.join("data/minecraft/maps");
    let mut cache = Cache::default();
    let mut next = 0;
    for id in ids.iter() {
        let Some(m) = db.get(format!("map_{id}").as_bytes(), &mut cache).ok().flatten().and_then(|raw| land::compounds(&raw).into_iter().next()) else { continue };
        player::write_file(&dir.join(format!("{next}.dat")), &one(&m))?;
        out.insert(map_number(*id), next);
        next += 1;
    }
    let mut last = Compound::new();
    last.insert("map", Tag::Int(next - 1));
    let mut root = Compound::new();
    root.insert("data", Tag::Compound(last));
    root.insert("DataVersion", Tag::Int(DATA_VERSION));
    player::write_file(&dir.join("last_id.dat"), &root)?;
    Ok(out)
}

fn one(m: &Compound) -> Compound {
    let number = |k: &str| Tag::Int(m.int(k).unwrap_or(0) as i32);
    let mut c = Compound::new();
    let dim = [Dim::Overworld, Dim::Nether, Dim::End].into_iter().find(|d| Some(d.bedrock_id() as i64) == m.int("dimension")).unwrap_or(Dim::Overworld);
    c.insert("dimension", Tag::String(dim.key().into()));
    c.insert("xCenter", number("xCenter"));
    c.insert("zCenter", number("zCenter"));
    c.insert("scale", Tag::Byte(m.int("scale").unwrap_or(0).clamp(0, 4) as i8));
    let mut colors = vec![0; 128 * 128];
    if let Some(rgba) = m.byte_array("colors").filter(|c| c.len() == 128 * 128 * 4) {
        for (to, from) in colors.iter_mut().zip(rgba.chunks_exact(4)) {
            let [r, g, b, a] = [from[0], from[1], from[2], from[3]].map(|v| v as u8 as u32);
            if a != 0 {
                *to = map::nearest(r << 16 | g << 8 | b) as _;
            }
        }
    }
    c.insert("colors", Tag::ByteArray(colors));
    c.insert("trackingPosition", Tag::Byte(1));
    c.insert("unlimitedTracking", Tag::Byte(m.flag("unlimitedTracking") as i8));
    c.insert("locked", Tag::Byte(m.flag("mapLocked") as i8));
    c.insert("banners", Tag::List(10, Vec::new()));
    c.insert("frames", Tag::List(10, Vec::new()));
    let mut root = Compound::new();
    root.insert("data", Tag::Compound(c));
    root.insert("DataVersion", Tag::Int(DATA_VERSION));
    root
}
