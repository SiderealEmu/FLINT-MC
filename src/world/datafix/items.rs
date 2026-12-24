//! Items: a `tag` with anything in it until 1.20.4, components since; and how the components
//! changed after that.

use super::text::{plain_translation, translation};
use super::walk::short;
use super::{compound, dye, elements, on, string, walk, Fields};
use crate::nbt::{Compound, Tag};

/// The id of an item, without `minecraft:`.
pub fn id(item: &Compound) -> &str {
    short(item.str("id").unwrap_or(""))
}

/// `V99.addNames`: the block entity and the entity in an item say what they are.
pub fn name_inner_data(item: &mut Compound) {
    let id = id(item).to_string();
    item.inner("tag", |tag| {
        if id != "air" {
            tag.inner("BlockEntityTag", |b| {
                // (Blocks that had one then, or whose items take after another.)
                let of = match id.as_str() {
                    "shield" => Some("banner"),
                    "trapped_chest" => Some("chest"),
                    i if i.ends_with("_bed") => Some("bed"),
                    i => crate::data::block_entities::of_block(i),
                };
                if let Some(of) = of {
                    let known = b.str("id").is_some();
                    b.insert("id", string(format!("minecraft:{}", short(of))));
                    // (The walk to this item missed what is in it, not knowing what it is.)
                    if !known {
                        let mut t = Tag::Compound(std::mem::take(b));
                        walk::each(walk::Kind::BlockEntity, &mut t, walk::Kind::Item, &mut |t| on(t, name_inner_data));
                        if let Tag::Compound(t) = t {
                            *b = t;
                        }
                    }
                }
            });
        }
        tag.inner("EntityTag", |e| {
            if e.get("id").is_none() {
                let of = match id.as_str() {
                    "armor_stand" | "painting" | "item_frame" | "glow_item_frame" => Some(id.as_str()),
                    _ => id.strip_suffix("_spawn_egg"),
                };
                if let Some(of) = of {
                    e.insert("id", string(format!("minecraft:{of}")));
                }
            }
        });
    });
}

pub const POTIONS: [&str; 4] = ["potion", "splash_potion", "lingering_potion", "tipped_arrow"];

/// An item being taken apart: its old tag shrinks as its components grow.
struct Parts {
    id: String,
    tag: Compound,
    components: Compound,
}

impl Parts {
    fn set(&mut self, component: &str, v: Tag) {
        self.components.insert(format!("minecraft:{component}"), v);
    }
    fn set_some(&mut self, component: &str, v: Option<Tag>) {
        if let Some(v) = v {
            self.set(component, v);
        }
    }
    fn moved(&mut self, field: &str, component: &str) {
        let v = self.tag.remove(field);
        self.set_some(component, v);
    }
    fn moved_unless(&mut self, field: &str, component: &str, default: &Tag) {
        let v = self.tag.remove(field).filter(|v| v != default);
        self.set_some(component, v);
    }
    fn into(&mut self, field: &str, to: &mut Compound, name: &str) {
        if let Some(v) = self.tag.remove(field) {
            to.insert(name, v);
        }
    }
    /// A compound in the tag, which goes when nothing is left in it.
    fn part(&mut self, field: &str, f: impl FnOnce(&mut Self, &mut Compound)) {
        let mut c = match self.tag.remove(field) {
            Some(Tag::Compound(c)) => c,
            _ => Compound::new(),
        };
        f(self, &mut c);
        if !c.0.is_empty() {
            self.tag.insert(field, Tag::Compound(c));
        }
    }
    fn is(&self, id: &str) -> bool {
        self.id == id
    }
}

/// `ItemStackComponentizationFix`.
pub fn components(item: &mut Compound) {
    let (Some(id), Some(count)) = (item.str("id").map(|i| short(i).to_string()), item.float("Count")) else { return };
    // (Another namespace stays as it is.)
    let full = item.str("id").map(|i| if i.contains(':') { i.to_string() } else { format!("minecraft:{i}") }).unwrap_or_default();
    item.drop_all(&["id", "Count"]);
    let tag = match item.remove("tag") {
        Some(Tag::Compound(t)) => t,
        _ => Compound::new(),
    };
    let mut p = Parts { id, tag, components: Compound::new() };
    take_apart(&mut p);
    if !p.tag.0.is_empty() {
        let rest = std::mem::take(&mut p.tag);
        p.set("custom_data", Tag::Compound(rest));
    }
    item.insert("id", string(full));
    item.insert("count", Tag::Int(count as i32));
    if !p.components.0.is_empty() {
        item.insert("components", Tag::Compound(p.components));
    }
}

