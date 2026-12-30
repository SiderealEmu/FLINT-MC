//! Bedrock's own structures (`.mcstructure`), as its structure blocks and `/structure` save them.

use super::{Building, NONE, being, empty, old, settle, whole};
use crate::bedrock::{item_from_disk, item_saved_nbt as item_disk_nbt, le};
use crate::data::blocks::registry;
use crate::data::generated::DATA_VERSION;
use crate::data::{bedrock_states, bedrock_blocks};
use crate::game::banner::{self, DYES};
use crate::game::mob::{own, types};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{Dir, has_prop, prop_value, with_prop};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// The file, if it is one of Bedrock's.
pub fn root(raw: &[u8]) -> Option<Compound> {
    if raw.first() != Some(&10) {
        return None;
    }
    let c = le::read_root(&mut crate::net::buf::Reader::new(raw)).ok()?;
    (c.compound("structure").is_some() && c.get("size").is_some()).then_some(c)
}

/// By Bedrock's network id: the Java state that says the least beyond what Bedrock knows of it (a
/// fence that reaches nowhere, stairs that are no corner, nothing in water).
fn plain() -> &'static HashMap<u32, u16> {
    static T: OnceLock<HashMap<u32, u16>> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let mut t: HashMap<u32, (usize, u16)> = HashMap::new();
        for (s, &id) in bedrock_blocks().iter().enumerate() {
            let s = s as u16;
            let usual = r.props(s).zip(r.props(r.block_of(s).default)).filter(|(a, b)| a == b).count();
            let other = r.props(s).count() - usual;
            // (Where blocks are one on Bedrock, the first of them.)
            let better = |b: &(usize, u16)| r.block_index(b.1) == r.block_index(s) && other < b.0;
            if t.get(&id).is_none_or(better) {
                t.insert(id, (other, s));
            }
        }
        t.into_iter().map(|(id, (_, s))| (id, s)).collect()
    })
}

/// Where the skin of a big mushroom's cap is, by `huge_mushroom_bits`.
const CAPS: [&[&str]; 10] = [
    &[],
    &["up", "north", "west"],
    &["up", "north"],
    &["up", "north", "east"],
    &["up", "west"],
    &["up"],
    &["up", "east"],
    &["up", "south", "west"],
    &["up", "south"],
    &["up", "south", "east"],
];

pub fn state(c: &Compound) -> Result<u16, String> {
    let full = c.str("name").unwrap_or("?");
    let name = full.strip_prefix("minecraft:").unwrap_or(full);
    let mut props: Vec<(String, String)> = Vec::new();
    for (k, v) in c.compound("states").map_or(&[][..], |s| &s.0) {
        props.push((k.clone(), v.as_str().map_or_else(|| v.as_i64().unwrap_or(0).to_string(), str::to_string)));
    }
    props.sort_unstable();
    let props: Vec<(&str, &str)> = props.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let r = registry();
    // A plugin's own block is the same on both editions.
    if let Some(own) = r.block(name).filter(|b| b.name.contains(':')) {
        return Ok(own.state(|k| props.iter().find(|p| p.0.strip_prefix("flint:") == Some(k)).map(|p| p.1)));
    }
    // Sixteen looks of a mushroom's cap there, sixty-four here: those whose skin is where it is there.
    let bits = props.iter().find(|p| p.0 == "huge_mushroom_bits").and_then(|p| p.1.parse::<usize>().ok());
    if let Some(sides) = bits.filter(|_| name.ends_with("_mushroom_block")).and_then(|n| CAPS.get(n))
        && let Some(s) = r.state(name, |k| Some(if sides.contains(&k) { "true" } else { "false" }))
    {
        return Ok(s);
    }
    let java = |id: u32| plain().get(&id).copied();
    let now = bedrock_states::closest(&format!("minecraft:{name}"), &props);
    if let Some(s) = now.filter(|n| n.1).and_then(|n| java(n.0)) {
        // (A vine that hangs on no side hangs from above.)
        let hangs = name == "vine" && props.iter().any(|p| p == &("vine_direction_bits", "0"));
        return Ok(if hangs { with_prop(s, "up", "true") } else { s });
    }
    if let Some(was) = old::bedrock(name, &props) {
        let (name, props) = old::split(was);
        if let Some(s) = r.state(name, |k| props.iter().find(|p| p.0 == k).map(|p| p.1)) {
            return Ok(java(bedrock_blocks()[s as usize]).unwrap_or(s));
        }
    }
    if let Some(s) = now.and_then(|n| java(n.0)) {
        return Ok(s);
    }
    // Education Edition's glass that nobody breaks and its coloured torches, and what is left of the first
    // versions: the nearest there is.
    let near = match name {
        _ if name.starts_with("hard_") => &name[5..],
        _ if name.starts_with("colored_torch_") => "torch",
        "underwater_torch" => "torch",
        "underwater_tnt" => "tnt",
        "glowingobsidian" => "crying_obsidian",
        "invisible_bedrock" => "barrier",
        "stonecutter" => "stonecutter_block",
        "deprecated_anvil" => "anvil",
        "deprecated_purpur_block_1" | "deprecated_purpur_block_2" => "purpur_block",
        _ => return Err(full.to_string()),
    };
    bedrock_states::closest(&format!("minecraft:{near}"), &props).and_then(|n| java(n.0)).ok_or_else(|| full.to_string())
}

