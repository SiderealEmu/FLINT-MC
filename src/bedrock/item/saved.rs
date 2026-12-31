//! What a stack that Bedrock saved carries beside its wear and its enchantments, as Java's
//! components: the other way of `user_nbt`.

use super::{GOAT_HORNS, MATERIALS, PATTERNS, POTIONS, STEWS, from_disk, potion_contents, strip};
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::game::banner::{self, DYES};
use crate::nbt::{Compound, Tag};

fn list_of(c: &Compound, key: &str) -> Vec<ItemStack> {
    c.list(key).unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(from_disk).filter(|s| !s.is_empty()).collect()
}

/// What the number beside a stack's name says of it where Java has a component for that: which potion it is, which
/// horn, which stew.
pub fn numbered(s: &mut ItemStack, id: &str, n: i64) {
    let n = n.max(0) as usize;
    match s.info().name {
        "potion" | "splash_potion" | "lingering_potion" => {
            if let Some(p) = POTIONS.get(n) {
                s.set_component("potion_contents", potion_contents(p));
            }
        }
        "arrow" if n > 0 && id.ends_with("arrow") => {
            if let (Some(p), Some(tipped)) = (POTIONS.get(n - 1), item_id("tipped_arrow")) {
                *s = ItemStack::new(tipped, s.count);
                s.set_component("potion_contents", potion_contents(p));
            }
        }
        "goat_horn" => {
            if let Some(h) = GOAT_HORNS.get(n) {
                s.set_component("instrument", Tag::String(format!("minecraft:{h}")));
            }
        }
        "suspicious_stew" => {
            if let Some((effect, ticks)) = STEWS.get(n) {
                let mut c = Compound::new();
                c.insert("id", Tag::String(format!("minecraft:{effect}")));
                c.insert("duration", Tag::Int(*ticks));
                s.set_component("suspicious_stew_effects", Tag::List(10, vec![Tag::Compound(c)]));
            }
        }
        "ominous_bottle" => s.set_component("ominous_bottle_amplifier", Tag::Int(n.min(4) as i32)),
        // (How worn a tool is, before that got a place of its own.)
        _ if n > 0 && s.max_damage() > 0 => s.set_damage(n.min(s.max_damage() as usize) as u16),
        _ => {}
    }
}

/// The number of a map of Bedrock's, which is twice as long there, until it has one of its own here.
/// (Many differ in their upper half alone.)
pub fn map_number(id: i64) -> i32 {
    ((id >> 32) as i32).wrapping_mul(0x01e3_779b).wrapping_add(id as i32)
}