fn take_apart(p: &mut Parts) {
    let hidden = p.tag.remove("HideFlags").and_then(|t| t.as_f64()).unwrap_or(0.0) as i32;
    let hides = |bit: i32| hidden & bit != 0;
    p.moved_unless("Damage", "damage", &Tag::Int(0));
    p.moved_unless("RepairCost", "repair_cost", &Tag::Int(0));
    p.moved("CustomModelData", "custom_model_data");
    if let Some(state) = p.tag.remove("BlockStateTag") {
        p.set("block_state", block_state(state));
    }
    p.moved("EntityTag", "entity_data");
    p.part("BlockEntityTag", |p, b| {
        let id = short(b.str("id").unwrap_or("")).to_string();
        block_entity(p, b, &id);
        if b.0.iter().all(|(k, _)| k == "id") {
            b.0.clear();
        }
    });
    p.moved("BlockEntityTag", "block_entity_data");
    if p.tag.remove("Unbreakable").and_then(|t| t.as_f64()).is_some_and(|v| v != 0.0) {
        p.set("unbreakable", shown(Compound::new(), hides(4)));
    }
    enchantments(p, "Enchantments", "enchantments", hides(1));
    if p.is("enchanted_book") {
        enchantments(p, "StoredEnchantments", "stored_enchantments", hides(32));
    }
    p.part("display", |p, d| display(p, d, hides(64)));
    block_predicates(p, "CanDestroy", "can_break", hides(8));
    block_predicates(p, "CanPlaceOn", "can_place_on", hides(16));
    if let Some(m) = p.tag.remove("AttributeModifiers") {
        let all = elements(m).iter().map(|m| modifier(m.as_compound().unwrap_or(&Compound::new()))).collect();
        let c = Compound::of(vec![("modifiers".into(), walk::list(all))]);
        p.set("attribute_modifiers", shown(c, hides(2)));
    }
    match p.tag.remove("Trim") {
        Some(Tag::Compound(t)) => p.set("trim", shown(t, hides(128))),
        t => p.set_some("trim", t),
    }
    if hides(32) {
        p.set("hide_additional_tooltip", Tag::Compound(Compound::new()));
    }
    let nothing = |t: &Tag| matches!(t, Tag::List(_, l) if l.is_empty());
    match p.id.as_str() {
        "crossbow" => {
            p.tag.remove("Charged");
            let shots = p.tag.remove("ChargedProjectiles").filter(|t| !nothing(t));
            p.set_some("charged_projectiles", shots);
        }
        "bundle" => {
            let items = p.tag.remove("Items").filter(|t| !nothing(t));
            p.set_some("bundle_contents", items);
        }
        "filled_map" => {
            p.moved("map", "map_id");
            let marks = p.tag.remove("Decorations").map(elements).unwrap_or_default();
            let mut all = Compound::new();
            for m in marks.iter().filter_map(Tag::as_compound) {
                let id = m.str("id").unwrap_or("");
                if all.get(id).is_none() {
                    all.insert(id, map_mark(m));
                }
            }
            if !all.0.is_empty() {
                p.set("map_decorations", Tag::Compound(all));
            }
        }
        "writable_book" => {
            if let Some(pages) = book_pages(p) {
                p.set("writable_book_content", compound([("pages", pages)]));
            }
        }
        "written_book" => {
            let pages = book_pages(p);
            let title = p.tag.remove("title").and_then(|t| t.as_str().map(str::to_string)).unwrap_or_default();
            let filtered = p.tag.remove("filtered_title").filter(|t| t.as_str().is_some());
            let mut c = Compound::of(vec![("title".into(), with_filtered(&title, filtered))]);
            for k in ["author", "resolved", "generation"] {
                p.into(k, &mut c, k);
            }
            if let Some(pages) = pages {
                c.insert("pages", pages);
            }
            p.set("written_book_content", Tag::Compound(c));
        }
        "suspicious_stew" => p.moved("effects", "suspicious_stew_effects"),
        "debug_stick" => p.moved("DebugProperty", "debug_stick_state"),
        "goat_horn" => p.moved("instrument", "instrument"),
        "knowledge_book" => p.moved("Recipes", "recipes"),
        "pufferfish_bucket" | "salmon_bucket" | "cod_bucket" | "tropical_fish_bucket" | "axolotl_bucket" | "tadpole_bucket" => {
            let mut c = Compound::new();
            for k in ["NoAI", "Silent", "NoGravity", "Glowing", "Invulnerable", "Health", "Age", "Variant", "HuntingCooldown", "BucketVariantTag"] {
                p.into(k, &mut c, k);
            }
            if !c.0.is_empty() {
                p.set("bucket_entity_data", Tag::Compound(c));
            }
        }
        "compass" => lodestone(p),
        "firework_rocket" if p.tag.get("Fireworks").is_some() => p.part("Fireworks", |p, f| {
            let all = f.remove("Explosions").map(elements).unwrap_or_default().into_iter().map(explosion).collect();
            let flight = f.number("Flight", 0.0) as i32 as i8;
            f.remove("Flight");
            p.set("fireworks", compound([("explosions", walk::list(all)), ("flight_duration", Tag::Byte(flight))]));
        }),
        "firework_star" if p.tag.get("Explosion").is_some() => p.part("Explosion", |p, e| {
            p.set("firework_explosion", explosion(Tag::Compound(e.clone())));
            e.drop_all(&["Type", "Colors", "FadeColors", "Trail", "Flicker"]);
        }),
        "player_head" => {
            let owner = p.tag.remove("SkullOwner").map(profile);
            p.set_some("profile", owner);
        }
        id if POTIONS.contains(&id) => {
            let mut c = Compound::new();
            if let Some(Tag::String(potion)) = p.tag.remove("Potion").filter(|t| t.as_str().is_some_and(|s| s != "minecraft:empty")) {
                c.insert("potion", Tag::String(potion));
            }
            p.into("CustomPotionColor", &mut c, "custom_color");
            p.into("custom_potion_effects", &mut c, "custom_effects");
            if !c.0.is_empty() {
                p.set("potion_contents", Tag::Compound(c));
            }
        }
        _ => {}
    }
}

