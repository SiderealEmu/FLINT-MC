//! What plugins add to the game: items of their own.
//!
//! A plugin says what an item is once (`content` in the plugin API): a name, a picture
//! and a few traits. Flint turns that into what each kind of client needs, so players
//! still install nothing:
//!
//! - **Java** gets a resource pack (an item definition, a model and the texture per
//!   item), served over HTTP on the game port and offered while the player joins. In the
//!   game the item is a vanilla carrier with components: `item_model` gives it its look,
//!   `item_name` its name, and `custom_data` says which plugin item it is. The carrier is
//!   the recovery compass: it does nothing when used and no recipe, trade or mob wants it,
//!   so nothing in the vanilla game mistakes a plugin item for something else. Worlds
//!   stay readable by vanilla.
//! - **Bedrock** gets a real item of its own (an entry in the item registry the client is
//!   sent) and a resource pack with its icon, downloaded over the game connection.
//!
//! Content is fixed while the server runs. It is collected once at start-up, before the
//! world opens and before anyone can connect, and never changes after that: clients are
//! told about items and packs as they join and cannot be told again.

use super::CustomItem;
use super::zip::Zip;
use crate::data::items;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::OnceLock;
use uuid::Uuid;

/// The key in an item's `custom_data` that names the plugin item it is.
pub const MARK: &str = "flint:item";
/// The vanilla item plugin items are made of (see the module documentation).
const CARRIER: &str = "recovery_compass";
/// The carrier's own stack limit: items that keep it need no `max_stack_size` component.
const CARRIER_STACK: u8 = 64;
/// Limits on what a plugin may add.
const MAX_ITEMS: usize = 4096;
const MAX_TEXTURE_BYTES: usize = 512 * 1024;
const MAX_TEXTURE_SIDE: u32 = 512;

/// One plugin item.
#[derive(Debug)]
pub struct Item {
    /// `gems:ruby`: the plugin's id and the item's name.
    pub id: String,
    /// The name players see.
    pub display: String,
    pub max_stack: u8,
    pub handheld: bool,
    pub glint: bool,
    /// The item's Bedrock network id (above every vanilla id).
    pub bedrock_id: i16,
}

/// The resource pack Java clients are offered.
pub struct JavaPack {
    pub zip: Vec<u8>,
    /// SHA-1 of the zip, as 40 hex digits: how the client knows a copy it already has.
    pub sha1: String,
    pub id: Uuid,
}

/// The resource pack Bedrock clients download.
pub struct BedrockPack {
    pub zip: Vec<u8>,
    pub sha256: [u8; 32],
    pub id: Uuid,
    pub version: &'static str,
}

/// Everything the plugins added, and the packs built from it.
pub struct Registry {
    pub items: Vec<Item>,
    by_id: HashMap<String, usize>,
    carrier: u16,
    first_bedrock_id: i16,
    pub java: JavaPack,
    pub bedrock: BedrockPack,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// What the plugins added, if anything. Set once at start-up and never changed.
#[inline]
pub fn get() -> Option<&'static Registry> {
    REGISTRY.get()
}

/// Make this the server's content (once, before the world opens). False when content
/// is already there.
pub fn install(r: Registry) -> bool {
    REGISTRY.set(r).is_ok()
}

/// The size of a PNG picture from its header.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 33 || png[..8] != *b"\x89PNG\r\n\x1a\n" || png[12..16] != *b"IHDR" {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]);
    Some((be(16), be(20)))
}

