//! Buildings of before 1.13, when blocks were numbers and much of what a block is was kept beside it:
//! MCEdit's and WorldEdit's old schematics, and the game's own templates of then.

use super::{Building, NONE, block, empty, old, settle, three};
use crate::data::blocks::registry;
use crate::data::items;
use crate::game::banner::DYES;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::{has_prop, prop_value, with_prop};

/// What these files were written by: 1.12.2.
const VERSION: i32 = 1343;

/// Enchantments by the numbers they had.
const ENCHANTMENTS: [(i64, &str); 30] = [
    (0, "protection"),
    (1, "fire_protection"),
    (2, "feather_falling"),
    (3, "blast_protection"),
    (4, "projectile_protection"),
    (5, "respiration"),
    (6, "aqua_affinity"),
    (7, "thorns"),
    (8, "depth_strider"),
    (9, "frost_walker"),
    (10, "binding_curse"),
    (16, "sharpness"),
    (17, "smite"),
    (18, "bane_of_arthropods"),
    (19, "knockback"),
    (20, "fire_aspect"),
    (21, "looting"),
    (22, "sweeping"),
    (32, "efficiency"),
    (33, "silk_touch"),
    (34, "unbreaking"),
    (35, "fortune"),
    (48, "power"),
    (49, "punch"),
    (50, "flame"),
    (51, "infinity"),
    (61, "luck_of_the_sea"),
    (62, "lure"),
    (70, "mending"),
    (71, "vanishing_curse"),
];

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// Plain words as the text they became.
fn words(s: &str) -> String {
    serde_json::Value::String(s.into()).to_string()
}

/// An item: which one it was could be in its damage.
pub fn item(t: &mut Tag) {
    let Tag::Compound(c) = t else { return };
    let damage = c.int("Damage").unwrap_or(0);
    let name = match c.get("id") {
        Some(Tag::String(s)) => short(s).to_string(),
        Some(n) if (0..256).contains(&n.as_i64().unwrap_or(0)) => {
            let now = old::numbered(n.as_i64().unwrap_or(0) as u16, damage as u8).map_or("air", |s| old::split(s).0);
            c.insert("id", Tag::String(format!("minecraft:{now}")));
            c.remove("Damage");
            return;
        }
        Some(n) => old::numbered_item(n.as_i64().unwrap_or(0)).unwrap_or("air").to_string(),
        None => return,
    };
    let egg = c.compound("tag").and_then(|t| t.compound("EntityTag")).and_then(|e| e.str("id")).map(|i| format!("{}_spawn_egg", short(i)));
    let now = match (old::item_with_data(&name, damage), egg) {
        (_, Some(egg)) if name == "spawn_egg" => egg,
        (Some(now), _) => now.to_string(),
        _ => {
            if items::item_id(&name).is_some_and(|i| items::ITEMS[i as usize].max_damage > 0) && damage > 0 {
                if c.compound("tag").is_none() {
                    c.insert("tag", Tag::Compound(Compound::new()));
                }
                if let Some(Tag::Compound(t)) = c.get_mut("tag") {
                    t.insert("Damage", Tag::Int(damage as i32));
                }
            }
            name
        }
    };
    c.insert("id", Tag::String(format!("minecraft:{now}")));
    c.remove("Damage");
    let Some(Tag::Compound(tag)) = c.get_mut("tag") else { return };
    for (was, is) in [("ench", "Enchantments"), ("StoredEnchantments", "StoredEnchantments")] {
        let Some(Tag::List(ty, mut l)) = tag.remove(was) else { continue };
        for e in &mut l {
            let Tag::Compound(e) = e else { continue };
            if let Some(&(_, name)) = e.int("id").and_then(|i| ENCHANTMENTS.iter().find(|e| e.0 == i)) {
                e.insert("id", Tag::String(format!("minecraft:{name}")));
            }
        }
        tag.insert(is, Tag::List(ty, l));
    }
    if let Some(Tag::Compound(d)) = tag.get_mut("display") {
        if let Some(Tag::String(s)) = d.get_mut("Name") {
            *s = words(s);
        }
        if let Some(Tag::List(_, l)) = d.get_mut("Lore") {
            l.iter_mut().for_each(|t| {
                if let Tag::String(s) = t {
                    *s = words(s);
                }
            });
        }
    }
}