/// A component that may say that it is not told on the item.
fn shown(mut c: Compound, hidden: bool) -> Tag {
    if hidden {
        c.insert("show_in_tooltip", Tag::Byte(0));
    }
    Tag::Compound(c)
}

/// The values of a block's properties, as text.
fn block_state(mut t: Tag) -> Tag {
    const FLAGS: [&str; 47] = [
        "attached", "bottom", "conditional", "disarmed", "drag", "enabled", "extended", "eye", "falling", "hanging", "has_bottle_0", "has_bottle_1",
        "has_bottle_2", "has_record", "has_book", "inverted", "in_wall", "lit", "locked", "occupied", "open", "persistent", "powered", "short", "signal_fire",
        "snowy", "triggered", "unstable", "waterlogged", "berries", "bloom", "shrieking", "can_summon", "up", "down", "north", "east", "south", "west",
        "slot_0_occupied", "slot_1_occupied", "slot_2_occupied", "slot_3_occupied", "slot_4_occupied", "slot_5_occupied", "cracked", "crafting",
    ];
    on(&mut t, |c| {
        for (k, v) in &mut c.0 {
            if let Some(n) = v.as_f64() {
                *v = string(if FLAGS.contains(&k.as_str()) { (n != 0.0).to_string() } else { java_number(v) });
            }
        }
    });
    t
}

/// A number as `Number.toString` writes it.
fn java_number(t: &Tag) -> String {
    match t {
        Tag::Float(f) => format!("{f:?}"),
        Tag::Double(f) => format!("{f:?}"),
        t => t.as_i64().unwrap_or(0).to_string(),
    }
}