/// What is wrong with an item a plugin declared, if anything.
fn problem(it: &CustomItem) -> Option<String> {
    if it.name.is_empty() || it.name.len() > 48 || !it.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        return Some("its name must be 1 to 48 lowercase letters, digits and _".into());
    }
    let shown = it.display_name.trim();
    if shown.is_empty() || shown.chars().count() > 64 || shown.chars().any(char::is_control) {
        return Some("its display name must be 1 to 64 characters on one line".into());
    }
    if it.texture.len() > MAX_TEXTURE_BYTES {
        return Some(format!("its texture is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
    }
    match png_size(&it.texture) {
        None => Some("its texture is not a PNG file".into()),
        Some((w, h)) if w != h || w == 0 || w > MAX_TEXTURE_SIDE => {
            Some(format!("its texture is {w}x{h}: it must be square, at most {MAX_TEXTURE_SIDE}x{MAX_TEXTURE_SIDE}"))
        }
        Some(_) => None,
    }
}

impl Registry {
    /// Check what the plugins declared (`(plugin id, item)`) and build the packs. Items
    /// with something wrong are left out with an error in the log. None when nothing is
    /// left. `first_bedrock_id` is the first Bedrock item id no vanilla item uses.
    pub fn build(declared: Vec<(String, CustomItem)>, first_bedrock_id: i16) -> Option<Registry> {
        let mut good: Vec<(String, CustomItem)> = Vec::new();
        for (plugin, it) in declared {
            let id = format!("{plugin}:{}", it.name);
            if let Some(why) = problem(&it) {
                log::error!("plugin {plugin}: item \"{}\" is left out: {why}", it.name);
            } else if good.iter().any(|(other, _)| *other == id) {
                log::error!("plugin {plugin}: item \"{}\" is declared twice; the first one counts", it.name);
            } else if good.len() >= MAX_ITEMS {
                log::error!("plugin {plugin}: item \"{}\" is left out: the server holds at most {MAX_ITEMS} plugin items", it.name);
            } else {
                good.push((id, it));
            }
        }
        if good.is_empty() {
            return None;
        }
        // By id, so an item's Bedrock id does not depend on the order plugins load in.
        good.sort_by(|a, b| a.0.cmp(&b.0));
        let items: Vec<Item> = good
            .iter()
            .enumerate()
            .map(|(i, (id, it))| Item {
                id: id.clone(),
                display: it.display_name.trim().to_string(),
                max_stack: it.max_stack.clamp(1, 64),
                handheld: it.handheld,
                glint: it.glint,
                bedrock_id: first_bedrock_id + i as i16,
            })
            .collect();
        let textures: Vec<&[u8]> = good.iter().map(|(_, it)| it.texture.as_slice()).collect();
        let by_id = items.iter().enumerate().map(|(i, it)| (it.id.clone(), i)).collect();
        Some(Registry {
            java: java_pack(&items, &textures),
            bedrock: bedrock_pack(&items, &textures),
            carrier: items::item_id(CARRIER).unwrap_or(0),
            items,
            by_id,
            first_bedrock_id,
        })
    }

    /// A plugin item by its id (`gems:ruby`).
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.by_id.get(id).map(|&i| &self.items[i])
    }

    pub fn by_bedrock_id(&self, id: i16) -> Option<&Item> {
        self.items.get(usize::try_from(id.checked_sub(self.first_bedrock_id)?).ok()?)
    }

    /// The plugin item a stack is, if it is one.
    pub fn of(&self, s: &ItemStack) -> Option<&Item> {
        if s.id != self.carrier {
            return None;
        }
        let Tag::Compound(data) = s.component("custom_data")? else { return None };
        self.item(data.str(MARK)?)
    }

    /// A stack of a plugin item.
    pub fn stack(&self, item: &Item, count: u8) -> ItemStack {
        let mut s = ItemStack::new(self.carrier, count);
        s.set_component("item_model", Tag::String(item.id.clone()));
        s.set_component("item_name", Tag::String(item.display.clone()));
        if item.max_stack != CARRIER_STACK {
            s.set_component("max_stack_size", Tag::Int(item.max_stack as i32));
        }
        if item.glint {
            s.set_component("enchantment_glint_override", Tag::Byte(1));
        }
        let mut data = Compound::new();
        data.insert(MARK, Tag::String(item.id.clone()));
        s.set_component("custom_data", Tag::Compound(data));
        s
    }

    /// Whether a component of a plugin item's stack is one `stack` put there (and so not
    /// something a plugin set itself).
    pub fn is_own_component(&self, item: &Item, key: &str, value: &Tag) -> bool {
        match key {
            "minecraft:item_model" => value.as_str() == Some(&item.id),
            "minecraft:item_name" => value.as_str() == Some(&item.display),
            "minecraft:max_stack_size" => value.as_i64() == Some(item.max_stack as i64),
            "minecraft:enchantment_glint_override" => item.glint && value.as_i64() == Some(1),
            _ => false,
        }
    }

    /// Whether two registries hold the same content (a reload found nothing new).
    pub fn same_as(&self, other: &Registry) -> bool {
        self.java.sha1 == other.java.sha1 && self.bedrock.sha256 == other.bedrock.sha256
    }
}