/// A block of a name of then that is none of today's: a head without saying whose.
pub fn placeholder(name: &str, props: &[(&str, &str)]) -> Option<u16> {
    let r = registry();
    match name {
        "skull" => match props.iter().find(|p| p.0 == "facing").map_or("up", |p| p.1) {
            "up" | "down" => Some(r.block("skeleton_skull")?.default),
            f => Some(with_prop(r.block("skeleton_wall_skull")?.default, "facing", f)),
        },
        // What is in a pot is kept beside it.
        n if n.starts_with("potted_") => Some(r.block("flower_pot")?.default),
        _ => None,
    }
}

/// The same block as another, with all of its properties that the other has too.
fn became(state: u16, name: &str) -> u16 {
    registry().state(name, |k| registry().prop(state, k)).unwrap_or(state)
}

/// What was kept beside a block and is the block itself today.
pub fn tell(b: &mut Building, i: usize, c: &mut Compound) {
    let state = b.cells[i];
    if state == NONE {
        return;
    }
    let name = registry().block_of(state).name;
    let dye = |n: Option<i64>, without: i64| DYES[n.unwrap_or(without).clamp(0, 15) as usize];
    b.cells[i] = match name {
        "skeleton_skull" | "skeleton_wall_skull" => {
            let (head, kind) = match c.int("SkullType").unwrap_or(0) {
                1 => ("wither_skeleton", "skull"),
                2 => ("zombie", "head"),
                3 => ("player", "head"),
                4 => ("creeper", "head"),
                5 => ("dragon", "head"),
                _ => ("skeleton", "skull"),
            };
            let wall = if name == "skeleton_wall_skull" { "wall_" } else { "" };
            let s = became(state, &format!("{head}_{wall}{kind}"));
            if wall.is_empty() { with_prop(s, "rotation", &c.int("Rot").unwrap_or(0).rem_euclid(16).to_string()) } else { s }
        }
        "red_bed" => became(state, &format!("{}_bed", dye(c.int("color"), 14))),
        "white_banner" | "white_wall_banner" => {
            let base = dye(Some(15 - c.int("Base").unwrap_or(15)), 0);
            if let Some(Tag::List(_, l)) = c.get_mut("Patterns") {
                for p in l {
                    if let Tag::Compound(p) = p {
                        let color = p.int("Color").unwrap_or(0);
                        p.insert("Color", Tag::Int(15 - color as i32));
                    }
                }
            }
            became(state, &name.replace("white", base))
        }
        "flower_pot" => {
            let data = c.int("Data").unwrap_or(0);
            let plant = match c.get("Item") {
                Some(Tag::String(s)) => {
                    let s = short(s);
                    old::item_with_data(s, data).or_else(|| old::item(s, VERSION)).unwrap_or(s).to_string()
                }
                Some(n) => old::numbered(n.as_i64().unwrap_or(0) as u16, data as u8).unwrap_or("air").to_string(),
                None => return,
            };
            registry().block(&format!("potted_{plant}")).map_or(state, |b| b.default)
        }
        "note_block" => with_prop(state, "note", &c.int("note").unwrap_or(0).clamp(0, 24).to_string()),
        _ if name.ends_with("_sign") => {
            for line in ["Text1", "Text2", "Text3", "Text4"] {
                if let Some(Tag::String(s)) = c.get_mut(line) {
                    // (Before 1.8 they were plain words.)
                    if serde_json::from_str::<serde_json::Value>(s).is_err() || s == "null" {
                        *s = words(if s == "null" { "" } else { s });
                    }
                }
            }
            state
        }
        _ => state,
    };
}

/// What every building of then needs once its blocks are there.
pub fn finish(b: &mut Building) {
    settle::pair_chests(b);
    settle::settle(b, true);
}

