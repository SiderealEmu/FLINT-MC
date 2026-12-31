//! Structures in Bedrock's own format (`.mcstructure`), for the structure block screen: its
//! Export button writes them to a file, and its Load mode draws them. Laid out as Mojang's
//! server 1.26.71 answers.

use super::item::saved_nbt as disk_nbt;
use crate::command::snbt::to_snbt;
use crate::data::{bedrock_states, blocks::registry};
use crate::game::container::read_items;
use crate::game::item::ItemStack;
use crate::game::mob::types;
use crate::nbt::{Compound, Tag};
use crate::world::building::being_there;
use crate::world::encode::{bedrock_block_actor, bedrock_water_layer};
use crate::world::worldgen::structure::template::{EntityInfo, Template};
use std::collections::HashMap;

fn ints(v: [i32; 3]) -> Tag {
    Tag::List(3, v.map(Tag::Int).to_vec())
}

/// The palette of block states a structure uses.
#[derive(Default)]
struct Palette {
    states: Vec<Tag>,
    /// By Java state: its place in the palette (-1 for a block Bedrock does not have).
    known: HashMap<u16, i32>,
    /// The same by what is written of it: Java states that are one block on Bedrock share its entry.
    written: HashMap<String, i32>,
}

impl Palette {
    fn index(&mut self, state: u16) -> i32 {
        if let Some(&i) = self.known.get(&state) {
            return i;
        }
        let i = match bedrock_states::named(state) {
            Some(c) => {
                let c = Tag::Compound(c);
                *self.written.entry(to_snbt(&c)).or_insert_with(|| {
                    self.states.push(c);
                    self.states.len() as i32 - 1
                })
            }
            None => -1,
        };
        self.known.insert(state, i);
        i
    }
}

/// The structure `t` as Bedrock saves it, its lowest corner at `origin` in the world.
pub fn structure(t: &Template, origin: [i32; 3]) -> Compound {
    let size = [t.size.x, t.size.y, t.size.z].map(|v| v.max(0));
    let cells = size.iter().map(|&v| v as usize).product();
    // Which block of the palette stands where (z counts fastest, then y), and in a second
    // layer the water it stands in.
    let (mut blocks, mut water) = (vec![-1; cells], Vec::new());
    let (mut palette, mut data) = (Palette::default(), Compound::new());
    for b in t.palettes.first().into_iter().flat_map(|p| p.iter()) {
        let p = [b.pos.x, b.pos.y, b.pos.z];
        if (0..3).any(|a| !(0..size[a]).contains(&p[a])) {
            continue;
        }
        let at = ((p[0] * size[1] + p[1]) * size[2] + p[2]) as usize;
        blocks[at] = palette.index(b.state);
        if bedrock_water_layer(b.state) {
            water.resize(cells, -1);
            water[at] = palette.index(crate::data::generated::WATER);
        }
        let world = [origin[0] + p[0], origin[1] + p[1], origin[2] + p[2]];
        if let Some(actor) = block_actor(b.state, b.nbt.as_deref(), world) {
            let mut c = Compound::new();
            c.insert("block_entity_data", Tag::Compound(actor));
            data.insert(at.to_string(), Tag::Compound(c));
        }
    }
    // (Arrays since format version 2; version 1 had lists.)
    let mut layers = vec![Tag::IntArray(blocks)];
    if !water.is_empty() {
        layers.push(Tag::IntArray(water));
    }
    let mut default = Compound::new();
    default.insert("block_palette", Tag::List(10, palette.states));
    default.insert("block_position_data", Tag::Compound(data));
    let mut palettes = Compound::new();
    palettes.insert("default", Tag::Compound(default));
    let entities = t.entities.iter().enumerate().filter_map(|(i, e)| entity(e, i, origin)).map(Tag::Compound).collect();
    let mut inner = Compound::new();
    inner.insert("block_indices", Tag::List(11, layers));
    inner.insert("entities", Tag::List(10, entities));
    inner.insert("palette", Tag::Compound(palettes));
    let mut c = Compound::new();
    c.insert("compression", Tag::Int(0));
    c.insert("format_version", Tag::Int(2));
    c.insert("size", ints(size));
    c.insert("structure", Tag::Compound(inner));
    c.insert("structure_world_origin", ints(origin));
    c
}