/// The numbers of a layer: an array, or a list in older files.
fn layer(t: &Tag) -> Vec<i32> {
    match t {
        Tag::IntArray(v) => v.clone(),
        Tag::List(_, l) => l.iter().map(|n| n.as_i64().unwrap_or(-1) as i32).collect(),
        _ => Vec::new(),
    }
}

pub fn read(c: &Compound) -> Result<Building, String> {
    let size = whole(c.get("size")).ok_or("the file does not say its size")?.map(|v| v.max(0) as u32);
    let mut b = empty(size)?;
    let inner = c.compound("structure").expect("it was there");
    let palette = inner.compound("palette").and_then(|p| p.compound("default").or_else(|| p.0.first()?.1.as_compound()));
    let list = palette.and_then(|p| p.list("block_palette")).unwrap_or(&[]);
    let states: Vec<Result<u16, String>> = list.iter().map(|t| t.as_compound().map_or(Err("?".into()), state)).collect();
    // Frames are blocks there and hang there as things here.
    let frames: Vec<bool> =
        list.iter().map(|t| matches!(t.as_compound().and_then(|c| c.str("name")), Some("minecraft:frame" | "minecraft:glow_frame"))).collect();
    let layers: Vec<Vec<i32>> = inner.list("block_indices").unwrap_or(&[]).iter().map(layer).collect();
    let of = |k: usize, i: usize| layers.get(k).and_then(|l| l.get(i)).and_then(|&n| usize::try_from(n).ok());
    let [w, h, d] = size.map(|v| v as usize);
    if layers.first().is_some_and(|l| l.len() < w * h * d) {
        return Err("the file has fewer blocks than it says".into());
    }
    let data = palette.and_then(|p| p.compound("block_position_data"));
    let actor = |i: usize| data.and_then(|d| d.compound(&i.to_string())).and_then(|d| d.compound("block_entity_data"));
    let air = registry().block("air").map_or(0, |b| b.default);
    for x in 0..w {
        for y in 0..h {
            for z in 0..d {
                let (i, cell) = ((x * h + y) * d + z, x + z * w + y * w * d);
                let Some(n) = of(0, i) else { continue };
                if frames.get(n) == Some(&true) {
                    b.cells[cell] = air;
                    let facing = list[n].as_compound().and_then(|c| c.compound("states")).and_then(|s| s.int("facing_direction")).unwrap_or(2);
                    frame(&mut b, [x, y, z], facing as i8, list[n].as_compound().and_then(|c| c.str("name")) == Some("minecraft:glow_frame"), actor(i));
                    continue;
                }
                b.put(cell, states.get(n).ok_or("a block is not in the palette")?);
                let s = b.cells[cell];
                if s == NONE {
                    continue;
                }
                // What it stands in is a layer of its own.
                let wet = of(1, i).and_then(|n| states.get(n)).is_some_and(|s| s.as_ref().is_ok_and(|&s| s != air));
                if wet && has_prop(s, "waterlogged") {
                    b.cells[cell] = with_prop(s, "waterlogged", "true");
                }
                if let Some(a) = actor(i) {
                    tell(&mut b, cell, a);
                }
            }
        }
    }
    let origin = whole(c.get("structure_world_origin")).unwrap_or_default();
    for e in inner.list("entities").unwrap_or(&[]) {
        let Some(e) = e.as_compound() else { continue };
        let (Some(at), Some(e)) = (super::three(e.get("Pos")), living(e)) else { continue };
        b.add(std::array::from_fn(|a| at[a] - origin[a] as f64), e, DATA_VERSION);
    }
    settle::settle(&mut b, false);
    Ok(b)
}