fn block_entity(p: &mut Parts, b: &mut Compound, id: &str) {
    let lock = b.remove("Lock");
    p.set_some("lock", lock);
    if let Some(table) = b.remove("LootTable") {
        let mut c = Compound::of(vec![("loot_table".into(), table)]);
        let seed = b.remove("LootTableSeed").and_then(|t| t.as_i64()).unwrap_or(0);
        if seed != 0 {
            c.insert("seed", Tag::Long(seed));
        }
        p.set("container_loot", Tag::Compound(c));
    }
    let mut goes = |field: &str, component: &str| {
        let v = b.remove(field);
        p.set_some(component, v);
    };
    match id {
        "skull" => goes("note_block_sound", "note_block_sound"),
        "beehive" => goes("bees", "bees"),
        "decorated_pot" => {
            goes("sherds", "pot_decorations");
            if let Some(item) = b.remove("item") {
                p.set("container", walk::list(vec![compound([("slot", Tag::Int(0)), ("item", item)])]));
            }
        }
        "banner" => {
            goes("patterns", "banner_patterns");
            if let Some(base) = b.remove("Base").and_then(|t| t.as_i64()) {
                p.set("base_color", string(dye(base)));
            }
        }
        "shulker_box" | "chest" | "trapped_chest" | "furnace" | "ender_chest" | "dispenser" | "dropper" | "brewing_stand" | "hopper" | "barrel" | "smoker"
        | "blast_furnace" | "campfire" | "chiseled_bookshelf" | "crafter" => {
            let slot = |mut item: Tag| {
                let mut at = 0;
                on(&mut item, |i| at = i.remove("Slot").and_then(|t| t.as_i64()).unwrap_or(0) & 255);
                compound([("slot", Tag::Int(at as i32)), ("item", item)])
            };
            let items: Vec<Tag> = b.remove("Items").map(elements).unwrap_or_default().into_iter().map(slot).collect();
            if !items.is_empty() {
                p.set("container", walk::list(items));
            }
        }
        _ => {}
    }
}

fn enchantments(p: &mut Parts, field: &str, component: &str, hidden: bool) {
    let raw = p.tag.remove(field);
    let had = raw.is_some();
    let mut levels = Compound::new();
    for e in raw.map(elements).unwrap_or_default() {
        let Some(c) = e.as_compound() else { continue };
        if let (Some(id), Some(level)) = (c.str("id"), c.whole("lvl")) {
            let level = (level as i32).clamp(0, 255);
            if level > 0 {
                levels.insert(id, Tag::Int(level));
            }
        }
    }
    let none = levels.0.is_empty();
    if !none || hidden {
        p.set(component, shown(Compound::of(vec![("levels".into(), Tag::Compound(levels))]), hidden));
    }
    if had && none {
        p.set("enchantment_glint_override", Tag::Byte(1));
    }
}

fn display(p: &mut Parts, d: &mut Compound, hide_dye: bool) {
    // (An empty string is good JSON to vanilla.)
    let good = |t: &Tag| t.as_str().is_some_and(|s| s.trim().is_empty() || serde_json::from_str::<serde_json::Value>(s).is_ok());
    let name = d.remove("Name").filter(good);
    p.set_some("custom_name", name);
    if let Some(lore) = d.remove("Lore") {
        p.set("lore", walk::list(elements(lore).into_iter().filter(good).collect()));
    }
    let color = d.remove("color").and_then(|t| t.as_f64()).map(|c| c as i32);
    if color.is_some() || hide_dye {
        p.set("dyed_color", shown(Compound::of(vec![("rgb".into(), Tag::Int(color.unwrap_or(10_511_680)))]), hide_dye));
    }
    if let Some(Tag::String(key)) = d.remove("LocName") {
        p.set("item_name", string(serde_json::json!({ "translate": key }).to_string()));
    }
    if p.is("filled_map") {
        let color = d.remove("MapColor");
        p.set_some("map_color", color);
    }
}

fn block_predicates(p: &mut Parts, field: &str, component: &str, hidden: bool) {
    let Some(old) = p.tag.remove(field) else { return };
    let all = elements(old).into_iter().map(|t| t.as_str().map(block_predicate).unwrap_or(t)).collect();
    p.set(component, shown(Compound::of(vec![("predicates".into(), walk::list(all))]), hidden));
}

/// `stone[a=b]{nbt}`.
fn block_predicate(s: &str) -> Tag {
    let (props, nbt) = (s.find('['), s.find('{'));
    let end = props.unwrap_or(s.len()).min(nbt.unwrap_or(s.len()));
    let mut c = Compound::of(vec![("blocks".into(), string(s[..end].trim()))]);
    if let (Some(from), Some(to)) = (props, s.find(']')) {
        let mut state = Compound::new();
        for part in s.get(from + 1..to).unwrap_or("").split(',') {
            if let Some((k, v)) = part.split_once('=') {
                state.insert(k.trim(), string(v.trim()));
            }
        }
        c.insert("state", Tag::Compound(state));
    }
    if let (Some(from), Some(to)) = (nbt, s.find('}')) {
        c.insert("nbt", string(s.get(from..to + 1).unwrap_or("")));
    }
    Tag::Compound(c)
}