/// A list of items in a block or entity as Bedrock keeps it (`slot`: Bedrock's number of a
/// Java slot).
fn items(be: &Compound, slot: impl Fn(usize) -> usize) -> Tag {
    let list = read_items(be.list("Items"), 54);
    let one = |(i, s): (usize, &ItemStack)| {
        let mut c = disk_nbt(s)?;
        c.insert("Slot", Tag::Byte(slot(i) as i8));
        Some(Tag::Compound(c))
    };
    Tag::List(10, list.iter().enumerate().filter_map(one).collect())
}

/// What Bedrock keeps about a block besides its state: what its clients are shown, and what
/// lies in it.
pub fn block_actor(state: u16, be: Option<&Compound>, at: [i32; 3]) -> Option<Compound> {
    let name = registry().block_of(state).name;
    if let (true, Some(be)) = (name.ends_with("command_block"), be) {
        return Some(super::conn::cmd::command_block_actor(at, state, be));
    }
    // (A plugin's bed is itself in a file, whoever is in it.)
    let shown = if registry().for_bedrock(state).is_some() { None } else { bedrock_block_actor(at[0], at[1], at[2], state, be) };
    let id = match name {
        "hopper" => "Hopper",
        "dispenser" => "Dispenser",
        "dropper" => "Dropper",
        "furnace" => "Furnace",
        "blast_furnace" => "BlastFurnace",
        "smoker" => "Smoker",
        "brewing_stand" => "BrewingStand",
        "jukebox" => "Jukebox",
        "note_block" => "Music",
        "comparator" => "Comparator",
        "daylight_detector" => "DaylightDetector",
        "end_portal" => "EndPortal",
        "end_gateway" => "EndGateway",
        "bee_nest" | "beehive" => "Beehive",
        "sculk_sensor" => "SculkSensor",
        "calibrated_sculk_sensor" => "CalibratedSculkSensor",
        "sculk_shrieker" => "SculkShrieker",
        "sculk_catalyst" => "SculkCatalyst",
        "creaking_heart" => "CreakingHeart",
        "piston" | "sticky_piston" => "PistonArm",
        _ => "",
    };
    let mut c = match shown {
        // (What players are told of a vault is not what a file has to know.)
        Some(_) if name == "vault" => vault(be, at),
        Some(c) => c,
        None if id.is_empty() => return None,
        None => {
            let mut c = Compound::new();
            c.insert("id", Tag::String(id.into()));
            for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
                c.insert(k, Tag::Int(v));
            }
            c.insert("BlockEntityVersion", Tag::Int(0));
            c
        }
    };
    if id == "Music" {
        // (Its note is no part of the block there.)
        let note = registry().prop(state, "note").and_then(|n| n.parse::<i8>().ok()).unwrap_or(0);
        c.insert("note", Tag::Byte(note));
    }
    if id == "PistonArm" {
        // 0 is drawn back, 2 is out.
        let out = registry().prop(state, "extended") == Some("true");
        for k in ["AttachedBlocks", "BreakBlocks"] {
            c.insert(k, Tag::List(3, Vec::new()));
        }
        for k in ["LastProgress", "Progress"] {
            c.insert(k, Tag::Float(out as i8 as f32));
        }
        for k in ["NewState", "State"] {
            c.insert(k, Tag::Byte(out as i8 * 2));
        }
        c.insert("Sticky", Tag::Byte((name == "sticky_piston") as i8));
    }
    let Some(be) = be else { return Some(c) };
    if matches!(
        c.str("id"),
        Some("Chest" | "Barrel" | "ShulkerBox" | "Crafter" | "Hopper" | "Dispenser" | "Dropper" | "Furnace" | "BlastFurnace" | "Smoker" | "ChiseledBookshelf")
    ) {
        c.insert("Items", items(be, |i| i));
    }
    let number = |k: &str| be.int(k).unwrap_or(0);
    match id {
        // Bedrock counts what is brewed in first, then the bottles.
        "BrewingStand" => c.insert("Items", items(be, |i| [1, 2, 3, 0].get(i).copied().unwrap_or(i))),
        "Jukebox" => {
            if let Some(disc) = be.compound("RecordItem").and_then(|i| disk_nbt(&ItemStack::from_nbt(i))) {
                c.insert("RecordItem", Tag::Compound(disc));
            }
        }
        "Hopper" => c.insert("TransferCooldown", Tag::Int(number("TransferCooldown") as i32)),
        "Comparator" => c.insert("OutputSignal", Tag::Int(number("OutputSignal") as i32)),
        "Furnace" | "BlastFurnace" | "Smoker" => {
            for (theirs, ours) in [("BurnTime", "lit_time_remaining"), ("BurnDuration", "lit_total_time"), ("CookTime", "cooking_time_spent")] {
                c.insert(theirs, Tag::Short(number(ours).clamp(0, 32_767) as i16));
            }
        }
        "EndGateway" => {
            c.insert("Age", Tag::Int(number("Age").clamp(0, i32::MAX as i64) as i32));
            c.insert("ExitPortal", ints(be.ints::<3>("exit_portal").unwrap_or_default()));
        }
        "Beehive" => {
            let one = |t: &Tag| {
                let bee = t.as_compound()?;
                let inside = Compound::of(vec![("id".into(), Tag::String("minecraft:bee".into()))]);
                let e = EntityInfo { pos: [0.0; 3], block_pos: Default::default(), nbt: bee.compound("entity_data").filter(|e| e.str("id").is_some()).cloned().unwrap_or(inside) };
                let mut c = Compound::new();
                c.insert("ActorIdentifier", Tag::String("minecraft:bee<>".into()));
                c.insert("SaveData", Tag::Compound(entity(&e, 0, at)?));
                let left = bee.int("min_ticks_in_hive").unwrap_or(600) - bee.int("ticks_in_hive").unwrap_or(0);
                c.insert("TicksLeftToStay", Tag::Int(left.clamp(1, 2400) as i32));
                Some(Tag::Compound(c))
            };
            let all: Vec<Tag> = be.list("bees").unwrap_or(&[]).iter().filter_map(one).collect();
            if !all.is_empty() {
                c.insert("Occupants", Tag::List(10, all));
            }
        }
        _ => {}
    }
    match id {
        "BrewingStand" => {
            c.insert("CookTime", Tag::Short(number("BrewTime").clamp(0, 400) as i16));
            c.insert("FuelAmount", Tag::Short(number("Fuel").clamp(0, 20) as i16));
            c.insert("FuelTotal", Tag::Short(20));
        }
        // (What was shown of them has no more than what is seen.)
        _ if name == "decorated_pot" => {
            if let Some(item) = be.compound("item").and_then(|i| disk_nbt(&ItemStack::from_nbt(i))) {
                c.insert("item", Tag::Compound(item));
            }
        }
        _ => {}
    }
    crate::world::building::bedrock::treasure_there(be, &mut c);
    // Which mobs come out of it. (Both have the same names for that.)
    if c.str("id") == Some("TrialSpawner") {
        for k in ["normal_config", "ominous_config"] {
            if let Some(named) = be.str(k) {
                c.insert(k, Tag::String(named.into()));
            }
        }
    }
    if let Some(n) = be.get("CustomName") {
        c.insert("CustomName", Tag::String(crate::text::Text(n.clone()).to_bedrock()));
    }
    Some(c)
}