/// One of the game's mobs or a plugin's by its name there, and how it is saved here.
pub(super) fn mob(id: &str) -> Option<(&'static types::MobType, Compound)> {
    let own = own::find(id);
    let ty = own.map_or_else(|| types::by_bedrock(id).or_else(|| types::by_name(id).map(types::get)), |own| Some(types::get(own.ty)))?;
    let mut c = Compound::new();
    c.insert("id", Tag::String(format!("minecraft:{}", ty.name)));
    if let Some(own) = own {
        c.insert(own::KEY, Tag::String(own.id.clone()));
    }
    Some((ty, c))
}

/// A frame, and what is in it.
pub fn frame(b: &mut Building, at: [usize; 3], facing: i8, glows: bool, actor: Option<&Compound>) {
    let mut c = Compound::new();
    c.insert("id", Tag::String(if glows { "minecraft:glow_item_frame" } else { "minecraft:item_frame" }.into()));
    c.insert("Facing", Tag::Byte(facing));
    c.insert("block_pos", Tag::IntArray(at.map(|v| v as i32).to_vec()));
    if let Some(a) = actor {
        if let Some(item) = a.compound("Item").map(item_from_disk).filter(|s| !s.is_empty()) {
            c.insert("Item", Tag::Compound(item.to_nbt()));
        }
        let turned = a.float("ItemRotation").unwrap_or(0.0);
        // Degrees today, eighths of a turn in older files.
        c.insert("ItemRotation", Tag::Byte(if turned >= 8.0 { (turned / 45.0).round() as i8 % 8 } else { turned as i8 }));
    }
    let way = [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]][facing.clamp(0, 5) as usize];
    b.add(std::array::from_fn(|a| at[a] as f64 + 0.5 - way[a] * 0.46875), c, DATA_VERSION);
}

/// The dye whose colour on Bedrock's signs this is.
fn sign_color(argb: i64) -> &'static str {
    let parts = |c: u32| [16, 8, 0].map(|s| (c >> s & 255) as i32);
    let here = parts(argb as u32);
    let far = |c: &u32| parts(*c).iter().zip(here).map(|(a, b)| (a - b).pow(2)).sum::<i32>();
    let nearest = crate::game::blockfx::SIGN_COLORS.iter().enumerate().min_by_key(|(_, c)| far(c));
    DYES[nearest.map_or(15, |n| n.0)]
}

/// One side of a sign.
fn side(c: &Compound, max_width: u32) -> Compound {
    let lines = crate::game::blockfx::sign_lines(c.str("Text").unwrap_or(""), max_width);
    let mut out = Compound::new();
    out.insert("messages", Tag::List(8, lines.into_iter().map(Tag::String).collect()));
    out.insert("color", Tag::String(c.int("SignTextColor").map_or("black", sign_color).into()));
    out.insert("has_glowing_text", Tag::Byte(c.flag("IgnoreLighting") as i8));
    out
}

/// Bedrock's list of the items in a block.
pub(super) fn items(list: &[Tag], slot: impl Fn(usize) -> usize) -> Tag {
    let one = |(n, t): (usize, &Tag)| {
        let c = t.as_compound()?;
        let s = item_from_disk(c);
        if s.is_empty() {
            return None;
        }
        let mut out = s.to_nbt();
        out.insert("Slot", Tag::Byte(slot(c.int("Slot").unwrap_or(n as i64).max(0) as usize) as i8));
        Some(Tag::Compound(out))
    };
    Tag::List(10, list.iter().enumerate().filter_map(one).collect())
}

/// The potted plants of Java by the plant that Bedrock keeps beside the pot.
fn potted(plant: &Compound) -> Option<u16> {
    static T: OnceLock<Vec<(Compound, u16)>> = OnceLock::new();
    let all = T.get_or_init(|| {
        let pots = registry().blocks.iter().filter(|b| b.name.starts_with("potted_")).map(|b| b.default);
        pots.filter_map(|s| Some((crate::game::blockfx::bedrock_block_actor(s, 0, 0, 0, None)?.compound("PlantBlock")?.clone(), s))).collect()
    });
    let named = |c: &Compound| c.str("name") == plant.str("name");
    let same = all.iter().find(|(c, _)| named(c) && c.get("states") == plant.get("states"));
    if let Some((_, s)) = same.or_else(|| all.iter().find(|(c, _)| named(c))) {
        return Some(*s);
    }
    // By its Java name: older files have older names.
    let flower = registry().block_of(state(plant).ok()?).name;
    registry().block(&format!("potted_{flower}")).map(|b| b.default)
}