/// A picture or a frame as 1.13 has it. Nothing else of what lived then is taken along.
fn hanging(e: &Compound) -> Option<Compound> {
    let mut c = e.clone();
    let kind = match short(e.str("id")?) {
        "Painting" | "painting" => "painting",
        "ItemFrame" | "item_frame" => "item_frame",
        "ArmorStand" | "armor_stand" => "armor_stand",
        _ => return None,
    };
    c.insert("id", Tag::String(format!("minecraft:{kind}")));
    let facing = c.int("Facing").or_else(|| c.int("Direction")).unwrap_or(0);
    match kind {
        "painting" => {
            let motive = e.str("Motive").unwrap_or("Kebab");
            let mut name = String::from("minecraft:");
            for (i, l) in motive.chars().enumerate() {
                if l.is_ascii_uppercase() && i > 0 {
                    name.push('_');
                }
                name.push(l.to_ascii_lowercase());
            }
            c.insert("Motive", Tag::String(name));
            c.insert("Facing", Tag::Byte(facing as i8));
        }
        // South, west, north, east, today counted with down and up.
        "item_frame" => c.insert("Facing", Tag::Byte([3, 4, 2, 5][facing.rem_euclid(4) as usize])),
        _ => {}
    }
    Some(c)
}

/// `.schematic`: the number and the data of every block.
pub fn schematic(c: &Compound) -> Result<Building, String> {
    let length = |k: &str| c.int(k).map(|v| v as u16 as u32).ok_or_else(|| format!("the file does not say its {k}"));
    let mut b = empty([length("Width")?, length("Height")?, length("Length")?])?;
    let blocks = c.byte_array("Blocks").expect("it was there");
    let (data, more) = (c.byte_array("Data").unwrap_or(&[]), c.byte_array("AddBlocks").unwrap_or(&[]));
    if blocks.len() < b.cells.len() {
        return Err("the file has fewer blocks than it says".into());
    }
    let mut known: std::collections::HashMap<(u16, u8), Result<u16, String>> = Default::default();
    for i in 0..b.cells.len() {
        let high = more.get(i / 2).map_or(0, |v| if i % 2 == 0 { v & 15 } else { v >> 4 });
        let (id, data) = (blocks[i] as u16 | (high as u16) << 8, data.get(i).copied().unwrap_or(0) & 15);
        let state = known.entry((id, data)).or_insert_with(|| {
            let (name, props) = old::split(old::numbered(id, data).ok_or_else(|| format!("number {id}:{data}"))?);
            // (These are today's names already.)
            placeholder(name, &props).map_or_else(|| block(name, &props, crate::data::generated::DATA_VERSION), Ok)
        });
        let state = state.clone();
        b.put(i, &state);
    }
    let of = |k: [&str; 3]| k.map(|k| c.int(k).unwrap_or(0) as i32);
    b.offset = of(["WEOffsetX", "WEOffsetY", "WEOffsetZ"]);
    let origin = of(["WEOriginX", "WEOriginY", "WEOriginZ"]);
    for t in c.list("TileEntities").unwrap_or(&[]) {
        let Some(t) = t.as_compound() else { continue };
        let at = ["x", "y", "z"].map(|k| t.int(k).unwrap_or(-1) as i32);
        if let Some(i) = b.place(at) {
            b.hold(i, t.clone(), VERSION);
        }
    }
    let size = b.size.map(|s| s as f64);
    for e in c.list("Entities").unwrap_or(&[]) {
        let Some((at, e)) = e.as_compound().and_then(|e| Some((three(e.get("Pos"))?, hanging(e)?))) else { continue };
        let inside = |p: &[f64; 3]| (0..3).all(|a| p[a] > -1.0 && p[a] < size[a] + 1.0);
        let moved: [f64; 3] = std::array::from_fn(|a| at[a] - origin[a] as f64);
        if let Some(at) = [at, moved].into_iter().find(inside) {
            b.add(at, e, VERSION);
        }
    }
    finish(&mut b);
    Ok(b)
}