fn modifier(m: &Compound) -> Tag {
    let mut c = Compound::of(vec![("name".into(), string("")), ("amount".into(), Tag::Double(0.0)), ("operation".into(), string("add_value"))]);
    for (old, new) in [("AttributeName", "type"), ("Slot", "slot"), ("UUID", "uuid"), ("Name", "name"), ("Amount", "amount")] {
        if let Some(v) = m.get(old) {
            c.insert(new, v.clone());
        }
    }
    if m.get("Operation").is_some() {
        let how = match m.number("Operation", 0.0) as i32 {
            1 => "add_multiplied_base",
            2 => "add_multiplied_total",
            _ => "add_value",
        };
        c.insert("operation", string(how));
    }
    Tag::Compound(c)
}

/// The marks on maps in the order of their numbers.
pub(crate) const MAP_MARKS: [&str; 34] = [
    "player", "frame", "red_marker", "blue_marker", "target_x", "target_point", "player_off_map", "player_off_limits", "mansion", "monument", "banner_white",
    "banner_orange", "banner_magenta", "banner_light_blue", "banner_yellow", "banner_lime", "banner_pink", "banner_gray", "banner_light_gray", "banner_cyan",
    "banner_purple", "banner_blue", "banner_brown", "banner_green", "banner_red", "banner_black", "red_x", "village_desert", "village_plains",
    "village_savanna", "village_snowy", "village_taiga", "jungle_temple", "swamp_hut",
];

fn map_mark(m: &Compound) -> Tag {
    let kind = MAP_MARKS.get(m.number("type", 0.0) as usize).unwrap_or(&"player");
    compound([
        ("type", string(*kind)),
        ("x", Tag::Double(m.number("x", 0.0))),
        ("z", Tag::Double(m.number("z", 0.0))),
        ("rotation", Tag::Float(m.number("rot", 0.0) as f32)),
    ])
}

fn with_filtered(raw: &str, filtered: Option<Tag>) -> Tag {
    let mut c = Compound::of(vec![("raw".into(), string(raw))]);
    if let Some(f) = filtered {
        c.insert("filtered", f);
    }
    Tag::Compound(c)
}

fn book_pages(p: &mut Parts) -> Option<Tag> {
    let pages = p.tag.remove("pages").map(elements).unwrap_or_default();
    let filtered = p.tag.remove("filtered_pages");
    let filtered = |i: usize| filtered.as_ref()?.as_compound()?.get(&i.to_string()).map(|t| string(t.as_str().unwrap_or("")));
    let all = pages.iter().enumerate().map(|(i, page)| with_filtered(page.as_str().unwrap_or(""), filtered(i)));
    (!pages.is_empty()).then(|| walk::list(all.collect()))
}

fn lodestone(p: &mut Parts) {
    let (pos, dimension) = (p.tag.remove("LodestonePos"), p.tag.remove("LodestoneDimension"));
    if pos.is_none() && dimension.is_none() {
        return;
    }
    let tracked = p.tag.remove("LodestoneTracked").and_then(|t| t.as_f64()).is_none_or(|v| v != 0.0);
    let mut c = Compound::new();
    if let (Some(pos), Some(dimension)) = (pos, dimension) {
        c.insert("target", compound([("pos", pos), ("dimension", dimension)]));
    }
    if !tracked {
        c.insert("tracked", Tag::Byte(0));
    }
    p.set("lodestone_tracker", Tag::Compound(c));
}

fn explosion(mut t: Tag) -> Tag {
    on(&mut t, |c| {
        let shape = match c.number("Type", 0.0) as i32 {
            1 => "large_ball",
            2 => "star",
            3 => "creeper",
            4 => "burst",
            _ => "small_ball",
        };
        c.insert("shape", string(shape));
        c.remove("Type");
        for (old, new) in [("Colors", "colors"), ("FadeColors", "fade_colors"), ("Trail", "has_trail"), ("Flicker", "has_twinkle")] {
            c.rename(old, new);
        }
    });
    t
}