/// The block that a jigsaw block of Bedrock's becomes, as Java writes it. It is written so there as well, only a wrong state in it
/// does not matter; what is no block is air.
fn becomes(text: &str) -> String {
    let (name, states) = text.split_once('[').map_or((text, ""), |(name, states)| (name, states.trim_end_matches(']')));
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let r = registry();
    let of = |k: &str| states.split(',').filter_map(|s| s.split_once('=')).find(|s| s.0.trim().trim_matches('"') == k).map(|s| s.1.trim().trim_matches('"'));
    let state = r.state(name, of).or_else(|| {
        let mut c = Compound::new();
        c.insert("name", Tag::String(format!("minecraft:{name}")));
        state(&c).ok()
    });
    let state = state.unwrap_or_else(|| {
        // (The file may be read again and again.)
        static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let mut told = TOLD.lock().unwrap();
        if told.len() < 100 && !told.iter().any(|t| t == text) {
            told.push(text.to_string());
            log::warn!("there is no block {text:?}, which a jigsaw block of a structure is to become");
        }
        r.block("air").map_or(0, |b| b.default)
    });
    crate::game::sim::state_string(state)
}

/// What Bedrock keeps beside a block, as Java has it: some of it is the block itself there.
pub fn tell(b: &mut Building, cell: usize, a: &Compound) {
    let s = b.cells[cell];
    let r = registry();
    let name = r.block_of(s).name;
    // The same block in another colour.
    let dyed = |n: i64, kind: &str| r.state(&format!("{}_{kind}", DYES[n.clamp(0, 15) as usize]), |k| r.prop(s, k)).unwrap_or(s);
    let mut c = Compound::new();
    match a.str("id").unwrap_or("") {
        "Bed" if name.ends_with("_bed") && !name.contains(':') => b.cells[cell] = dyed(a.int("color").unwrap_or(14), "bed"),
        "Banner" => {
            let kind = if name.ends_with("_wall_banner") { "wall_banner" } else { "banner" };
            if name.ends_with(kind) {
                b.cells[cell] = dyed(15 - a.int("Base").unwrap_or(15), kind);
            }
            if let Some(layers) = banner::from_bedrock(a) {
                c.insert("patterns", banner::layers_tag(&layers));
            }
        }
        "Skull" => {
            // (Before 1.21.40 one block was every head.)
            let kinds = ["skeleton_skull", "wither_skeleton_skull", "zombie_head", "player_head", "creeper_head", "dragon_head", "piglin_head"];
            let kind = a.int("SkullType").filter(|&k| k > 0 && name.starts_with("skeleton_")).and_then(|k| kinds.get(k as usize));
            let mut now = s;
            if let Some(kind) = kind {
                let wall = kind.replace("_skull", "_wall_skull").replace("_head", "_wall_head");
                let kind = if name.contains("_wall_") { wall.as_str() } else { kind };
                now = r.state(kind, |k| r.prop(s, k)).unwrap_or(s);
            }
            if has_prop(now, "rotation") {
                let turned = a.float("Rotation").map(|d| (d / 22.5).round() as i64).or_else(|| a.int("Rot")).unwrap_or(0);
                now = with_prop(now, "rotation", &turned.rem_euclid(16).to_string());
            }
            b.cells[cell] = now;
        }
        "FlowerPot" => {
            if let Some(pot) = a.compound("PlantBlock").and_then(potted) {
                b.cells[cell] = pot;
            }
        }
        "ShulkerBox" => {
            let facing = ["down", "up", "north", "south", "west", "east"][a.int("facing").unwrap_or(1).clamp(0, 5) as usize];
            b.cells[cell] = with_prop(s, "facing", facing);
        }
        "Music" => b.cells[cell] = with_prop(s, "note", &a.int("note").unwrap_or(0).clamp(0, 24).to_string()),
        "Sign" | "HangingSign" => {
            let max = crate::game::blockfx::sign_line_width(a.str("id") == Some("HangingSign"));
            // (One side with its words beside the block, before 1.19.80.)
            c.insert("front_text", Tag::Compound(side(a.compound("FrontText").unwrap_or(a), max)));
            c.insert("back_text", Tag::Compound(side(a.compound("BackText").unwrap_or(&Compound::new()), max)));
            c.insert("is_waxed", Tag::Byte(a.flag("IsWaxed") as i8));
        }
        "Lectern" => {
            if let Some(book) = a.compound("book").map(item_from_disk).filter(|s| !s.is_empty()) {
                c.insert("Book", Tag::Compound(book.to_nbt()));
                c.insert("Page", Tag::Int(a.int("page").unwrap_or(0) as i32));
            }
        }
        "Jukebox" => {
            if let Some(disc) = a.compound("RecordItem").map(item_from_disk).filter(|s| !s.is_empty()) {
                c.insert("RecordItem", Tag::Compound(disc.to_nbt()));
            }
        }
        "Campfire" => {
            let food: Vec<Tag> = (1..=4).map(|i| Tag::Compound(a.compound(&format!("Item{i}")).cloned().unwrap_or_default())).collect();
            c.insert("Items", items(&food, |i| i));
        }
        "CommandBlock" => {
            c.insert("Command", Tag::String(a.str("Command").unwrap_or("").into()));
            for (key, usual) in [("auto", false), ("powered", false), ("conditionMet", false), ("TrackOutput", true)] {
                c.insert(key, Tag::Byte(a.bool(key).unwrap_or(usual) as i8));
            }
        }
        "MobSpawner" => {
            if let Some((_, entity)) = a.str("EntityIdentifier").and_then(mob) {
                let mut data = Compound::new();
                data.insert("entity", Tag::Compound(entity));
                c.insert("SpawnData", Tag::Compound(data));
            }
            for key in ["Delay", "MinSpawnDelay", "MaxSpawnDelay", "SpawnCount", "MaxNearbyEntities", "RequiredPlayerRange", "SpawnRange"] {
                if let Some(n) = a.short(key) {
                    c.insert(key, Tag::Short(n));
                }
            }
        }
        "DecoratedPot" => {
            if let Some(sides) = crate::bedrock::item_sherds(a) {
                c.insert("sherds", Tag::Compound(sides));
            }
            if let Some(item) = a.compound("item").map(item_from_disk).filter(|s| !s.is_empty()) {
                c.insert("item", Tag::Compound(item.to_nbt()));
            }
        }
        "JigsawBlock" => {
            // (It names the pool otherwise, and the block that it becomes as Java does: `minecraft:oak_stairs[facing=east]`.)
            for (theirs, java) in [("name", "name"), ("target", "target"), ("target_pool", "pool")] {
                c.insert(java, Tag::String(a.str(theirs).filter(|t| !t.is_empty()).unwrap_or("minecraft:empty").into()));
            }
            c.insert("joint", Tag::String(if a.str("joint") == Some("rollable") { "rollable" } else { "aligned" }.into()));
            for priority in ["placement_priority", "selection_priority"] {
                c.insert(priority, Tag::Int(a.int(priority).unwrap_or(0) as i32));
            }
            c.insert("final_state", Tag::String(becomes(a.str("final_state").unwrap_or("minecraft:air"))));
        }
        "Chest" => pair(b, cell, a),
        "Furnace" | "BlastFurnace" | "Smoker" => {
            let of = |k: &str| Tag::Int(a.int(k).unwrap_or(0).clamp(0, 32_767) as i32);
            c.insert("lit_time_remaining", of("BurnTime"));
            c.insert("lit_total_time", of("BurnDuration"));
            c.insert("cooking_time_spent", of("CookTime"));
            c.insert("cooking_total_time", Tag::Int(if name == "furnace" { 200 } else { 100 }));
        }
        "BrewingStand" => {
            c.insert("BrewTime", Tag::Int(a.int("CookTime").unwrap_or(0) as i32));
            c.insert("Fuel", Tag::Int(a.int("FuelAmount").unwrap_or(0) as i32));
        }
        "Beacon" => {
            for (theirs, ours) in [("primary", "primary_effect"), ("secondary", "secondary_effect")] {
                if let Some(effect) = a.int(theirs).and_then(being::effect) {
                    c.insert(ours, Tag::String(format!("minecraft:{effect}")));
                }
            }
        }
        "Hopper" => c.insert("TransferCooldown", Tag::Int(a.int("TransferCooldown").unwrap_or(0) as i32)),
        "Comparator" => c.insert("OutputSignal", Tag::Int(a.int("OutputSignal").unwrap_or(0) as i32)),
        "Crafter" => {
            let off = a.int("disabled_slots").unwrap_or(0);
            c.insert("disabled_slots", Tag::IntArray((0..9).filter(|i| off >> i & 1 != 0).collect()));
        }
        "EndGateway" => {
            let to: Vec<i32> = a.list("ExitPortal").unwrap_or(&[]).iter().filter_map(|n| Some(n.as_i64()? as i32)).collect();
            // (Nothing: it has not been gone through yet.)
            if to.len() == 3 && to.iter().any(|n| *n != 0) {
                c.insert("exit_portal", Tag::IntArray(to));
                c.insert("ExactTeleport", Tag::Byte(0));
            }
            c.insert("Age", Tag::Long(a.long("Age").unwrap_or(0)));
        }
        "Beehive" => {
            let one = |t: &Tag| {
                let bee = t.as_compound()?;
                let mut saved = bee.compound("SaveData").cloned().unwrap_or_default();
                saved.insert("identifier", Tag::String("minecraft:bee".into()));
                let mut c = Compound::new();
                c.insert("entity_data", Tag::Compound(living(&saved)?));
                c.insert("ticks_in_hive", Tag::Int(0));
                c.insert("min_ticks_in_hive", Tag::Int(bee.int("TicksLeftToStay").unwrap_or(600).clamp(0, 2400) as i32));
                Some(Tag::Compound(c))
            };
            c.insert("bees", Tag::List(10, a.list("Occupants").unwrap_or(&[]).iter().filter_map(one).collect()));
        }
        "CopperGolemStatue" => {
            let pose = ["standing", "sitting", "running", "star"][a.int("Pose").unwrap_or(0).clamp(0, 3) as usize];
            b.cells[cell] = with_prop(s, "copper_golem_pose", pose);
        }
        // Something that a piston pushed as the world was saved is where it was going to.
        "MovingBlock" => {
            if let Some(s) = a.compound("movingBlock").and_then(|m| state(m).ok()) {
                b.cells[cell] = s;
                if let Some(inner) = a.compound("movingEntity").filter(|m| m.str("id") != Some("MovingBlock")) {
                    return tell(b, cell, inner);
                }
            }
        }
        "BrushableBlock" => {
            if let Some(item) = a.compound("item").map(item_from_disk).filter(|s| !s.is_empty()) {
                c.insert("item", Tag::Compound(item.to_nbt()));
            }
        }
        "TrialSpawner" => {
            if let Some(named) = a.str("normal_config").zip(a.str("ominous_config")) {
                c.insert("normal_config", Tag::String(named.0.into()));
                c.insert("ominous_config", Tag::String(named.1.into()));
            } else if let Some(kind) = trial(a) {
                c.insert("normal_config", Tag::String(format!("minecraft:trial_chamber/{kind}/normal")));
                c.insert("ominous_config", Tag::String(format!("minecraft:trial_chamber/{kind}/ominous")));
            }
        }
        "Vault" if prop_value(s, "ominous") == Some("true") => {
            let mut key = Compound::new();
            key.insert("id", Tag::String("minecraft:ominous_trial_key".into()));
            key.insert("count", Tag::Int(1));
            let mut config = Compound::new();
            config.insert("key_item", Tag::Compound(key));
            config.insert("loot_table", Tag::String("minecraft:chests/trial_chambers/reward_ominous".into()));
            c.insert("config", Tag::Compound(config));
        }
        _ => {}
    }
    match a.list("Items") {
        // What is brewed in comes first there, then the bottles.
        Some(l) if name == "brewing_stand" => c.insert("Items", items(l, |i| [3, 0, 1, 2].get(i).copied().unwrap_or(i))),
        Some(l) if !l.is_empty() => c.insert("Items", items(l, |i| i)),
        _ => {}
    }
    treasure(a, &mut c);
    if let Some(n) = a.str("CustomName").filter(|n| !n.is_empty()) {
        c.insert("CustomName", Tag::String(n.into()));
    }
    b.hold(cell, c, DATA_VERSION);
}