/// A vault: which key opens it, and what it gives for that.
fn vault(be: Option<&Compound>, at: [i32; 3]) -> Compound {
    let v = crate::game::trial::Vault::load(be);
    let mut config = Compound::new();
    config.insert("activation_range", Tag::Float(v.activation_range as f32));
    config.insert("deactivation_range", Tag::Float(v.deactivation_range as f32));
    if let Some(key) = disk_nbt(&v.key_item) {
        config.insert("key_item", Tag::Compound(key));
    }
    config.insert("loot_table", Tag::String(crate::world::building::bedrock::loot_table_there(&v.loot_table)));
    config.insert("override_loot_table_to_display", Tag::String(v.display_loot_table.as_deref().map(crate::world::building::bedrock::loot_table_there).unwrap_or_default()));
    let mut data = Compound::new();
    data.insert("items_to_eject", Tag::List(10, Vec::new()));
    data.insert("rewarded_players", Tag::List(4, Vec::new()));
    data.insert("state_updating_resumes_at", Tag::Long(0));
    let mut c = Compound::new();
    c.insert("id", Tag::String("Vault".into()));
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        c.insert(k, Tag::Int(v));
    }
    c.insert("config", Tag::Compound(config));
    c.insert("data", Tag::Compound(data));
    c
}