/// `gems:ruby` as its two halves.
fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("", id))
}

fn json(v: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&v).unwrap_or_default()
}

/// A UUID from 16 bytes of a hash: the same content always gets the same id.
fn uuid_of(bytes: &[u8]) -> Uuid {
    let mut b = [0u8; 16];
    b.copy_from_slice(&bytes[..16]);
    uuid::Builder::from_random_bytes(b).into_uuid()
}

/// The Java resource pack: for each item an item definition (`assets/<plugin>/items`),
/// a flat model and the texture.
fn java_pack(items: &[Item], textures: &[&[u8]]) -> JavaPack {
    let format = crate::java::RESOURCE_PACK_FORMAT;
    let mut zip = Zip::new();
    zip.file(
        "pack.mcmeta",
        &json(serde_json::json!({ "pack": { "description": "Items this server's plugins add", "min_format": format, "max_format": format } })),
    );
    for (it, png) in items.iter().zip(textures) {
        let (ns, name) = split(&it.id);
        let parent = if it.handheld { "minecraft:item/handheld" } else { "minecraft:item/generated" };
        zip.file(
            &format!("assets/{ns}/items/{name}.json"),
            &json(serde_json::json!({ "model": { "type": "minecraft:model", "model": format!("{ns}:item/{name}") } })),
        );
        zip.file(
            &format!("assets/{ns}/models/item/{name}.json"),
            &json(serde_json::json!({ "parent": parent, "textures": { "layer0": format!("{ns}:item/{name}") } })),
        );
        zip.file(&format!("assets/{ns}/textures/item/{name}.png"), png);
    }
    let zip = zip.finish();
    let hash = Sha1::digest(&zip);
    JavaPack { sha1: hash.iter().map(|b| format!("{b:02x}")).collect(), id: uuid_of(&hash), zip }
}