/// The loot tables that are not called the same: Java's names and Bedrock's. (Who looks for one takes the first.)
const LOOT: [(&str, &str); 15] = [
    ("chests/buried_treasure", "chests/buriedtreasure"),
    ("chests/jungle_temple_dispenser", "chests/dispenser_trap"),
    ("chests/shipwreck_map", "chests/shipwreck"),
    ("chests/shipwreck_supply", "chests/shipwrecksupply"),
    ("chests/shipwreck_treasure", "chests/shipwrecktreasure"),
    ("chests/village/village_fisher", "chests/village/village_plains_house"),
    ("chests/village/village_weaponsmith", "chests/village_blacksmith"),
    ("chests/village/village_plains_house", "chests/village_two_room_house"),
    ("chests/simple_dungeon", "chests/monster_room"),
    ("archaeology/desert_pyramid", "entities/desert_pyramid_brushable_block"),
    ("archaeology/desert_well", "entities/desert_well_brushable_block"),
    ("archaeology/ocean_ruin_cold", "entities/cold_ocean_ruins_brushable_block"),
    ("archaeology/ocean_ruin_warm", "entities/warm_ocean_ruins_brushable_block"),
    ("archaeology/trail_ruins_common", "entities/trail_ruins_brushable_block_common"),
    ("archaeology/trail_ruins_rare", "entities/trail_ruins_brushable_block_rare"),
];