/// The owner of a head: a name, or a profile with its skin.
pub fn profile(t: Tag) -> Tag {
    let good = |name: &str| name.encode_utf16().count() <= 16 && name.chars().all(|c| c > ' ' && c < '\x7f');
    let mut out = Compound::new();
    match t {
        Tag::String(name) => {
            if good(&name) {
                out.insert("name", Tag::String(name));
            }
        }
        Tag::Compound(mut c) => {
            let name = c.str("Name").unwrap_or("").to_string();
            if good(&name) {
                out.insert("name", Tag::String(name));
            }
            if let Some(id) = c.remove("Id") {
                out.insert("id", id);
            }
            if let Some(Tag::Compound(all)) = c.remove("Properties").filter(|p| p.as_compound().is_some_and(|c| !c.0.is_empty())) {
                let mut list = Vec::new();
                for (key, values) in all.0 {
                    for v in elements(values) {
                        let of = |k| v.as_compound().and_then(|v| v.str(k));
                        let mut one = Compound::of(vec![("name".into(), string(&*key)), ("value".into(), string(of("Value").unwrap_or("")))]);
                        if let Some(s) = of("Signature") {
                            one.insert("signature", string(s));
                        }
                        list.push(Tag::Compound(one));
                    }
                }
                out.insert("properties", walk::list(list));
            }
        }
        _ => {}
    }
    Tag::Compound(out)
}

// ---------------- components after 1.20.5 ----------------

/// Another name for the component `old` (or several, or none), wherever it is named: as a
/// component, as one that is taken away (`!name`) and among those the tooltip hides.
pub fn component_name(c: &mut Compound, old: &str, new: &[&str]) {
    let named = |name: &str| -> Option<Vec<String>> { (short(name) == old).then(|| new.iter().map(|n| format!("minecraft:{n}")).collect()) };
    c.inner("minecraft:tooltip_display", |t| {
        t.change("hidden_components", |l| {
            let mut out = Vec::new();
            for e in elements(l) {
                match e.as_str().and_then(named) {
                    Some(new) => out.extend(new.into_iter().map(Tag::String)),
                    None => out.push(e),
                }
            }
            walk::list(out)
        });
    });
    let old = std::mem::take(&mut c.0);
    for (k, v) in old {
        let (bare, taken) = k.strip_prefix('!').map_or((k.as_str(), false), |b| (b, true));
        match named(bare) {
            Some(new) => new.into_iter().for_each(|n| c.insert(if taken { format!("!{n}") } else { n }, v.clone())),
            None => c.insert(k, v),
        }
    }
}

/// `LodestoneCompassComponentFix`.
pub fn lodestone_target(c: &mut Compound) {
    component_name(c, "lodestone_target", &["lodestone_tracker"]);
    c.inner("minecraft:lodestone_tracker", |c| {
        if let (Some(pos), Some(dimension)) = (c.remove("pos"), c.remove("dimension")) {
            c.insert("target", compound([("pos", pos), ("dimension", dimension)]));
        }
    });
}

/// `ItemStackCustomNameToOverrideComponentFix`: names the game gave are no names of a player's.
pub fn game_names(item: &mut Compound) {
    let id = id(item).to_string();
    let given = |key: &str| match id.as_str() {
        "white_banner" => key == "block.minecraft.ominous_banner",
        "filled_map" => key.strip_prefix("filled_map.").is_some_and(|k| {
            let kinds = ["buried_treasure", "explorer_jungle", "explorer_swamp", "mansion", "monument", "trial_chambers"];
            kinds.contains(&k) || ["desert", "plains", "savanna", "snowy", "taiga"].iter().any(|v| k.strip_prefix("village_") == Some(v))
        }),
        _ => false,
    };
    item.inner("components", |c| {
        if c.str("minecraft:custom_name").and_then(translation).is_some_and(|k| given(&k)) {
            c.rename("minecraft:custom_name", "minecraft:item_name");
        }
    });
}

/// `OminousBannerRarityFix`.
pub fn ominous_rarity(c: &mut Compound) {
    if c.str("minecraft:item_name").and_then(translation).as_deref() == Some("block.minecraft.ominous_banner") {
        c.insert("minecraft:item_name", string(r#"{"translate":"block.minecraft.ominous_banner"}"#));
        c.insert("minecraft:rarity", string("uncommon"));
    }
}

/// `FoodToConsumableFix`.
pub fn food(c: &mut Compound) {
    let Some(mut food) = c.get("minecraft:food").cloned() else { return };
    let mut seconds = 1.6;
    let mut effects = Vec::new();
    let mut becomes = None;
    on(&mut food, |f| {
        seconds = f.number("eat_seconds", 1.6f32 as f64) as f32;
        f.remove("eat_seconds");
        effects = f.remove("effects").map(elements).unwrap_or_default();
        becomes = f.remove("using_converts_to");
    });
    let effects = effects.into_iter().map(|e| {
        let e = e.as_compound().cloned().unwrap_or_default();
        compound([
            ("type", string("minecraft:apply_effects")),
            ("effects", walk::list(e.get("effect").cloned().into_iter().collect())),
            ("probability", Tag::Float(e.number("probability", 1.0) as f32)),
        ])
    });
    let effects = walk::list(effects.collect());
    if let Some(b) = becomes {
        c.insert("minecraft:use_remainder", b);
    }
    c.insert("minecraft:food", food);
    c.insert("minecraft:consumable", compound([("consume_seconds", Tag::Float(seconds)), ("on_consume_effects", effects)]));
}

/// A lock was a name, and is a predicate for the key.
pub fn lock(t: Tag) -> Option<Tag> {
    let name = t.as_str().filter(|s| !s.is_empty())?;
    let name = format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""));
    Some(compound([("components", compound([("minecraft:custom_name", string(name))]))]))
}