/// An entity as Bedrock saves it. None for what is no entity there.
fn entity(e: &EntityInfo, i: usize, origin: [i32; 3]) -> Option<Compound> {
    // (A painting takes its place from the block it hangs in: in a file nobody knows that.)
    if e.nbt.str("id").is_some_and(|id| id.ends_with("painting")) {
        return None;
    }
    let mut c = being(&e.nbt, std::array::from_fn(|a| origin[a] as f64 + e.pos[a]), -1 - i as i64)?;
    c.insert("Persistent", Tag::Byte(1));
    Some(c)
}

/// What Java saves of a creature or a thing as Bedrock saves it, at `at` and by the number `id`.
pub fn being(e: &Compound, at: [f64; 3], id: i64) -> Option<Compound> {
    let kind = types::get(types::by_name(e.str("id")?)?);
    // What is a block on Bedrock (frames).
    if kind.bedrock.is_empty() || matches!(kind.name, "item_frame" | "glow_item_frame") {
        return None;
    }
    let mut c = Compound::new();
    c.insert("identifier", Tag::String(kind.bedrock.into()));
    c.insert("UniqueID", Tag::Long(id));
    c.insert("Pos", Tag::List(5, at.map(|v| Tag::Float(v as f32)).to_vec()));
    let turn = |i: usize| e.list("Rotation").and_then(|l| l.get(i)).and_then(Tag::as_f64).unwrap_or(0.0) as f32;
    c.insert("Rotation", Tag::List(5, vec![Tag::Float(turn(0)), Tag::Float(turn(1))]));
    c.insert("Persistent", Tag::Byte((e.flag("PersistenceRequired") || e.get("CustomName").is_some()) as i8));
    if let Some(n) = e.get("CustomName") {
        c.insert("CustomName", Tag::String(crate::text::Text(n.clone()).to_bedrock()));
        c.insert("CustomNameVisible", Tag::Byte(e.flag("CustomNameVisible") as i8));
    }
    if e.int("Age").is_some_and(|a| a < 0) || e.flag("IsBaby") {
        c.insert("IsBaby", Tag::Byte(1));
        if let Some(age) = e.int("Age") {
            c.insert("Age", Tag::Int(age as i32));
        }
    }
    being_there::tell(kind, e, &mut c).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::structure::template::BlockInfo;
    use std::sync::Arc;

    /// The box of the recording from Mojang's server: stone, stairs, a chest with apples, air,
    /// and a hole where a structure void was; here also a slab in water.
    #[test]
    fn a_box_of_blocks_in_bedrocks_format() {
        let r = registry();
        let state = |n: &str, props: &[(&str, &str)]| r.state(n, |k| props.iter().find(|p| p.0 == k).map(|p| p.1)).unwrap();
        let mut apples = Compound::new();
        apples.insert("Slot", Tag::Byte(3));
        apples.insert("id", Tag::String("minecraft:apple".into()));
        apples.insert("count", Tag::Int(5));
        let mut chest = Compound::new();
        chest.insert("id", Tag::String("minecraft:chest".into()));
        chest.insert("Items", Tag::List(10, vec![Tag::Compound(apples)]));
        let at = |x, y, z| crate::world::worldgen::feature::level::P::new(x, y, z);
        let block = |x, y, z, state, nbt: Option<Compound>| BlockInfo { pos: at(x, y, z), state, nbt: nbt.map(Arc::new) };
        let slab = state("oak_slab", &[("type", "bottom"), ("waterlogged", "true")]);
        let mut cow = Compound::new();
        cow.insert("id", Tag::String("minecraft:cow".into()));
        cow.insert("Age", Tag::Int(-100));
        let mut display = Compound::new();
        display.insert("id", Tag::String("minecraft:text_display".into()));
        let entity = |nbt| EntityInfo { pos: [0.5, 1.0, 1.5], block_pos: at(0, 1, 1), nbt };
        let t = Template {
            size: at(2, 2, 2),
            palettes: vec![vec![
                block(0, 0, 0, state("stone", &[]), None),
                block(0, 0, 1, state("oak_stairs", &[("facing", "south"), ("half", "top")]), None),
                block(1, 0, 0, slab, None),
                block(1, 1, 1, state("stone", &[]), None),
                block(0, 1, 1, state("air", &[]), None),
                block(0, 1, 0, state("chest", &[]), Some(chest)),
            ]
            .into()],
            entities: vec![entity(cow), entity(display)],
            author: String::new(),
        };
        let c = structure(&t, [21, -60, 20]);
        assert_eq!((c.int("format_version"), c.get("size"), c.get("structure_world_origin")), (Some(2), Some(&ints([2, 2, 2])), Some(&ints([21, -60, 20]))));
        let inner = c.compound("structure").unwrap();
        assert_eq!(inner.list("block_indices").unwrap(), [[0, 1, 5, 4, 2, -1, -1, 0], [-1, -1, -1, -1, 3, -1, -1, -1]].map(|l| Tag::IntArray(l.to_vec())));
        let palette = inner.compound("palette").and_then(|p| p.compound("default")).unwrap();
        let names: Vec<&str> = palette.list("block_palette").unwrap().iter().filter_map(|b| b.as_compound()?.str("name")).collect();
        assert_eq!(names, ["minecraft:stone", "minecraft:oak_stairs", "minecraft:oak_slab", "minecraft:water", "minecraft:air", "minecraft:chest"]);
        let data = palette.compound("block_position_data").unwrap();
        let actor = data.compound("2").and_then(|d| d.compound("block_entity_data")).unwrap();
        assert_eq!((actor.str("id"), actor.int("x"), actor.int("y"), actor.int("z")), (Some("Chest"), Some(21), Some(-59), Some(20)));
        let item = actor.list("Items").unwrap()[0].as_compound().unwrap();
        assert_eq!((item.str("Name"), item.int("Count"), item.int("Slot")), (Some("minecraft:apple"), Some(5), Some(3)));
        let entities = inner.list("entities").unwrap();
        assert_eq!(entities.len(), 1);
        let cow = entities[0].as_compound().unwrap();
        assert_eq!((cow.str("identifier"), cow.int("IsBaby")), (Some("minecraft:cow"), Some(1)));
        assert_eq!(cow.get("Pos"), Some(&Tag::List(5, vec![Tag::Float(21.5), Tag::Float(-59.0), Tag::Float(21.5)])));
    }
}