/// A loot table by its name here.
fn loot_table(theirs: &str) -> String {
    let table = theirs.strip_prefix("loot_tables/").and_then(|t| t.strip_suffix(".json")).unwrap_or(theirs).to_ascii_lowercase();
    // (Village houses have their name in both.)
    match LOOT.iter().find(|l| l.1 == table && table != "chests/village/village_plains_house") {
        Some(l) => format!("minecraft:{}", l.0),
        None if table.contains(':') => table,
        None => format!("minecraft:{table}"),
    }
}

/// And by its file there.
pub fn loot_table_there(ours: &str) -> String {
    let table = ours.trim_start_matches("minecraft:");
    // (Those that are called the same are the newer ones of two.)
    let of = LOOT.iter().find(|l| l.0 == table && !matches!(table, "chests/village/village_weaponsmith" | "chests/village/village_plains_house" | "chests/simple_dungeon"));
    format!("loot_tables/{}.json", of.map_or(table, |l| l.1))
}

/// What something gives when it is first opened (`loot_tables/chests/desert_pyramid.json`, or by Java's name for it), into `c`.
pub fn treasure(a: &Compound, c: &mut Compound) {
    if let Some(table) = a.str("LootTable").filter(|t| !t.is_empty()) {
        c.insert("LootTable", Tag::String(loot_table(table)));
        c.insert("LootTableSeed", Tag::Long(a.int("LootTableSeed").unwrap_or(0)));
    }
}