/// Takes what `tag` says into the stack.
pub fn take(s: &mut ItemStack, tag: &Compound) {
    let name = s.info().name;
    if let Some(d) = tag.compound("display") {
        if let Some(n) = d.str("Name").filter(|n| !n.is_empty()) {
            s.set_component("custom_name", Tag::String(n.into()));
        }
        let lore: Vec<Tag> = d.list("Lore").unwrap_or(&[]).iter().filter(|t| t.as_str().is_some()).cloned().collect();
        if !lore.is_empty() {
            s.set_component("lore", Tag::List(8, lore));
        }
    }
    if let Some(cost) = tag.int("RepairCost").filter(|c| *c > 0) {
        s.set_component("repair_cost", Tag::Int(cost as i32));
    }
    if tag.flag("Unbreakable") {
        s.set_component("unbreakable", Tag::Compound(Compound::new()));
    }
    // (A firework star is drawn in this colour, which is no dye of its own.)
    if let Some(argb) = tag.int("customColor").filter(|_| name != "firework_star") {
        s.set_component("dyed_color", Tag::Int(argb as i32 & 0xff_ffff));
    }
    if let Some(t) = tag.compound("Trim") {
        let (material, pattern) = (t.str("Material").map(strip), t.str("Pattern").map(strip));
        if let (Some(m), Some(p)) = (MATERIALS.iter().find(|m| Some(m.0) == material), PATTERNS.iter().find(|p| Some(**p) == pattern)) {
            let mut c = Compound::new();
            c.insert("material", Tag::String(format!("minecraft:{}", m.0)));
            c.insert("pattern", Tag::String(format!("minecraft:{p}")));
            s.set_component("trim", Tag::Compound(c));
        }
    }
    if name.ends_with("_banner") || name == "shield" {
        if let Some(layers) = banner::from_bedrock(tag) {
            s.set_component("banner_patterns", banner::layers_tag(&layers));
        }
        if let Some(base) = tag.int("Base").filter(|_| name == "shield") {
            s.set_component("base_color", Tag::String(DYES[(15 - base).clamp(0, 15) as usize].into()));
        }
    }
    if let Some(f) = tag.compound("Fireworks") {
        let mut c = Compound::new();
        c.insert("flight_duration", Tag::Byte(f.int("Flight").unwrap_or(1) as i8));
        let bursts: Vec<Tag> = f.list("Explosions").unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(|e| Tag::Compound(burst(e))).collect();
        if !bursts.is_empty() {
            c.insert("explosions", Tag::List(10, bursts));
        }
        s.set_component("fireworks", Tag::Compound(c));
    }
    if let Some(e) = tag.compound("FireworksItem") {
        s.set_component("firework_explosion", Tag::Compound(burst(e)));
    }
    match name {
        "writable_book" | "written_book" => book(s, tag),
        // The number of the map; whoever knows how it is called here puts that in its place.
        "filled_map" => {
            if let Some(id) = tag.long("map_uuid") {
                s.set_component("map_id", Tag::Int(map_number(id)));
            }
        }
        "bundle" => bundle(s, tag),
        _ if name.ends_with("_bundle") => bundle(s, tag),
        "crossbow" => {
            if let Some(shot) = tag.compound("chargedItem").map(from_disk).filter(|s| !s.is_empty()) {
                s.set_component("charged_projectiles", Tag::List(10, vec![Tag::Compound(shot.to_template())]));
            }
        }
        "decorated_pot" => {
            if let Some(sides) = sherds(tag) {
                s.set_component("pot_decorations", Tag::Compound(sides));
            }
        }
        _ => {
            // A shulker box, or a chest somebody took with all that was in it.
            let mut items = vec![ItemStack::EMPTY; 54];
            for (n, c) in tag.list("Items").unwrap_or(&[]).iter().filter_map(Tag::as_compound).enumerate() {
                if let Some(at) = items.get_mut(c.int("Slot").unwrap_or(n as i64).max(0) as usize) {
                    *at = from_disk(c);
                }
            }
            if let Some(t) = crate::game::container::items_to_component(&items) {
                s.set_component("container", t);
            }
        }
    }
}

fn bundle(s: &mut ItemStack, tag: &Compound) {
    let held: Vec<Tag> = list_of(tag, "storage_item_component_content").iter().map(|s| Tag::Compound(s.to_template())).collect();
    if !held.is_empty() {
        s.set_component("bundle_contents", Tag::List(10, held));
    }
}

/// The four sides of a decorated pot, if one of them is no brick.
pub fn sherds(c: &Compound) -> Option<Compound> {
    let sides: Vec<&str> = c.list("sherds")?.iter().filter_map(Tag::as_str).collect();
    if sides.iter().all(|s| s.is_empty() || strip(s) == "brick") {
        return None;
    }
    let sides = ["back", "left", "right", "front"].into_iter().zip(sides).filter(|(_, v)| !v.is_empty());
    Some(Compound::of(sides.map(|(k, v)| (k.to_string(), Tag::String(v.into()))).collect()))
}

fn book(s: &mut ItemStack, tag: &Compound) {
    let text = |p: &Tag| p.as_compound().and_then(|p| p.str("text")).unwrap_or("").to_string();
    let pages: Vec<Tag> = tag.list("pages").unwrap_or(&[]).iter().take(100).map(|p| Tag::String(text(p))).collect();
    let mut c = Compound::new();
    if s.info().name == "writable_book" {
        if pages.is_empty() {
            return;
        }
        c.insert("pages", Tag::List(8, pages));
        s.set_component("writable_book_content", Tag::Compound(c));
        return;
    }
    // (Java's titles are no longer than this.)
    c.insert("title", Tag::String(tag.str("title").unwrap_or("").chars().take(32).collect()));
    c.insert("author", Tag::String(tag.str("author").unwrap_or("").into()));
    c.insert("generation", Tag::Int(tag.int("generation").unwrap_or(0).clamp(0, 3) as i32));
    c.insert("pages", Tag::List(8, pages));
    s.set_component("written_book_content", Tag::Compound(c));
}