/// The Bedrock resource pack: each item's icon in the item atlas and its name.
fn bedrock_pack(items: &[Item], textures: &[&[u8]]) -> BedrockPack {
    let mut atlas = serde_json::Map::new();
    let mut lang = String::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (it, png) in items.iter().zip(textures) {
        let (ns, name) = split(&it.id);
        atlas.insert(it.id.clone(), serde_json::json!({ "textures": format!("textures/items/{ns}/{name}") }));
        lang.push_str(&format!("item.{}.name={}\n", it.id, it.display));
        files.push((format!("textures/items/{ns}/{name}.png"), png.to_vec()));
    }
    files.push((
        "textures/item_texture.json".into(),
        json(serde_json::json!({ "resource_pack_name": "vanilla", "texture_name": "atlas.items", "texture_data": atlas })),
    ));
    files.push(("texts/en_US.lang".into(), lang.into_bytes()));
    // The pack's ids come from its content: the client keeps packs by id and version, so
    // the same content is downloaded once and changed content is fetched again.
    let mut hash = Sha256::new();
    for (name, data) in &files {
        hash.update((name.len() as u32).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((data.len() as u32).to_le_bytes());
        hash.update(data);
    }
    let hash = hash.finalize();
    let (id, module) = (uuid_of(&hash[..16]), uuid_of(&hash[16..]));
    let version = [1, 0, 0];
    let about = "Items this server's plugins add";
    let manifest = serde_json::json!({
        "format_version": 2,
        "header": { "name": "Flint plugin items", "description": about, "uuid": id.to_string(), "version": version, "min_engine_version": [1, 21, 0] },
        "modules": [{ "type": "resources", "uuid": module.to_string(), "description": about, "version": version }],
    });
    let mut zip = Zip::new();
    zip.file("manifest.json", &json(manifest));
    for (name, data) in &files {
        zip.file(name, data);
    }
    let zip = zip.finish();
    BedrockPack { sha256: Sha256::digest(&zip).into(), id, version: "1.0.0", zip }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A one-colour square PNG (what a plugin would `include_bytes!`).
    pub fn png(side: u32, rgba: [u8; 4]) -> Vec<u8> {
        use std::io::Write;
        let mut raw = Vec::new();
        for _ in 0..side {
            raw.push(0);
            for _ in 0..side {
                raw.extend_from_slice(&rgba);
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(9));
        z.write_all(&raw).unwrap();
        let idat = z.finish().unwrap();
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&crc.sum().to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&side.to_be_bytes());
        ihdr.extend_from_slice(&side.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &idat);
        chunk(b"IEND", &[]);
        out
    }

    fn item(name: &str, shown: &str) -> CustomItem {
        CustomItem { name: name.into(), display_name: shown.into(), texture: png(16, [200, 30, 60, 255]), max_stack: 64, handheld: false, glint: false }
    }

    fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
        &files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} is not in the pack")).1
    }

    fn parsed(files: &[(String, Vec<u8>)], name: &str) -> serde_json::Value {
        serde_json::from_slice(file(files, name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn items_become_packs_for_both_editions() {
        let wand = CustomItem { max_stack: 1, handheld: true, glint: true, ..item("wand", "Magic Wand") };
        let declared = vec![("gems".to_string(), wand), ("gems".to_string(), item("ruby", " Ruby ")), ("alpha".to_string(), item("coin", "Coin"))];
        let reg = Registry::build(declared, 900).expect("content");
        // sorted by id, Bedrock ids in that order
        let ids: Vec<(&str, i16)> = reg.items.iter().map(|i| (i.id.as_str(), i.bedrock_id)).collect();
        assert_eq!(ids, [("alpha:coin", 900), ("gems:ruby", 901), ("gems:wand", 902)]);
        assert_eq!(reg.item("gems:ruby").unwrap().display, "Ruby");
        assert_eq!(reg.by_bedrock_id(902).unwrap().id, "gems:wand");
        assert!(reg.by_bedrock_id(899).is_none() && reg.by_bedrock_id(903).is_none());

        // Java: the pack says which game it is for, and every item has a definition, a
        // model and its texture where the client looks for them.
        let java = super::super::zip::read(&reg.java.zip);
        let meta = parsed(&java, "pack.mcmeta");
        assert_eq!(meta["pack"]["min_format"], crate::java::RESOURCE_PACK_FORMAT);
        assert_eq!(meta["pack"]["max_format"], crate::java::RESOURCE_PACK_FORMAT);
        assert_eq!(parsed(&java, "assets/gems/items/ruby.json")["model"], serde_json::json!({ "type": "minecraft:model", "model": "gems:item/ruby" }));
        assert_eq!(
            parsed(&java, "assets/gems/models/item/ruby.json"),
            serde_json::json!({ "parent": "minecraft:item/generated", "textures": { "layer0": "gems:item/ruby" } })
        );
        assert_eq!(parsed(&java, "assets/gems/models/item/wand.json")["parent"], "minecraft:item/handheld");
        assert_eq!(file(&java, "assets/gems/textures/item/ruby.png"), png(16, [200, 30, 60, 255]));
        assert!(java.iter().any(|(n, _)| n == "assets/alpha/items/coin.json"));
        assert_eq!(reg.java.sha1.len(), 40);
        assert_eq!(reg.java.sha1, Sha1::digest(&reg.java.zip).iter().map(|b| format!("{b:02x}")).collect::<String>());

        // Bedrock: a manifest with the pack's ids, the icon atlas, the textures, the names.
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let manifest = parsed(&bedrock, "manifest.json");
        assert_eq!(manifest["format_version"], 2);
        assert_eq!(manifest["header"]["uuid"], reg.bedrock.id.to_string());
        assert_eq!(manifest["header"]["version"], serde_json::json!([1, 0, 0]));
        assert_eq!(manifest["modules"][0]["type"], "resources");
        assert_ne!(manifest["modules"][0]["uuid"], manifest["header"]["uuid"]);
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert_eq!(atlas["texture_name"], "atlas.items");
        assert_eq!(atlas["texture_data"]["gems:ruby"]["textures"], "textures/items/gems/ruby");
        assert_eq!(file(&bedrock, "textures/items/gems/ruby.png"), png(16, [200, 30, 60, 255]));
        let lang = String::from_utf8(file(&bedrock, "texts/en_US.lang").to_vec()).unwrap();
        assert!(lang.contains("item.gems:ruby.name=Ruby\n") && lang.contains("item.gems:wand.name=Magic Wand\n"), "{lang}");
        assert_eq!(reg.bedrock.sha256, <[u8; 32]>::from(Sha256::digest(&reg.bedrock.zip)));

        // The same content gives the same packs (clients keep their copies); different
        // content gives new ones.
        let again = Registry::build(
            vec![
                ("alpha".to_string(), item("coin", "Coin")),
                ("gems".to_string(), item("ruby", "Ruby")),
                ("gems".to_string(), CustomItem { max_stack: 1, handheld: true, glint: true, ..item("wand", "Magic Wand") }),
            ],
            900,
        )
        .unwrap();
        assert!(reg.same_as(&again));
        assert_eq!(reg.bedrock.id, again.bedrock.id);
        let other = Registry::build(vec![("gems".to_string(), item("ruby", "Red Ruby"))], 900).unwrap();
        assert!(!reg.same_as(&other));
        assert_ne!(reg.bedrock.id, other.bedrock.id);
    }

    #[test]
    fn stacks_carry_the_item_and_bad_items_are_left_out() {
        let declared = vec![
            ("gems".to_string(), CustomItem { max_stack: 16, glint: true, ..item("ruby", "Ruby") }),
            ("gems".to_string(), item("ruby", "Second ruby")),
            ("gems".to_string(), item("Bad Name", "x")),
            ("gems".to_string(), item("blank", "  ")),
            ("gems".to_string(), CustomItem { texture: b"not a png".to_vec(), ..item("broken", "Broken") }),
            ("gems".to_string(), CustomItem { texture: png(600, [0; 4]), ..item("huge", "Huge") }),
        ];
        let reg = Registry::build(declared, 900).expect("content");
        assert_eq!(reg.items.len(), 1, "{:?}", reg.items);
        let ruby = reg.item("gems:ruby").unwrap();
        assert_eq!((ruby.display.as_str(), ruby.max_stack, ruby.glint), ("Ruby", 16, true));

        let stack = reg.stack(ruby, 5);
        assert_eq!(stack.info().name, CARRIER);
        assert_eq!(stack.count, 5);
        assert_eq!(stack.max_stack(), 16);
        assert_eq!(stack.component("item_model").and_then(Tag::as_str), Some("gems:ruby"));
        assert_eq!(reg.of(&stack).map(|i| i.id.as_str()), Some("gems:ruby"));
        // a plain recovery compass, or anything else, is not a plugin item
        assert!(reg.of(&ItemStack::new(stack.id, 1)).is_none());
        assert!(reg.of(&ItemStack::new(items::item_id("diamond").unwrap(), 1)).is_none());
        // it survives a save and the Java network form
        assert_eq!(reg.of(&ItemStack::from_nbt(&stack.to_nbt())).map(|i| i.id.as_str()), Some("gems:ruby"));
        let mut wire = Vec::new();
        stack.write_java(&mut wire);
        let back = ItemStack::read_java(&mut crate::net::buf::Reader::new(&wire)).unwrap();
        assert_eq!(back, stack);

        assert!(Registry::build(vec![("gems".to_string(), item("Bad Name", "x"))], 900).is_none());
        assert!(Registry::build(Vec::new(), 900).is_none());
    }
}