/// The other way.
pub fn treasure_there(be: &Compound, c: &mut Compound) {
    if let Some(table) = be.str("LootTable").filter(|t| !t.is_empty()) {
        c.insert("LootTable", Tag::String(loot_table_there(table)));
        c.insert("LootTableSeed", Tag::Int(be.int("LootTableSeed").unwrap_or(0) as i32));
    }
}

/// What a trial spawner makes, by the mob that is named in its data: Java has a name for each kind.
fn trial(a: &Compound) -> Option<&'static str> {
    const KINDS: [(&str, &str); 11] = [
        ("breeze", "breeze"),
        ("husk", "melee/husk"),
        ("cave_spider", "small_melee/cave_spider"),
        ("spider", "melee/spider"),
        ("silverfish", "small_melee/silverfish"),
        ("slime", "small_melee/slime"),
        ("bogged", "ranged/poison_skeleton"),
        ("stray", "ranged/stray"),
        ("skeleton", "ranged/skeleton"),
        ("zombie", "melee/zombie"),
        ("baby_zombie", "small_melee/baby_zombie"),
    ];
    fn named(c: &Compound) -> Option<&str> {
        let id = c.0.iter().find_map(|(k, v)| if matches!(k.as_str(), "TypeId" | "type") { v.as_str() } else { None });
        id.or_else(|| {
            c.0.iter().find_map(|(_, v)| match v {
                Tag::Compound(c) => named(c),
                Tag::List(_, l) => l.iter().filter_map(Tag::as_compound).find_map(named),
                _ => None,
            })
        })
    }
    let mob = named(a)?.trim_start_matches("minecraft:");
    let mob = mob.split_once('<').map_or(mob, |m| m.0);
    KINDS.iter().find(|k| k.0 == mob).map(|k| k.1)
}

/// A chest that is one with the chest beside it says where that is.
fn pair(b: &mut Building, cell: usize, a: &Compound) {
    let (Some(px), Some(pz), Some(x), Some(z)) = (a.int("pairx"), a.int("pairz"), a.int("x"), a.int("z")) else { return };
    let s = b.cells[cell];
    let Some(right) = prop_value(s, "facing").and_then(Dir::from_name).map(|f| f.clockwise().step()) else { return };
    // The left half has the other one to its right as it looks.
    let side = match ((px - x) as i32, (pz - z) as i32) {
        at if at == (right.0, right.2) => "left",
        at if at == (-right.0, -right.2) => "right",
        _ => return,
    };
    b.cells[cell] = with_prop(s, "type", side);
}

/// An entity as Java saves it: its kind, how it stands, its name and the looks both keep alike.
pub fn living(e: &Compound) -> Option<Compound> {
    let id = e.str("identifier").filter(|i| !i.is_empty())?;
    // (`minecraft:zombie<minecraft:as_baby>` names how it came to be as well.)
    let id = id.split_once('<').map_or(id, |i| i.0);
    let (ty, mut c) = being::boat(id, e).or_else(|| mob(id))?;
    if let Some(l @ Tag::List(..)) = e.get("Rotation") {
        c.insert("Rotation", l.clone());
    }
    if let Some(n) = e.str("CustomName").filter(|n| !n.is_empty()) {
        c.insert("CustomName", Tag::String(n.into()));
        c.insert("CustomNameVisible", Tag::Byte(e.flag("CustomNameVisible") as i8));
    }
    if e.flag("IsBaby") {
        c.insert("Age", Tag::Int(e.int("Age").filter(|&a| a < 0).unwrap_or(-24_000) as i32));
        c.insert("IsBaby", Tag::Byte(1));
    }
    being::tell(ty, e, &mut c).then_some(c)
}