/// A lock that asks for an item without a name was none.
pub fn broken_lock(t: &Tag) -> bool {
    let only = |t: &Tag, k: &str| t.as_compound().filter(|c| c.0.len() == 1).and_then(|c| c.get(k)).cloned();
    only(t, "components").and_then(|c| only(&c, "minecraft:custom_name")).is_some_and(|n| n.as_str() == Some("\"\""))
}

/// `EntitySpawnerItemVariantComponentFix`.
pub fn bucket_variants(item: &mut Compound) {
    let id = id(item).to_string();
    item.inner("components", |c| {
        if id == "painting" {
            return painting(c);
        }
        let Some(Tag::Compound(mut data)) = c.get("minecraft:bucket_entity_data").cloned() else { return };
        let mut set = Vec::new();
        match id.as_str() {
            "salmon_bucket" => {
                if let Some(size) = data.remove("type") {
                    set.push(("salmon/size", size));
                }
            }
            "axolotl_bucket" => {
                if let Some(v) = data.whole("Variant") {
                    data.remove("Variant");
                    set.push(("axolotl/variant", string(*["lucy", "wild", "gold", "cyan", "blue"].get(v as i32 as usize).unwrap_or(&"lucy"))));
                }
            }
            "tropical_fish_bucket" => {
                if let Some(v) = data.whole("BucketVariantTag").map(|v| v as i32) {
                    data.remove("BucketVariantTag");
                    let pattern = match v & 65535 {
                        1 => "flopper",
                        256 => "sunstreak",
                        257 => "stripey",
                        512 => "snooper",
                        513 => "glitter",
                        768 => "dasher",
                        769 => "blockfish",
                        1024 => "brinely",
                        1025 => "betty",
                        1280 => "spotty",
                        1281 => "clayfish",
                        _ => "kob",
                    };
                    set.push(("tropical_fish/pattern", string(pattern)));
                    set.push(("tropical_fish/base_color", string(dye(((v >> 16) & 255) as i64))));
                    set.push(("tropical_fish/pattern_color", string(dye(((v >> 24) & 255) as i64))));
                }
            }
            _ => return,
        }
        if !set.is_empty() {
            c.insert("minecraft:bucket_entity_data", Tag::Compound(data));
            set.into_iter().for_each(|(k, v)| c.insert(format!("minecraft:{k}"), v));
        }
    });
}

fn painting(c: &mut Compound) {
    let Some(Tag::Compound(mut data)) = c.get("minecraft:entity_data").cloned() else { return };
    if data.str("id") != Some("minecraft:painting") {
        return;
    }
    let variant = data.remove("variant");
    if data.0.len() == 1 {
        c.remove("minecraft:entity_data");
    } else {
        c.insert("minecraft:entity_data", Tag::Compound(data));
    }
    if let Some(v) = variant {
        c.insert("minecraft:painting/variant", v);
    }
}