/// A firework's burst: its dyes count down from 15 there.
fn burst(e: &Compound) -> Compound {
    let shape = ["small_ball", "large_ball", "star", "creeper", "burst"][e.int("FireworkType").unwrap_or(0).clamp(0, 4) as usize];
    let colors = |k: &str| {
        let dyes: Vec<u8> = match e.get(k) {
            Some(Tag::ByteArray(b)) => b.to_vec(),
            Some(Tag::List(_, l)) => l.iter().filter_map(|n| Some(n.as_i64()? as u8)).collect(),
            _ => Vec::new(),
        };
        dyes.iter().map(|d| crate::game::recipe::FIREWORK_TINT[15 - (d & 15) as usize] as i32).collect::<Vec<i32>>()
    };
    let mut c = Compound::new();
    c.insert("shape", Tag::String(shape.into()));
    for (theirs, ours) in [("FireworkColor", "colors"), ("FireworkFade", "fade_colors")] {
        let of = colors(theirs);
        if !of.is_empty() {
            c.insert(ours, Tag::IntArray(of));
        }
    }
    for (theirs, ours) in [("FireworkTrail", "has_trail"), ("FireworkFlicker", "has_twinkle")] {
        if e.flag(theirs) {
            c.insert(ours, Tag::Byte(1));
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::super::saved_nbt;
    use super::*;

    fn stack(name: &str, components: &str) -> ItemStack {
        let mut s = ItemStack::new(crate::data::items::item_id(name).unwrap(), 1);
        for (k, v) in crate::command::snbt::parse_str(components).unwrap().as_compound().unwrap().0.iter() {
            s.set_component(k, v.clone());
        }
        s
    }

    #[test]
    fn what_a_stack_carries_goes_there_and_back() {
        for (name, components) in [
            ("diamond_sword", r#"{custom_name:"Edge",lore:["one","two"],repair_cost:3,enchantments:{"minecraft:sharpness":4}}"#),
            ("leather_boots", "{dyed_color:1122867}"),
            ("iron_helmet", r#"{trim:{material:"minecraft:gold",pattern:"minecraft:eye"}}"#),
            ("red_banner", r#"{banner_patterns:[{pattern:"minecraft:cross",color:"blue"}]}"#),
            ("firework_rocket", r#"{fireworks:{flight_duration:2b,explosions:[{shape:"star",colors:[I;11743532],has_trail:1b}]}}"#),
            ("written_book", r#"{written_book_content:{title:"T",author:"A",generation:1,pages:["one","two"]}}"#),
            ("writable_book", r#"{writable_book_content:{pages:["a page"]}}"#),
            ("crossbow", r#"{charged_projectiles:[{id:"minecraft:arrow"}]}"#),
            ("lime_shulker_box", r#"{container:[{slot:4,item:{id:"minecraft:stone",count:7}}]}"#),
            ("bundle", r#"{bundle_contents:[{id:"minecraft:stone",count:7}]}"#),
            ("filled_map", "{map_id:7}"),
            ("tipped_arrow", r#"{potion_contents:{potion:"minecraft:swiftness"}}"#),
            ("goat_horn", r#"{instrument:"minecraft:seek_goat_horn"}"#),
            ("ominous_bottle", "{ominous_bottle_amplifier:3}"),
            ("suspicious_stew", r#"{suspicious_stew_effects:[{id:"minecraft:weakness",duration:140}]}"#),
            ("potion", r#"{potion_contents:{potion:"minecraft:strong_healing"}}"#),
        ] {
            let was = stack(name, components);
            let there = saved_nbt(&was).unwrap();
            let back = from_disk(&there);
            assert_eq!(back.to_nbt(), was.to_nbt(), "{there:?}");
        }
        assert_eq!(super::super::DYE_COLOR.len(), 16);
    }
}