/// The other way: a building as Bedrock saves it, with the frames that are things on Java.
pub fn write(b: &Building) -> Vec<u8> {
    let mut c = crate::bedrock::structure::structure(&b.template(), [0; 3]);
    frames(b, &mut c);
    let mut out = Vec::new();
    le::write_root(&c, &mut out);
    out
}

/// A frame as the block it is on Bedrock, and what is kept beside that.
pub fn frame_there(e: &Compound, at: [i32; 3]) -> (Compound, Compound) {
    let glows = e.str("id") == Some("minecraft:glow_item_frame");
    let item = e.compound("Item").map(crate::game::item::ItemStack::from_nbt).filter(|s| !s.is_empty());
    let mut states = Compound::new();
    states.insert("facing_direction", Tag::Int(e.int("Facing").unwrap_or(2) as i32));
    states.insert("item_frame_map_bit", Tag::Byte(item.as_ref().is_some_and(|s| s.info().name == "filled_map") as i8));
    states.insert("item_frame_photo_bit", Tag::Byte(0));
    let mut block = Compound::new();
    block.insert("name", Tag::String(if glows { "minecraft:glow_frame" } else { "minecraft:frame" }.into()));
    block.insert("states", Tag::Compound(states));
    block.insert("version", Tag::Int(bedrock_states::VERSION));
    let mut actor = Compound::new();
    actor.insert("id", Tag::String(if glows { "GlowItemFrame" } else { "ItemFrame" }.into()));
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        actor.insert(k, Tag::Int(v));
    }
    if let Some(item) = item.as_ref().and_then(item_disk_nbt) {
        actor.insert("Item", Tag::Compound(item));
        actor.insert("ItemRotation", Tag::Float(e.int("ItemRotation").unwrap_or(0) as f32 * 45.0));
        actor.insert("ItemDropChance", Tag::Float(1.0));
    }
    (block, actor)
}

/// Puts frames into a structure as the blocks they are there, where nothing else stands.
fn frames(b: &Building, c: &mut Compound) {
    let Some(inner) = c.get_mut("structure").and_then(|t| if let Tag::Compound(c) = t { Some(c) } else { None }) else { return };
    let (mut list, mut data) = (Vec::new(), Vec::new());
    let [_, h, d] = b.size.map(|v| v as usize);
    let mut put: Vec<(usize, usize)> = Vec::new();
    for e in b.living() {
        if !matches!(e.nbt.str("id"), Some("minecraft:item_frame" | "minecraft:glow_item_frame")) {
            continue;
        }
        let at = [e.block_pos.x, e.block_pos.y, e.block_pos.z];
        let Some(cell) = b.place(at).filter(|&i| b.cells[i] == NONE || b.cells[i] == 0) else { continue };
        let (block, actor) = frame_there(&e.nbt, at);
        let block = Tag::Compound(block);
        let n = list.iter().position(|b| *b == block).unwrap_or_else(|| {
            list.push(block);
            list.len() - 1
        });
        let i = ((at[0] as usize) * h + at[1] as usize) * d + at[2] as usize;
        put.push((i, n));
        let mut one = Compound::new();
        one.insert("block_entity_data", Tag::Compound(actor));
        data.push((i.to_string(), Tag::Compound(one)));
        debug_assert!(cell < b.cells.len());
    }
    let mut first = 0;
    if let Some(Tag::Compound(p)) = inner.get_mut("palette") {
        if let Some(Tag::Compound(p)) = p.get_mut("default") {
            if let Some(Tag::List(_, all)) = p.get_mut("block_palette") {
                first = all.len();
                all.extend(list);
            }
            if let Some(Tag::Compound(all)) = p.get_mut("block_position_data") {
                data.into_iter().for_each(|(k, v)| all.insert(k, v));
            }
        }
    }
    if let Some(Tag::List(_, layers)) = inner.get_mut("block_indices") {
        if let Some(Tag::IntArray(cells)) = layers.first_mut() {
            put.iter().for_each(|&(i, n)| cells[i] = (first + n) as i32);
        }
    }
}