/// `TooltipDisplayComponentFix`: what the tooltip hides is told in one place.
pub fn tooltip(c: &mut Compound) {
    let mut hidden: Vec<&'static str> = Vec::new();
    for k in ["minecraft:can_place_on", "minecraft:can_break"] {
        if let Some(Tag::Compound(p)) = c.get_mut(k) {
            if let Some(list) = p.get("predicates").cloned() {
                if !p.flag_or("show_in_tooltip", true) {
                    hidden.push(k);
                }
                c.insert(k, list);
            }
        }
    }
    for (k, inside) in [
        ("minecraft:trim", ""),
        ("minecraft:unbreakable", ""),
        ("minecraft:dyed_color", "rgb"),
        ("minecraft:attribute_modifiers", "modifiers"),
        ("minecraft:enchantments", "levels"),
        ("minecraft:stored_enchantments", "levels"),
        ("minecraft:jukebox_playable", "song"),
    ] {
        c.change(k, |mut t| {
            let mut inner = None;
            on(&mut t, |v| {
                if !v.flag_or("show_in_tooltip", true) {
                    hidden.push(k);
                }
                v.remove("show_in_tooltip");
                inner = v.get(inside).cloned();
            });
            inner.unwrap_or(t)
        });
    }
    let nothing = c.remove("minecraft:hide_tooltip").is_some();
    if c.remove("minecraft:hide_additional_tooltip").is_some() {
        const MORE: [&str; 17] = [
            "minecraft:banner_patterns",
            "minecraft:bees",
            "minecraft:block_entity_data",
            "minecraft:block_state",
            "minecraft:bundle_contents",
            "minecraft:charged_projectiles",
            "minecraft:container",
            "minecraft:container_loot",
            "minecraft:firework_explosion",
            "minecraft:fireworks",
            "minecraft:instrument",
            "minecraft:map_id",
            "minecraft:painting/variant",
            "minecraft:pot_decorations",
            "minecraft:potion_contents",
            "minecraft:tropical_fish/pattern",
            "minecraft:written_book_content",
        ];
        hidden.extend(MORE.iter().filter(|k| c.get(k).is_some()));
    }
    if nothing || !hidden.is_empty() {
        let list = walk::list(hidden.into_iter().map(string).collect());
        c.insert("minecraft:tooltip_display", compound([("hide_tooltip", Tag::Byte(nothing as i8)), ("hidden_components", list)]));
    }
}

/// `PotDecorationsComponentUnflatteningFix`: the sides of a pot by name.
pub fn pot_sides(t: Tag) -> Tag {
    if !matches!(t, Tag::List(..)) {
        return t;
    }
    let old = t.clone();
    let names: Vec<Option<String>> = elements(t).iter().map(|e| e.as_str().map(str::to_string)).collect();
    let mut c = Compound::new();
    for (i, side) in ["back", "left", "right", "front"].into_iter().enumerate() {
        let id = names.get(i).cloned().flatten().unwrap_or_else(|| "minecraft:brick".into());
        if id.is_empty() {
            return old;
        }
        c.insert(side, compound([("id", string(id))]));
    }
    Tag::Compound(c)
}

/// `ExplorerMapItemFix`: maps to a place are items of their own.
pub fn explorer_maps(item: &mut Compound) {
    if id(item) != "filled_map" {
        return;
    }
    let Some(c) = item.compound("components") else { return };
    let Some(mark) = c.compound("minecraft:map_decorations").and_then(|m| m.compound("+")) else { return };
    let (new, key) = match short(mark.str("type").unwrap_or("")) {
        "mansion" => ("woodland_explorer_map", "mansion"),
        "monument" => ("ocean_explorer_map", "monument"),
        "trial_chambers" => ("trial_explorer_map", "trial_chambers"),
        "jungle_temple" => ("jungle_explorer_map", "explorer_jungle"),
        "swamp_hut" => ("swamp_explorer_map", "explorer_swamp"),
        "village_desert" => ("desert_village_map", "village_desert"),
        "village_plains" => ("plains_village_map", "village_plains"),
        "village_savanna" => ("savanna_village_map", "village_savanna"),
        "village_snowy" => ("snowy_village_map", "village_snowy"),
        "village_taiga" => ("taiga_village_map", "village_taiga"),
        "red_x" => ("buried_treasure_map", "buried_treasure"),
        _ => return,
    };
    item.insert("id", string(format!("minecraft:{new}")));
    item.inner("components", |c| {
        let named = c.get("minecraft:item_name").and_then(plain_translation).and_then(|k| k.strip_prefix("filled_map.")) == Some(key);
        if named {
            c.remove("minecraft:item_name");
        }
    });
}

/// `UnfilledBuriedTreasureMapFix`.
pub fn unfilled_treasure_map(item: &mut Compound) {
    if id(item) != "map" {
        return;
    }
    item.inner("components", |c| {
        if c.get("minecraft:item_name").and_then(plain_translation) == Some("filled_map.buried_treasure") {
            c.insert("minecraft:item_name", compound([("translate", string("item.minecraft.buried_treasure_map"))]));
        }
    });
}
