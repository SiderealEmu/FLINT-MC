//! What plugins add to the game: items, blocks and icons of their own.
//!
//! A plugin says what an item or a block is once (`content` in the plugin API): a name,
//! pictures and a few traits. Flint turns that into what each kind of client needs, so
//! players still install nothing:
//!
//! - **Java** gets a resource pack, served over HTTP on the game port and offered while
//!   the player joins. An item is a vanilla carrier with components: `item_model` gives
//!   it its look, `item_name` its name, and `custom_data` says which plugin item it is.
//!   The carrier is the recovery compass: it does nothing when used and no recipe, trade
//!   or mob wants it, so nothing in the vanilla game mistakes a plugin item for something
//!   else. A block is shown as a spare state of a note block, or of leaves (or a smaller
//!   block of its shape) when light goes through it (`data::java_blocks`), which the pack
//!   gives the block's model.
//!   Worlds stay readable by vanilla as far as items go; a plugin block is saved under
//!   its own name, which only Flint with that plugin knows.
//! - **Bedrock** gets real items and blocks of their own (entries in the item registry
//!   and the block list the client is sent) and a resource pack with their pictures,
//!   downloaded over the game connection.
//!
//! An icon is a small picture that is a character: one of the private-use characters
//! from U+E300 on, the same one on both editions, so text that holds it is the same text
//! everywhere. Java learns the picture from a font provider in its pack, Bedrock from a
//! glyph sheet (`font/glyph_E3.png` holds the 256 characters from U+E300) in its own.
//!
//! In the server a plugin block is a block of its own (`data::blocks::Custom`): its own
//! state after vanilla's, a row in every block table. The item that places it is a plugin
//! item with the same id.
//!
//! Content is fixed while the server runs. It is collected once at start-up, before the
//! world opens and before anyone can connect, and never changes after that: the block
//! tables are built from it, and clients are told about items, blocks and packs as they
//! join and cannot be told again.

use super::cracks;
use super::cuts;
use super::doors;
use super::earlier_pack;
use super::fences;
use super::fixed;
use super::flats;
use super::hung;
use super::in_hand;
use super::liquids;
use super::mobs::{self, OwnMob};
use super::item_boards;
use super::menu_pictures;
use super::moving;
use super::models::{self, Model};
use super::pieces;
use super::languages::{Line, Names};
use super::leaves::Leaves;
use super::plants::Plants;
use super::{block_looks, item_looks};
use super::pack_files::{self, Extra};
use super::player_moves::{self, Move};
use super::arts::{self, Painting};
use super::coats::{self, Coats};
use super::skins::{self, OwnSkin};
use super::sounds::{self, Sound};
use super::sparks::{self, Kind};
use super::worn;
use super::runtime::bindings::flint::plugin::types::{BlockSeat, PlantBoneMeal, Tree as PluginTree};
use super::fonts;
use super::whole;
use super::zip::Zip;
use super::beds;
use super::{
    BlockDrop, BlockDrops, BlockHolds, BlockLook, BlockMaterial, BlockProperty, BlockShape, BlockTurn, BlockValue, CustomBlock, CustomIcon, CustomItem, CustomModel,
    CustomRecipe, ToolLevel,
};
use crate::data::blocks::{self, Custom};
use crate::data::packed::Packed;
use crate::data::sounds::Said;
use crate::data::leaves::stands_for;
use crate::data::{items, java_blocks, places};
use crate::game::ItemStack;
use crate::game::mob::attrs::Usual;
use crate::game::mob::spawn::{self, Biomes};
use crate::memory::Cold;
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// The key in an item's `custom_data` that names the plugin item it is.
pub const MARK: &str = "flint:item";
/// The vanilla item plugin items are made of (see the module documentation).
const CARRIER: &str = "recovery_compass";
/// The folder in Bedrock's pack with the first pictures of what moves, for forms. (No block has a `/` in its name, nor the
/// name of the folder with models' pictures.)
const STILL: &str = "still";
/// The carrier's own stack limit: items that keep it need no `max_stack_size` component.
const CARRIER_STACK: u8 = 64;
/// Limits on what a plugin may add.
pub(super) const MAX_ITEMS: usize = 16384;
/// (A kind of fluid is told apart by eight bits: `data::behavior::FIRST_OWN` and on.)
const MAX_LIQUIDS: usize = 200;
/// The most properties of its own a block can have, the most values one of them can have, and
/// the most ways to combine their values.
const MAX_PROPERTIES: usize = 6;
const MAX_VALUES: usize = 16;
const MAX_WAYS: usize = 64;
pub(super) const MAX_TEXTURE_BYTES: usize = 512 * 1024;
const MAX_TEXTURE_SIDE: u32 = 512;
pub(super) const MAX_ICONS: usize = 1024;
const MAX_ICON_SIDE: u32 = 64;
/// The character of the first icon. Bedrock keeps a sheet of 256 pictures for every 256
/// private-use characters; its own are the sheets E0 and E1, so icons start at E3.
const FIRST_ICON: u32 = 0xE300;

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
    /// The item's Bedrock network id: above every vanilla id, or a block's own number
    /// (`block_item_id`) for an item the game makes from its block.
    pub bedrock_id: i16,
    /// Its picture's name in Bedrock's item atlas. "" for a block's item that looks like its
    /// block; a plant's and a door's is a flat picture.
    pub icon: String,
    /// It is the item of a plant.
    pub plant: bool,
    /// It is a bucket of the plugin's liquid `block`, which is poured out, not placed.
    pub bucket: bool,
    /// The plugin block this item places (an index into `Registry::blocks`).
    pub block: Option<usize>,
    /// What it does besides being an item (food, a tool, armour), if anything.
    pub uses: Option<super::item_uses::Uses>,
    /// The components Java clients are told of every item: its cooldown group (`use_cooldown`)
    /// and how rare it is.
    pub java: Vec<(u16, Vec<u8>)>,
    /// The song a jukebox plays with it in, by its id.
    pub song: Option<String>,
    /// The component that tells Java clients so.
    pub disc: OnceLock<Option<(u16, Vec<u8>)>>,
    /// The behaviour as the plugin wrote it, to see whether a reload changed it.
    pub behaviour: String,
}

impl Item {
    /// The component that makes it a disc for Java clients. (It says the song by its number,
    /// which nobody knows before all data packs are read.)
    pub fn disc(&self) -> Option<&(u16, Vec<u8>)> {
        let song = self.song.as_ref()?;
        let coded = || Some((super::item_uses::component("jukebox_playable"), super::item_uses::coded("jukebox_playable", &crate::nbt::Tag::String(song.clone()))?));
        self.disc.get_or_init(coded).as_ref()
    }

    /// Whether it is worn as armour.
    pub fn is_armour(&self) -> bool {
        self.uses.as_ref().is_some_and(|u| matches!(u.kind, super::item_uses::Kind::Armour(..)))
    }

    /// Whether Bedrock's game makes it from its block and is told no more of it than its name.
    /// (A plant's item, or that of a block that burns, is one of its own that places the block.)
    pub fn is_of_block(&self) -> bool {
        self.block.is_some_and(|k| self.bedrock_id == block_item_id(k))
    }

    /// The tab of Bedrock's creative inventory it is in.
    pub fn tab(&self) -> Tab {
        match self.block {
            _ if self.plant => Tab::Nature,
            Some(_) if !self.bucket => Tab::Construction,
            _ => Tab::Items,
        }
    }
}

/// The tabs of Bedrock's creative inventory that plugin items are in (3 is equipment).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tab {
    Construction = 1,
    Nature = 2,
    Items = 4,
}

/// A plugin's own category in a tab of Bedrock's creative inventory.
#[derive(Debug, PartialEq)]
pub struct Category {
    pub tab: Tab,
    /// The key of its name in the pack's texts (`gems:itemGroup.name`).
    pub key: String,
    /// The plugin's name, which players see.
    pub display: String,
    /// What is in it (indices into `Registry::items`), in the order the plugin declared it.
    /// The first one is its picture.
    pub items: Vec<usize>,
}

/// One of the things a plugin block drops.
#[derive(Clone, Debug, PartialEq)]
pub enum Drops {
    Itself,
    /// Between `min` and `max` of an item (a vanilla one or a plugin's own), this often if not
    /// always.
    Items { item: String, min: u8, max: u8, chance: Option<f32> },
}

/// What a plugin block drops while properties of its own have these values.
#[derive(Clone, Debug, PartialEq)]
pub struct DropsWhen {
    values: Vec<(String, String)>,
    drops: Vec<Drops>,
}

/// One plugin block.
#[derive(Clone, Debug)]
pub struct Block {
    /// `gems:ruby_block`: the plugin's id and the block's name. Its item has the same id.
    pub id: String,
    /// The name players see.
    pub display: String,
    /// Its pictures may move (`plugin::moving`).
    pub moves: bool,
    pub material: BlockMaterial,
    pub hardness: f32,
    pub blast_resistance: f32,
    pub needs: ToolLevel,
    pub drops: Vec<Drops>,
    /// Whether it turns to face a way, and so how many states it has.
    pub turn: blocks::Turn,
    /// It can give off redstone (`set-redstone-output`), and dust leads to it.
    pub emits_redstone: bool,
    /// Fire and lava never set it alight, whatever its material.
    pub fireproof: bool,
    /// Whether it is solid to look at, can be seen through, or is not drawn at all.
    pub look: blocks::Look,
    /// What one walks against and points at.
    pub shape: blocks::Shape,
    /// The slots it has for items.
    pub holds: Option<blocks::Holds>,
    pub keeps_data: bool,
    /// The names of the properties of its own it has, and their values.
    pub own: Vec<(String, Vec<String>)>,
    /// The places it takes besides its own, and where one sits on it (the bits of the numbers).
    pub places: Vec<[i8; 3]>,
    pub seats: Vec<[u64; 4]>,
    /// Water can fill the rest of its place.
    pub waterlogs: bool,
    /// How it lives, if it is a plant, and how it grows by itself, if it does: as the plugin
    /// said it, for `Registry::same_as` (the game goes by `blocks::Custom`).
    pub plant: Option<PlantFacts>,
    pub growth: Option<(String, u32, u8, bool)>,
    /// The same of how it flows, if it is a liquid.
    pub fluid: Option<String>,
    /// The trees it turns into, if it is a sapling: what the plugin said, for `Registry::same_as`.
    pub sapling: Option<String>,
    /// It is leaves that go away far from a trunk.
    pub decays: bool,
    /// What it drops with some values of its own properties, where a value says so.
    pub drops_when: Vec<DropsWhen>,
    /// How it is drawn: one way, or one for each way to combine the values of those
    /// properties. The first is how it is placed, and its item's look.
    pub drawn: Vec<Drawn>,
    /// Its item (an index into `Registry::items`).
    pub item: usize,
    /// One climbs in it.
    pub climbs: bool,
    /// What it says of its sounds.
    pub sounds: Option<Said>,
}

/// The ends of the names of a block's pictures: the one on its sides, then those that sides
/// can have of their own. The last six are the faces the game calls `FACES`.
const ENDS: [&str; 7] = ["", "_top", "_bottom", "_front", "_back", "_left", "_right"];

/// The faces of a block's top, underside, front, back, left and right. (Who looks at its
/// front, on the north, has the east to the left.)
const FACES: [&str; 6] = ["up", "down", "north", "south", "east", "west"];

/// How a plugin block is drawn (with some values of its own properties, if it has any), and
/// the light it gives off then.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub light: u8,
    /// What its pictures' names end in, after the block's, in the order of `ENDS`.
    parts: [String; 7],
    /// Their names in Bedrock's block atlas.
    pub textures: [String; 7],
    /// The model it is drawn with in place of its pictures (an index into
    /// `Registry::models`).
    pub model: Option<usize>,
    /// Which of its block's places this is. (Java draws all of it in the first.)
    pub part: usize,
    /// Its geometry on Bedrock, and the pictures that go on it: for each, what the geometry
    /// calls it (a side, or `*` for every side that is not named) and its name in the block
    /// atlas.
    pub geometry: String,
    /// The same of a bed's head half, while `geometry` is that of its foot half ("" for all else).
    pub head: String,
    pub pictures: Vec<(String, String)>,
    /// How Bedrock draws its pictures (of a block that is not drawn: on its item).
    pub render: &'static str,
}

impl Drawn {
    /// A plain cube with one picture, dark.
    #[cfg(test)]
    pub fn cube(texture: &str) -> Drawn {
        Drawn {
            light: 0,
            parts: Default::default(),
            textures: [(); 7].map(|_| texture.to_string()),
            model: None,
            part: 0,
            geometry: FULL_CUBE.into(),
            head: String::new(),
            pictures: vec![("*".into(), texture.into())],
            render: "opaque",
        }
    }

    /// Whether it looks like another one, whatever the light.
    pub fn looks_like(&self, o: &Drawn) -> bool {
        (&self.parts, self.model) == (&o.parts, o.model)
    }

    /// The same to a Bedrock client, which draws each place of a block with what is in it.
    pub fn looks_like_on_bedrock(&self, o: &Drawn) -> bool {
        self.looks_like(o) && self.geometry == o.geometry
    }
}

impl Block {
    /// Which of its pictures stands for it in a slot, as the end of the file's name.
    fn slot_part(&self) -> &str {
        let [side, _, _, front, ..] = &self.drawn[0].parts;
        if self.shape == blocks::Shape::Cube { front } else { side }
    }

    /// Which of the ways it is drawn (`drawn`) one of its states has.
    pub fn way_drawn(&self, state: usize) -> usize {
        self.body().stand(state).value
    }

    /// Where Bedrock's pack has the pictures of its sides and of its ends, if it is a plain cube when
    /// drawn this way, with one round its sides and one at both ends, which can only lie as a log does.
    pub fn plain_cube(&self, way: usize) -> Option<[String; 2]> {
        let d = self.drawn.get(way)?;
        let [side, top, bottom, others @ ..] = &d.textures;
        let turns = !matches!(self.turn, blocks::Turn::Fixed | blocks::Turn::Axis);
        let plain = self.shape == blocks::Shape::Cube && self.look == blocks::Look::Solid && d.model.is_none() && !self.moves && self.places.is_empty();
        if !plain || top != bottom || others.iter().any(|o| o != side) || turns && top != side {
            return None;
        }
        let (ns, name) = split(&self.id);
        Some([0, 1].map(|k| format!("textures/blocks/{ns}/{name}{}", d.parts[k])))
    }

    /// Drawn with a model, and drawn at all.
    fn has_model(&self) -> bool {
        self.look != blocks::Look::Unseen && self.drawn[0].model.is_some()
    }

    /// The properties of its own, each with the value it has in the `i`th of the ways the
    /// block is drawn.
    pub fn values_in(&self, i: usize) -> impl Iterator<Item = (&str, &str)> {
        let sizes: Vec<usize> = self.own.iter().map(|(_, values)| values.len()).collect();
        self.own.iter().zip(split_ways(&sizes, i)).map(|((name, values), v)| (name.as_str(), values[v].as_str()))
    }

    /// The name of the model in the Java pack for one of the ways it is drawn, within the
    /// plugin's own: the block's, with a number after a `-` where it looks different.
    fn java_model(&self, i: usize) -> String {
        let name = split(&self.id).1;
        let same = self.drawn.iter().position(|d| d.looks_like(&self.drawn[i])).unwrap_or(i);
        if same == 0 { name.into() } else { format!("{name}-{same}") }
    }

    fn body(&self) -> blocks::Body {
        blocks::Body {
            look: self.look,
            shape: self.shape,
            turn: self.turn,
            values: self.own.iter().map(|(_, values)| values.len() as u16).product(),
            parts: 1 + self.places.len() as u8,
            wet: self.waterlogs,
            climbs: self.climbs,
        }
    }

    /// How Java draws one of its states, if that takes one model: the folder that is in, and how far
    /// it is turned about x, then about y (as vanilla turns its logs, furnaces and dispensers, its
    /// doors, and its stairs and gates).
    fn java_drawn(&self, way: usize) -> (Cow<'static, str>, (u32, u32)) {
        let shape = self.shape;
        let (folder, turned) = match shape {
            blocks::Shape::Fluid => return (liquids::java_folder(liquids::height(way)).into(), (0, 0)),
            blocks::Shape::Stairs | blocks::Shape::Halves => cuts::java_model(shape, way),
            _ if shape.has_power() => doors::java_model(shape, way),
            _ if flats::is_laid(shape) => flats::java_model(shape, way),
            _ if shape.is_hung() => hung::java_model(shape, way),
            _ if shape.is_fixed() => fixed::java_model(shape, way),
            blocks::Shape::Bed(_) => beds::java_model(way),
            blocks::Shape::TallPlant => (if shape.says(way, "half") == "upper" { UPPER_HALF } else { "" }, (0, 0)),
            _ => ("", java_turn(self.turn, way)),
        };
        (folder.into(), turned)
    }

    /// The look of one of its states in the hands of an entity, for the blocks past the last spare
    /// state on Java (`java_blocks::goes_on`).
    fn look_apart(&self, stand: blocks::Stand) -> Apart {
        let look = |folder: &str| format!("{}:{LOOKS}{folder}{}", split(&self.id).0, self.java_model(stand.value));
        if pieces::has(self.shape) {
            return Apart { look: look(pieces::folder(self.shape)), turned: (0, 0), pieces: pieces::there(self.shape, stand.way) };
        }
        let (folder, turned) = self.java_drawn(stand.way);
        Apart { look: look(&folder), turned, pieces: Vec::new() }
    }
}

/// How an entity shows a block.
struct Apart {
    /// The `item_model` of what it holds.
    look: String,
    /// How far that is turned about x, then about y.
    turned: (u32, u32),
    /// Which pieces of it there are, for one that is held in pieces (`pieces`).
    pieces: Vec<bool>,
}

/// The model of a block that is there and not drawn, as an entity is its look.
const HOLLOW: &str = "flint:block/hollow";

/// The folder of the looks of blocks in the hands of entities.
const LOOKS: &str = "look/";

/// One plugin icon: a picture that text shows where its character stands.
#[derive(Debug)]
pub struct Icon {
    /// `gems:coin`.
    pub id: String,
    pub ch: char,
}

/// The resource pack Java clients are offered.
pub struct JavaPack {
    pub zip: Cold,
    /// SHA-1 of the zip, as 40 hex digits: how the client knows a copy it already has.
    pub sha1: String,
    pub id: Uuid,
    /// What its numbers stand for (`Zip::means`): another number, another meaning.
    pub means: u64,
}

impl JavaPack {
    /// The pack with these files in it, and the file that says what it is. The same content has
    /// the same id.
    pub fn seal(about: &str, files: &[(String, Vec<u8>)]) -> JavaPack {
        let mut zip = Zip::new();
        zip.file("pack.mcmeta", &java_meta(about, None));
        for (name, data) in files {
            zip.file(name, data);
        }
        Self::of(zip)
    }

    fn of(zip: Zip) -> JavaPack {
        let means = zip.means();
        let zip = zip.finish();
        let hash = Sha1::digest(&zip);
        JavaPack { sha1: crate::skin::hex(&hash), id: uuid_of(&hash), zip: zip.into(), means }
    }
}

/// What a Java pack is, for every version that may join (`java::older`): those before 1.21.9
/// ask for the two older fields. `overlays`: its folders for some of them.
fn java_meta(about: &str, overlays: Option<serde_json::Value>) -> Vec<u8> {
    let (oldest, newest) = (OLDEST_PACK_FORMAT, crate::java::RESOURCE_PACK_FORMAT);
    let formats = serde_json::json!({ "min_inclusive": oldest, "max_inclusive": newest });
    let mut meta = serde_json::json!({ "pack": { "description": about, "min_format": oldest, "max_format": newest, "pack_format": oldest, "supported_formats": formats } });
    if let Some(overlays) = overlays {
        meta["overlays"] = overlays;
    }
    json(meta)
}

/// The resource packs of Java 1.20.
const OLDEST_PACK_FORMAT: u32 = 15;

/// The resource pack Bedrock clients download.
pub struct BedrockPack {
    pub zip: Cold,
    pub sha256: [u8; 32],
    pub id: Uuid,
    pub version: &'static str,
}

impl BedrockPack {
    /// The pack with these files in it, and a manifest. Its ids come from what is in it: the
    /// client keeps packs by id and version, so the same content is downloaded once and
    /// changed content is fetched again.
    pub fn seal(name: &str, about: &str, files: &[(String, Vec<u8>)]) -> BedrockPack {
        let mut hash = Sha256::new();
        // (What the manifest says besides its ids counts as well.)
        hash.update(b"pbr");
        for (name, data) in files {
            hash.update((name.len() as u32).to_le_bytes());
            hash.update(name.as_bytes());
            hash.update((data.len() as u32).to_le_bytes());
            hash.update(data);
        }
        let hash = hash.finalize();
        let (id, module) = (uuid_of(&hash[..16]), uuid_of(&hash[16..]));
        let version = [1, 0, 0];
        let manifest = serde_json::json!({
            "format_version": 2,
            "header": { "name": name, "description": about, "uuid": id.to_string(), "version": version, "min_engine_version": [1, 21, 120] },
            "modules": [{ "type": "resources", "uuid": module.to_string(), "description": about, "version": version }],
            // Without this the game takes the pack for one that Vibrant Visuals cannot draw, and
            // takes that choice away from players in their video settings. (The version is the
            // one Mojang's own guide names for it.)
            "capabilities": ["pbr"],
        });
        let mut zip = Zip::new();
        zip.file("manifest.json", manifest.to_string().as_bytes());
        for (name, data) in files {
            zip.file(name, data);
        }
        let zip = zip.finish();
        BedrockPack { sha256: Sha256::digest(&zip).into(), id, version: "1.0.0", zip: zip.into() }
    }
}

/// Everything the plugins added, and the packs built from it.
pub struct Registry {
    /// By id; a block's item is among them.
    pub items: Vec<Item>,
    /// By id: the `k`th is the `k`th plugin block of the block registry.
    pub blocks: Vec<Block>,
    /// What entities hold to be the looks of blocks on Java (`Block::look_apart`), by name.
    #[allow(dead_code)] // for tests
    pub looks: Vec<String>,
    /// The tint of the cracks in each block that has such a look (`cracks::tint`), by its place in
    /// `blocks`.
    crack_tints: HashMap<usize, i32>,
    /// The numbers all those looks and more have for older Java clients.
    earlier: earlier_pack::Looks,
    /// The plugins' categories in Bedrock's creative inventory, by tab and then by name.
    pub categories: Vec<Category>,
    /// By id: the `k`th has the `k`th icon character.
    pub icons: Vec<Icon>,
    /// For item menus, by id.
    menu_pictures: Vec<menu_pictures::Own>,
    /// Places for items on drawn screens, by id.
    item_boards: Vec<item_boards::Own>,
    /// By id.
    pub models: Vec<Model>,
    /// Whether the Java pack draws pictures on the screen (`plugin::pictures`).
    pub pictures: bool,
    /// Whether players see their own body (`plugin::own_body`), and whether Bedrock's pack can
    /// show it.
    pub own_body: bool,
    pub own_body_on_bedrock: bool,
    /// Whether Bedrock's pack shows what some helmets look like from inside (`plugin::helmet_view`).
    pub views_on_bedrock: bool,
    /// The pictures of data packs' things among those, in their order there, after those of plugins' helmets.
    pub views_of_packs: Vec<String>,
    /// Whether the Java pack has a heading for plugins' toasts (`plugin::toasts`).
    pub toasts: bool,
    /// By id.
    sounds: Vec<Sound>,
    /// By id.
    mobs: Vec<OwnMob>,
    /// The game's own mobs that plugins change.
    mob_changes: Vec<Usual>,
    extra: Extra,
    /// By id.
    moves: Vec<Move>,
    skins: Vec<OwnSkin>,
    /// By id.
    paintings: Vec<Painting>,
    /// Kinds of the game's animals.
    pub(super) coats: Coats,
    /// What Bedrock's players see of the signs in packs' fonts, and of the pictures that texts name.
    pub fonts: Option<fonts::Fonts>,
    particles: Vec<Arc<Kind>>,
    /// The names of all this in the languages the plugins have them in.
    pub names: Names,
    /// What turns up in each biome with the plugins' mobs among it, once it was asked for.
    own_spawns: OnceLock<Option<Vec<spawn::Told>>>,
    /// The items of resource packs of Java's that look like none of the game's.
    pub item_looks: Option<item_looks::Looks>,
    pub block_looks: Option<block_looks::Looks>,
    mob_settings: crate::world::dimtype::PerType<Biomes>,
    by_id: HashMap<String, usize>,
    block_by_id: HashMap<String, usize>,
    icon_by_id: HashMap<String, usize>,
    /// The blocks' and mobs' loot tables in the data pack's form, by name
    /// (`gems:blocks/ruby_block`, `gems:entities/ruby_knight`).
    loot: HashMap<String, Packed>,
    pub carrier: u16,
    first_bedrock_id: i16,
    /// There are only biomes, which Java players need no pack for.
    only_biomes: bool,
    /// Asked for with `java_pack`: there may be nothing in it.
    pub java: JavaPack,
    /// Asked for with `bedrock_pack`: there may be nothing in it.
    pub bedrock: BedrockPack,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

#[cfg(test)]
thread_local! {
    /// A test's own content, for the thread it runs on (see `tests::with_test_blocks`).
    static IN_TEST: std::cell::Cell<Option<&'static Registry>> = const { std::cell::Cell::new(None) };
}

/// What the plugins added, if anything. Set once at start-up and never changed.
#[inline]
pub fn get() -> Option<&'static Registry> {
    #[cfg(test)]
    if let Some(r) = IN_TEST.with(|t| t.get()) {
        return Some(r);
    }
    REGISTRY.get()
}

/// The plugin item a stack is, by id (`gems:ruby`); None for anything else.
#[inline]
pub fn item_id_of(s: &ItemStack) -> Option<&'static str> {
    get()?.of(s).map(|it| it.id.as_str())
}

/// The cooldown group of an item by its id (`minecraft:bow`, `gems:wand`), as
/// `ItemStack::cooldown_group` names it.
pub fn cooldown_named(id: &str) -> Option<Cow<'static, str>> {
    let id = &*super::own_names::item(id);
    if let Some(it) = get().and_then(|c| Some(&c.items[*c.by_id.get(id)? as usize])) {
        return Some(Cow::Borrowed(it.id.as_str()));
    }
    items::item_id(id).filter(|&i| i != 0).map(|i| Cow::Borrowed(items::item(i).name))
}

/// A cooldown group as clients are told it.
pub fn cooldown_id(group: &str) -> String {
    if group.contains(':') { group.to_string() } else { format!("minecraft:{group}") }
}

/// The same for Bedrock's clients: Mojang's server says `minecraft:wind_charge` though its item list
/// says `wind_charge`, and the fruit's group has a name of its own.
pub fn bedrock_cooldown_id(group: &str) -> String {
    if group == "chorus_fruit" { "minecraft:chorusfruit".into() } else { cooldown_id(group) }
}

/// The vanilla item every plugin item is made of.
pub fn carrier() -> Option<u16> {
    items::item_id(CARRIER)
}

/// Make this the server's content (once, before the world opens). False when content
/// is already there.
pub fn install(r: Registry) -> bool {
    REGISTRY.set(r).is_ok()
}

/// The size of a PNG picture from its header.
pub(super) fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 33 || png[..8] != *b"\x89PNG\r\n\x1a\n" || png[12..16] != *b"IHDR" {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]);
    Some((be(16), be(20)))
}

pub(super) fn name_problem(name: &str) -> Option<String> {
    let ok = !name.is_empty() && name.len() <= 48 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    (!ok).then(|| "its name must be 1 to 48 lowercase letters, digits and _".into())
}

pub(super) fn display_problem(shown: &str) -> Option<String> {
    let shown = shown.trim();
    let ok = !shown.is_empty() && shown.chars().count() <= 64 && !shown.chars().any(char::is_control);
    (!ok).then(|| "its display name must be 1 to 64 characters on one line".into())
}

/// What there is where the bytes of a PNG file belong: a script's `'ruby.png'` is only a text.
pub(super) fn not_png(what: &str, png: &[u8]) -> String {
    match std::str::from_utf8(png) {
        Ok(text) if !text.is_empty() && text.len() <= 100 && !text.chars().any(char::is_control) => {
            format!("its {what} is the text \"{text}\", not the bytes of a PNG file (a script gets them with `import ruby from './ruby.png'`) nor an item of the game's, such as `stick`, whose picture it takes then")
        }
        // (`texture: { top, side }` came as JSON.)
        _ if png.starts_with(b"{") => format!("its {what} is an object, not the bytes of one PNG file (other sides of a block stand beside its `texture`: `top`, `bottom`, `front`, `back`, `left`, `right`)"),
        _ => format!("its {what} is not a PNG file"),
    }
}

pub(super) fn texture_problem(what: &str, png: &[u8]) -> Option<String> {
    if png.len() > MAX_TEXTURE_BYTES {
        return Some(format!("its {what} is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
    }
    match png_size(png) {
        None => Some(not_png(what, png)),
        Some((w, h)) if w != h || w == 0 || w > MAX_TEXTURE_SIDE => {
            Some(format!("its {what} is {w}x{h}: it must be square, at most {MAX_TEXTURE_SIDE}x{MAX_TEXTURE_SIDE}"))
        }
        Some(_) => None,
    }
}

/// What is wrong with an item a plugin declared, if anything.
fn problem(it: &CustomItem) -> Option<String> {
    name_problem(&it.name)
        .or_else(|| display_problem(&it.display_name))
        .or_else(|| texture_problem("texture", &it.texture))
        .or_else(|| super::item_uses::problem(&it.behaviour))
        .or_else(|| super::item_uses::care_problem(it))
        .or_else(|| super::traits::problem(it.traits.as_ref()?, &it.behaviour))
        .or_else(|| {
            it.in_hand
                .as_ref()
                .and_then(|h| in_hand::problem(h, &it.behaviour))
        })
}

/// What is wrong with a block a plugin declared, if anything.
fn block_problem(b: &CustomBlock) -> Option<String> {
    name_problem(&b.name)
        .or_else(|| stands_for(&b.name).map(|_| "Flint has blocks of that name".into()))
        .or_else(|| display_problem(&b.display_name))
        .or_else(|| moving::problem(b.moves.as_ref()))
        .or_else(|| texture_problem("texture", &b.texture))
        .or_else(|| sides_problem(b.turns, &sides_of(b)))
        .or_else(|| {
            (b.shape == BlockShape::Slab && matches!(b.turns, BlockTurn::Axis | BlockTurn::Facing))
                .then(|| "a slab lies flat: it can only turn as \"horizontal\", or not at all".into())
        })
        .or_else(|| like_problem(b))
        .or_else(|| places_problem(b))
        .or_else(|| super::traits::problem(b.item_traits.as_ref()?, &super::ItemBehaviour::Plain))
        .or_else(|| b.item_texture.as_ref().and_then(|png| texture_problem("item's texture", png)))
        .or_else(|| (!b.hardness.is_finite() || b.hardness > 1.0e6).then(|| "its hardness is not a number the game can use".into()))
        .or_else(|| {
            (!b.blast_resistance.is_finite() || !(0.0..=3.6e6).contains(&b.blast_resistance)).then(|| "its blast resistance must be 0 to 3,600,000".into())
        })
        .or_else(|| (b.light > 15).then(|| "its light must be 0 to 15".into()))
        .or_else(|| b.holds.as_ref().and_then(holds_problem))
        .or_else(|| plant_problem(b))
        .or_else(|| sounds_problem(b))
        .or_else(|| liquids::problem(b))
        .or_else(|| b.properties.iter().enumerate().find_map(|(i, p)| property_problem(b, i, p)))
        .or_else(|| {
            let ways: usize = b.properties.iter().map(|p| p.values.len()).product();
            (ways > MAX_WAYS).then(|| format!("the values of its properties can be combined in {ways} ways: at most {MAX_WAYS} are possible"))
        })
        .or_else(|| {
            let g = b.growth.as_ref()?;
            if !b.properties.iter().any(|p| p.name == g.property) {
                return Some(format!("it grows through its property \"{}\", and it has none of that name", g.property));
            }
            (g.one_in == 0 || g.light > 15).then(|| "it grows at one in some random ticks, at least 1, and in a light of 0 to 15".into())
        })
        .or_else(|| sapling_problem(b))
        .or_else(|| {
            let p = b.properties.iter().find(|p| b.decays && p.name == blocks::PERSISTENT)?;
            (!p.values.iter().map(|v| v.name.as_str()).eq(["false", "true"]))
                .then(|| format!("the values of the property \"{}\" of leaves are \"false\" and \"true\"", p.name))
        })
}

/// What is wrong with the places a block takes besides its own, or with its seats, if anything.
fn places_problem(b: &CustomBlock) -> Option<String> {
    let places = places_of(b);
    if !places.is_empty() && (b.plant.is_some() || b.fluid.is_some() || b.decays) {
        return Some("a plant, leaves and a liquid take one place each".into());
    }
    let wrong = |(i, p): (usize, &[i8; 3])| {
        let [x, y, z] = p;
        if p.iter().any(|v| !(-1..=1).contains(v)) || *p == [0; 3] {
            return Some(format!("it cannot take the place {x} {y} {z}: those besides its own are next to it, -1 to 1 each way"));
        }
        places[..i].contains(p).then(|| format!("it takes the place {x} {y} {z} twice"))
    };
    if let Some(why) = places.iter().enumerate().find_map(wrong) {
        return Some(why);
    }
    if !places.is_empty() && b.properties.iter().any(|p| p.name == places::PART) {
        return Some(format!("it takes several places, so it cannot have a property of its own called \"{}\": that one says which of them it is", places::PART));
    }
    if b.seats.len() > MAX_SEATS {
        return Some(format!("it has {} seats: it can have {MAX_SEATS}", b.seats.len()));
    }
    let out = |seat: &BlockSeat| [seat.at.x, seat.at.y, seat.at.z].iter().any(|v| !(-1.0..=2.0).contains(v));
    if b.seats.iter().any(|s| !s.turned.is_finite()) {
        return Some("its seats must be turned by a number of degrees".into());
    }
    b.seats.iter().any(out).then(|| "its seats must be within a block of its own place, -1 to 2 each way".into())
}

/// A seat as `data::blocks::Custom` has it.
fn seat_numbers(s: &BlockSeat) -> [f64; 4] {
    [s.at.x, s.at.y, s.at.z, s.turned as f64]
}

/// The most seats a block can have.
const MAX_SEATS: usize = 16;

/// The places a block takes besides its own.
fn places_of(b: &CustomBlock) -> Vec<[i8; 3]> {
    b.places.iter().map(|&(x, y, z)| [x, y, z]).collect()
}

/// What is wrong with a block as a sapling, if it is one and anything is. (Whether the trees
/// are there shows when it grows: a data pack may bring them later.)
fn sapling_problem(b: &CustomBlock) -> Option<String> {
    let s = b.sapling.as_ref()?;
    if b.plant.is_none() {
        return Some("a sapling is a plant".into());
    }
    if s.one_in == 0 || s.light > 15 {
        return Some("a sapling grows at one in some random ticks, at least 1, and in a light of 0 to 15".into());
    }
    if s.trees.is_empty() || s.trees.len().max(s.big_trees.len()) > MAX_TREES {
        return Some(format!("a sapling turns into one of 1 to {MAX_TREES} trees"));
    }
    s.trees.iter().chain(&s.big_trees).find_map(|(tree, weight)| {
        let (PluginTree::Feature(id) | PluginTree::Template(id)) = tree;
        if !names_something(id) {
            return Some(format!("it turns into \"{id}\", which is no id of a tree (such as minecraft:cherry)"));
        }
        (!(1..=1_000_000).contains(weight)).then(|| format!("how often it turns into {id} is a number from 1 to 1,000,000"))
    })
}

/// The most kinds of trees one sapling can turn into.
const MAX_TREES: usize = 64;

/// Whether this is an id with its namespace.
pub(super) fn names_something(id: &str) -> bool {
    id.split_once(':').is_some_and(|(ns, name)| {
        let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-./".contains(&b));
        ok(ns) && ok(name)
    })
}

/// A sapling as the block registry takes it, for as long as the server lives.
fn sapling_of(b: &CustomBlock) -> Option<blocks::Sapling> {
    let s = b.sapling.as_ref()?;
    let trees = |list: &[(PluginTree, u32)]| -> &'static [(blocks::Tree, i32)] {
        let keep = |id: &String| -> &'static str { Box::leak(id.clone().into_boxed_str()) };
        let one = |(tree, weight): &(PluginTree, u32)| match tree {
            PluginTree::Feature(id) => (blocks::Tree::Feature(keep(id)), *weight as i32),
            PluginTree::Template(id) => (blocks::Tree::Template(keep(id)), *weight as i32),
        };
        Box::leak(list.iter().map(one).collect())
    };
    Some(blocks::Sapling { trees: trees(&s.trees), big: trees(&s.big_trees), one_in: s.one_in, light: s.light, bone_meal: s.bone_meal })
}

/// What is wrong with a block as stairs, a slab, a door or the like as vanilla's are, if it is
/// one and anything is: all their states are vanilla's, and so is their form.
fn like_problem(b: &CustomBlock) -> Option<String> {
    let what = match b.shape {
        BlockShape::Stairs => "stairs",
        BlockShape::Halves => "slabs in halves",
        BlockShape::Door => "doors",
        BlockShape::Trapdoor => "trapdoors",
        BlockShape::Gate => "fence gates",
        BlockShape::Fence => "fences",
        BlockShape::Wall => "walls",
        BlockShape::Pane => "panes",
        BlockShape::Plate | BlockShape::MobPlate | BlockShape::CountingPlate => "pressure plates",
        BlockShape::Rail | BlockShape::PoweredRail | BlockShape::ActivatorRail | BlockShape::DetectorRail => "rails",
        BlockShape::Ladder => "ladders",
        BlockShape::Chain => "chains",
        BlockShape::Lantern => "lanterns",
        BlockShape::Button => "buttons",
        BlockShape::Lever => "levers",
        BlockShape::Torch => "torches",
        BlockShape::Bed => "beds",
        BlockShape::Cube | BlockShape::Slab | BlockShape::Rod | BlockShape::Thin | BlockShape::Panel => return None,
    };
    let gives = matches!(b.shape, BlockShape::Plate | BlockShape::MobPlate | BlockShape::CountingPlate | BlockShape::DetectorRail);
    let gives = gives || matches!(b.shape, BlockShape::Button | BlockShape::Lever);
    let sides = sides_of(b);
    let has = |some: &[usize]| some.iter().any(|&side| sides[side].is_some());
    let of_values = || b.properties.iter().flat_map(|p| &p.values).any(|v| v.model.is_some() || sides_with(v)[1..].iter().any(Option::is_some));
    let why = if b.plant.is_some() {
        "are no plants"
    } else if b.turns != BlockTurn::Fixed {
        "turn by themselves: they need no `turns`"
    } else if !b.properties.is_empty() && b.shape != BlockShape::Torch {
        "cannot have properties of their own"
    } else if b.model.is_some() && b.shape != BlockShape::Bed {
        "are drawn with the block's pictures, not with a model"
    } else if of_values() {
        "have one picture for each value of a property, and no model"
    } else if b.look == BlockLook::Unseen {
        "cannot be unseen"
    } else if matches!(b.shape, BlockShape::Stairs | BlockShape::Halves) && has(&[3, 4, 5, 6]) {
        "have pictures for their sides, top and bottom only"
    } else if b.shape == BlockShape::Door && has(&[2, 3, 4, 5, 6]) {
        "have a picture for the lower half and one for the upper (`top`) only"
    } else if b.shape == BlockShape::Bed && has(&[2, 3, 4, 5, 6]) {
        "have a picture for the foot half and one for the head half (`top`) only"
    } else if b.shape == BlockShape::Bed && (b.holds.is_some() || !b.seats.is_empty()) {
        "are to lie down in when they are clicked: they hold no items and have no seats"
    } else if b.shape == BlockShape::Lever && has(&[2, 3, 4, 5, 6]) {
        "have a picture for the stick and one for its foot (`top`) only"
    } else if b.shape == BlockShape::Pane && has(&[2, 3, 4, 5, 6]) {
        "have a picture for the pane and one for its edge (`top`) only"
    } else if gives && b.emits_redstone {
        "give off redstone by themselves, not by their plugin's word"
    } else if flats::is_laid(shape_of(b)) && has(&[2, 3, 4, 5, 6]) {
        "have one picture and another (`top`) for when they are pressed, have power or go round a corner"
    } else if (shape_of(b).is_hung() || matches!(b.shape, BlockShape::Button | BlockShape::Torch | BlockShape::Trapdoor | BlockShape::Gate | BlockShape::Fence | BlockShape::Wall)) && has(&[1, 2, 3, 4, 5, 6]) {
        "have one picture only"
    } else {
        return None;
    };
    Some(format!("{what} {why}"))
}

/// What is wrong with a block as a plant, if it is one and anything is.
fn plant_problem(b: &CustomBlock) -> Option<String> {
    let p = b.plant.as_ref()?;
    if b.turns != BlockTurn::Fixed {
        return Some("a plant cannot turn".into());
    }
    if b.holds.is_some() {
        return Some("a plant cannot hold items".into());
    }
    if p.tall && !b.properties.is_empty() {
        return Some("a plant two blocks high cannot have properties of its own".into());
    }
    if p.tall && b.model.is_some() {
        return Some("a plant two blocks high is drawn with its pictures, not with a model".into());
    }
    if p.tall && b.sapling.is_some() {
        return Some("a sapling is one block high".into());
    }
    if p.tall && sides_of(b)[2..].iter().any(Option::is_some) {
        return Some("a plant two blocks high has a picture for its lower half and one for the upper (`top`) only".into());
    }
    match &p.bone_meal {
        Some(_) if b.sapling.is_some() || b.growth.is_some() => {
            return Some("what bone meal does to a sapling or to a plant that grows is said there, not in `plant`".into());
        }
        Some(PlantBoneMeal::Into(_)) if p.tall => return Some("bone meal turns a plant two blocks high into no other".into()),
        Some(PlantBoneMeal::Into(id)) if !names_something(id) => {
            return Some(format!("bone meal turns it into \"{id}\", which is no id of a block (such as minecraft:tall_grass)"));
        }
        _ => {}
    }
    p.grows_on.iter().find(|what| !names_something(what.strip_prefix('#').unwrap_or(what))).map(|what| format!("it grows on \"{what}\", which is no block or tag (such as minecraft:sand or #minecraft:dirt)"))
}

/// What is wrong with the sounds a block says it has, if anything.
fn sounds_problem(b: &CustomBlock) -> Option<String> {
    let s = b.sounds.as_ref()?;
    let named = [&s.breaks, &s.places, &s.hits, &s.steps, &s.falls].into_iter().flatten();
    if let Some(name) = named.into_iter().find(|name| !name.is_empty() && !names_something(name)) {
        return Some(format!("it sounds like \"{name}\", which is no id of a sound (such as minecraft:block.bell.use)"));
    }
    if !(0.0..=4.0).contains(&s.volume) || !(0.5..=2.0).contains(&s.pitch) {
        return Some(format!("its sounds have the volume {} and the pitch {}: they can have 0 to 4 and 0.5 to 2", s.volume, s.pitch));
    }
    None
}

/// A block's own pictures: for its sides, and for each side that has another one, in the
/// order of `ENDS`.
fn sides_of(b: &CustomBlock) -> [Option<&Vec<u8>>; 7] {
    [Some(&b.texture), b.top.as_ref(), b.bottom.as_ref(), b.front.as_ref(), b.back.as_ref(), b.left.as_ref(), b.right.as_ref()]
}

/// The pictures one value of a property gives a block, in the same order.
fn sides_with(v: &BlockValue) -> [Option<&Vec<u8>>; 7] {
    [&v.texture, &v.top, &v.bottom, &v.front, &v.back, &v.left, &v.right].map(|p| p.as_ref())
}

/// What is wrong with such pictures, if anything.
fn sides_problem(turns: BlockTurn, sides: &[Option<&Vec<u8>>; 7]) -> Option<String> {
    let what = ["texture", "top texture", "bottom texture", "front texture", "back texture", "left texture", "right texture"];
    what.into_iter().zip(sides).find_map(|(what, png)| texture_problem(what, png.as_ref()?)).or_else(|| {
        let faces = sides[3..].iter().any(Option::is_some);
        (faces && turns == BlockTurn::Axis).then(|| "a block that lies along an axis has no front, back, left or right to give a picture".into())
    })
}

/// What is wrong with a block's own property, if anything.
fn property_problem(b: &CustomBlock, i: usize, p: &BlockProperty) -> Option<String> {
    let of = |why: String| format!("of its property \"{}\", {why}", p.name);
    if let Some(why) = name_problem(&p.name) {
        return Some(of(why));
    }
    if ["facing", "axis", "waterlogged"].contains(&p.name.as_str()) {
        return Some(format!("a property of its own cannot be called \"{}\": the game changes that one itself", p.name));
    }
    if i >= MAX_PROPERTIES {
        return Some(format!("it has {} properties of its own: it can have {MAX_PROPERTIES}", b.properties.len()));
    }
    if b.properties[..i].iter().any(|o| o.name == p.name) {
        return Some(format!("it has two properties called \"{}\"", p.name));
    }
    if !(2..=MAX_VALUES).contains(&p.values.len()) {
        return Some(format!("its property \"{}\" has {} values: it can have 2 to {MAX_VALUES}", p.name, p.values.len()));
    }
    p.values.iter().enumerate().find_map(|(i, v)| {
        let of = |why: String| format!("of the value \"{}\" of its property \"{}\", {why}", v.name, p.name);
        if let Some(why) = name_problem(&v.name) {
            return Some(of(why));
        }
        if p.values[..i].iter().any(|o| o.name == v.name) {
            return Some(format!("its property \"{}\" has the value \"{}\" twice", p.name, v.name));
        }
        if v.light.is_some_and(|l| l > 15) {
            return Some(of("its light must be 0 to 15".into()));
        }
        sides_problem(b.turns, &sides_with(v)).map(of)
    })
}

/// How many ways there are to combine the values of a block's own properties (1 without any).
fn ways(b: &CustomBlock) -> usize {
    b.properties.iter().map(|p| p.values.len()).product::<usize>() * parts(b)
}

/// How many places the block takes.
fn parts(b: &CustomBlock) -> usize {
    1 + b.places.len()
}

/// The value each of some properties has in the `i`th of the ways to combine them, by its
/// place in the property's list (`blocks::Stand::value` counts them so): the last goes on
/// first. `sizes` says how many values each has.
fn split_ways(sizes: &[usize], mut i: usize) -> Vec<usize> {
    let mut values = vec![0; sizes.len()];
    for (value, n) in values.iter_mut().zip(sizes).rev() {
        (*value, i) = (i % n, i / n);
    }
    values
}

/// A picture of a block: what its name ends in, after the block's, and its file.
type Picture<'a> = (String, &'a [u8]);

/// What is particular about a block with some values of its own properties.
struct With<'a> {
    /// Its pictures, in the order of `ENDS`. A side without one of its own has the sides'.
    pictures: [Picture<'a>; 7],
    model: Option<&'a String>,
    light: u8,
}

/// A block as it is in the `i`th way to combine the values of its own properties: what the
/// last of them to say anything says, and the block's own word for the rest.
fn with_values(b: &CustomBlock, i: usize) -> With<'_> {
    // (Which of its places it is in goes on first: see `own_properties`.)
    let i = i / parts(b);
    let sizes: Vec<usize> = b.properties.iter().map(|p| p.values.len()).collect();
    let said: Vec<(usize, usize, &BlockValue)> = split_ways(&sizes, i).into_iter().enumerate().rev().map(|(p, v)| (p, v, &b.properties[p].values[v])).collect();
    let side = |k: usize| -> Option<Picture> {
        let of_value = said.iter().find_map(|&(p, v, value)| Some((picture_name(Some((p, v)), k), sides_with(value)[k]?.as_slice())));
        of_value.or_else(|| Some((picture_name(None, k), sides_of(b)[k]?.as_slice())))
    };
    let sides = side(0).unwrap_or_default();
    With {
        pictures: std::array::from_fn(|k| side(k).unwrap_or_else(|| sides.clone())),
        model: said.iter().find_map(|(.., v)| v.model.as_ref()).or(b.model.as_ref()),
        light: said.iter().find_map(|(.., v)| v.light).unwrap_or(b.light),
    }
}

/// What the name of one of a block's pictures ends in: its own for the side `ENDS[k]`, or the
/// one a value (by its place in the property's list) of a property (by its place in the
/// block's) gives it. No block's name has a `-` in it.
fn picture_name(of: Option<(usize, usize)>, k: usize) -> String {
    match of {
        None => ENDS[k].to_string(),
        Some((0, v)) => format!("-{v}{}", ENDS[k]),
        Some((p, v)) => format!("-{p}-{v}{}", ENDS[k]),
    }
}

/// What is wrong with the slots a block is to have for items, if anything.
fn holds_problem(h: &BlockHolds) -> Option<String> {
    let n = h.slots as usize;
    if n == 0 || n > blocks::MAX_SLOTS {
        return Some(format!("it can hold items in 1 to {} slots, not {n}", blocks::MAX_SLOTS));
    }
    if h.opens && n % 9 != 0 {
        return Some(format!("a block that opens has rows of 9 slots, and {n} do not fill theirs"));
    }
    let beyond = [&h.takes, &h.gives].into_iter().flatten().flatten().find(|s| **s >= h.slots)?;
    Some(format!("it names slot {beyond}, and its {n} slots are counted from 0"))
}

/// The same for the block table.
fn holds_of(h: &BlockHolds) -> blocks::Holds {
    let all = u64::MAX >> (64 - h.slots.clamp(1, 64) as u32);
    let bits = |slots: &Option<Vec<u8>>| slots.as_ref().map_or(all, |v| v.iter().fold(0, |m, s| m | 1 << s));
    blocks::Holds { slots: h.slots, opens: h.opens, takes: bits(&h.takes), gives: bits(&h.gives) }
}

/// Whether a picture has places one can see through, and whether some of those are only
/// partly clear.
fn clear_places(png: &[u8]) -> (bool, bool) {
    let rgba = Image::decode_png(png).map_or_else(|_| Vec::new(), |i| i.rgba);
    rgba.chunks_exact(4).fold((false, false), |(clear, tinted), px| (clear || px[3] < 255, tinted || (1..255).contains(&px[3])))
}

/// The same for some pictures together.
fn any_clear(pictures: impl Iterator<Item = (bool, bool)>) -> (bool, bool) {
    pictures.fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1))
}

/// Bedrock's way to draw a block's pictures, or those of its model, by the places one can see
/// through in them: as solid, with holes (like its own glass, seen from outside only), or
/// tinted (like stained glass).
fn render_method(b: &CustomBlock, clear: (bool, bool), model: bool) -> &'static str {
    match (b.look, clear) {
        _ if stands_for(&b.name).is_some() => super::leaves::RENDER,
        (BlockLook::Solid, _) | (BlockLook::Unseen, (false, _)) => "opaque",
        (_, (_, true)) => "blend",
        _ if b.plant.is_some() && !model => "alpha_test_single_sided",
        (_, (false, _)) if model || b.shape != BlockShape::Cube || b.fluid.is_some() => "opaque",
        _ => "alpha_test_single_sided",
    }
}

/// What is wrong with an icon a plugin declared, if anything.
fn icon_problem(ic: &CustomIcon) -> Option<String> {
    name_problem(&ic.name).or_else(|| {
        if ic.texture.len() > MAX_TEXTURE_BYTES {
            return Some(format!("its picture is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
        }
        match png_size(&ic.texture) {
            None => Some(not_png("picture", &ic.texture)),
            Some((w, h)) if w == 0 || h == 0 || h > MAX_ICON_SIDE || w > h => {
                Some(format!("its picture is {w}x{h}: it must be at most {MAX_ICON_SIDE}x{MAX_ICON_SIDE} and no wider than it is tall"))
            }
            Some(_) => Image::decode_png(&ic.texture).err().map(|e| format!("its picture cannot be read: {e}")),
        }
    })
}

/// What the plugins declared.
#[derive(Default)]
pub struct Declared {
    /// Each plugin's id and the name players see.
    pub names: Vec<(String, String)>,
    /// `(plugin id, item)`.
    pub items: Vec<(String, CustomItem)>,
    pub blocks: Vec<(String, CustomBlock)>,
    pub icons: Vec<(String, CustomIcon)>,
    /// Checked on their own (`plugin::menu_pictures`).
    pub menu_pictures: Vec<(String, super::MenuPicture)>,
    /// Checked on their own (`plugin::item_boards`).
    pub item_boards: Vec<(String, super::ItemBoard)>,
    /// Checked on their own (`plugin::recipes`), once the items are known.
    pub recipes: Vec<(String, CustomRecipe)>,
    /// Checked on their own (`plugin::loot`), once the items are known.
    pub loot: Vec<(String, super::LootChange)>,
    pub models: Vec<(String, CustomModel)>,
    /// Checked on their own (`plugin::land`): what newly made land gets.
    pub land: Vec<(String, super::LandAddition)>,
    /// Each plugin's data pack files (`game::plugin_packs`), in the order of the plugins.
    pub world_files: Vec<crate::game::plugin_packs::PluginPack>,
    /// Which plugins' items their enchantments fit. The rest of an enchantment is among the
    /// files (`plugin::enchants`).
    pub enchantments: Vec<super::enchants::Fits>,
    /// What was left out already, for the owner.
    pub notes: Vec<String>,
    /// Some plugin shows pictures on players' screens (`plugin::pictures`).
    pub pictures: bool,
    /// Some plugin has players see their own body (`plugin::own_body`).
    pub own_body: bool,
    /// Some plugin shows toasts (`plugin::toasts`).
    pub toasts: bool,
    /// How leaves move in the wind (`plugin::leaves`), by the first plugin that says so.
    pub leaves: Option<(String, super::LeavesInWind)>,
    /// How small plants bend in it (`plugin::plants`), by the first plugin that says so.
    pub plants: Option<(String, super::PlantSway)>,
    /// The game's own pictures that glow for Bedrock players (`plugin::glowing`).
    pub glowing: Vec<(String, super::GlowingPicture)>,
    pub sounds: Vec<(String, super::CustomSound)>,
    pub mobs: Vec<(String, super::CustomMob)>,
    /// To the game's own mobs.
    pub mob_changes: Vec<(String, super::MobChange)>,
    /// Other pictures for the game's own things.
    pub picture_changes: Vec<(String, super::PictureChange)>,
    /// Files of their own for the packs, and what the companion mod is told (`plugin::pack_files`).
    pub pack_files: Vec<(String, super::PackFile)>,
    /// For players' bodies (`plugin::player_moves`).
    pub player_animations: Vec<(String, super::PlayerAnimations)>,
    /// For people who are no players (`plugin::skins`).
    pub skins: Vec<(String, super::CustomSkin)>,
    /// To hang on walls (`plugin::arts`, which made data pack files of the rest of them, and of
    /// songs and horns).
    pub paintings: Vec<Painting>,
    pub particles: Vec<(String, super::CustomParticle)>,
    /// How far songs and horns carry plugins' sounds, in blocks, by the sounds' ids.
    pub far: BTreeMap<String, u32>,
    pub look: Vec<(String, super::LookSetting)>,
    /// What each plugin says in several languages (`plugin::languages`).
    pub languages: Vec<(String, Arc<super::languages::Texts>)>,
    /// The words of packs for Java's game.
    pub words: super::languages::Texts,
}

/// What the plugins declared with everything wrong left out, in the order the server
/// keeps it. Checking touches no game table, so it can run before any is built.
pub struct Checked {
    names: Vec<(String, String)>,
    /// The ids of the blocks and items as the plugins declared them, blocks first.
    order: Vec<String>,
    items: Vec<(String, CustomItem)>,
    blocks: Vec<(String, CustomBlock)>,
    icons: Vec<(String, CustomIcon)>,
    menu_pictures: Vec<menu_pictures::Own>,
    item_boards: Vec<item_boards::Own>,
    models: Vec<Model>,
    pictures: bool,
    own_body: bool,
    toasts: bool,
    leaves: Option<Arc<Leaves>>,
    plants: Option<Arc<Plants>>,
    /// What Mojang's file says of how players look on Bedrock, to add their own body to.
    looks_of_players: Option<serde_json::Value>,
    /// What one sees through things of data packs, for Bedrock players.
    views: Vec<super::helmet_view::OfPack>,
    sounds: Vec<Sound>,
    mobs: Vec<OwnMob>,
    mob_changes: Vec<mobs::Change>,
    extra: Extra,
    /// By id.
    moves: Vec<Move>,
    /// By id.
    skins: Vec<OwnSkin>,
    /// By id.
    paintings: Vec<Painting>,
    /// By id.
    particles: Vec<Arc<Kind>>,
    translated: Names,
    /// What there was no room for, for the owner.
    pub left_out: Vec<String>,
}

/// What the parts of a pack are written into.
pub trait JavaFiles {
    fn file(&mut self, name: &str, data: &[u8]);
}

impl JavaFiles for Zip {
    fn file(&mut self, name: &str, data: &[u8]) {
        Zip::file(self, name, data)
    }
}

/// The models with nothing wrong, by id.
fn check_models(declared: &[(String, CustomModel)]) -> Vec<Model> {
    let mut good: Vec<(String, &CustomModel, Vec<models::Element>)> = Vec::new();
    for (plugin, m) in declared {
        let id = format!("{plugin}:{}", m.name);
        match name_problem(&m.name).map_or_else(|| models::check(m), Err) {
            Err(why) => log::error!("plugin {plugin}: model \"{}\" is left out: {why}", m.name),
            Ok(_) if good.iter().any(|(other, ..)| *other == id) => {
                log::error!("plugin {plugin}: model \"{}\" is declared twice; the first one counts", m.name)
            }
            Ok(_) if good.len() >= models::MAX_MODELS => {
                log::error!("plugin {plugin}: model \"{}\" is left out: the server holds at most {} plugin models", m.name, models::MAX_MODELS)
            }
            Ok(elements) => good.push((id, m, elements)),
        }
    }
    good.sort_by(|a, b| a.0.cmp(&b.0));
    let mut all: Vec<Model> = good.into_iter().enumerate().map(|(k, (id, m, elements))| Model::new(id, m, elements, k)).collect();
    models::families(&mut all);
    all
}

/// Settle how a block is drawn and what shape it has: a model that cannot be used is
/// dropped, with an error in the log, and a block that is not drawn as a full cube lets
/// light through whatever the plugin said.
fn settle(plugin: &str, b: &mut CustomBlock, models: &[Model]) {
    if b.plant.is_some() {
        // (What it is made of, how hard it is and the like go for every plant alike.)
        (b.look, b.shape, b.needs) = (BlockLook::SeeThrough, BlockShape::Cube, ToolLevel::Hand);
        (b.hardness, b.blast_resistance, b.waterlogs) = (0.0, 0.0, false);
    }
    if b.fluid.is_some() {
        // (As vanilla's water and lava.)
        (b.look, b.needs, b.drops) = (BlockLook::SeeThrough, ToolLevel::Hand, BlockDrops::Nothing);
        (b.hardness, b.blast_resistance, b.waterlogs, b.fireproof) = (100.0, 100.0, false, true);
        let traits = b.item_traits.get_or_insert_with(super::traits::none);
        if matches!(traits.leaves, super::Leftover::Nothing) {
            traits.leaves = super::Leftover::Item("minecraft:bucket".into());
        }
    }
    let others = places_of(b);
    if !others.is_empty() {
        if b.shape != BlockShape::Cube {
            log::warn!("plugin {plugin}: block \"{}\" is a full cube in each of the places it takes: only a cube can take several", b.name);
            b.shape = BlockShape::Cube;
        }
        if matches!(b.turns, BlockTurn::Axis | BlockTurn::Facing) {
            log::warn!("plugin {plugin}: block \"{}\" turns four ways: a block that takes several places always stands upright", b.name);
            b.turns = BlockTurn::Horizontal;
        }
    }
    let of_values = b.properties.iter_mut().flat_map(|p| p.values.iter_mut().map(|v| &mut v.model));
    for model in std::iter::once(&mut b.model).chain(of_values) {
        let Some(name) = model else { continue };
        let id = format!("{plugin}:{name}");
        let why = match models.iter().find(|m| m.id == id) {
            None => Some("the plugin has no such model (or it was left out)".to_string()),
            Some(m) => {
                // (What carries a slab on Java covers the ground, so the game draws none there.)
                if b.shape == BlockShape::Slab && !models::covers_ground(&m.elements) {
                    log::warn!(
                        "plugin {plugin}: Java players look under the ground beside block \"{}\": as it is a slab, its model \"{name}\" has to cover all of the ground it stands on",
                        b.name
                    );
                }
                match b.shape {
                    BlockShape::Bed => beds::problem(&m.elements),
                    _ if others.is_empty() => models::block_problem(&m.elements),
                    _ => whole::problem(&m.elements, &others),
                }
            }
        };
        if let Some(why) = why {
            log::error!("plugin {plugin}: block \"{}\" is drawn without its model \"{name}\": {why}", b.name);
            *model = None;
        }
    }
    if !others.is_empty() && b.model.is_none() && b.look != BlockLook::Unseen {
        log::error!("plugin {plugin}: block \"{}\" takes one place only: it needs a model to be drawn over several", b.name);
        b.places.clear();
    }
    let climbs = matches!(b.shape, BlockShape::Ladder | BlockShape::Chain) || b.plant.as_ref().is_some_and(|p| !p.tall);
    if b.climbable && !climbs {
        log::warn!("plugin {plugin}: nobody climbs in block \"{}\": only a ladder, a chain or a plant one block high can be climbed", b.name);
        b.climbable = false;
    }
    if b.look == BlockLook::Solid {
        let modelled = b.model.is_some() || b.properties.iter().flat_map(|p| &p.values).any(|v| v.model.is_some());
        if b.shape != BlockShape::Cube || modelled {
            b.look = BlockLook::SeeThrough;
        } else if block_files(b).iter().any(|(_, png)| clear_places(png).0) {
            log::warn!(
                "plugin {plugin}: block \"{}\" has a picture with see-through places, but the block is solid: say see-through to show what is behind them",
                b.name
            );
        }
    }
    match b.shape {
        BlockShape::Stairs | BlockShape::Halves | BlockShape::Trapdoor | BlockShape::Fence | BlockShape::Wall | BlockShape::Pane => b.waterlogs = true,
        BlockShape::Rail | BlockShape::PoweredRail | BlockShape::ActivatorRail | BlockShape::DetectorRail => b.waterlogs = true,
        BlockShape::Ladder | BlockShape::Chain | BlockShape::Lantern => b.waterlogs = true,
        // (There is no board without a wall behind it.)
        BlockShape::Panel => b.turns = BlockTurn::Horizontal,
        BlockShape::Door | BlockShape::Gate | BlockShape::Plate | BlockShape::MobPlate | BlockShape::CountingPlate => b.waterlogs = false,
        BlockShape::Button | BlockShape::Lever | BlockShape::Torch | BlockShape::Bed => b.waterlogs = false,
        BlockShape::Thin if b.waterlogs => {
            log::warn!("plugin {plugin}: block \"{}\" does not stand in water: a sheet on the ground cannot", b.name);
            b.waterlogs = false;
        }
        BlockShape::Cube | BlockShape::Slab | BlockShape::Rod | BlockShape::Thin => {}
    }
    if b.look == BlockLook::Solid && b.waterlogs {
        log::warn!("plugin {plugin}: block \"{}\" does not stand in water: a solid cube leaves no room for any", b.name);
        b.waterlogs = false;
    }
}

/// Check what the plugins declared. Items, blocks and icons with something wrong are
/// left out with an error in the log.
pub fn check(mut declared: Declared) -> Checked {
    let mut models = check_models(&declared.models);
    let mut left_out = Vec::new();
    let mut blocks: Vec<(String, CustomBlock)> = Vec::new();
    let mut states = 0;
    let mut blocks_known: HashSet<String> = HashSet::new();
    for (plugin, mut b) in declared.blocks {
        let id = format!("{plugin}:{}", b.name);
        if let Some(why) = block_problem(&b) {
            log::error!("plugin {plugin}: block \"{}\" is left out: {why}", b.name);
        } else if blocks_known.contains(&id) {
            log::error!("plugin {plugin}: block \"{}\" is declared twice; the first one counts", b.name);
        } else {
            settle(&plugin, &mut b, &models);
            if b.shape == BlockShape::Bed && b.model.is_none() {
                // Its model is made of its pictures.
                if models.len() >= models::MAX_MODELS {
                    left_out.push(format!("the bed {id} is left out: the server holds at most {} models, and each bed has one", models::MAX_MODELS));
                    continue;
                }
                let mut name = format!("{}_bed", b.name);
                while models.iter().any(|m| m.id == format!("{plugin}:{name}")) {
                    name.push('_');
                }
                models.push(beds::made_of(format!("{plugin}:{name}"), &b.texture, b.top.as_ref().unwrap_or(&b.texture), models.len()));
                b.model = Some(name);
            }
            if states + body_of(&b).states() > blocks::MAX_CUSTOM {
                left_out.push(format!(
                    "the block {id} is left out: the server holds at most {} states of plugin blocks, all plugins together (stairs have 80 of them, a slab has 6, a door or trapdoor 64, a gate, fence or pane 32, a wall 324, a rail 20 or 24, a liquid 16)",
                    blocks::MAX_CUSTOM
                ));
                continue;
            }
            if b.fluid.is_some() && blocks.iter().filter(|(_, b)| b.fluid.is_some()).count() >= MAX_LIQUIDS {
                left_out.push(format!("the liquid {id} is left out: the server holds at most {MAX_LIQUIDS} liquids of plugins"));
                continue;
            }
            states += body_of(&b).states();
            blocks_known.insert(id.clone());
            blocks.push((id, b));
        }
    }
    for (id, b) in &blocks {
        let Some(PlantBoneMeal::Into(other)) = b.plant.as_ref().and_then(|p| p.bone_meal.as_ref()) else { continue };
        if !other.starts_with("minecraft:") && !blocks.iter().any(|(there, _)| there == other) {
            log::warn!("bone meal does nothing to {id}: there is no block {other} for it to turn into");
        }
    }
    let mob_changes = mobs::check_changes(std::mem::take(&mut declared.mob_changes));
    let (mut mobs, eggs) = mobs::check(std::mem::take(&mut declared.mobs), &mut left_out);
    declared.items.extend(eggs);
    let mut items: Vec<(String, CustomItem)> = Vec::new();
    let mut items_known: HashSet<String> = HashSet::new();
    for (plugin, it) in declared.items {
        let id = format!("{plugin}:{}", it.name);
        if let Some(why) = problem(&it) {
            log::error!("plugin {plugin}: item \"{}\" is left out: {why}", it.name);
        } else if items_known.contains(&id) {
            log::error!("plugin {plugin}: item \"{}\" is declared twice; the first one counts", it.name);
        } else if blocks_known.contains(&id) {
            log::error!("plugin {plugin}: item \"{}\" is left out: the block of that name has an item of its own", it.name);
        } else if items.len() + blocks.len() >= MAX_ITEMS {
            log::error!("plugin {plugin}: item \"{}\" is left out: the server holds at most {MAX_ITEMS} plugin items", it.name);
        } else {
            items_known.insert(id.clone());
            items.push((id, it));
        }
    }
    let mut icons: Vec<(String, CustomIcon)> = Vec::new();
    for (plugin, ic) in declared.icons {
        let id = format!("{plugin}:{}", ic.name);
        if let Some(why) = icon_problem(&ic) {
            log::error!("plugin {plugin}: icon \"{}\" is left out: {why}", ic.name);
        } else if icons.iter().any(|(other, _)| *other == id) {
            log::error!("plugin {plugin}: icon \"{}\" is declared twice; the first one counts", ic.name);
        } else if icons.len() >= MAX_ICONS {
            log::error!("plugin {plugin}: icon \"{}\" is left out: the server holds at most {MAX_ICONS} plugin icons", ic.name);
        } else {
            icons.push((id, ic));
        }
    }
    let helmets = items.iter().any(|(_, it)| matches!(&it.behaviour, super::ItemBehaviour::Armour(a) if a.view.is_some()));
    let extra = pack_files::check(super::glowing::and_files(declared.glowing, super::repaint::and_files(declared.picture_changes, declared.pack_files)), declared.look);
    let views = super::helmet_view::of_packs(&extra.java);
    let looks_of_players = (declared.own_body || helmets || !views.is_empty()).then(super::own_body::looks_of_players).flatten();
    let moves = player_moves::check(declared.player_animations);
    let order = blocks.iter().map(|(id, _)| id.clone()).chain(items.iter().map(|(id, _)| id.clone())).collect();
    // (Nobody is offered the blocks that stand in for leaves in a storm: they are not in `order`.)
    let leaves = declared.leaves.and_then(|(plugin, said)| super::leaves::make(&plugin, said));
    let leaves = leaves.filter(|l| {
        let more: usize = l.blocks().map(|(_, b)| body_of(&b).states()).sum();
        let fits = states + more <= blocks::MAX_CUSTOM;
        if !fits {
            left_out.push("leaves do not move in the wind: the server holds no more blocks".into());
        }
        fits
    });
    blocks.extend(leaves.iter().flat_map(|l| l.blocks()));
    let plants = declared.plants.and_then(|(plugin, said)| Some((super::plants::said(&plugin, said)?, plugin))).and_then(|(said, plugin)| {
        super::plants::plugins(&mut blocks, said);
        super::plants::make(&plugin, said)
    });
    // By id, so that ids on the wire, in the block tables and in text do not depend on
    // the order plugins load in.
    items.sort_by(|a, b| a.0.cmp(&b.0));
    blocks.sort_by(|a, b| a.0.cmp(&b.0));
    icons.sort_by(|a, b| a.0.cmp(&b.0));
    // Blocks past the last spare states of vanilla's are shown to Java players by entities: those
    // with the most looks, and the last by their ids (`java_blocks`).
    let bodies: Vec<blocks::Body> = blocks.iter().map(|(_, b)| body_of(b)).collect();
    for (((id, _), body), room) in blocks.iter().zip(&bodies).zip(java_blocks::find_room(&bodies)).filter(|(_, room)| !room.is_whole()) {
        if body.shape == blocks::Shape::Fluid {
            log::warn!(
                "Java players see vanilla's water {} {id}: there is no room left for its look (12 liquids can have one, and 9 of them where they flow)",
                if room.wet { "where it flows, in place of" } else { "in place of" },
            );
        } else if body.climbs && body.shape == blocks::Shape::Chain {
            log::warn!("Java players cannot climb on {id}: their game has room for {} chains of plugins' that one climbs on", java_blocks::climbing_chains());
        }
    }
    // A block that drops an item nobody knows drops itself.
    let known: HashSet<String> = items_known.into_iter().chain(blocks_known).collect();
    let is_item = |id: &str| id.strip_prefix("minecraft:").is_some_and(|n| items::item_id(n).is_some()) || known.contains(id);
    let wrong = |d: &BlockDrop| {
        if !is_item(&d.item) {
            Some(super::near::not_among(format!("drops \"{}\", which is not an item (a vanilla item is minecraft:<name>)", d.item), &d.item, &known))
        } else if d.min > d.max || d.max == 0 || d.max > 64 {
            Some(format!("drops {} to {} of \"{}\": it must be between 0 and 64, least first", d.min, d.max, d.item))
        } else if let Some(chance) = d.chance.filter(|c| !(0.0..=1.0).contains(c)) {
            Some(format!("drops \"{}\" with a chance of {chance}: it must be from 0 to 1", d.item))
        } else {
            None
        }
    };
    for (id, b) in &mut blocks {
        let why = match &b.drops {
            BlockDrops::Items(d) => wrong(d),
            BlockDrops::Several(list) => list.iter().find_map(wrong),
            BlockDrops::Itself | BlockDrops::Nothing => None,
        };
        if let Some(why) = why {
            log::error!("block {id} {why}; it drops itself instead");
            b.drops = BlockDrops::Itself;
        }
        for (name, v) in b.properties.iter_mut().flat_map(|p| p.values.iter_mut().map(|v| (&p.name, v))) {
            let Some(drops) = &mut v.drops else { continue };
            drops.retain(|d| {
                let why = wrong(d);
                if let Some(why) = &why {
                    log::error!("block {id}[{name}={}] {why}; it does not drop that", v.name);
                }
                why.is_none()
            });
        }
    }
    mobs::check_drops(&mut mobs, |d| match d {
        Drops::Items { item, min, max, chance } => wrong(&BlockDrop { item: item.clone(), min: *min, max: *max, chance: *chance }),
        Drops::Itself => None,
    });
    mobs::check_worn(&mut mobs, |id| (!is_item(id)).then(|| super::near::not_among(format!("is not an item, \"{id}\""), id, &known)));
    let mut sounds = sounds::check(declared.sounds, &mut left_out);
    for s in &mut sounds {
        s.far = declared.far.get(&s.id).copied().filter(|far| *far > s.range);
    }
    let skins = skins::check(declared.skins, &mut left_out);
    let actors: std::collections::HashSet<&str> = models.iter().map(|m| m.id.as_str()).chain(mobs::shapes_of(&mobs).map(|s| s.actor.as_str())).collect();
    let mut paintings = arts::of_packs(&extra.java);
    paintings.retain(|p| declared.paintings.iter().all(|own| own.id != p.id));
    paintings.extend(declared.paintings);
    let paintings = arts::settle(paintings, |name| actors.contains(name));
    let particles = sparks::check(declared.particles, &mut left_out);
    let there = |id: &str, sound: bool| if sound { sounds.iter().any(|s| s.id == id) } else { particles.iter().any(|p| p.id == id) };
    for shape in mobs::shapes_of(&mobs) {
        shape.wrong_cues(there).iter().for_each(|why| log::warn!("plugin {}: the mob {}: {why}", split(&shape.id).0, shape.id));
    }
    for m in &moves {
        m.wrong_cues(there).iter().for_each(|why| log::warn!("plugin {}: for players: {why}", split(&m.id).0));
    }
    let menu_pictures = menu_pictures::check(declared.menu_pictures, &mut left_out);
    let item_boards = item_boards::check(declared.item_boards, &mut left_out);
    Checked { names: declared.names, order, items, blocks, icons, menu_pictures, item_boards, models, pictures: declared.pictures, own_body: declared.own_body, toasts: declared.toasts, leaves, plants, looks_of_players, views, sounds, mobs, mob_changes, extra, moves, skins, paintings, particles, translated: Names::new(declared.languages).with(declared.words), left_out }
}

/// The plugins' categories in Bedrock's creative inventory: one for each plugin in each tab it
/// has something in. `order` is the items as the plugins declared them, `names` the plugins'.
fn categories(items: &[Item], order: impl Iterator<Item = usize>, names: &[(String, String)]) -> Vec<Category> {
    let mut found: BTreeMap<(Tab, &str), Vec<usize>> = BTreeMap::new();
    for i in order {
        found.entry((items[i].tab(), split(&items[i].id).0)).or_default().push(i);
    }
    let mut all: Vec<Category> = found
        .into_iter()
        .map(|((tab, plugin), items)| {
            // (On one line, as the pack's texts have it.)
            let name = names.iter().find(|(id, _)| id == plugin).map(|(_, name)| name.split_whitespace().collect::<Vec<_>>().join(" "));
            let display = name.filter(|name| !name.is_empty() && name != plugin).unwrap_or_else(|| spelled(plugin));
            Category { tab, key: format!("{plugin}:itemGroup.name"), display, items }
        })
        .collect();
    // (By key where two plugins have the same name.)
    all.sort_by(|a, b| (a.tab, a.display.to_lowercase(), &a.key).cmp(&(b.tab, b.display.to_lowercase(), &b.key)));
    all
}

/// A name for a plugin that gives none but its id: "Warp Gates" for `warp-gates`.
fn spelled(id: &str) -> String {
    let word = |w: &str| w[..1].to_uppercase() + &w[1..];
    id.split(['-', '_']).filter(|w| !w.is_empty()).map(word).collect::<Vec<_>>().join(" ")
}

/// How many of a block's item fit in a slot: one bucket of a liquid.
fn block_stack(b: &CustomBlock) -> u8 {
    if b.fluid.is_some() || b.shape == BlockShape::Bed { 1 } else { 64 }
}

/// How many of an item fit in a slot: what the plugin said, but one for anything that
/// wears down.
fn stack_limit(it: &CustomItem) -> u8 {
    if super::item_uses::wears(&it.behaviour) { 1 } else { it.max_stack.clamp(1, 64) }
}

/// The vanilla block a material's blocks copy, and the tool that digs them quickly.
fn material_facts(m: BlockMaterial) -> (&'static str, Option<&'static str>) {
    match m {
        BlockMaterial::Stone => ("stone", Some("pickaxe")),
        BlockMaterial::Wood => ("oak_planks", Some("axe")),
        BlockMaterial::Metal => ("iron_block", Some("pickaxe")),
        BlockMaterial::Dirt => ("dirt", Some("shovel")),
        BlockMaterial::Wool => ("white_wool", None),
        BlockMaterial::Leaves => (blocks::LEAVES_TEMPLATE, Some("hoe")),
    }
}

/// A block's loot table as the data pack would name it: `gems:blocks/ruby_block`.
fn loot_name(id: &str) -> String {
    let (ns, name) = split(id);
    format!("{ns}:blocks/{name}")
}

impl Checked {
    /// (For tests, which cannot ask for Mojang's file.)
    #[cfg(test)]
    pub fn sees_through(&mut self, views: Vec<super::helmet_view::OfPack>, looks_of_players: serde_json::Value) {
        (self.views, self.looks_of_players) = (views, Some(looks_of_players));
    }

    pub fn is_empty(&self) -> bool {
        self.adds_nothing() && self.mob_changes.is_empty() && !super::biome_looks::any()
    }

    /// Nothing but, maybe, biomes, whose looks Bedrock players need a pack for, and changes to the
    /// game's own mobs, which nobody needs one for.
    fn adds_nothing(&self) -> bool {
        self.items.is_empty()
            && self.blocks.is_empty()
            && self.icons.is_empty()
            && self.menu_pictures.is_empty()
            && self.item_boards.is_empty()
            && self.models.is_empty()
            && self.sounds.is_empty()
            && self.mobs.is_empty()
            && !self.pictures
            && !self.own_body
            && self.plants.is_none()
            && self.extra.is_empty()
            && self.moves.is_empty()
            && self.skins.is_empty()
            && self.paintings.is_empty()
            && self.particles.is_empty()
            && self.translated.is_empty()
    }

    /// Every plugin item (the blocks' items too) and how many fit in a slot.
    pub fn item_stacks(&self) -> Vec<(String, u8)> {
        self.items.iter().map(|(id, it)| (id.clone(), stack_limit(it))).chain(self.blocks.iter().map(|(id, b)| (id.clone(), block_stack(b)))).collect()
    }

    /// The blocks as the block registry takes them (`data::blocks::install_custom`), in
    /// the order of `Registry::blocks`. The names live as long as the server.
    pub fn customs(&self) -> Vec<Custom> {
        let keep = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        self.blocks
            .iter()
            .map(|(id, b)| {
                let (template, tool) = template_of(b.plant.is_some(), b.fluid.is_some(), b.material);
                // Without a tool of its own a block cannot ask for one.
                let level = if tool.is_some() { b.needs } else { ToolLevel::Hand };
                Custom {
                    name: keep(id.clone()),
                    template,
                    hardness: Some(b.hardness),
                    blast_resistance: Some(b.blast_resistance),
                    emission: Some(b.light),
                    tool,
                    tier: match level {
                        ToolLevel::Hand | ToolLevel::Wood => 0,
                        ToolLevel::Stone => 1,
                        ToolLevel::Iron => 2,
                        ToolLevel::Diamond => 3,
                    },
                    requires_tool: level != ToolLevel::Hand,
                    loot: if drops_of(b).is_empty() && drops_when(b).is_empty() && !b.decays { "" } else { keep(loot_name(id)) },
                    turn: turn_of(b),
                    fireproof: b.fireproof,
                    look: look_of(b),
                    shape: shape_of(b),
                    plant: b.plant.as_ref().map(|p| blocks::Plant {
                        grows_on: Box::leak(p.grows_on.iter().map(|on| keep(on.clone())).collect()),
                        replaceable: p.replaceable,
                        bone_meal: p.bone_meal.as_ref().map(|does| match does {
                            PlantBoneMeal::Another => blocks::Fed::Another,
                            PlantBoneMeal::Into(id) => blocks::Fed::Into(keep(id.clone())),
                        }),
                    }),
                    fluid: b.fluid.as_ref().map(|f| blocks::Fluid {
                        pace: f.pace,
                        reach: f.reach,
                        renews: f.renews,
                        hardens: Box::leak(f.hardens.iter().map(|m| (keep(m.with.clone()), keep(m.makes.clone()))).collect()),
                    }),
                    growth: b.growth.as_ref().map(|g| blocks::Growth {
                        property: keep(g.property.clone()),
                        one_in: g.one_in,
                        light: g.light,
                        bone_meal: g.bone_meal,
                    }),
                    sapling: sapling_of(b),
                    decays: b.decays,
                    holds: b.holds.as_ref().map(holds_of),
                    keeps_data: b.keeps_data,
                    own: Box::leak(own_properties(b).into_iter().map(own_property).collect()),
                    places: Box::leak(places_of(b).into_boxed_slice()),
                    seats: Box::leak(b.seats.iter().map(seat_numbers).collect()),
                    lights: match b.properties.iter().flat_map(|p| &p.values).any(|v| v.light.is_some()) {
                        true => Box::leak((0..ways(b)).map(|i| Some(with_values(b, i).light)).collect()),
                        false => &[],
                    },
                    waterlogs: b.waterlogs,
                    climbs: b.climbable,
                    sounds: said_of(b).map(|said| &*Box::leak(Box::new(said))),
                }
            })
            .collect()
    }
}

/// The vanilla block one behaves like where it does not say otherwise, and the tool it is dug with.
fn template_of(plant: bool, fluid: bool, material: BlockMaterial) -> (&'static str, Option<&'static str>) {
    match material {
        _ if plant => (blocks::PLANT_TEMPLATE, None),
        _ if fluid => (material_facts(BlockMaterial::Stone).0, None),
        material => material_facts(material),
    }
}

/// What a block says of its sounds, as the table of blocks' sounds takes it.
fn said_of(b: &CustomBlock) -> Option<Said> {
    let s = b.sounds.as_ref()?;
    let keep = |name: &Option<String>| -> Option<&'static str> {
        let name = name.as_ref()?;
        Some(Box::leak(name.strip_prefix("minecraft:").unwrap_or(name).to_string().into_boxed_str()))
    };
    Some(Said { names: [&s.breaks, &s.steps, &s.places, &s.hits, &s.falls].map(keep), volume: s.volume, pitch: s.pitch })
}

/// Names for pictures in a Bedrock atlas, one for each id: letters, digits and `_` only,
/// and no two alike.
fn atlas_names<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, id) in ids.enumerate() {
        let mut name = format!("flint_{}", id.replace(':', "_"));
        if out.contains(&name) {
            name = format!("{name}_{i}");
        }
        out.push(name);
    }
    out
}

/// What sets one picture of the block at `k` apart (`_top`), so that no other block has a
/// picture of that name: next to a block `crate_top`, the top of `crate` is `crate-top`.
/// `names` are the blocks' names in the atlas. The names of blocks have no `-`.
fn own_part(names: &[String], k: usize, part: String) -> String {
    let full = format!("{}{part}", names[k]);
    match part.strip_prefix('_') {
        Some(side) if names.contains(&full) => format!("-{side}"),
        _ => part,
    }
}

/// The number Bedrock knows the first plugin block by (`block_id` in its definition), the
/// others counting on from it: Mojang's server numbers the blocks of add-ons from here.
pub const FIRST_BLOCK_ID: i32 = 10_000;

/// The Bedrock item id of the plugin block at `k`. The game finds a block's item by the
/// block's number, not by its name: every block above 255 has the item `255 - block_id`.
/// A client that is told of a block and finds no item there leaves while it joins.
pub fn block_item_id(k: usize) -> i16 {
    (255 - FIRST_BLOCK_ID - k as i32) as i16
}

impl Registry {
    /// Build the server's content and its packs from what `check` let through. None when
    /// that is nothing. `first_bedrock_id` is the first Bedrock item id no vanilla item
    /// uses. The blocks have to be in the block registry already (`Checked::customs`)
    /// when this is the content the server runs with.
    pub fn build(checked: Checked, first_bedrock_id: i16) -> Option<Registry> {
        let bare = checked.is_empty();
        // (What data packs hand out may be worth a pack for Bedrock's players: heads, things that look like others, pictures in texts.)
        let in_texts = item_looks::given::pictures();
        if bare && in_texts.is_empty() && checked.views.is_empty() && !item_looks::given::has_heads() && !item_looks::any_given() {
            return None;
        }
        let only_biomes = checked.adds_nothing();
        let Checked { names, order, items: plain, blocks: declared, icons: pictures, mut menu_pictures, item_boards, mut models, pictures: on_screen, own_body, toasts, leaves, plants, looks_of_players, views, mut sounds, mut mobs, mob_changes, extra, moves, mut skins, mut paintings, mut particles, translated, .. } = checked;
        let mut extra = extra;
        // Items and the blocks' items in one list, by id.
        enum Src<'a> {
            Item(&'a CustomItem),
            Block(usize),
        }
        let mut all: Vec<(&str, Src)> = plain.iter().map(|(id, it)| (id.as_str(), Src::Item(it))).collect();
        all.extend(declared.iter().enumerate().map(|(k, (id, _))| (id.as_str(), Src::Block(k))));
        all.sort_by(|a, b| a.0.cmp(b.0));
        let carrier = items::item_id(CARRIER).unwrap_or(0);
        let icons = atlas_names(all.iter().map(|(id, _)| *id));
        let mut item_of_block = vec![0usize; declared.len()];
        let mut item_art: Vec<Option<ItemArt>> = Vec::new();
        // A plant's item is a flat picture, on Bedrock an item of its own that places the plant,
        // as that of vanilla's red shrub is. So is a door's, a pane's, a rail's, and that of any block
        // that has a picture for it.
        let flat: Vec<Option<Cow<[u8]>>> = declared
            .iter()
            .map(|(id, b)| match &b.item_texture {
                Some(own) => Some(Cow::Borrowed(own.as_slice())),
                // (Of a tall one the upper half, as of vanilla's.)
                None if b.fluid.is_some() => Some(Cow::Owned(liquids::bucket(&b.texture))),
                None if shape_of(b) == blocks::Shape::TallPlant => Some(moving::still(b.top.as_ref().unwrap_or(&b.texture))),
                None if shape_of(b).is_hung() => Some(Cow::Owned(hung::icon(shape_of(b), &b.texture))),
                None if matches!(b.shape, BlockShape::Lever | BlockShape::Torch) => {
                    Some(Cow::Owned(fixed::icon(shape_of(b), &b.texture, b.top.as_ref().unwrap_or(&b.texture))))
                }
                None if b.plant.is_some() || matches!(shape_of(b), blocks::Shape::Pane | blocks::Shape::Rail(_)) => Some(moving::still(&b.texture)),
                None if !b.places.is_empty() || b.shape == BlockShape::Bed => {
                    let id = with_values(b, 0).model.map(|name| format!("{}:{name}", split(id).0));
                    models.iter().find(|m| Some(&m.id) == id.as_ref()).map(|m| Cow::Owned(whole::icon(m)))
                }
                None if b.shape == BlockShape::Door => Some(Cow::Owned(door_icon(&b.texture, b.top.as_ref().unwrap_or(&b.texture)))),
                None => None,
            })
            .collect();
        let items: Vec<Item> = all
            .iter()
            .enumerate()
            .map(|(i, (id, src))| {
                match src {
                    Src::Item(it) => {
                        let mut art = ItemArt { icon: &it.texture, worn: None, wings: None, view: None, held: None, shield: None, in_hand: it.in_hand.as_ref() };
                        match &it.behaviour {
                            super::ItemBehaviour::Armour(a) => (art.worn, art.wings, art.view) = (a.worn.as_ref(), a.wings.as_deref(), a.view.as_deref()),
                            super::ItemBehaviour::Held(h) => art.held = Some(h),
                            super::ItemBehaviour::Shield(s) => art.shield = Some(&s.texture),
                            _ => {}
                        }
                        item_art.push(Some(art));
                        Item {
                            id: id.to_string(),
                            display: it.display_name.trim().to_string(),
                            max_stack: stack_limit(it),
                            handheld: it.handheld || matches!(it.behaviour, super::ItemBehaviour::Tool(_)),
                            glint: it.glint,
                            bedrock_id: first_bedrock_id + i as i16,
                            icon: icons[i].clone(),
                            plant: false,
                            bucket: false,
                            block: None,
                            uses: super::item_uses::build(id, it, carrier),
                            java: vec![super::item_uses::java_cooldown(id), super::traits::java_rarity(it.traits.as_ref())],
                            song: it.song.as_ref().map(|s| arts::own_id(split(id).0, s)),
                            disc: OnceLock::new(),
                            behaviour: super::item_uses::describe(it),
                        }
                    }
                    Src::Block(k) => {
                        item_of_block[*k] = i;
                        let b = &declared[*k].1;
                        let flat = flat[*k].as_deref();
                        item_art.push(flat.map(|icon| ItemArt { icon, worn: None, wings: None, view: None, held: None, shield: None, in_hand: None }));
                        let uses = b.item_traits.as_ref().map(|t| super::item_uses::build_of_block(t, carrier));
                        // (Bedrock's game knows nothing of an item it makes from a block.)
                        let own = flat.is_some() || uses.as_ref().is_some_and(|u| u.traits.need_an_entry(u.info));
                        Item {
                            id: id.to_string(),
                            display: liquids::bucket_name(b).unwrap_or_else(|| b.display_name.trim().to_string()),
                            max_stack: block_stack(b),
                            handheld: false,
                            glint: false,
                            bedrock_id: if own { first_bedrock_id + i as i16 } else { block_item_id(*k) },
                            icon: if flat.is_some() { icons[i].clone() } else { String::new() },
                            plant: b.plant.is_some(),
                            bucket: b.fluid.is_some(),
                            block: Some(*k),
                            uses,
                            java: vec![super::item_uses::java_cooldown(id), super::traits::java_rarity(b.item_traits.as_ref())],
                            song: None,
                            disc: OnceLock::new(),
                            behaviour: super::traits::describe(b.item_traits.as_ref()),
                        }
                    }
                }
            })
            .collect();
        for it in &items {
            let known = |id: &str| id.strip_prefix("minecraft:").is_some_and(|v| items::item_id(v).is_some()) || all.iter().any(|(own, _)| *own == id);
            for id in it.uses.iter().flat_map(|u| u.traits.unknown(known)) {
                log::warn!("{} leaves \"{id}\" behind, which no plugin here has: it will leave nothing", it.id);
            }
        }
        let block_names = atlas_names(declared.iter().map(|(id, _)| id.as_str()));
        let model_names = atlas_names(models.iter().map(|m| m.id.as_str()));
        let clear_models: Vec<(bool, bool)> = models.iter().map(|m| any_clear(m.textures.iter().map(|png| clear_places(png)))).collect();
        let blocks: Vec<Block> = declared
            .iter()
            .enumerate()
            .map(|(k, (id, b))| {
                let (shape, turn) = (shape_of(b), turn_of(b));
                let others = places_of(b);
                // (Each picture is looked at once, however many ways the block is drawn.)
                let seen: HashMap<String, (bool, bool)> =
                    block_files(b).into_iter().map(|(part, png)| (own_part(&block_names, k, part), clear_places(png))).collect();
                Block {
                    id: id.clone(),
                    display: b.display_name.trim().to_string(),
                    moves: b.moves.is_some(),
                    material: b.material,
                    hardness: b.hardness,
                    blast_resistance: b.blast_resistance,
                    needs: if material_facts(b.material).1.is_some() { b.needs } else { ToolLevel::Hand },
                    drops: drops_of(b),
                    drops_when: drops_when(b),
                    plant: b.plant.as_ref().map(|p| (p.grows_on.clone(), p.replaceable, p.bone_meal.as_ref().map(|does| format!("{does:?}")))),
                    fluid: b.fluid.as_ref().map(|f| format!("{:?}", (f.pace, f.reach, f.renews, &f.hardens))),
                    growth: b.growth.as_ref().map(|g| (g.property.clone(), g.one_in, g.light, g.bone_meal)),
                    sapling: b.sapling.as_ref().map(|s| format!("{s:?}")),
                    decays: b.decays,
                    turn,
                    emits_redstone: b.emits_redstone,
                    fireproof: b.fireproof,
                    look: look_of(b),
                    shape,
                    holds: b.holds.as_ref().map(holds_of),
                    keeps_data: b.keeps_data,
                    own: own_properties(b),
                    places: places_of(b),
                    seats: b.seats.iter().map(|s| seat_numbers(s).map(f64::to_bits)).collect(),
                    waterlogs: b.waterlogs,
                    drawn: (0..ways(b))
                        .map(|i| {
                            let with = with_values(b, i);
                            let part = i % parts(b);
                            let parts = with.pictures.each_ref().map(|(part, _)| own_part(&block_names, k, part.clone()));
                            let textures = parts.clone().map(|part| format!("{}{part}", block_names[k]));
                            let model = with.model.and_then(|name| {
                                let want = format!("{}:{name}", split(id).0);
                                models.iter().position(|m| m.id == want)
                            });
                            let mut pictures = vec![("*".to_string(), textures[0].clone())];
                            // (Bedrock draws each place of a block with the part of the model that is in it.)
                            let whole = model.filter(|_| !others.is_empty()).map(|m| whole::split(&models[m].elements, &others));
                            let empty = whole.is_some_and(|parts| parts[part].is_empty());
                            match model {
                                _ if empty => pictures = vec![("*".to_string(), UNSEEN.to_string())],
                                Some(m) => pictures.extend(models[m].keys.iter().map(|key| (key.clone(), model_picture(&model_names[m], key)))),
                                None if matches!(shape, blocks::Shape::Door(_)) => pictures.push((doors::UPPER.into(), textures[1].clone())),
                                None if shape == blocks::Shape::Pane => pictures.push((fences::EDGE.into(), textures[1].clone())),
                                None if shape == blocks::Shape::Lever => pictures.push((fixed::FOOT.into(), textures[1].clone())),
                                // (Their other picture comes with a state: see `custom_blocks`.)
                                None if flats::is_laid(shape) || shape == blocks::Shape::TallPlant => {}
                                None => pictures.extend(
                                    FACES.iter().zip(&textures[1..]).filter(|(_, t)| **t != textures[0]).map(|(face, t)| (face.to_string(), t.clone())),
                                ),
                            }
                            pictures.sort();
                            Drawn {
                                light: with.light,
                                geometry: match (model, shape) {
                                    _ if empty => FULL_CUBE.into(),
                                    (Some(m), _) if !others.is_empty() => format!("geometry.{}.{}.{part}", model_names[m], block_names[k]),
                                    (Some(m), blocks::Shape::Bed(_)) => format!("geometry.{}.{}.foot", model_names[m], block_names[k]),
                                    (Some(m), _) => format!("geometry.{}", model_names[m]),
                                    (None, blocks::Shape::Cube) => FULL_CUBE.into(),
                                    (None, blocks::Shape::Plant | blocks::Shape::TallPlant) => CROSS.into(),
                                    (None, blocks::Shape::Stairs | blocks::Shape::Halves) => {
                                        cuts::bedrock_geometry(cuts::fills(shape, cuts::dry_states(shape)[0]))
                                    }
                                    (None, blocks::Shape::Fluid) => format!("geometry.{}", liquids::geometry(0)),
                                    (None, _) if fences::is_joined(shape) => format!("geometry.{}", fences::geometry(shape)),
                                    (None, _) if flats::is_laid(shape) => {
                                        let first = flats::pose(shape, flats::dry_states(shape)[0]);
                                        first.map_or_else(|| FULL_CUBE.into(), |pose| format!("geometry.{}", pose.form.geometry()))
                                    }
                                    (None, _) if shape.is_hung() => {
                                        let first = hung::pose(shape, hung::dry_states(shape)[0]);
                                        first.map_or_else(|| FULL_CUBE.into(), |pose| format!("geometry.{}", pose.form.geometry()))
                                    }
                                    (None, _) if shape.is_fixed() => {
                                        let way = if shape == blocks::Shape::Torch { 0 } else { fixed::states(shape)[0] };
                                        fixed::pose(shape, way).map_or_else(|| FULL_CUBE.into(), |pose| format!("geometry.{}", pose.geometry()))
                                    }
                                    (None, _) if shape.has_power() => {
                                        let first = doors::looks(shape).first().and_then(|&s| doors::pose(shape, s));
                                        first.map_or_else(|| FULL_CUBE.into(), |pose| format!("geometry.{}", pose.geometry()))
                                    }
                                    (None, _) => box_geometry(shape, turn).0.into(),
                                },
                                head: match (model, shape) {
                                    (Some(m), blocks::Shape::Bed(_)) => format!("geometry.{}.{}.head", model_names[m], block_names[k]),
                                    _ => String::new(),
                                },
                                textures,
                                model,
                                part,
                                pictures,
                                render: if empty {
                                    HOLES
                                } else {
                                    let clear = model.map_or_else(|| any_clear(parts.iter().map(|p| seen[p])), |m| clear_models[m]);
                                    render_method(b, clear, model.is_some())
                                },
                                parts,
                            }
                        })
                        .collect(),
                    item: item_of_block[k],
                    climbs: b.climbable || shape == blocks::Shape::Ladder,
                    sounds: said_of(b),
                }
            })
            .collect();
        let block_textures: Vec<Vec<(String, &[u8])>> = declared
            .iter()
            .enumerate()
            .map(|(k, (_, b))| block_files(b).into_iter().map(|(part, png)| (own_part(&block_names, k, part), png)).collect())
            .collect();
        let icons: Vec<Icon> =
            pictures.iter().enumerate().filter_map(|(i, (id, _))| Some(Icon { id: id.clone(), ch: char::from_u32(FIRST_ICON + i as u32)? })).collect();
        let icon_textures: Vec<&[u8]> = pictures.iter().map(|(_, ic)| ic.texture.as_slice()).collect();
        let by_id: HashMap<String, usize> = items.iter().enumerate().map(|(i, it)| (it.id.clone(), i)).collect();
        let categories = categories(&items, order.iter().filter_map(|id| by_id.get(id).copied()), &names);
        let block_by_id = blocks.iter().enumerate().map(|(i, b)| (b.id.clone(), i)).collect();
        let icon_by_id = icons.iter().enumerate().map(|(i, ic)| (ic.id.clone(), i)).collect();
        // (Nothing keeps a plugin from naming a model `mob_beetle` next to its mob `beetle`.)
        for s in mobs.iter_mut().filter_map(|m| m.shape.as_mut()) {
            while models.iter().any(|m| m.id == s.actor) {
                s.actor.push('_');
            }
        }
        // What a button of a form shows of a block that is drawn with a model: the model as in a slot.
        let slots: Vec<(&str, Vec<u8>)> = blocks
            .iter()
            .filter(|b| items[b.item].icon.is_empty() && b.has_model())
            .filter_map(|b| Some((b.id.as_str(), whole::icon(&models[b.drawn[0].model?]))))
            .collect();
        let looks = looks_apart(&blocks);
        let crack_tints = crack_tints(&blocks, &block_textures, &models);
        let coats = coats::make(&mut extra);
        let fonts = fonts::make(&mut extra, FIRST_ICON..FIRST_ICON + icons.len() as u32, &in_texts, &item_looks::games());
        // (Before Bedrock's looks are made of them.)
        let lent = plants.as_ref().map_or_else(Vec::new, |p| p.in_packs(&mut extra.java));
        let block_looks = block_looks::make(&mut extra, FIRST_BLOCK_ID + blocks.len() as i32);
        let sent = !(items.is_empty() && icons.is_empty() && models.is_empty() && views.is_empty() && extra.bedrock.is_empty());
        let item_looks = item_looks::make(&mut extra, &skins, first_bedrock_id as i32 + items.len() as i32, sent);
        // (Until here: an item can be drawn as such a block is.)
        lent.iter().for_each(|path| drop(extra.java.remove(path)));
        if bare && views.is_empty() && item_looks.is_none() && extra.is_empty() {
            return None;
        }
        let (java, earlier) = java_pack(&items, &item_art, &blocks, &block_textures, &looks, &slots, &icons, &icon_textures, &models, &sounds, &mobs, &skins, &paintings, &particles, &menu_pictures, &item_boards, on_screen, toasts, leaves.as_deref(), plants.as_deref(), &translated, &extra.java);
        let views_on_bedrock = looks_of_players.is_some() && (super::helmet_view::any(&items) || !views.is_empty());
        let bedrock = bedrock_pack(own_body, leaves.as_deref(), plants.as_deref(), &items, &item_art, &blocks, &block_textures, &slots, &icons, &icon_textures, &models, &sounds, &mobs, &paintings, &particles, &menu_pictures, &categories, &moves, &super::biome_looks::own(), looks_of_players.as_ref(), &views, &translated, &extra.bedrock);
        // The pictures and sounds are in the packs now, and nobody needs them a second time.
        models.iter_mut().for_each(|m| m.textures = Vec::new());
        sounds.iter_mut().for_each(Sound::packed);
        mobs.iter_mut().for_each(OwnMob::packed);
        skins.iter_mut().for_each(|s| s.skin.png = Vec::new());
        paintings.iter_mut().for_each(Painting::packed);
        particles.iter_mut().filter_map(Arc::get_mut).for_each(Kind::packed);
        menu_pictures.iter_mut().for_each(menu_pictures::Own::packed);
        let mut reg = Registry {
            java,
            bedrock,
            carrier,
            items,
            categories,
            blocks,
            looks,
            crack_tints,
            earlier,
            icons,
            menu_pictures,
            item_boards,
            models,
            pictures: on_screen,
            own_body,
            toasts,
            own_body_on_bedrock: own_body && looks_of_players.is_some(),
            views_on_bedrock,
            views_of_packs: views.into_iter().map(|v| v.name).collect(),
            sounds,
            mobs,
            mob_changes: mob_changes.into_iter().map(Usual::changed).collect(),
            extra: extra.packed(),
            moves,
            skins,
            paintings,
            coats,
            fonts,
            particles,
            names: translated,
            own_spawns: OnceLock::new(),
            item_looks,
            block_looks,
            mob_settings: crate::world::dimtype::PerType::new(),
            by_id,
            block_by_id,
            icon_by_id,
            loot: HashMap::new(),
            first_bedrock_id,
            only_biomes,
        };
        let of_blocks = reg.blocks.iter().filter_map(|b| Some((loot_name(&b.id), Packed::new(&reg.loot_of(b)?))));
        let of_mobs = reg.mobs.iter().filter_map(|m| Some((m.loot.clone(), Packed::new(&reg.loot_of_mob(m)?))));
        reg.loot = of_blocks.chain(of_mobs).collect();
        Some(reg)
    }

    /// Where the picture of a plugin's item is, for the button of a form: the sprite in Java's pack
    /// (`gems:item/ruby`) and the path in Bedrock's.
    pub fn slot_picture(&self, id: &str) -> Option<(String, String)> {
        let it = &self.items[*self.by_id.get(id)?];
        let (ns, name) = split(&it.id);
        let flat = |file: String| (format!("{ns}:item/{file}"), format!("textures/items/{ns}/{file}"));
        let Some(b) = it.block.map(|k| &self.blocks[k]).filter(|_| it.icon.is_empty()) else { return Some(flat(name.into())) };
        if b.has_model() {
            return Some(flat(format!("slot/{name}")));
        }
        let part = b.slot_part();
        let folder = if b.moves { format!("{ns}/{STILL}") } else { ns.into() };
        Some((format!("{ns}:block/{name}{part}"), format!("textures/blocks/{folder}/{name}{part}")))
    }

    /// The path of one of their icons in Bedrock's pack. (On Java it is a character.)
    pub fn icon_picture(&self, id: &str) -> Option<String> {
        self.icon(id)?;
        let (ns, name) = split(id);
        Some(format!("textures/items/{ns}/icon/{name}"))
    }

    /// The pack Java clients get: none when all there is are biomes, and heads that data packs hand out.
    pub fn java_pack(&self) -> Option<&JavaPack> {
        (!self.only_biomes).then_some(&self.java)
    }

    /// The pack Bedrock clients get: none when all that plugins add is for Java (pictures,
    /// skins).
    pub fn bedrock_pack(&self) -> Option<&BedrockPack> {
        (!(self.items.is_empty() && self.icons.is_empty() && self.menu_pictures.is_empty() && self.models.is_empty() && self.sounds.is_empty() && self.extra.bedrock.is_empty() && self.moves.is_empty() && mobs::shapes_of(&self.mobs).next().is_none() && self.paintings.is_empty() && self.particles.is_empty() && !self.own_body_on_bedrock && !self.views_on_bedrock) || super::biome_looks::any()).then_some(&self.bedrock)
    }

    /// Whether a pack brings files that say how the forms of Bedrock's game look, or their buttons.
    pub fn restyles_forms(&self) -> bool {
        self.extra.restyles_forms()
    }

    /// What the companion mod is told of how the world looks (`plugin::pack_files`).
    pub fn look_payload(&self) -> Option<Vec<u8>> {
        self.extra.look_payload()
    }

    /// The plugins' animations for players, by id.
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    /// The place of one among them, by its id (`blades:slash`).
    pub fn move_named(&self, id: &str) -> Option<usize> {
        self.moves.binary_search_by(|m| m.id.as_str().cmp(id)).ok()
    }

    /// A plugin sound by its id (`gems:chime`).
    pub fn sound(&self, id: &str) -> Option<&Sound> {
        self.sounds.binary_search_by(|s| s.id.as_str().cmp(id)).ok().map(|i| &self.sounds[i])
    }

    /// By id.
    pub fn sounds(&self) -> &[Sound] {
        &self.sounds
    }

    /// A plugin's own mob by its id (`gems:ruby_knight`).
    pub fn mob(&self, id: &str) -> Option<&OwnMob> {
        self.mobs.binary_search_by(|m| m.id.as_str().cmp(id)).ok().map(|i| &self.mobs[i])
    }

    /// What all mobs of a type are like, when a plugin changes them.
    pub fn changed_mob(&self, ty: u16) -> Option<&Usual> {
        self.mob_changes.iter().find(|u| u.change.as_ref().is_some_and(|c| c.ty == ty))
    }

    /// By id.
    pub fn mobs(&self) -> &[OwnMob] {
        &self.mobs
    }

    /// A plugin's own skin by its id (`market:keeper`).
    pub fn skin(&self, id: &str) -> Option<&OwnSkin> {
        self.skins.binary_search_by(|s| s.id.as_str().cmp(id)).ok().map(|i| &self.skins[i])
    }

    /// A plugin's own painting by its id (`gems:dawn`).
    pub fn painting(&self, id: &str) -> Option<&Painting> {
        self.paintings.binary_search_by(|p| p.id.as_str().cmp(id)).ok().map(|i| &self.paintings[i])
    }

    /// By id.
    pub fn paintings(&self) -> &[Painting] {
        &self.paintings
    }

    /// By id.
    pub fn particles(&self) -> &[Arc<Kind>] {
        &self.particles
    }

    /// A plugin's own particle by its id (`gems:spark`).
    pub fn particle(&self, id: &str) -> Option<&Arc<Kind>> {
        self.particles.binary_search_by(|p| p.id.as_str().cmp(id)).ok().map(|i| &self.particles[i])
    }

    /// What plugins say of what turns up in each biome: their own mobs, and the game's.
    pub fn own_spawns(&'static self) -> Option<&'static [spawn::Told]> {
        if self.mobs.is_empty() && self.mob_changes.is_empty() {
            return None;
        }
        let changes = || self.mob_changes.iter().filter_map(|u| u.change.as_ref()).collect::<Vec<_>>();
        self.own_spawns.get_or_init(|| spawn::own_spawns(&self.mobs, &changes())).as_deref()
    }

    /// What turns up in each biome of a dimension, when plugins have a say in it.
    pub fn mob_settings(&'static self, d: crate::world::dim::Dim) -> Option<&'static Biomes> {
        let own = self.own_spawns()?;
        Some(self.mob_settings.get(d, |d| spawn::with_own(spawn::plain_settings(d), own)))
    }

    /// A plugin model by its id (`gems:cog`).
    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.binary_search_by(|m| m.id.as_str().cmp(id)).ok().map(|i| &self.models[i])
    }

    /// A plugin item by its id (`gems:ruby`).
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.by_id.get(id).map(|&i| &self.items[i])
    }

    /// The number by which Java clients older than 1.21.4 know a look, by its `item_model`, and
    /// whether they know it as that of something with a tint.
    pub fn look_number(&self, id: &str) -> Option<(i32, bool)> {
        self.earlier.number(id)
    }

    /// What an entity holds to be the look of a block in a state, and how far that is turned about
    /// x, then about y (`java_blocks::is_held_apart`).
    pub fn look_apart(&self, state: u16) -> Option<(ItemStack, (u32, u32))> {
        let def = blocks::registry().block_of(state);
        let b = self.block(def.name)?;
        let Apart { look, turned, pieces } = b.look_apart(b.body().stand((state - def.base) as usize));
        let mut stack = ItemStack::new(self.carrier, 1);
        stack.set_component("item_model", Tag::String(look));
        if !pieces.is_empty() {
            let mut told = Compound::new();
            told.insert("flags", Tag::ByteArray(pieces.into_iter().map(u8::from).collect()));
            stack.set_component("custom_model_data", Tag::Compound(told));
        }
        Some((stack, turned))
    }

    /// The item whose bits are to fly on Java when a block breaks: that of a fence, a wall or a pane.
    /// The client takes the bits of all blocks put together from parts from the first part of the
    /// first of them, which is the game's own.
    pub fn bits(&self, state: u16) -> Option<ItemStack> {
        let b = self.block(blocks::registry().block_of(state).name).filter(|b| fences::is_joined(b.shape))?;
        let mut stack = ItemStack::new(self.carrier, 1);
        stack.set_component("item_model", Tag::String(self.items[b.item].id.clone()));
        Some(stack)
    }

    /// What entities hold to be the cracks in such a block, at a stage of the digging: with its tint
    /// (`tinted`), or without for clients that would not know it.
    pub fn cracks_apart(&self, state: u16, stage: u8, tinted: bool) -> ItemStack {
        let tint = || self.crack_tints.get(self.block_by_id.get(blocks::registry().block_of(state).name)?).copied();
        cracks::stack(self.carrier, stage, tinted.then(tint).flatten())
    }

    /// Whether any plugin block holds items.
    pub fn any_holds(&self) -> bool {
        self.blocks.iter().any(|b| b.holds.is_some())
    }

    /// A plugin block by its id (`gems:ruby_block`).
    pub fn block(&self, id: &str) -> Option<&Block> {
        self.block_by_id.get(id).map(|&i| &self.blocks[i])
    }

    /// The places for items on drawn screens, by id.
    pub fn item_boards(&self) -> &[item_boards::Own] {
        &self.item_boards
    }

    /// The pictures for item menus, by id.
    pub fn menu_pictures(&self) -> &[menu_pictures::Own] {
        &self.menu_pictures
    }

    /// The character that shows a plugin icon (`gems:coin`) in text.
    pub fn icon(&self, id: &str) -> Option<char> {
        self.icon_by_id.get(id).map(|&i| self.icons[i].ch)
    }

    pub fn by_bedrock_id(&self, id: i16) -> Option<&Item> {
        let it = if id < 0 {
            let k = 255 - FIRST_BLOCK_ID - id as i32;
            &self.items[self.blocks.get(usize::try_from(k).ok()?)?.item]
        } else {
            self.items.get(usize::try_from(id.checked_sub(self.first_bedrock_id)?).ok()?)?
        };
        (it.bedrock_id == id).then_some(it)
    }

    /// The plugin item a stack is, if it is one.
    pub fn of(&self, s: &ItemStack) -> Option<&Item> {
        if s.id != self.carrier {
            return None;
        }
        let Tag::Compound(data) = s.component("custom_data")? else { return None };
        self.item(data.str(MARK)?)
    }

    /// The plugin block a block state is, if it is one.
    pub fn block_at(&self, state: u16) -> Option<&Block> {
        let reg = blocks::registry();
        if !reg.is_custom(state) {
            return None;
        }
        // The block registry is the one to say what a state is.
        self.block(reg.block_of(state).name)
    }

    /// A plugin block's state in the block registry.
    pub fn state_of(&self, b: &Block) -> Option<u16> {
        blocks::registry().block(&b.id).map(|d| d.default)
    }

    /// The state of the plugin block a stack places, if it places one.
    /// (Not a bucket of a plugin's liquid, which is poured out: `sim::buckets`.)
    pub fn placed_by(&self, s: &ItemStack) -> Option<u16> {
        self.state_of(Some(&self.blocks[self.of(s)?.block?]).filter(|b| b.shape != blocks::Shape::Fluid)?)
    }

    /// The item that places a plugin block, as a stack of one.
    pub fn block_item(&self, b: &Block) -> ItemStack {
        self.stack(&self.items[b.item], 1)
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

    /// A loot table entry for an item by id: a vanilla item, or a plugin's own as its
    /// carrier with the components `stack` gives it.
    pub(crate) fn loot_entry(&self, id: &str) -> serde_json::Value {
        let Some(item) = self.item(id) else { return serde_json::json!({ "type": "minecraft:item", "name": id }) };
        let mut components = serde_json::Map::new();
        components.insert("minecraft:item_model".into(), item.id.clone().into());
        components.insert("minecraft:item_name".into(), item.display.clone().into());
        if item.max_stack != CARRIER_STACK {
            components.insert("minecraft:max_stack_size".into(), item.max_stack.into());
        }
        if item.glint {
            components.insert("minecraft:enchantment_glint_override".into(), true.into());
        }
        components.insert("minecraft:custom_data".into(), serde_json::json!({ MARK: item.id }));
        serde_json::json!({
            "type": "minecraft:item",
            "name": format!("minecraft:{CARRIER}"),
            "functions": [{ "function": "minecraft:set_components", "components": components }],
        })
    }

    /// A plugin block's loot table by the table's name (`gems:blocks/ruby_block`).
    pub fn loot_table(&self, name: &str) -> Option<Arc<serde_json::Value>> {
        self.loot.get(name).map(|t| Arc::new(t.open()))
    }

    /// The names of the plugin blocks' loot tables, in no order.
    pub fn loot_tables(&self) -> impl Iterator<Item = &str> {
        self.loot.keys().map(String::as_str)
    }

    /// A plugin block's loot table in the data pack's form: what vanilla would have in
    /// a file for it. None when it drops nothing.
    fn loot_of(&self, b: &Block) -> Option<serde_json::Value> {
        let mut pools: Vec<serde_json::Value> = Vec::new();
        // What a block of several places drops comes from its first.
        let of_first = |pool: &mut serde_json::Value| {
            let first = serde_json::json!({ "condition": "minecraft:block_state_property", "block": b.id, "properties": { (places::PART): "0" } });
            match pool["conditions"].as_array_mut() {
                Some(conditions) => conditions.insert(0, first),
                None => pool["conditions"] = serde_json::json!([first]),
            }
        };
        if b.drops_when.is_empty() {
            pools.extend(b.drops.iter().filter_map(|d| self.loot_pool(b, d)));
        }
        let both = serde_json::json!({ "condition": "minecraft:block_state_property", "block": b.id, "properties": { "type": "double" } });
        // As vanilla's: what a door or a tall plant drops comes from its lower half, and what a bed
        // drops from its head half.
        let half = match b.shape {
            blocks::Shape::Door(_) | blocks::Shape::TallPlant => Some(serde_json::json!({ "half": "lower" })),
            blocks::Shape::Bed(_) => Some(serde_json::json!({ "part": "head" })),
            _ => None,
        };
        if let Some(half) = half {
            let of_half = serde_json::json!({ "condition": "minecraft:block_state_property", "block": b.id, "properties": half });
            for entry in pools.iter_mut().filter_map(|pool| pool["entries"].as_array_mut()).flatten() {
                entry["conditions"] = serde_json::json!([of_half]);
            }
        }
        if b.shape == blocks::Shape::Halves && b.drops == [Drops::Itself] {
            // As vanilla's: a stack of two for two in one place, of which an explosion may take
            // some.
            for pool in &mut pools {
                let mut functions = pool["entries"][0]["functions"].as_array().cloned().unwrap_or_default();
                functions.push(serde_json::json!({ "function": "minecraft:set_count", "count": 2, "conditions": [both] }));
                functions.push(serde_json::json!({ "function": "minecraft:explosion_decay" }));
                pool["entries"][0]["functions"] = functions.into();
                pool["conditions"] = serde_json::json!([]);
            }
        } else if b.shape == blocks::Shape::Halves {
            // Anything else two slabs in one place drop twice.
            for mut pool in pools.clone() {
                match pool["conditions"].as_array_mut() {
                    Some(conditions) => conditions.insert(0, both.clone()),
                    None => pool["conditions"] = serde_json::json!([both]),
                }
                pools.push(pool);
            }
        }
        for when in &b.drops_when {
            let values: serde_json::Map<_, _> = when.values.iter().map(|(name, value)| (name.clone(), value.clone().into())).collect();
            let has_them = serde_json::json!({ "condition": "minecraft:block_state_property", "block": b.id, "properties": values });
            for mut pool in when.drops.iter().filter_map(|d| self.loot_pool(b, d)) {
                match pool["conditions"].as_array_mut() {
                    Some(conditions) => conditions.insert(0, has_them.clone()),
                    None => pool["conditions"] = serde_json::json!([has_them]),
                }
                pools.push(pool);
            }
        }
        if b.decays && !(b.drops == [Drops::Itself] && b.drops_when.is_empty()) {
            // As vanilla's leaves: whole for shears and Silk Touch, and what they drop otherwise.
            let whole = serde_json::json!({ "type": "minecraft:any_of", "terms": ["minecraft:tool/can_shear", "minecraft:tool/can_silk_touch"] });
            for pool in &mut pools {
                let not = serde_json::json!({ "type": "minecraft:inverted", "term": whole });
                match pool["conditions"].as_array_mut() {
                    Some(conditions) => conditions.insert(0, not),
                    None => pool["conditions"] = serde_json::json!([not]),
                }
            }
            pools.push(serde_json::json!({ "rolls": 1.0, "bonus_rolls": 0.0, "entries": [self.loot_entry(&b.id)], "conditions": [whole] }));
        }
        if !b.places.is_empty() {
            pools.iter_mut().for_each(of_first);
        }
        (!pools.is_empty()).then(|| serde_json::json!({ "type": "minecraft:block", "pools": pools }))
    }

    /// The loot table of a mob with drops of its own.
    fn loot_of_mob(&self, m: &OwnMob) -> Option<serde_json::Value> {
        let pools: Vec<_> = m.drops.as_ref()?.iter().filter_map(|d| self.items_pool(d)).collect();
        Some(serde_json::json!({ "type": "minecraft:entity", "pools": pools }))
    }

    /// Between so many and so many of an item, always or as often as it says.
    fn items_pool(&self, drops: &Drops) -> Option<serde_json::Value> {
        let Drops::Items { item, min, max, chance } = drops else { return None };
        let mut entry = self.loot_entry(item);
        let mut functions = entry["functions"].as_array().cloned().unwrap_or_default();
        if (*min, *max) != (1, 1) {
            let count = if min == max {
                serde_json::json!(*min as f64)
            } else {
                serde_json::json!({ "type": "minecraft:uniform", "min": *min as f64, "max": *max as f64 })
            };
            functions.push(serde_json::json!({ "function": "minecraft:set_count", "count": count, "add": false }));
        }
        if !functions.is_empty() {
            entry["functions"] = functions.into();
        }
        let mut pool = serde_json::json!({ "rolls": 1.0, "bonus_rolls": 0.0, "entries": [entry] });
        if let Some(chance) = chance {
            pool["conditions"] = serde_json::json!([{ "condition": "minecraft:random_chance", "chance": chance }]);
        }
        Some(pool)
    }

    /// The part of a block's loot table for one of the things it drops.
    fn loot_pool(&self, b: &Block, drops: &Drops) -> Option<serde_json::Value> {
        Some(match drops {
            // Like vanilla's blocks that drop themselves: all or nothing in an explosion.
            Drops::Itself => serde_json::json!({
                "rolls": 1.0,
                "bonus_rolls": 0.0,
                "entries": [self.loot_entry(&b.id)],
                "conditions": [{ "condition": "minecraft:survives_explosion" }],
            }),
            // Like vanilla's ores: each item may be lost in an explosion.
            Drops::Items { .. } => {
                let mut pool = self.items_pool(drops)?;
                let decay = serde_json::json!({ "function": "minecraft:explosion_decay" });
                match pool["entries"][0]["functions"].as_array_mut() {
                    Some(functions) => functions.push(decay),
                    None => pool["entries"][0]["functions"] = serde_json::json!([decay]),
                }
                pool
            }
        })
    }

    /// Whether two registries hold the same content (a reload found nothing new). The order the
    /// plugins declared it in does not count.
    pub fn same_as(&self, other: &Registry) -> bool {
        self.java.sha1 == other.java.sha1 && self.bedrock.sha256 == other.bedrock.sha256 && self.facts() == other.facts() && self.mobs == other.mobs && self.fonts == other.fonts && self.mob_changes == other.mob_changes && self.extra.look == other.extra.look && self.moves == other.moves && self.skins == other.skins && self.paintings == other.paintings && self.particles == other.particles
            && self.block_looks == other.block_looks
    }

    /// What is not in the packs: how blocks and items behave.
    fn facts(&self) -> (Vec<BlockFacts<'_>>, Vec<&str>) {
        let blocks = self.blocks.iter().map(|b| BlockFacts {
            id: &b.id,
            material: b.material,
            numbers: [b.hardness.to_bits(), b.blast_resistance.to_bits()],
            light: b.drawn.iter().map(|d| d.light).collect(),
            needs: b.needs,
            drops: &b.drops,
            turn: b.turn,
            emits_redstone: b.emits_redstone,
            look: b.look,
            shape: b.shape,
            holds: b.holds,
            keeps_data: b.keeps_data,
            own: &b.own,
            places: (&b.places, &b.seats),
            waterlogs: b.waterlogs,
            fireproof: b.fireproof,
            plant: b.plant.as_ref(),
            fluid: b.fluid.as_deref(),
            growth: b.growth.as_ref(),
            sapling: b.sapling.as_deref(),
            decays: b.decays,
            drops_when: &b.drops_when,
            climbs: b.climbs,
            sounds: b.sounds.as_ref(),
        });
        (blocks.collect(), self.items.iter().map(|it| it.behaviour.as_str()).collect())
    }
}

/// What a plant stands on, whether something can be put in its place, and what bone meal does to
/// it (as text).
type PlantFacts = (Vec<String>, bool, Option<String>);

/// How a block behaves, for `Registry::same_as`: a new setting of a block goes here too, or
/// a reload does not tell the owner that it needs a restart.
#[derive(PartialEq)]
struct BlockFacts<'a> {
    id: &'a str,
    material: BlockMaterial,
    numbers: [u32; 2],
    light: Vec<u8>,
    needs: ToolLevel,
    drops: &'a [Drops],
    turn: blocks::Turn,
    emits_redstone: bool,
    look: blocks::Look,
    shape: blocks::Shape,
    holds: Option<blocks::Holds>,
    keeps_data: bool,
    own: &'a [(String, Vec<String>)],
    places: (&'a [[i8; 3]], &'a [[u64; 4]]),
    waterlogs: bool,
    fireproof: bool,
    plant: Option<&'a PlantFacts>,
    fluid: Option<&'a str>,
    growth: Option<&'a (String, u32, u8, bool)>,
    sapling: Option<&'a str>,
    decays: bool,
    drops_when: &'a [DropsWhen],
    climbs: bool,
    sounds: Option<&'a Said>,
}

/// A data-pack file only plugins have: the loot table of a plugin block (`kind` is the
/// data pack's folder, `loot_table`; `name` is `gems:blocks/ruby_block`). The loot code
/// asks here for names outside vanilla's namespace.
pub fn datapack_json(kind: &str, name: &str) -> Option<Arc<serde_json::Value>> {
    if kind != "loot_table" {
        return None;
    }
    get()?.loot_table(name)
}

/// A block's picture files: its own, and those the values of its own properties give it.
fn block_files(b: &CustomBlock) -> Vec<Picture<'_>> {
    let mut sets = vec![(None, sides_of(b))];
    for (p, property) in b.properties.iter().enumerate() {
        sets.extend(property.values.iter().enumerate().map(|(v, value)| (Some((p, v)), sides_with(value))));
    }
    let files = sets.into_iter().flat_map(|(of, sides)| sides.into_iter().enumerate().map(move |(k, png)| (of, k, png)));
    files.filter_map(|(of, k, png)| Some((picture_name(of, k), png?.as_slice()))).collect()
}

/// The plugin blocks' states in the block registry's order: for each, the block (an index
/// into `blocks`) and what the state says: which way it stands, which value its own property
/// has (that is how it is drawn: an index into `Block::drawn`), whether it is in water.
pub fn plugin_states(blocks: &[Block]) -> Vec<(usize, blocks::Stand)> {
    bodies(blocks).enumerate().flat_map(|(k, body)| (0..body.states()).map(move |s| (k, body.stand(s)))).collect()
}

/// The turn of a block's model on Java (degrees about x, then about y) for a state: the
/// model has its front on the north and its top up, as vanilla's furnace and log do.
fn java_turn(turn: blocks::Turn, way: usize) -> (u32, u32) {
    let value = turn.property().map_or("", |(_, values, _)| values[way]);
    match (turn, value) {
        (blocks::Turn::Axis, "x") => (90, 90),
        (blocks::Turn::Axis, "z") => (90, 0),
        (_, "east") => (0, 90),
        (_, "south") => (0, 180),
        (_, "west") => (0, 270),
        (_, "up") => (270, 0),
        (_, "down") => (90, 0),
        _ => (0, 0),
    }
}

/// The API's word for how a block turns, as the block tables say it.
fn turn_of(b: &CustomBlock) -> blocks::Turn {
    match b.turns {
        _ if shape_of(b) == blocks::Shape::Torch => blocks::Turn::Standing,
        BlockTurn::Fixed => blocks::Turn::Fixed,
        BlockTurn::Axis => blocks::Turn::Axis,
        BlockTurn::Horizontal => blocks::Turn::Horizontal,
        BlockTurn::Facing => blocks::Turn::Facing,
    }
}

/// The API's word for how a block is drawn, as the block tables say it.
fn look_of(b: &CustomBlock) -> blocks::Look {
    if let Some(kind) = stands_for(&b.name) {
        return blocks::Look::Leaves(kind);
    }
    match b.look {
        BlockLook::Solid => blocks::Look::Solid,
        BlockLook::SeeThrough => blocks::Look::SeeThrough,
        BlockLook::Unseen => blocks::Look::Unseen,
    }
}

/// What a block takes up, as the block tables say it.
fn shape_of(b: &CustomBlock) -> blocks::Shape {
    match b.shape {
        _ if b.plant.as_ref().is_some_and(|p| p.tall) => blocks::Shape::TallPlant,
        _ if b.plant.is_some() => blocks::Shape::Plant,
        _ if b.fluid.is_some() => blocks::Shape::Fluid,
        BlockShape::Cube => blocks::Shape::Cube,
        BlockShape::Slab => blocks::Shape::Slab,
        BlockShape::Rod => blocks::Shape::Rod,
        BlockShape::Stairs => blocks::Shape::Stairs,
        BlockShape::Halves => blocks::Shape::Halves,
        BlockShape::Door => blocks::Shape::Door(opens(b)),
        BlockShape::Trapdoor => blocks::Shape::Trapdoor(opens(b)),
        BlockShape::Gate => blocks::Shape::Gate,
        BlockShape::Fence => blocks::Shape::Fence,
        BlockShape::Wall => blocks::Shape::Wall,
        BlockShape::Pane => blocks::Shape::Pane,
        BlockShape::Thin => blocks::Shape::Thin,
        BlockShape::Plate => blocks::Shape::Plate(blocks::Presses::Anything),
        BlockShape::MobPlate => blocks::Shape::Plate(blocks::Presses::Beings),
        BlockShape::CountingPlate => blocks::Shape::Plate(blocks::Presses::Count),
        BlockShape::Rail => blocks::Shape::Rail(blocks::Rails::Plain),
        BlockShape::PoweredRail => blocks::Shape::Rail(blocks::Rails::Powered),
        BlockShape::ActivatorRail => blocks::Shape::Rail(blocks::Rails::Activator),
        BlockShape::DetectorRail => blocks::Shape::Rail(blocks::Rails::Detector),
        BlockShape::Ladder => blocks::Shape::Ladder,
        BlockShape::Chain => blocks::Shape::Chain,
        BlockShape::Lantern => blocks::Shape::Lantern,
        BlockShape::Panel => blocks::Shape::Panel,
        BlockShape::Button => blocks::Shape::Button(match b.material {
            BlockMaterial::Stone | BlockMaterial::Metal => blocks::Clicks::Stone,
            BlockMaterial::Wood | BlockMaterial::Dirt | BlockMaterial::Wool | BlockMaterial::Leaves => blocks::Clicks::Wood,
        }),
        BlockShape::Lever => blocks::Shape::Lever,
        BlockShape::Torch => blocks::Shape::Torch,
        BlockShape::Bed => blocks::Shape::Bed(beds::color(&b.texture)),
    }
}

/// How a door or trapdoor opens, and with that which of vanilla's it sounds like.
fn opens(b: &CustomBlock) -> blocks::Opens {
    match b.material {
        _ if b.redstone_only => blocks::Opens::Iron,
        BlockMaterial::Stone | BlockMaterial::Metal => blocks::Opens::Copper,
        BlockMaterial::Wood | BlockMaterial::Dirt | BlockMaterial::Wool | BlockMaterial::Leaves => blocks::Opens::Wood,
    }
}

/// The picture of a door's item where it has none of its own: its halves on top of each other,
/// in the middle.
fn door_icon(lower: &[u8], upper: &[u8]) -> Vec<u8> {
    let [lower, upper] = [lower, upper].map(|png| Image::decode_png(png).unwrap_or_else(|_| Image::new(16, 16)));
    let side = lower.w.max(upper.w);
    let mut icon = Image::new(side * 2, side * 2);
    for (y, half) in [(0, &upper), (side, &lower)] {
        icon.blit(half, [0, 0, half.w, half.h], [side / 2, y, side, side], false);
    }
    icon.encode_png()
}

/// What a block drops, whatever the values of its own properties.
fn drops_of(b: &CustomBlock) -> Vec<Drops> {
    match &b.drops {
        BlockDrops::Itself => vec![Drops::Itself],
        BlockDrops::Nothing => Vec::new(),
        BlockDrops::Items(d) => vec![some_of(d)],
        BlockDrops::Several(list) => list.iter().map(some_of).collect(),
    }
}

pub(super) fn some_of(d: &BlockDrop) -> Drops {
    Drops::Items { item: d.item.clone(), min: d.min, max: d.max, chance: d.chance }
}

/// What it drops with each of the values of those of its properties whose values say
/// something about it: what the last of them says, and the block's own word where none does.
/// Nothing when no value says anything.
fn drops_when(b: &CustomBlock) -> Vec<DropsWhen> {
    let telling: Vec<&BlockProperty> = b.properties.iter().filter(|p| p.values.iter().any(|v| v.drops.is_some())).collect();
    if telling.is_empty() {
        return Vec::new();
    }
    let sizes: Vec<usize> = telling.iter().map(|p| p.values.len()).collect();
    let with = |i: usize| {
        let values: Vec<(&BlockProperty, &BlockValue)> = telling.iter().zip(split_ways(&sizes, i)).map(|(p, v)| (*p, &p.values[v])).collect();
        let said = values.iter().rev().find_map(|(_, v)| v.drops.as_ref());
        DropsWhen {
            values: values.iter().map(|(p, v)| (p.name.clone(), v.name.clone())).collect(),
            drops: said.map_or_else(|| drops_of(b), |l| l.iter().map(some_of).collect()),
        }
    };
    (0..sizes.iter().product()).map(with).collect()
}

fn body_of(b: &CustomBlock) -> blocks::Body {
    let shape = shape_of(b);
    blocks::Body {
        look: look_of(b),
        shape,
        turn: turn_of(b),
        values: ways(b) as u16,
        parts: parts(b) as u8,
        wet: b.waterlogs,
        climbs: b.climbable || shape == blocks::Shape::Ladder,
    }
}

/// A property of a block's own for the block table, which keeps it for as long as the server
/// runs.
fn own_property((name, values): (String, Vec<String>)) -> blocks::OwnProperty {
    let keep = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    blocks::OwnProperty { name: keep(name), values: Box::leak(values.into_iter().map(keep).collect()) }
}

/// The names of a block's own properties, with those of their values. The last one says which of
/// its places a state is in, for a block that takes several.
fn own_properties(b: &CustomBlock) -> Vec<(String, Vec<String>)> {
    let mut own: Vec<_> = b.properties.iter().map(|p| (p.name.clone(), p.values.iter().map(|v| v.name.clone()).collect())).collect();
    if !b.places.is_empty() {
        own.push((places::PART.into(), (0..parts(b)).map(|part| part.to_string()).collect()));
    }
    own
}

/// Blocks as the table of what carries them on Java takes them.
fn bodies(blocks: &[Block]) -> impl Iterator<Item = blocks::Body> + '_ {
    blocks.iter().map(Block::body)
}

/// All looks of blocks in the hands of entities (`Block::look_apart`), in the order of their names.
fn looks_apart(blocks: &[Block]) -> Vec<String> {
    let states = plugin_states(blocks).into_iter().zip(java_blocks::looks_apart(bodies(blocks)));
    let drawn = states.filter(|((k, _), apart)| *apart && blocks[*k].look != blocks::Look::Unseen);
    drawn.map(|((k, stand), _)| blocks[k].look_apart(stand).look).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The tints of the cracks in the blocks that have such looks, by their places among `blocks`.
fn crack_tints(blocks: &[Block], textures: &[Vec<(String, &[u8])>], models: &[Model]) -> HashMap<usize, i32> {
    let states = plugin_states(blocks).into_iter().zip(java_blocks::looks_apart(bodies(blocks)));
    let apart: BTreeSet<usize> = states.filter(|((k, _), apart)| *apart && blocks[*k].look != blocks::Look::Unseen).map(|((k, _), _)| k).collect();
    let tint = |k: &usize| match blocks[*k].drawn[0].model {
        Some(m) => cracks::tint(models[m].textures.iter().map(Vec::as_slice)),
        None => cracks::tint(textures[*k].iter().map(|(_, png)| *png)),
    };
    apart.iter().map(|k| (*k, tint(k))).collect()
}

/// The box a block smaller than a cube is, in sixteenths, before it is turned any way (its
/// front on the north, its top up): a rod that turns to face a way runs from north to
/// south, any other one upright.
pub fn shape_box(shape: blocks::Shape, turn: blocks::Turn) -> ([f32; 3], [f32; 3]) {
    match (shape, turn) {
        (blocks::Shape::Cube, _) => ([0.0; 3], [16.0; 3]),
        (blocks::Shape::Slab, _) => ([0.0; 3], [16.0, 8.0, 16.0]),
        (blocks::Shape::Rod, blocks::Turn::Fixed | blocks::Turn::Axis) => ([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]),
        (blocks::Shape::Rod, _) => ([6.0, 6.0, 0.0], [10.0, 10.0, 16.0]),
        // (Only to point at: as wide and high as a sugar cane.)
        (blocks::Shape::Plant | blocks::Shape::TallPlant, _) => ([2.0, 0.0, 2.0], [14.0, 16.0, 14.0]),
        // (What their first states take up between two corners: see `cuts` for the rest.)
        (blocks::Shape::Stairs, _) => ([0.0; 3], [16.0; 3]),
        (blocks::Shape::Halves, _) => ([0.0; 3], [16.0, 8.0, 16.0]),
        // (And see `doors` for these.)
        (blocks::Shape::Door(_), _) => ([0.0, 0.0, 13.0], [16.0; 3]),
        (blocks::Shape::Trapdoor(_), _) => ([0.0; 3], [16.0, 3.0, 16.0]),
        (blocks::Shape::Gate, _) => ([0.0, 0.0, 6.0], [16.0, 16.0, 10.0]),
        // (Their posts: see `fences`.)
        (blocks::Shape::Fence, _) => ([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]),
        (blocks::Shape::Wall, _) => ([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]),
        (blocks::Shape::Pane, _) => ([7.0, 0.0, 7.0], [9.0, 16.0, 9.0]),
        // (Only to point at, as all that lies flat. See `flats` for plates and rails.)
        (blocks::Shape::Thin, _) => ([0.0; 3], [16.0, 1.0, 16.0]),
        (blocks::Shape::Plate(_), _) => flats::Form::Plate { pressed: false }.pointed(),
        (blocks::Shape::Rail(_), _) => flats::Form::Rail.pointed(),
        // (See `hung` for these.)
        (blocks::Shape::Ladder, _) => hung::Form::Ladder.pointed(),
        (blocks::Shape::Chain, _) => hung::Form::Chain.pointed(),
        (blocks::Shape::Lantern, _) => hung::Form::Lantern { hanging: false }.pointed(),
        // (And `fixed` for these, which nobody bumps into.)
        (blocks::Shape::Button(_) | blocks::Shape::Lever | blocks::Shape::Torch, _) => {
            let way = if shape == blocks::Shape::Torch { 0 } else { fixed::states(shape)[0] };
            fixed::pose(shape, way).map_or(([0.0; 3], [16.0; 3]), |pose| pose.pointed())
        }
        (blocks::Shape::Bed(_), _) => beds::BOX,
        // (Its front to the north, the wall behind it.)
        (blocks::Shape::Panel, _) => ([0.0, 0.0, 13.0], [16.0; 3]),
        // (Of a source. Nobody points at it: see `custom_blocks`.)
        (blocks::Shape::Fluid, _) => ([0.0; 3], [16.0, liquids::sixteenths(0), 16.0]),
    }
}

/// Bedrock's geometry for a full cube, and its own for a plant.
pub const FULL_CUBE: &str = "minecraft:geometry.full_block";
const CROSS: &str = "minecraft:geometry.cross";

/// The folder of the Java models of tall plants' upper halves.
const UPPER_HALF: &str = "plant_top/";

/// The geometry a block smaller than a cube is drawn with on Bedrock when it has no model
/// (one the pack holds for all such blocks), and the name of its file. (Those of models have
/// a second `_` in their names.)
fn box_geometry(shape: blocks::Shape, turn: blocks::Turn) -> (&'static str, &'static str) {
    match (shape, turn) {
        (blocks::Shape::Slab, _) => ("geometry.flint_slab", "flint_slab"),
        (blocks::Shape::Thin, _) => ("geometry.flint_sheet", "flint_sheet"),
        (blocks::Shape::Panel, _) => ("geometry.flint_panel", "flint_panel"),
        (_, blocks::Turn::Fixed | blocks::Turn::Axis) => ("geometry.flint_rod", "flint_rod"),
        _ => ("geometry.flint_bar", "flint_bar"),
    }
}

/// The name in Bedrock's block atlas of one of a model's pictures, for the blocks drawn with
/// it. (A block's own have no `.`.)
fn model_picture(model: &str, key: &str) -> String {
    format!("{model}.{key}")
}

/// `gems:ruby` as its two halves.
pub(super) fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("", id))
}

pub(super) fn json(v: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&v).unwrap_or_default()
}

/// A UUID from 16 bytes of a hash: the same content always gets the same id.
fn uuid_of(bytes: &[u8]) -> Uuid {
    let mut b = [0u8; 16];
    b.copy_from_slice(&bytes[..16]);
    uuid::Builder::from_random_bytes(b).into_uuid()
}

/// An item's pictures, for the packs.
struct ItemArt<'a> {
    icon: &'a [u8],
    /// Its worn look, for armour that has one of its own.
    worn: Option<&'a super::WornLook>,
    /// The wings on its wearer's back, for a chestplate with some of its own.
    wings: Option<&'a [u8]>,
    /// What its wearer sees round them, for a helmet that says so.
    view: Option<&'a [u8]>,
    /// How it is held in use, for an item that is: its pose and the pictures it goes through.
    held: Option<&'a super::HeldSpec>,
    /// Its picture on the arm, for a shield.
    shield: Option<&'a [u8]>,
    /// How it lies in a hand, for one that says so.
    in_hand: Option<&'a super::InHand>,
}

/// Write into a line of a `blockstates` file how far its model is turned about x and y, and
/// whether its pictures stay as they lie.
fn set_turn(v: &mut serde_json::Value, (x, y): (u32, u32), locked: bool) {
    if locked && (x, y) != (0, 0) {
        v["uvlock"] = true.into();
    }
    for (axis, by) in [("x", x), ("y", y)] {
        if by != 0 {
            v[axis] = by.into();
        }
    }
}

/// The look of a spyglass that does less than the game's while somebody looks through it: nothing in
/// their hand, itself in the hotbar; and its rim (`game::zoom`).
fn raised_spyglass(zip: &mut Zip) {
    let itself = serde_json::json!({ "type": "minecraft:model", "model": "minecraft:item/spyglass" });
    let look = serde_json::json!({ "model": {
        "type": "minecraft:select",
        "property": "minecraft:display_context",
        "cases": [{ "when": ["gui", "ground", "fixed"], "model": itself }],
        "fallback": { "type": "minecraft:empty" },
    } });
    zip.file("assets/flint/items/spyglass_raised.json", &json(look));
    zip.file("assets/flint/textures/misc/spyglass_rim.png", include_bytes!("../assets/looks/spyglass_rim.png"));
}

/// The Java resource pack. For each item: an item definition (`assets/<plugin>/items`),
/// a flat model and the texture (and an equipment asset for armour with a worn look). For
/// each block: a cube model (or the model or box it is
/// drawn as), its textures, an item definition that shows the block, and its model on the
/// state that carries it (in `assets/minecraft/blockstates/note_block.json`, or another
/// carrier's; every other state of the carrier keeps the carrier's own model). The client draws a picture with holes or
/// tints as such by itself. For each icon: its picture, and a line in the game's fonts that
/// makes the icon's character show it.
fn java_pack(
    items: &[Item],
    item_art: &[Option<ItemArt>],
    blocks: &[Block],
    block_textures: &[Vec<(String, &[u8])>],
    looks: &[String],
    slots: &[(&str, Vec<u8>)],
    icons: &[Icon],
    icon_textures: &[&[u8]],
    models: &[Model],
    sounds: &[Sound],
    own_mobs: &[OwnMob],
    own_skins: &[OwnSkin],
    paintings: &[Painting],
    particles: &[Arc<Kind>],
    behind_menus: &[menu_pictures::Own],
    boards: &[item_boards::Own],
    on_screen: bool,
    toasts: bool,
    leaves: Option<&Leaves>,
    plants: Option<&Plants>,
    names: &Names,
    own_files: &BTreeMap<String, Vec<u8>>,
) -> (JavaPack, earlier_pack::Looks) {
    let mut zip = Zip::for_java();
    raised_spyglass(&mut zip);
    for (it, art) in items.iter().zip(item_art) {
        let (ns, name) = split(&it.id);
        let Some(art) = art else {
            // A block's item looks like the block.
            zip.file(
                &format!("assets/{ns}/items/{name}.json"),
                &json(serde_json::json!({ "model": { "type": "minecraft:model", "model": format!("{ns}:block/{name}") } })),
            );
            continue;
        };
        // (Vanilla's own bow and crossbow say how such an item lies in the hand.)
        let parent = match art.held.map(|h| h.pose) {
            Some(super::HeldPose::Bow) => "minecraft:item/bow",
            Some(super::HeldPose::Crossbow) => "minecraft:item/crossbow",
            _ if it.handheld => "minecraft:item/handheld",
            _ => "minecraft:item/generated",
        };
        let mut flat =
            serde_json::json!({ "type": "minecraft:model", "model": format!("{ns}:item/{name}") });
        if let Some(super::item_uses::Kind::Armour(piece, _)) = it.uses.as_ref().map(|u| u.kind) {
            flat = super::trims::java_item(piece, &it.id, flat, |at, trimmed| zip.file(&format!("assets/{ns}/models/{at}.json"), &json(trimmed)));
        }
        // The model shown in a hand is another one where the item says how it lies there.
        let display = art
            .in_hand
            .map(|h| in_hand::java_display(h, art.held.map(|h| h.pose)));
        let mut flat_file = |at: &str, picture: &str| {
            let mut v = serde_json::json!({ "parent": parent, "textures": { "layer0": format!("{ns}:{picture}") } });
            if let Some(d) = &display {
                v["display"] = d.clone();
            }
            zip.file(&format!("assets/{ns}/models/{at}.json"), &json(v));
            serde_json::json!({ "type": "minecraft:model", "model": format!("{ns}:{at}") })
        };
        let mut model = match art.in_hand {
            Some(h) => {
                let own = format!("item/hand/{name}");
                let icon = format!("item/{name}");
                flat_file(&own, if h.texture.is_some() { &own } else { &icon })
            }
            None => flat.clone(),
        };
        let stages = art.held.map_or(&[][..], |h| &h.stages);
        if !stages.is_empty() {
            // As vanilla's bow: other models by how long it has been in use.
            let mut entries = Vec::new();
            for (i, s) in stages.iter().enumerate() {
                let at = format!("item/held/{name}_{i}");
                entries.push(serde_json::json!({ "threshold": s.after as f32, "model": flat_file(&at, &at) }));
            }
            model = serde_json::json!({
                "type": "minecraft:condition",
                "property": "minecraft:using_item",
                "on_false": model,
                "on_true": { "type": "minecraft:range_dispatch", "property": "minecraft:use_duration", "entries": entries, "fallback": model },
            });
        }
        for (i, s) in stages.iter().enumerate() {
            zip.picture(
                &format!("assets/{ns}/textures/item/held/{name}_{i}.png"),
                &s.texture,
            );
        }
        if let Some(h) = art.in_hand {
            model = in_hand::java_item(flat, model);
            if let Some(png) = &h.texture {
                zip.picture(&format!("assets/{ns}/textures/item/hand/{name}.png"), png);
            }
        }
        if let Some(png) = art.shield {
            model = super::shields::java_item(ns, name);
            zip.file(&format!("assets/{ns}/textures/item/shield/{name}.png"), png);
            for (file, model) in super::shields::java_models(name, &format!("{ns}:item/shield/{name}")) {
                zip.file(&format!("assets/{ns}/models/item/shield/{file}.json"), &json(model));
            }
        }
        zip.file(&format!("assets/{ns}/items/{name}.json"), &json(serde_json::json!({ "model": model })));
        zip.file(
            &format!("assets/{ns}/models/item/{name}.json"),
            &json(serde_json::json!({ "parent": parent, "textures": { "layer0": format!("{ns}:item/{name}") } })),
        );
        zip.picture(&format!("assets/{ns}/textures/item/{name}.png"), art.icon);
        if let Some(png) = art.view {
            zip.file(&super::helmet_view::java_path(&it.id), png);
        }
        super::wings::java_files(it, art.worn, art.wings, &mut zip);
    }
    // The looks that entities hold in pieces, and the shapes of those blocks.
    let mut in_pieces: HashMap<String, serde_json::Value> = HashMap::new();
    let mut cut: Vec<blocks::Shape> = Vec::new();
    for (b, pictures) in blocks.iter().zip(block_textures) {
        let (ns, name) = split(&b.id);
        for (i, d) in b.drawn.iter().enumerate() {
            let file = b.java_model(i);
            if b.drawn[..i].iter().any(|o| o.looks_like(d)) {
                continue;
            }
            let [side, top, bottom, front, back, left, right] = d.parts.each_ref().map(|part| format!("{ns}:block/{name}{part}"));
            if let (blocks::Shape::Bed(_), Some(m)) = (b.shape, d.model) {
                let m = &models[m];
                for (folder, half) in beds::FOLDERS.iter().zip(beds::halves(&m.elements)) {
                    let mut textures = m.java_textures();
                    if !m.keys.iter().any(|k| k == "particle") {
                        textures["particle"] = side.clone().into();
                    }
                    let model = serde_json::json!({ "parent": "minecraft:block/block", "textures": textures, "elements": models::java_elements(&half, &m.keys) });
                    zip.file(&format!("assets/{ns}/models/block/{folder}{file}.json"), &json(model));
                }
                continue;
            }
            let mut model = if let Some(m) = d.model {
                // The model with the block's own picture for the bits that fly when it breaks.
                let m = &models[m];
                let mut v = serde_json::json!({ "parent": m.java_item_model() });
                if !m.keys.iter().any(|k| k == "particle") {
                    v["textures"] = serde_json::json!({ "particle": side });
                }
                v
            } else if let blocks::Look::Leaves(_) = b.look {
                serde_json::json!({ "parent": "minecraft:block/leaves", "textures": { "all": side } })
            } else if b.shape == blocks::Shape::Plant {
                serde_json::json!({ "parent": "minecraft:block/cross", "textures": { "cross": side } })
            } else if b.shape == blocks::Shape::TallPlant {
                for (folder, picture) in [("", &side), (UPPER_HALF, &top)] {
                    let model = serde_json::json!({ "parent": "minecraft:block/cross", "textures": { "cross": picture } });
                    zip.file(&format!("assets/{ns}/models/block/{folder}{file}.json"), &json(model));
                }
                continue;
            } else if b.shape == blocks::Shape::Fluid {
                for height in 0..liquids::HEIGHTS {
                    let model = serde_json::json!({
                        "parent": "minecraft:block/block",
                        "ambientocclusion": false,
                        "textures": { "particle": side, "side": side, "top": top },
                        "elements": models::java_elements(&liquids::elements(height), &["side", "top"]),
                    });
                    zip.file(&format!("assets/{ns}/models/block/{}{file}.json", liquids::java_folder(height)), &json(model));
                }
                continue;
            } else if flats::is_laid(b.shape) {
                let key = if matches!(b.shape, blocks::Shape::Rail(_)) { "rail" } else { "texture" };
                for (folder, parent, other) in flats::java_models(b.shape) {
                    let picture = if *other { &top } else { &side };
                    let model = serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": { key: picture } });
                    zip.file(&format!("assets/{ns}/models/block/{folder}{file}.json"), &json(model));
                }
                continue;
            } else if b.shape.is_hung() {
                let textures: serde_json::Map<_, _> = hung::java_pictures(b.shape).iter().map(|key| (key.to_string(), side.clone().into())).collect();
                for (folder, parent) in hung::java_models(b.shape) {
                    let model = serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": textures });
                    zip.file(&format!("assets/{ns}/models/block/{folder}{file}.json"), &json(model));
                }
                continue;
            } else if b.shape.is_fixed() {
                let textures: serde_json::Map<_, _> =
                    fixed::java_pictures(b.shape).iter().map(|(key, foot)| (key.to_string(), if *foot { &top } else { &side }.clone().into())).collect();
                for (folder, parent) in fixed::java_models(b.shape) {
                    let model = serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": textures });
                    zip.file(&format!("assets/{ns}/models/block/{folder}{file}.json"), &json(model));
                }
                continue;
            } else if b.shape.properties().is_some() {
                let textures = match b.shape {
                    blocks::Shape::Door(_) => serde_json::json!({ "bottom": side, "top": top }),
                    blocks::Shape::Trapdoor(_) | blocks::Shape::Gate | blocks::Shape::Fence => serde_json::json!({ "texture": side }),
                    blocks::Shape::Wall => serde_json::json!({ "wall": side }),
                    blocks::Shape::Pane => serde_json::json!({ "pane": side, "edge": top }),
                    _ => serde_json::json!({ "side": side, "top": top, "bottom": bottom }),
                };
                let look = format!("{ns}:{LOOKS}{}{file}", pieces::folder(b.shape));
                if pieces::has(b.shape) && looks.binary_search(&look).is_ok() {
                    for (at, model) in pieces::java_models(b.shape, &file, &textures) {
                        zip.file(&format!("assets/{ns}/models/block/{at}.json"), &json(model));
                    }
                    in_pieces.insert(look, pieces::java_item(b.shape, ns, &file));
                    if !cut.contains(&b.shape) {
                        cut.push(b.shape);
                    }
                }
                let of_doors = doors::java_models(b.shape).iter().map(|(_, folder, parent)| (folder, parent));
                let of_others = cuts::java_models(b.shape).iter().chain(fences::java_models(b.shape)).map(|(folder, parent)| (folder, parent));
                for (folder, parent) in of_others.chain(of_doors) {
                    let model = serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": textures });
                    zip.file(&format!("assets/{ns}/models/block/{folder}{file}.json"), &json(model));
                }
                continue;
            } else if b.shape != blocks::Shape::Cube {
                let (from, to) = shape_box(b.shape, b.turn);
                serde_json::json!({
                    "parent": "minecraft:block/block",
                    "textures": { "particle": side, "top": top, "bottom": bottom, "front": front, "back": back, "left": left, "right": right },
                    "elements": models::java_elements(&models::box_elements(from, to), &models::BOX_KEYS),
                })
            } else if [&back, &left, &right].iter().any(|s| **s != side) {
                serde_json::json!({
                    "parent": "minecraft:block/cube",
                    "textures": { "particle": side, "up": top, "down": bottom, "north": front, "south": back, "east": left, "west": right },
                })
            } else if front != side {
                // Vanilla's model for a furnace's or a dispenser's look: the front on the north.
                serde_json::json!({
                    "parent": "minecraft:block/orientable_with_bottom",
                    "textures": { "side": side, "front": front, "top": top, "bottom": bottom },
                })
            } else if top == side && bottom == side {
                serde_json::json!({ "parent": "minecraft:block/cube_all", "textures": { "all": side } })
            } else {
                serde_json::json!({ "parent": "minecraft:block/cube_bottom_top", "textures": { "side": side, "top": top, "bottom": bottom } })
            };
            // (The least of all that look like this one, as they share the file.)
            let light = b.drawn[i..].iter().filter(|o| o.looks_like(d)).map(|o| o.light).min().unwrap_or(0);
            if b.shape == blocks::Shape::Cube && d.model.is_none() && matches!(b.look, blocks::Look::Solid) && light > 0 {
                model["elements"] = models::java_glowing_cube(light);
            }
            zip.file(&format!("assets/{ns}/models/block/{file}.json"), &json(model));
        }
        if b.look == blocks::Look::Unseen {
            // Nothing to draw, only the picture of the bits that fly when it breaks (as
            // vanilla's barrier has it). A name of a block has no `/`, so none is hidden.
            let bits = serde_json::json!({ "textures": { "particle": format!("{ns}:block/{name}{}", b.drawn[0].parts[0]) } });
            zip.file(&format!("assets/{ns}/models/block/unseen/{name}.json"), &json(bits));
        }
        // (Those that move: `leaves`.)
        for (part, png) in pictures.iter().filter(|_| !matches!(b.look, blocks::Look::Leaves(_))) {
            moving::java(&mut zip, &format!("assets/{ns}/textures/block/{name}{part}.png"), png);
        }
    }
    // Those whose looks are in the hands of entities.
    for look in looks {
        let (ns, name) = split(look);
        let model = format!("{ns}:block/{}", &name[LOOKS.len()..]);
        let whole = || serde_json::json!({ "model": { "type": "minecraft:model", "model": model } });
        zip.file(&format!("assets/{ns}/items/{name}.json"), &json(in_pieces.remove(look).unwrap_or_else(whole)));
    }
    for (at, model) in cut.into_iter().flat_map(pieces::java_templates) {
        zip.file(&format!("assets/flint/models/block/{at}.json"), &json(model));
    }
    if !looks.is_empty() {
        cracks::java_files(&mut zip);
        // (The bits that fly when such a block breaks are those of nothing, too.)
        let (ns, name) = split(HOLLOW);
        zip.file(&format!("assets/{ns}/models/{name}.json"), &json(serde_json::json!({ "textures": { "particle": HOLLOW } })));
        zip.file(&format!("assets/{ns}/textures/{name}.png"), &crate::skin::image::Image::new(16, 16).encode_png());
    }
    let states = plugin_states(blocks);
    for mut carrier in java_blocks::carriers(bodies(blocks)) {
        // The models each of its states is drawn with, and for one of a shape that is put
        // together also the states each model is there in.
        let mut variants = serde_json::Map::new();
        let mut parts: Vec<(serde_json::Value, Vec<usize>)> = Vec::new();
        for (at, java_blocks::Variant { name: variant, carries, hollow, own }) in std::mem::take(&mut carrier.variants).into_iter().enumerate() {
            if hollow {
                // (One that is put together has no part then.)
                variants.insert(variant, serde_json::json!({ "model": HOLLOW }));
                continue;
            }
            let shown = match carries {
                Some(i) if fences::is_joined(blocks[states[i].0].shape) => {
                    let (k, stand) = states[i];
                    let b = &blocks[k];
                    let (ns, file) = (split(&b.id).0, b.java_model(stand.value));
                    let part = |(folder, y)| {
                        let mut v = serde_json::json!({ "model": format!("{ns}:block/{folder}{file}") });
                        set_turn(&mut v, (0, y), b.shape != blocks::Shape::Pane);
                        v
                    };
                    fences::java_parts(b.shape, java_blocks::drawn(b.shape, stand.way)).into_iter().map(part).collect()
                }
                Some(i) => {
                    let (k, stand) = states[i];
                    let (ns, name) = split(&blocks[k].id);
                    if blocks[k].look == blocks::Look::Unseen {
                        variants.insert(variant, serde_json::json!({ "model": format!("{ns}:block/unseen/{name}") }));
                        continue;
                    }
                    let (folder, turned) = blocks[k].java_drawn(stand.way);
                    let mut v = serde_json::json!({ "model": format!("{ns}:block/{folder}{}", blocks[k].java_model(stand.value)) });
                    // (The pictures of these lie as on any other block all the same.)
                    set_turn(&mut v, turned, matches!(blocks[k].shape, blocks::Shape::Stairs | blocks::Shape::Halves | blocks::Shape::Gate));
                    vec![v]
                }
                None => {
                    let model = |own: java_blocks::Model| {
                        let mut v = serde_json::json!({ "model": format!("minecraft:block/{}", own.name) });
                        set_turn(&mut v, own.turned, own.locked);
                        v
                    };
                    own.into_iter().map(model).collect()
                }
            };
            if !carrier.joined {
                variants.extend(shown.into_iter().map(|v| (variant.clone(), v)));
                continue;
            }
            for v in shown {
                match parts.iter_mut().find(|(model, _)| *model == v) {
                    Some((_, there)) => there.push(at),
                    None => parts.push((v, vec![at])),
                }
            }
        }
        let file = match carrier.joined {
            true => {
                let when = |one: Vec<(&'static str, Vec<&'static str>)>| -> serde_json::Value {
                    one.into_iter().map(|(name, values)| (name.to_string(), values.join("|").into())).collect::<serde_json::Map<_, _>>().into()
                };
                let part = |(model, there): (serde_json::Value, Vec<usize>)| {
                    let any: Vec<_> = carrier.conditions(there.into_iter()).into_iter().map(when).collect();
                    // (One condition that asks for nothing is one that always holds.)
                    if any.iter().any(|one| one == &serde_json::json!({})) {
                        return serde_json::json!({ "apply": model });
                    }
                    serde_json::json!({ "when": { "OR": any }, "apply": model })
                };
                serde_json::json!({ "multipart": parts.into_iter().map(part).collect::<Vec<_>>() })
            }
            false => serde_json::json!({ "variants": variants }),
        };
        zip.file(&format!("assets/minecraft/blockstates/{}.json", carrier.name), &json(file));
    }
    if let Some(leaves) = leaves {
        leaves.java_files(&mut zip);
    }
    if let Some(plants) = plants {
        plants.java_files(&mut zip, |path| own_files.contains_key(path));
    }
    for m in models {
        models::java_files(m, &mut zip);
    }
    if on_screen {
        super::pictures::java_files(&mut zip);
    }
    sounds::java_files(sounds, &mut zip);
    for (id, png) in slots {
        let (ns, name) = split(id);
        zip.picture(&format!("assets/{ns}/textures/item/slot/{name}.png"), png);
    }
    let own_looks = items.iter().zip(item_art).filter_map(|(it, art)| Some((it, art.as_ref()?.worn?.texture.as_slice()))).filter(|(_, png)| !png.is_empty());
    mobs::java_files(own_mobs, own_looks, &mut zip);
    skins::java_files(own_skins, &mut zip);
    arts::java_files(paintings, &mut zip);
    sparks::java_files(particles, &mut zip);
    menu_pictures::java_files(behind_menus, &mut zip);
    // (Plants lie flat in an inventory.)
    let plants: HashSet<usize> = blocks.iter().filter(|b| matches!(b.shape, blocks::Shape::Plant | blocks::Shape::TallPlant)).map(|b| b.item).collect();
    let own_items = items.iter().zip(item_art).enumerate().map(|(i, (it, art))| (it.id.as_str(), art.is_none().then(|| !plants.contains(&i))));
    item_boards::java_files(boards, own_items, &mut zip);
    if !icons.is_empty() {
        // One picture to a provider, as tall as a capital letter and on the same line.
        // Fonts add up across packs, so these lines join the game's own.
        let mut providers = Vec::new();
        for (ic, png) in icons.iter().zip(icon_textures) {
            let (ns, name) = split(&ic.id);
            zip.file(&format!("assets/{ns}/textures/font/{name}.png"), png);
            providers
                .push(serde_json::json!({ "type": "bitmap", "file": format!("{ns}:font/{name}.png"), "ascent": 7, "height": 8, "chars": [ic.ch.to_string()] }));
        }
        let font = json(serde_json::json!({ "providers": providers }));
        // `uniform` is the font of players who turned "Force Unicode Font" on.
        for path in FONTS {
            zip.file(path, &own_files.get(path).and_then(|theirs| pack_files::joined(path, &font, theirs)).unwrap_or_else(|| font.clone()));
        }
        for (path, data) in super::marks::java_files(icons, icon_textures) {
            zip.file(&path, &data);
        }
    }
    names.java_files(&mut zip);
    // Files that also have what a plugin's own file of the same name says.
    let mut joined = if toasts { super::toasts::java_files(own_files) } else { Default::default() };
    if mobs::wear_armour(own_mobs) {
        joined.insert(worn::ATLAS.into(), worn::atlas(own_files.get(worn::ATLAS).map(Vec::as_slice)));
    }
    let in_there = |path: &str| joined.contains_key(path) || (!icons.is_empty() && FONTS.contains(&path));
    let (last, rest): (Vec<_>, Vec<_>) =
        pack_files::beside("Java", own_files, zip.files(), in_there).into_iter().partition(|(path, _)| earlier_pack::is_shared(path, CARRIER));
    rest.into_iter().for_each(|(path, data)| zip.file(path, data));
    joined.iter().for_each(|(path, data)| zip.file(path, data));
    // For older games, by all that is in there.
    let mut earlier = zip.earlier.take().unwrap_or_default();
    let (numbers, mut files) = earlier.looks(CARRIER, |path| zip.files().contains(path));
    if java_blocks::any_rods(bodies(blocks)) {
        files.extend(earlier.rods(HOLLOW));
    }
    for (path, v) in files {
        // (In a folder for newer games, a plugin's own file says what these see.)
        let own = last.iter().find(|(own, _)| path.strip_suffix(own.as_str()).is_some_and(|folder| folder.ends_with('/')));
        zip.file(&path, &own.map_or_else(|| json(v), |(_, data)| data.to_vec()));
    }
    for (path, data) in last {
        if !zip.files().contains(path) {
            zip.file(path, data);
        }
    }
    zip.file("pack.mcmeta", &java_meta("What this server's plugins add", earlier.overlays()));
    (JavaPack::of(zip), numbers)
}

/// Java's fonts for all that is not said to be in another one.
const FONTS: [&str; 2] = ["assets/minecraft/font/default.json", "assets/minecraft/font/uniform.json"];

/// The name in Bedrock's block atlas of the picture of nothing, which a block that is not
/// drawn has on all sides. (No block's own picture can be called that.)
pub const UNSEEN: &str = "flint_unseen";
/// How it is drawn there: not at all.
pub const HOLES: &str = "alpha_test_single_sided";

/// How a block sounds on Bedrock (a sound set of `blocks.json`). The game takes the sound of a
/// door from the same set, so one has the set of vanilla's that open like it.
fn bedrock_sound(b: &Block) -> &'static str {
    match b.shape {
        blocks::Shape::Plant | blocks::Shape::TallPlant => return "grass",
        blocks::Shape::Door(opens) | blocks::Shape::Trapdoor(opens) => {
            return match opens {
                blocks::Opens::Wood => "wood",
                blocks::Opens::Copper => "copper",
                blocks::Opens::Iron => "iron",
            };
        }
        blocks::Shape::Gate => return "wood",
        _ => {}
    }
    match b.material {
        BlockMaterial::Stone => "stone",
        BlockMaterial::Wood => "wood",
        BlockMaterial::Metal => "metal",
        BlockMaterial::Dirt => "gravel",
        BlockMaterial::Wool => "cloth",
        BlockMaterial::Leaves => "grass",
    }
}

/// A Bedrock glyph sheet: 16 rows of 16 icons, each as high as a letter, as on Java.
fn glyph_sheet(pictures: &[&[u8]]) -> Vec<u8> {
    let icons: Vec<Option<Image>> = pictures.iter().map(|png| fonts::icon(png)).collect();
    fonts::page(16, icons.iter().enumerate().filter_map(|(i, icon)| Some((i as u32, icon.as_ref()?))))
}

/// The Bedrock resource pack: each item's icon in the item atlas, each block's pictures
/// in the block atlas, its geometry and its sounds, the names of both, and the icons'
/// glyph sheets.
fn bedrock_pack(
    own_body: bool,
    leaves: Option<&Leaves>,
    plants: Option<&Plants>,
    items: &[Item],
    item_art: &[Option<ItemArt>],
    blocks: &[Block],
    block_textures: &[Vec<(String, &[u8])>],
    slots: &[(&str, Vec<u8>)],
    icons: &[Icon],
    icon_textures: &[&[u8]],
    models: &[Model],
    added_sounds: &[Sound],
    own_mobs: &[OwnMob],
    paintings: &[Painting],
    particles: &[Arc<Kind>],
    behind_menus: &[menu_pictures::Own],
    categories: &[Category],
    moves: &[Move],
    biomes: &[super::biome_looks::OwnBiome],
    looks_of_players: Option<&serde_json::Value>,
    views: &[super::helmet_view::OfPack],
    names: &Names,
    own_files: &BTreeMap<String, Vec<u8>>,
) -> BedrockPack {
    // (A plugin has the same name in every tab.)
    let of_plugins = categories.iter().map(|c| (&c.key, &c.display)).collect::<BTreeMap<_, _>>();
    let mut lang: Vec<(String, Line, String)> =
        of_plugins.into_iter().map(|(key, display)| (key.clone(), Line::Plugin(split(key).0.to_string()), display.clone())).collect();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    // `sounds.json`: the blocks' and the biomes' part of it.
    let mut heard = serde_json::Value::Null;
    let mut atlas = serde_json::Map::new();
    for (it, art) in items.iter().zip(item_art) {
        let Some(art) = art else { continue };
        let (ns, name) = split(&it.id);
        atlas.insert(it.icon.clone(), serde_json::json!({ "textures": format!("textures/items/{ns}/{name}") }));
        let key = super::languages::key(if it.block.is_some() && !it.bucket { "block" } else { "item" }, &it.id);
        lang.push((format!("item.{}.name", it.id), Line::Thing(key), it.display.clone()));
        files.push((format!("textures/items/{ns}/{name}.png"), art.icon.to_vec()));
        if let Some(png) = art.view {
            files.push((format!("{}.png", super::helmet_view::bedrock_path(it)), png.to_vec()));
        }
        if let Some(png) = art.shield {
            let path = format!("textures/models/shield/{}", it.icon);
            files.push((format!("{path}.png"), png.to_vec()));
            files.push((format!("attachables/{}.json", it.icon), json(super::shields::bedrock_attachable(&it.id, &path))));
        }
        // (A drawn bow is held as the game holds a flat item: its arms know no other.)
        let drawn = art
            .held
            .is_some_and(|h| matches!(h.pose, super::HeldPose::Bow | super::HeldPose::Crossbow));
        if let Some(h) = art.in_hand.filter(|_| !drawn) {
            let mut path = format!("textures/items/{ns}/{name}");
            if let Some(png) = &h.texture {
                path = format!("textures/items/{ns}/hand/{name}");
                files.push((format!("{path}.png"), png.clone()));
            }
            in_hand::bedrock_files(
                &it.id,
                &it.icon,
                h,
                &path,
                h.texture.as_deref().unwrap_or(art.icon),
                &mut files,
            );
        }
        super::wings::bedrock_files(it, art.worn, art.wings, &mut files);
    }
    for (id, png) in slots.iter().map(|(id, png)| (*id, png.as_slice())) {
        let (ns, name) = split(id);
        files.push((format!("textures/items/{ns}/slot/{name}.png"), png.to_vec()));
    }
    for (ic, png) in icons.iter().zip(icon_textures) {
        let (ns, name) = split(&ic.id);
        files.push((format!("textures/items/{ns}/icon/{name}.png"), png.to_vec()));
    }
    if !atlas.is_empty() {
        files.push((
            "textures/item_texture.json".into(),
            json(serde_json::json!({ "resource_pack_name": "vanilla", "texture_name": "atlas.items", "texture_data": atlas })),
        ));
    }
    if !blocks.is_empty() {
        let mut tiles = moving::Tiles::default();
        let mut sounds = serde_json::Map::new();
        sounds.insert("format_version".into(), serde_json::json!([1, 1, 0]));
        for (b, pngs) in blocks.iter().zip(block_textures) {
            let (ns, name) = split(&b.id);
            let atlas = b.drawn[0].textures[0].strip_suffix(b.drawn[0].parts[0].as_str()).unwrap_or_default();
            for (part, png) in pngs.iter().filter(|_| !matches!(b.look, blocks::Look::Leaves(_))) {
                tiles.add(format!("{atlas}{part}"), format!("textures/blocks/{ns}/{name}{part}"), png, &mut files);
                if b.moves && part == b.slot_part() {
                    // (A form would show all pictures of the column.)
                    files.push((format!("textures/blocks/{ns}/{STILL}/{name}{part}.png"), moving::still(png).into_owned()));
                }
            }
            let sound = if b.sounds.is_some() { b.id.as_str() } else { bedrock_sound(b) };
            sounds.insert(b.id.clone(), serde_json::json!({ "sound": sound }));
            lang.push((format!("tile.{}.name", b.id), Line::Thing(super::languages::key("block", &b.id)), b.display.clone()));
        }
        // The geometry of blocks that are not drawn as a cube, once for all that share it,
        // and the pictures of the models among it.
        let mut shapes: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
        let mut pictured: BTreeSet<&str> = BTreeSet::new();
        let mut cut_shapes: BTreeMap<String, cuts::Fills> = BTreeMap::new();
        let mut door_shapes: BTreeMap<String, doors::Pose> = BTreeMap::new();
        let mut joined: BTreeSet<blocks::Shape> = BTreeSet::new();
        let mut laid: BTreeSet<flats::Form> = BTreeSet::new();
        let mut hangs: BTreeSet<hung::Form> = BTreeSet::new();
        let mut fixed_on: BTreeSet<fixed::Pose> = BTreeSet::new();
        if blocks.iter().any(|b| b.shape == blocks::Shape::Fluid) {
            for height in 0..liquids::HEIGHTS {
                let name = liquids::geometry(height);
                let geo = models::block_geometry(&format!("geometry.{name}"), &liquids::elements(height), |_| None);
                files.push((format!("models/blocks/{name}.geo.json"), json(geo)));
            }
        }
        for (b, d) in blocks.iter().flat_map(|b| b.drawn.iter().map(move |d| (b, d))) {
            if let Some(m) = d.model.map(|m| &models[m]) {
                let (ns, name) = split(&m.id);
                let file = d.geometry.strip_prefix("geometry.").unwrap_or(&d.geometry);
                if d.geometry == FULL_CUBE || shapes.contains_key(file) {
                    continue;
                }
                // (All of the model, or what of it is in one of the block's places.)
                let part = (!b.places.is_empty()).then(|| whole::split(&m.elements, &b.places).swap_remove(d.part));
                let in_model = |k: usize| Some(m.keys[k].clone());
                if let Some(head) = d.head.strip_prefix("geometry.") {
                    let halves = beds::halves(&m.elements);
                    for (file, name, half) in [(file, &d.geometry, &halves[0]), (head, &d.head, &halves[1])] {
                        shapes.insert(file, json(models::block_geometry(name, half, in_model)));
                    }
                } else {
                    let elements = part.as_deref().unwrap_or(&m.elements);
                    shapes.insert(file, json(models::block_geometry(&d.geometry, elements, in_model)));
                }
                let atlas = file.split('.').next().unwrap_or(file);
                if pictured.insert(atlas) {
                    for (key, png) in m.keys.iter().zip(&m.textures) {
                        tiles.add(model_picture(atlas, key), format!("textures/blocks/{ns}/model/{name}/{key}"), png, &mut files);
                    }
                }
            } else if fences::is_joined(b.shape) {
                joined.insert(b.shape);
            } else if flats::is_laid(b.shape) {
                laid.extend(flats::dry_states(b.shape).into_iter().filter_map(|s| flats::pose(b.shape, s)).map(|pose| pose.form));
            } else if b.shape.is_hung() {
                hangs.extend(hung::dry_states(b.shape).into_iter().filter_map(|s| hung::pose(b.shape, s)).map(|pose| pose.form));
            } else if b.shape.is_fixed() {
                let ways = if b.shape == blocks::Shape::Torch { vec![0, 1] } else { fixed::states(b.shape) };
                fixed_on.extend(ways.into_iter().filter_map(|way| fixed::pose(b.shape, way)).map(|pose| fixed::Pose { turns: 0, ..pose }));
                if let Some(item) = fixed::item(b.shape) {
                    let geo = models::block_geometry(&format!("geometry.{}", fixed::ITEM_GEOMETRY), &item, |_| None);
                    shapes.entry(fixed::ITEM_GEOMETRY).or_insert_with(|| json(geo));
                }
            } else if b.shape.has_power() {
                for pose in doors::looks(b.shape).into_iter().filter_map(|s| doors::pose(b.shape, s)) {
                    door_shapes.entry(pose.geometry()).or_insert(pose);
                }
            } else if b.shape.properties().is_some() && !b.shape.is_plant() && b.shape != blocks::Shape::Fluid {
                for way in cuts::dry_states(b.shape).into_iter().map(|s| cuts::fills(b.shape, s)) {
                    if let Some(name) = way.geometry() {
                        cut_shapes.entry(name).or_insert(way);
                    }
                }
            } else if !matches!(b.shape, blocks::Shape::Cube | blocks::Shape::Fluid) && !b.shape.is_plant() {
                let (from, to) = shape_box(b.shape, b.turn);
                let (id, file) = box_geometry(b.shape, b.turn);
                shapes.entry(file).or_insert_with(|| json(models::block_geometry(id, &models::box_elements(from, to), |_| None)));
            }
        }
        files.extend(shapes.into_iter().map(|(file, geo)| (format!("models/blocks/{}.geo.json", file.replace('.', "-")), geo)));
        for (name, pose) in door_shapes {
            let geo = models::block_geometry(&format!("geometry.{name}"), &pose.elements(), |picture| (picture == 1).then(|| doors::UPPER.to_string()));
            files.push((format!("models/blocks/{name}.geo.json"), json(geo)));
        }
        for shape in joined {
            let name = fences::geometry(shape);
            let bones = fences::bones(shape);
            let named: Vec<_> = bones.iter().map(|b| (b.name.as_str(), b.elements.as_slice())).collect();
            let geo = models::bones_geometry(&format!("geometry.{name}"), &named, |picture| (picture == 1).then(|| fences::EDGE.to_string()));
            files.push((format!("models/blocks/{name}.geo.json"), json(geo)));
            if let Some(item) = fences::item(shape) {
                let name = fences::item_geometry(shape);
                files.push((format!("models/blocks/{name}.geo.json"), json(models::block_geometry(&format!("geometry.{name}"), &item, |_| None))));
            }
        }
        let laid = laid.into_iter().map(|form| (form.geometry(), form.elements()));
        for (name, elements) in laid.chain(hangs.into_iter().map(|form| (form.geometry(), form.elements()))) {
            files.push((format!("models/blocks/{name}.geo.json"), json(models::block_geometry(&format!("geometry.{name}"), &elements, |_| None))));
        }
        for pose in fixed_on {
            let name = pose.geometry();
            let geo = models::block_geometry(&format!("geometry.{name}"), &pose.elements(), |picture| (picture == 1).then(|| fixed::FOOT.to_string()));
            files.push((format!("models/blocks/{name}.geo.json"), json(geo)));
        }
        for (name, way) in cut_shapes {
            let geo = json(models::block_geometry(&cuts::bedrock_geometry(way), &way.elements(), |_| None));
            let path = format!("models/blocks/{name}.geo.json");
            // (The lower half is the same as that of slabs that have only the one.)
            if !files.iter().any(|(other, _)| *other == path) {
                files.push((path, geo));
            }
        }
        if let Some(leaves) = leaves {
            let tile = |id: &str| blocks.iter().find(|b| b.id == id).map(|b| b.drawn[0].textures[0].clone());
            leaves.bedrock_files(tile, &mut tiles, &mut files);
        }
        if let Some(plants) = plants {
            plants.bedrock_files(|path| own_files.contains_key(path), &mut tiles, &mut files);
        }
        let nothing = |d: &Drawn| d.pictures.iter().any(|(_, picture)| picture == UNSEEN);
        if blocks.iter().any(|b| b.look == blocks::Look::Unseen || b.drawn.iter().any(nothing)) {
            // What a block that is not drawn is drawn with.
            tiles.add(UNSEEN.into(), "textures/blocks/flint_unseen".into(), &Image::new(16, 16).encode_png(), &mut files);
        }
        tiles.write(&mut files);
        files.push(("blocks.json".into(), json(sounds.into())));
        let own = blocks.iter().filter_map(|b| {
            let template = template_of(b.shape.is_plant(), b.shape == blocks::Shape::Fluid, b.material).0;
            let like = blocks::registry().block(template).and_then(|t| crate::data::sounds::block_sounds(t.default));
            Some((b.id.as_str(), b.sounds?.over("", like)))
        });
        if let Some(own) = sounds::bedrock_blocks(own, added_sounds) {
            heard = own;
        }
    }
    let named = super::biome_looks::bedrock_files(biomes, added_sounds, own_files, &mut files);
    if !named.is_empty() {
        heard["individual_named_sounds"] = serde_json::json!({ "sounds": named });
    }
    if !heard.is_null() {
        files.push(("sounds.json".into(), json(heard)));
    }
    // 256 icons to a sheet: `glyph_E3.png` holds the characters U+E300 to U+E3FF.
    for (page, pictures) in icon_textures.chunks(256).enumerate() {
        let first = icons.get(page * 256).map_or(FIRST_ICON, |ic| ic.ch as u32);
        files.push((format!("font/glyph_{:02X}.png", first >> 8), glyph_sheet(pictures)));
    }
    files.extend(super::marks::bedrock_files(icons, icon_textures));
    models::bedrock_files(models, &mut files);
    files.extend(crate::bedrock::hand::files().iter().cloned());
    files.extend(crate::bedrock::hull::files(blocks));
    arts::bedrock_files(paintings, &mut files);
    sparks::bedrock_files(particles, &mut files);
    menu_pictures::bedrock_files(behind_menus, own_files.get(menu_pictures::SCREENS).map(Vec::as_slice), &mut files);
    for shape in mobs::shapes_of(own_mobs) {
        shape.bedrock_files(&mut files);
    }
    sounds::bedrock_files(added_sounds, &mut files);
    player_moves::bedrock_files(moves, &mut files);
    if let Some(mut looks) = looks_of_players.cloned() {
        let worn = |it: &Item| items.iter().zip(item_art).any(|(i, art)| i.id == it.id && art.as_ref().is_some_and(|a| a.worn.is_some_and(|w| !w.texture.is_empty())));
        if own_body {
            super::own_body::bedrock_files(&mut looks, items, worn, &mut files);
        }
        if super::helmet_view::any(items) || !views.is_empty() {
            super::helmet_view::bedrock_files(&mut looks, items, views, &mut files);
        }
        files.push((super::own_body::LOOKS_FILE.into(), json(looks)));
    }
    names.bedrock_files(&lang, &mut files);
    // (What lists of the game's own hold is put together.)
    for (path, data) in &mut files {
        if let Some(both) = own_files.get(path).and_then(|theirs| pack_files::joined(path, data, theirs)) {
            *data = both;
        }
    }
    let made: BTreeSet<String> = files.iter().map(|(path, _)| path.clone()).collect();
    let theirs = pack_files::beside("Bedrock", own_files, &made, |path| (path == menu_pictures::SCREENS || pack_files::is_list(path)) && made.contains(path));
    files.extend(theirs.into_iter().map(|(path, data)| (path.clone(), data.clone())));
    BedrockPack::seal("Flint plugin content", "What this server's plugins add", &files)
}

#[cfg(test)]
pub mod tests {
    use super::super::runtime::bindings::flint::plugin::types::Vec3;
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

    /// Content of items only.
    fn build(items: Vec<(String, CustomItem)>, first_bedrock_id: i16) -> Option<Registry> {
        Registry::build(check(Declared { items, ..Default::default() }), first_bedrock_id)
    }

    /// A value of a block's own property that changes nothing.
    fn value(name: &str) -> BlockValue {
        BlockValue { name: name.into(), texture: None, top: None, bottom: None, front: None, back: None, left: None, right: None, model: None, light: None, drops: None }
    }

    pub fn block(name: &str, shown: &str) -> CustomBlock {
        CustomBlock {
            name: name.into(),
            display_name: shown.into(),
            texture: png(16, [150, 20, 40, 255]),
            top: None,
            bottom: None,
            front: None,
            back: None,
            left: None,
            right: None,
            material: BlockMaterial::Stone,
            hardness: 1.5,
            blast_resistance: 6.0,
            light: 0,
            needs: ToolLevel::Hand,
            drops: BlockDrops::Itself,
            turns: BlockTurn::Fixed,
            emits_redstone: false,
            fireproof: false,
            look: BlockLook::Solid,
            model: None,
            shape: BlockShape::Cube,
            holds: None,
            keeps_data: false,
            plant: None,
            growth: None,
            properties: Vec::new(),
            waterlogs: false,
            item_texture: None,
            redstone_only: false,
            moves: None,
            sapling: None,
            decays: false,
            item_traits: None,
            fluid: None,
            climbable: false,
            sounds: None,
            places: Vec::new(),
            seats: Vec::new(),
        }
    }

    fn by_turn(customs: &[Custom], name: &str) -> blocks::Turn {
        customs.iter().find(|c| c.name == name).unwrap().turn
    }

    fn drop_of(item: &str, min: u8, max: u8) -> BlockDrops {
        BlockDrops::Items(crate::plugin::BlockDrop { item: item.into(), min, max, chance: None })
    }

    /// The blocks that stand in for leaves in a storm are in both packs, coloured as the real ones, and
    /// are offered to nobody.
    #[test]
    fn leaves_of_a_storm_are_blocks_nobody_has() {
        let stone = Declared { blocks: vec![("a".into(), block("rock", "Rock")), ("a".into(), block("storm_in_oak_leaves", "Mine"))], ..Default::default() };
        let mut checked = check(stone);
        assert_eq!(checked.blocks.len(), 1, "that name is Flint's");
        let leaves = Arc::new(crate::plugin::leaves::tests::made(true));
        checked.blocks.extend(leaves.blocks());
        checked.leaves = Some(leaves);
        let customs = checked.customs();
        let reg = Registry::build(checked, 1000).unwrap();
        assert_eq!((reg.blocks.len(), customs.len()), (15, 15));
        assert_eq!(reg.categories.iter().map(|c| c.items.len()).sum::<usize>(), 1);
        let own = |name: &str| reg.blocks.iter().position(|b| b.id == format!("flint:storm_in_{name}")).unwrap();
        for (name, tint) in [("birch_leaves", "birch_foliage"), ("oak_leaves", "default_foliage"), ("cherry_leaves", "none")] {
            let b = &reg.blocks[own(name)];
            assert!(b.drops.is_empty() && b.drawn[0].render == "alpha_test_to_opaque");
            let told = format!("{:?}", crate::bedrock::custom_blocks::definition(b, own(name)));
            assert!(told.contains(&format!("\"{tint}\"")), "{told}");
        }
        let java = super::super::zip::read(&reg.java.zip);
        let model = parsed(&java, "assets/flint/models/block/storm_in_birch_leaves.json");
        assert_eq!((&model["parent"], &model["textures"]["all"]), (&"minecraft:block/leaves".into(), &"flint:block/storm_in_birch_leaves".into()));
        // One state dry and one in water carry it, and all others look as ever (but their picture moves).
        let states = parsed(&java, "assets/minecraft/blockstates/birch_leaves.json");
        let of = |model: &str| states["variants"].as_object().unwrap().values().filter(|v| v["model"] == model).count();
        assert_eq!((of("flint:block/storm_in_birch_leaves"), of("minecraft:block/birch_leaves")), (2, 26));
    }

    /// For a test in a process of its own: more blocks than Java has spare states for, and nothing
    /// else. Those with the most looks, `m:machine` and `m:window`, are the ones without, and the
    /// last ones of each other shape: `m:stairs05`, `m:wall17`, `m:pane05`, `m:slab31`...
    pub fn install_too_many() {
        // (Such a test has the blocks of its plugins alone, as a server has.)
        unsafe { std::env::set_var(crate::playtest::TOLD, "1") };
        let turned = |name: &str, look| CustomBlock { turns: BlockTurn::Horizontal, look, ..block(name, "B") };
        let mut all: Vec<CustomBlock> = (0..1322).map(|i| block(&format!("s{i:04}"), "B")).collect();
        all.extend((0..180).map(|i| CustomBlock { look: BlockLook::SeeThrough, ..block(&format!("o{i:03}"), "B") }));
        all.extend([turned("machine", BlockLook::Solid), turned("window", BlockLook::SeeThrough)]);
        let of = |name: &str, shape, n: usize| (0..n).map(|i| CustomBlock { shape, material: BlockMaterial::Wood, waterlogs: true, ..block(&format!("{name}{i:02}"), "B") }).collect::<Vec<_>>();
        for (name, shape, n) in [
            ("stairs", BlockShape::Stairs, 6),
            ("wall", BlockShape::Wall, 18),
            ("pane", BlockShape::Pane, 6),
            ("door", BlockShape::Door, 13),
            ("slab", BlockShape::Slab, 32),
            ("chain", BlockShape::Chain, 6),
        ] {
            all.extend(of(name, shape, n));
        }
        let checked = check(Declared { blocks: all.into_iter().map(|b| ("m".to_string(), b)).collect(), ..Default::default() });
        assert!(blocks::install_custom(checked.customs()) && install(Registry::build(checked, 900).unwrap()));
    }

    /// The model every test build has, `flint_test:wheel`: a disc lying flat.
    pub fn test_model() -> CustomModel {
        CustomModel {
            name: "wheel".into(),
            model: r##"{"elements": [{"from": [1, 7, 1], "to": [15, 9, 15], "faces": {"up": {"texture": "#side"}, "north": {"texture": "#rim"}}}]}"##.into(),
            textures: vec![("side".into(), png(16, [120, 120, 120, 255])), ("rim".into(), png(16, [60, 60, 60, 255]))],
            moves: None,
        }
    }

    /// The model of the block of several places every test build has: a seat over two of them and
    /// a post.
    fn bench_model() -> CustomModel {
        let faces = r##"{"up": {"texture": "#wood"}, "north": {"texture": "#wood"}, "south": {"texture": "#wood"}, "east": {"texture": "#wood"}, "west": {"texture": "#wood"}}"##;
        CustomModel {
            name: "zinc_bench".into(),
            model: format!(
                r#"{{"elements": [{{"from": [0, 0, 0], "to": [32, 8, 16], "faces": {faces}}}, {{"from": [20, 8, 4], "to": [28, 32, 12], "faces": {faces}}}]}}"#
            ),
            textures: vec![("wood".into(), png(16, [150, 110, 60, 255]))],
            moves: None,
        }
    }

    /// The content behind the plugin blocks every test build has in its block tables
    /// (`data::blocks::TEST_STONE`, `TEST_PLANKS` and `TEST_CRATE`): what a plugin
    /// `flint_test` would have declared for them, and an item of its own that the planks
    /// drop.
    pub fn test_content() -> &'static Registry {
        static R: OnceLock<Registry> = OnceLock::new();
        R.get_or_init(|| {
            let stone = CustomBlock {
                hardness: 3.0,
                blast_resistance: 9.0,
                light: 7,
                needs: ToolLevel::Iron,
                top: Some(png(16, [250, 250, 90, 255])),
                ..block("glow_stone", "Glow Stone")
            };
            let planks = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                drops: drop_of("flint_test:shard", 2, 2),
                ..block("planks", "Odd Planks")
            };
            let krate = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.5,
                blast_resistance: 3.0,
                front: Some(png(16, [40, 30, 20, 255])),
                turns: BlockTurn::Facing,
                emits_redstone: true,
                ..block("crate", "Crate")
            };
            let shaft = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                turns: BlockTurn::Axis,
                look: BlockLook::Unseen,
                ..block("shaft", "Shaft")
            };
            let window = CustomBlock {
                texture: png(16, [200, 200, 220, 0]),
                material: BlockMaterial::Metal,
                hardness: 5.0,
                look: BlockLook::SeeThrough,
                waterlogs: true,
                ..block("window", "Window")
            };
            // A thin rod drawn with a model of the plugin's, whatever way it lies.
            let axle = CustomBlock {
                material: BlockMaterial::Metal,
                hardness: 2.0,
                blast_resistance: 3.0,
                turns: BlockTurn::Axis,
                model: Some("wheel".into()),
                shape: BlockShape::Rod,
                waterlogs: true,
                ..block("axle", "Axle")
            };
            // Half a block high, with pictures of its own on it and a front.
            let step = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                front: Some(png(16, [40, 30, 20, 255])),
                turns: BlockTurn::Horizontal,
                shape: BlockShape::Slab,
                ..block("step", "Step")
            };
            // A plant that grows, on sand too: its item is a picture of its seeds, a half grown
            // one drops nothing and a ripe one a harvest.
            let drop = |item: &str, n: u8| BlockDrop { item: item.into(), min: n, max: n, chance: None };
            let herb = CustomBlock {
                hardness: 7.0,
                plant: Some(crate::plugin::PlantSpec {
                    grows_on: vec!["minecraft:sand".into(), "#minecraft:supports_vegetation".into()],
                    replaceable: false,
                    tall: false,
                    bone_meal: None,
                }),
                item_texture: Some(png(16, [90, 60, 20, 255])),
                growth: Some(crate::plugin::BlockGrowth { property: "age".into(), one_in: 2, light: 9, bone_meal: true }),
                properties: vec![BlockProperty {
                    name: "age".into(),
                    values: vec![
                        value("0"),
                        BlockValue { texture: Some(png(16, [40, 200, 40, 0])), drops: Some(Vec::new()), ..value("1") },
                        BlockValue {
                            texture: Some(png(16, [200, 40, 40, 0])),
                            drops: Some(vec![drop("flint_test:shard", 3), drop("flint_test:herb", 1)]),
                            ..value("2")
                        },
                    ],
                }],
                ..block("herb", "Herb")
            };
            // Two rows of slots that open: hoppers fill the upper one and empty the lower one.
            let bin = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                front: Some(png(16, [90, 60, 30, 255])),
                turns: BlockTurn::Horizontal,
                holds: Some(BlockHolds { slots: 18, opens: true, takes: Some((0..9).collect()), gives: Some((9..18).collect()) }),
                properties: vec![BlockProperty {
                    name: "lit".into(),
                    values: vec![value("false"), BlockValue { front: Some(png(16, [250, 180, 60, 255])), light: Some(9), ..value("true") }],
                }],
                ..block("wood_bin", "Wood Bin")
            };
            // A slab and stairs as vanilla's are, the slab with a picture of its own on top.
            let yard_slab = CustomBlock { shape: BlockShape::Halves, top: Some(png(16, [90, 90, 90, 255])), ..block("yard_slab", "Yard Slab") };
            let yard_stairs = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                shape: BlockShape::Stairs,
                ..block("yard_stairs", "Yard Stairs")
            };
            // A wooden door, a fence gate, and a trapdoor that only redstone opens.
            let wooden = |b: CustomBlock| CustomBlock { material: BlockMaterial::Wood, hardness: 3.0, blast_resistance: 3.0, ..b };
            let yard_door = wooden(CustomBlock { shape: BlockShape::Door, top: Some(png(16, [120, 80, 40, 90])), ..block("yard_door", "Yard Door") });
            let yard_gate = wooden(CustomBlock { shape: BlockShape::Gate, ..block("yard_gate", "Yard Gate") });
            let yard_hatch = CustomBlock {
                material: BlockMaterial::Metal,
                hardness: 5.0,
                shape: BlockShape::Trapdoor,
                redstone_only: true,
                ..block("yard_hatch", "Yard Hatch")
            };
            let shard = CustomItem { max_stack: 16, ..item("shard", "Shard") };
            // A wooden fence, a wall, and a metal pane with an edge of another picture.
            let yard_fence = CustomBlock { hardness: 2.0, shape: BlockShape::Fence, ..wooden(block("yard_fence", "Yard Fence")) };
            let yard_wall = CustomBlock { shape: BlockShape::Wall, ..block("yard_wall", "Yard Wall") };
            let yard_pane = CustomBlock {
                material: BlockMaterial::Metal,
                hardness: 1.0,
                shape: BlockShape::Pane,
                texture: png(16, [200, 220, 240, 0]),
                top: Some(png(16, [120, 130, 140, 255])),
                ..block("yard_pane", "Yard Pane")
            };
            // What lies flat: a pad that turns, plates and rails, each with its other picture.
            let flat = |name: &str, shown: &str, shape| CustomBlock {
                shape,
                look: BlockLook::SeeThrough,
                hardness: 0.5,
                blast_resistance: 0.5,
                top: Some(png(16, [250, 90, 60, 255])),
                ..block(name, shown)
            };
            let yard_pad = CustomBlock { material: BlockMaterial::Wool, turns: BlockTurn::Horizontal, top: None, ..flat("yard_pad", "Yard Pad", BlockShape::Thin) };
            let yard_plate = flat("yard_plate", "Yard Plate", BlockShape::MobPlate);
            let yard_scale = CustomBlock { material: BlockMaterial::Metal, ..flat("yard_scale", "Yard Scale", BlockShape::CountingPlate) };
            let yard_rail = flat("yard_rail", "Yard Rail", BlockShape::Rail);
            let yard_booster = flat("yard_rail_booster", "Yard Booster", BlockShape::PoweredRail);
            let yard_detector = flat("yard_rail_detector", "Yard Detector", BlockShape::DetectorRail);
            // What hangs: a ladder, a chain one climbs on, a lantern that is dimmer than any of the game's
            // and sounds its own way, and a board with two values.
            let hung = |name: &str, shown: &str, shape| CustomBlock { shape, hardness: 0.5, blast_resistance: 0.5, ..block(name, shown) };
            let yard_ladder = CustomBlock { shape: BlockShape::Ladder, hardness: 0.5, blast_resistance: 0.5, ..wooden(block("yard_ladder", "Yard Ladder")) };
            let yard_chain = CustomBlock { material: BlockMaterial::Metal, climbable: true, ..hung("yard_chain", "Yard Chain", BlockShape::Chain) };
            let yard_lantern = CustomBlock {
                material: BlockMaterial::Metal,
                light: 4,
                sounds: Some(crate::plugin::BlockSounds {
                    breaks: Some("flint_test:clink".into()),
                    places: None,
                    hits: Some(String::new()),
                    steps: None,
                    falls: Some("minecraft:block.bell.use".into()),
                    volume: 0.5,
                    pitch: 1.2,
                }),
                ..hung("yard_lantern", "Yard Lantern", BlockShape::Lantern)
            };
            let shows = |name: &str, light| BlockValue { light: Some(light), ..value(name) };
            let yard_panel = CustomBlock {
                waterlogs: true,
                front: Some(png(16, [250, 90, 60, 255])),
                properties: vec![BlockProperty { name: "shows".into(), values: vec![shows("low", 0), shows("high", 6)] }],
                ..hung("yard_panel", "Yard Panel", BlockShape::Panel)
            };
            let yard = [yard_slab, yard_stairs, yard_door, yard_gate, yard_hatch, yard_fence, yard_wall, yard_pane];
            let yard = yard.into_iter().chain([yard_pad, yard_plate, yard_scale, yard_rail, yard_booster, yard_detector]);
            // What is fixed to floors, walls and ceilings: a wooden button, a lever with a foot of its own
            // and a torch that can be out.
            let yard_button = CustomBlock { shape: BlockShape::Button, hardness: 0.5, blast_resistance: 0.5, ..wooden(block("yard_button", "Yard Button")) };
            let yard_lever = CustomBlock { top: Some(png(16, [120, 120, 120, 255])), ..hung("yard_lever", "Yard Lever", BlockShape::Lever) };
            let yard_torch = CustomBlock {
                shape: BlockShape::Torch,
                hardness: 0.0,
                blast_resistance: 0.0,
                properties: vec![BlockProperty {
                    name: "lit".into(),
                    values: vec![shows("true", 12), BlockValue { texture: Some(png(16, [60, 60, 60, 0])), light: Some(0), ..value("false") }],
                }],
                ..wooden(block("yard_torch", "Yard Torch"))
            };
            // A bed, blue at the feet and white at the pillow, whose form Flint makes.
            let yard_bed = CustomBlock {
                material: BlockMaterial::Wood,
                texture: png(16, [50, 56, 160, 255]),
                top: Some(png(16, [240, 240, 240, 255])),
                hardness: 0.2,
                blast_resistance: 0.2,
                ..hung("yard_bed", "Yard Bed", BlockShape::Bed)
            };
            let yard = yard.chain([yard_ladder, yard_chain, yard_lantern, yard_panel, yard_button, yard_lever, yard_torch, yard_bed]);
            // Leaves, some of which drop a shard, and a sapling that turns into the game's trees.
            let leaves = CustomBlock {
                material: BlockMaterial::Leaves,
                hardness: 0.2,
                blast_resistance: 0.2,
                look: BlockLook::SeeThrough,
                drops: drop_of("flint_test:shard", 1, 1),
                properties: vec![BlockProperty { name: "persistent".into(), values: vec![value("false"), value("true")] }],
                decays: true,
                ..block("yew_leaves", "Yew Leaves")
            };
            let tree = |id: &str| vec![(PluginTree::Feature(id.into()), 1)];
            let sapling = CustomBlock {
                plant: Some(crate::plugin::PlantSpec { grows_on: Vec::new(), replaceable: false, tall: false, bone_meal: None }),
                sapling: Some(crate::plugin::SaplingSpec {
                    trees: tree("minecraft:birch"),
                    big_trees: tree("minecraft:mega_spruce"),
                    one_in: 3,
                    light: 9,
                    bone_meal: true,
                }),
                ..block("yew_sapling", "Yew Sapling")
            };
            let grown = |tall, replaceable, on: &[&str], does| {
                Some(crate::plugin::PlantSpec { grows_on: on.iter().map(|s| s.to_string()).collect(), replaceable, tall, bone_meal: Some(does) })
            };
            let shrub = CustomBlock {
                top: Some(png(16, [60, 160, 60, 0])),
                plant: grown(true, false, &["minecraft:sand", "#minecraft:dirt"], PlantBoneMeal::Another),
                ..block("yew_shrub", "Yew Shrub")
            };
            let sprout = CustomBlock { plant: grown(false, true, &[], PlantBoneMeal::Into("flint_test:yew_shrub".into())), ..block("yew_sprout", "Yew Sprout") };
            let vine = CustomBlock { climbable: true, plant: grown(false, false, &["#minecraft:leaves", blocks::TEST_VINE], PlantBoneMeal::Another).map(|p| crate::plugin::PlantSpec { bone_meal: None, ..p }), ..block("yew_vine", "Yew Vine") };
            // Two liquids: a thick one that hardens, and a thin one that shines and renews itself.
            let flows = |pace, reach, renews, hardens: &[(&str, &str)]| {
                let hardens = hardens.iter().map(|(with, makes)| crate::plugin::FluidMeeting { with: with.to_string(), makes: makes.to_string() }).collect();
                Some(crate::plugin::FluidSpec { pace, reach, renews, hardens, bucket_name: None })
            };
            let hard = [("minecraft:lava", "minecraft:sandstone"), (blocks::TEST_BRINE, "minecraft:clay")];
            let yolk = CustomBlock { fluid: flows(10, 3, false, &hard), ..block("yolk", "Yolk") };
            let zest = CustomBlock { fluid: flows(5, 5, true, &[]), light: 7, top: Some(png(16, [250, 250, 90, 255])), ..block("zest", "Zest") };
            // Two places wide, with a post on the second of them.
            let bench = CustomBlock {
                material: BlockMaterial::Wood,
                hardness: 2.0,
                blast_resistance: 3.0,
                turns: BlockTurn::Horizontal,
                model: Some("zinc_bench".into()),
                places: vec![(1, 0, 0), (1, 1, 0)],
                seats: [(0.5, 0.0), (1.5, 90.0)].map(|(x, turned)| BlockSeat { at: Vec3 { x, y: 0.5, z: 0.5 }, turned }).to_vec(),
                keeps_data: true,
                waterlogs: true,
                properties: vec![BlockProperty { name: "used".into(), values: vec![value("false"), value("true")] }],
                ..block("zinc_bench", "Zinc Bench")
            };
            let blocks = [planks, stone, krate, window, shaft, step, axle, herb, bin].into_iter().chain(yard).chain([leaves, sapling, shrub, sprout, vine, yolk, zest, bench]);
            let declared = Declared {
                skins: vec![("flint_test".into(), crate::plugin::CustomSkin { name: "keeper".into(), picture: png(64, [120, 80, 40, 255]), slim: true })],
                player_animations: vec![(
                    "flint_test".into(),
                    crate::plugin::PlayerAnimations {
                        file: r#"{"animations":{
                            "bow":{"animation_length":0.25,"bones":{"waist":{"rotation":{"0.0":[0,0,0],"0.1":[40,0,0]}}}},
                            "guard":{"loop":true,"bones":{"leftArm":{"rotation":[-90,0,0]}}}
                        }}"#
                        .into(),
                        instead: vec![],
                    },
                )],
                items: vec![("flint_test".into(), shard)],
                blocks: blocks.map(|b| ("flint_test".to_string(), b)).collect(),
                icons: Vec::new(),
                recipes: Vec::new(),
                loot: Vec::new(),
                models: vec![("flint_test".into(), test_model()), ("flint_test".into(), bench_model())],
                ..Default::default()
            };
            Registry::build(check(declared), 900).expect("test content")
        })
    }

    /// While this lives, the thread it was made on has `test_content` as the server's
    /// content: its sims place, drop and pick the test blocks as a server with that
    /// plugin would.
    pub struct InTest(());

    impl Drop for InTest {
        fn drop(&mut self) {
            IN_TEST.with(|t| t.set(None));
        }
    }

    pub fn with_test_blocks() -> InTest {
        IN_TEST.with(|t| t.set(Some(test_content())));
        InTest(())
    }

    /// The same with nothing but pictures on the screen (`plugin::pictures`).
    pub fn with_pictures() -> InTest {
        with_content(Registry::build(check(Declared { pictures: true, ..Default::default() }), 900).expect("pictures are content"))
    }

    /// The same with an icon `gems:coin`.
    pub fn with_coin() -> InTest {
        let coin = CustomIcon { name: "coin".into(), texture: png(16, [230, 190, 40, 255]) };
        with_content(Registry::build(check(Declared { icons: vec![("gems".into(), coin)], ..Default::default() }), 900).expect("an icon is content"))
    }

    /// The same with content of the test's own (kept for the rest of the run). Only for
    /// tests without a world: the block tables still hold the test blocks.
    pub fn with_content(reg: Registry) -> InTest {
        IN_TEST.with(|t| t.set(Some(Box::leak(Box::new(reg)))));
        InTest(())
    }

    pub fn item(name: &str, shown: &str) -> CustomItem {
        CustomItem {
            name: name.into(),
            display_name: shown.into(),
            texture: png(16, [200, 30, 60, 255]),
            max_stack: 64,
            handheld: false,
            glint: false,
            behaviour: crate::plugin::ItemBehaviour::Plain,
            repaired_by: None,
            enchanting: None,
            in_hand: None,
            traits: None,
            song: None,
        }
    }

    #[test]
    fn a_block_that_burns_has_an_item_of_its_own_on_bedrock() {
        use crate::plugin::{ItemTraits, Leftover, Rarity};
        let none = ItemTraits { description: Vec::new(), rarity: Rarity::Common, burns: 0, composts: 0.0, leaves: Leftover::Nothing, leaves_eaten: None, fireproof: false };
        let with = |name: &str, traits: Option<ItemTraits>| ("gems".to_string(), CustomBlock { item_traits: traits, ..block(name, name) });
        let blocks = vec![
            with("bricks", Some(ItemTraits { description: vec!["Of ruby".into()], ..none.clone() })),
            with("planks", Some(ItemTraits { burns: 300, ..none.clone() })),
            with("stone", None),
            with("wrong", Some(ItemTraits { composts: 2.0, ..none })),
        ];
        let reg = Registry::build(check(Declared { blocks, ..Default::default() }), 900).unwrap();
        let of = |id: &str| reg.item(id).map(|it| (it.is_of_block(), it.bedrock_id, it.icon.as_str()));
        // (What a tooltip says goes with each stack.)
        assert_eq!(of("gems:bricks"), Some((true, block_item_id(0), "")));
        assert_eq!(of("gems:planks"), Some((false, 901, "")));
        assert_eq!(of("gems:stone"), Some((true, block_item_id(2), "")));
        assert_eq!(of("gems:wrong"), None, "refused");
        let fuel = |id: &str| reg.item(id).unwrap().uses.as_ref().map(|u| u.info.fuel);
        assert_eq!((fuel("gems:planks"), fuel("gems:bricks"), fuel("gems:stone")), (Some([300, 150]), Some([0, 0]), None));
    }

    #[test]
    fn models_go_into_both_packs() {
        let reg = test_content();
        let wheel = reg.model("flint_test:wheel").expect("the test model");
        assert_eq!((wheel.rid, wheel.keys.clone()), (4096, vec!["side".to_string(), "rim".to_string()]));
        assert!(reg.model("flint_test:cog").is_none());
        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(
            parsed(&java, "assets/flint_test/items/model/wheel.json"),
            serde_json::json!({ "model": { "type": "minecraft:model", "model": "flint_test:model/wheel" } })
        );
        let model = parsed(&java, "assets/flint_test/models/model/wheel.json");
        assert_eq!(model["textures"]["side"], "flint_test:block/model/wheel/side");
        assert_eq!(model["elements"][0]["faces"]["north"]["texture"], "#rim");
        assert_eq!(file(&java, "assets/flint_test/textures/block/model/wheel/rim.png"), png(16, [60, 60, 60, 255]));
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let entity = parsed(&bedrock, "entity/flint_flint_test_wheel.entity.json");
        assert_eq!(entity["minecraft:client_entity"]["description"]["identifier"], "flint_test:wheel");
        let geo = parsed(&bedrock, "models/entity/flint_flint_test_wheel.geo.json");
        assert_eq!(geo["minecraft:geometry"][0]["description"]["texture_height"], 32);
        assert!(bedrock.iter().any(|(n, _)| n == "textures/entity/flint/flint_test_wheel.png"));
        assert!(bedrock.iter().any(|(n, _)| n == "animations/flint_model.animation.json"));
    }

    fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
        &files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} is not in the pack")).1
    }

    fn parsed(files: &[(String, Vec<u8>)], name: &str) -> serde_json::Value {
        serde_json::from_slice(file(files, name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn an_item_is_held_the_way_it_says() {
        use crate::plugin::{InHand, ItemBehaviour, ToolKind, ToolSpec, ToolTier};
        let sword = ToolSpec {
            kind: ToolKind::Sword,
            tier: ToolTier::Iron,
            durability: None,
            attack_damage: None,
            attack_speed: None,
            swing: None,
        };
        let big = |texture| CustomItem {
            behaviour: ItemBehaviour::Tool(sword.clone()),
            in_hand: Some(InHand {
                texture,
                size: 2.0,
                grip: 0.1,
                lean: 0.0,
            }),
            ..item("claymore", "Claymore")
        };
        let reg = build(
            vec![
                ("gems".to_string(), big(Some(png(32, [9, 9, 9, 255])))),
                ("gold".to_string(), big(None)),
            ],
            900,
        )
        .expect("content");
        let java = super::super::zip::read(&reg.java.zip);
        let model = &parsed(&java, "assets/gems/items/claymore.json")["model"];
        assert_eq!(model["cases"][0]["model"]["model"], "gems:item/claymore");
        assert_eq!(model["fallback"]["model"], "gems:item/hand/claymore");
        let held = parsed(&java, "assets/gems/models/item/hand/claymore.json");
        assert_eq!(
            (held["parent"].as_str(), held["textures"]["layer0"].as_str()),
            (
                Some("minecraft:item/handheld"),
                Some("gems:item/hand/claymore")
            )
        );
        assert!(
            held["display"]["thirdperson_righthand"]["scale"][0]
                .as_f64()
                .unwrap()
                > 1.6
        );
        assert_eq!(
            parsed(&java, "assets/gold/models/item/hand/claymore.json")["textures"]["layer0"],
            "gold:item/claymore"
        );
        file(&java, "assets/gems/textures/item/hand/claymore.png");
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let hand = &parsed(&bedrock, "attachables/flint_gems_claymore.json")["minecraft:attachable"]
            ["description"];
        assert_eq!(
            (
                hand["identifier"].as_str(),
                hand["textures"]["default"].as_str()
            ),
            (
                Some("gems:claymore"),
                Some("textures/items/gems/hand/claymore")
            )
        );
        assert_eq!(
            parsed(&bedrock, "models/entity/flint_gems_claymore.geo.json")["minecraft:geometry"][0]
                ["description"]["texture_width"],
            32
        );
        let bad = CustomItem {
            in_hand: Some(InHand {
                texture: None,
                size: 9.0,
                grip: 0.1,
                lean: 0.0,
            }),
            ..item("tree", "Tree")
        };
        assert!(
            build(vec![("gems".to_string(), bad)], 900).is_none(),
            "nobody can hold that"
        );
    }

    #[test]
    fn items_become_packs_for_both_editions() {
        let wand = CustomItem { max_stack: 1, handheld: true, glint: true, ..item("wand", "Magic Wand") };
        let declared = vec![("gems".to_string(), wand), ("gems".to_string(), item("ruby", " Ruby ")), ("alpha".to_string(), item("coin", "Coin"))];
        let reg = build(declared, 900).expect("content");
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
        assert_eq!((&meta["pack"]["min_format"], &meta["pack"]["pack_format"]), (&15.into(), &15.into()));
        assert_eq!(meta["pack"]["max_format"], crate::java::RESOURCE_PACK_FORMAT);
        assert_eq!(parsed(&java, "assets/gems/items/ruby.json")["model"], serde_json::json!({ "type": "minecraft:model", "model": "gems:item/ruby" }));
        assert_eq!(
            parsed(&java, "assets/gems/models/item/ruby.json"),
            serde_json::json!({ "parent": "minecraft:item/generated", "textures": { "layer0": "gems:item/ruby" } })
        );
        assert_eq!(parsed(&java, "assets/gems/models/item/wand.json")["parent"], "minecraft:item/handheld");
        // Clients older than 1.21.4 find the look by a number.
        let looks = &parsed(&java, "assets/minecraft/models/item/recovery_compass.json")["overrides"];
        let ruby = looks.as_array().unwrap().iter().find(|o| o["model"] == "gems:item/ruby").unwrap();
        assert_eq!(ruby["predicate"]["custom_model_data"].as_i64().map(|n| n as i32), reg.look_number("gems:ruby").map(|n| n.0));
        assert_eq!(file(&java, "assets/gems/textures/item/ruby.png"), png(16, [200, 30, 60, 255]));
        assert!(java.iter().any(|(n, _)| n == "assets/alpha/items/coin.json"));
        assert_eq!(reg.java.sha1.len(), 40);
        assert_eq!(reg.java.sha1, Sha1::digest(reg.java.zip.read().unwrap()).iter().map(|b| format!("{b:02x}")).collect::<String>());

        // Bedrock: a manifest with the pack's ids, the icon atlas, the textures, the names.
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let manifest = parsed(&bedrock, "manifest.json");
        assert_eq!(manifest["format_version"], 2);
        assert_eq!(manifest["header"]["uuid"], reg.bedrock.id.to_string());
        assert_eq!(manifest["header"]["version"], serde_json::json!([1, 0, 0]));
        assert_eq!(manifest["modules"][0]["type"], "resources");
        assert_ne!(manifest["modules"][0]["uuid"], manifest["header"]["uuid"]);
        assert_eq!(manifest["capabilities"], serde_json::json!(["pbr"]), "players may turn Vibrant Visuals on");
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert_eq!(atlas["texture_name"], "atlas.items");
        assert_eq!(atlas["texture_data"]["flint_gems_ruby"]["textures"], "textures/items/gems/ruby");
        assert_eq!(file(&bedrock, "textures/items/gems/ruby.png"), png(16, [200, 30, 60, 255]));
        let lang = String::from_utf8(file(&bedrock, "texts/en_US.lang").to_vec()).unwrap();
        assert!(lang.contains("item.gems:ruby.name=Ruby\n") && lang.contains("item.gems:wand.name=Magic Wand\n"), "{lang}");
        assert_eq!(reg.bedrock.sha256, <[u8; 32]>::from(Sha256::digest(reg.bedrock.zip.read().unwrap())));

        // The same content gives the same packs (clients keep their copies); different
        // content gives new ones.
        let again = build(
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
        let other = build(vec![("gems".to_string(), item("ruby", "Red Ruby"))], 900).unwrap();
        assert!(!reg.same_as(&other));
        assert_ne!(reg.bedrock.id, other.bedrock.id);
    }

    /// A PNG header of this size: enough for what only looks at the size.
    fn header(w: u32, h: u32) -> Vec<u8> {
        let mut out = png(16, [0; 4]);
        out[16..20].copy_from_slice(&w.to_be_bytes());
        out[20..24].copy_from_slice(&h.to_be_bytes());
        out
    }

    #[test]
    fn shields_go_into_both_packs() {
        use crate::plugin::{ItemBehaviour, ShieldSpec};
        let spec = ShieldSpec { texture: header(64, 64), durability: Some(500), delay: 5, arc: 180, stops: 1.0, disabled: 100 };
        let shield = CustomItem { behaviour: ItemBehaviour::Shield(spec), ..item("aegis", "Aegis") };
        let reg = build(vec![("gems".to_string(), shield)], 900).expect("content");
        let it = reg.item("gems:aegis").unwrap();
        assert_eq!(it.max_stack, 1);

        // Java: flat in a slot, the shield in a hand, raised while it is used.
        let java = super::super::zip::read(&reg.java.zip);
        let shown = &parsed(&java, "assets/gems/items/aegis.json")["model"];
        assert_eq!(shown["cases"][0]["model"]["model"], "gems:item/aegis");
        assert_eq!((&shown["fallback"]["property"], &shown["fallback"]["on_true"]["model"]), (&"minecraft:using_item".into(), &"gems:item/shield/aegis_up".into()));
        for model in ["shield/aegis", "shield/aegis_up"] {
            assert_eq!(parsed(&java, &format!("assets/gems/models/item/{model}.json"))["textures"]["shield"], "gems:item/shield/aegis");
        }
        assert_eq!(file(&java, "assets/gems/textures/item/shield/aegis.png"), header(64, 64));
        assert_eq!(file(&java, "assets/gems/textures/item/aegis.png"), png(16, [200, 30, 60, 255]));

        // Bedrock: the game's own shield on the arm, with this picture.
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let (_, worn) = bedrock.iter().find(|(n, _)| n.starts_with("attachables/")).expect("an attachable");
        let worn: serde_json::Value = serde_json::from_slice(worn).unwrap();
        let worn = &worn["minecraft:attachable"]["description"];
        assert_eq!((&worn["identifier"], &worn["geometry"]["default"]), (&"gems:aegis".into(), &"geometry.shield".into()));
        assert_eq!(file(&bedrock, &format!("{}.png", worn["textures"]["default"].as_str().unwrap())), header(64, 64));
    }

    #[test]
    fn armour_with_a_look_of_its_own() {
        use crate::plugin::{ArmourLook, ArmourPiece, ArmourSpec, ItemBehaviour, WornLook};
        let piece = |name: &str, piece, texture, baby, shades| CustomItem {
            behaviour: ItemBehaviour::Armour(ArmourSpec {
                piece,
                look: ArmourLook::Leather,
                protection: Some(0),
                toughness: None,
                knockback_resistance: None,
                durability: None,
                worn: Some(WornLook { texture, baby }),
                view: None,
                shades,
                glides: false,
                wings: None,
            }),
            ..item(name, name)
        };
        let declared = vec![
            ("gems".to_string(), piece("mask", ArmourPiece::Helmet, header(64, 32), Some(header(64, 64)), false)),
            ("gems".to_string(), piece("jeans", ArmourPiece::Leggings, header(128, 64), None, true)),
            ("gems".to_string(), piece("square", ArmourPiece::Boots, header(64, 64), None, true)),
            ("gems".to_string(), piece("odd", ArmourPiece::Boots, header(64, 32), Some(header(64, 32)), true)),
            ("gems".to_string(), piece("none", ArmourPiece::Boots, b"no".to_vec(), None, true)),
        ];
        let reg = build(declared, 900).expect("content");
        let ids: Vec<&str> = reg.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["gems:jeans", "gems:mask"], "pictures of another shape are refused");
        let uses = |id: &str| reg.item(id).unwrap().uses.as_ref().unwrap();
        // The item names its own equipment asset, where a leather cap names leather.
        let equippable = crate::game::item::component_id("equippable").unwrap();
        let body = &uses("gems:mask").java().iter().find(|(id, _)| *id == equippable).unwrap().1;
        assert!(body.windows(10).any(|w| w == b"\x09gems:mask") && !body.windows(17).any(|w| w == b"minecraft:leather"));

        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(
            parsed(&java, "babies/assets/gems/equipment/mask.json"),
            serde_json::json!({ "layers": { "humanoid": [{ "texture": "gems:mask" }], "humanoid_baby": [{ "texture": "gems:mask" }] } })
        );
        assert_eq!(parsed(&java, "assets/gems/equipment/mask.json"), serde_json::json!({ "layers": { "humanoid": [{ "texture": "gems:mask" }] } }), "older games");
        assert_eq!(parsed(&java, "assets/gems/equipment/jeans.json"), serde_json::json!({ "layers": { "humanoid_leggings": [{ "texture": "gems:jeans" }] } }));
        assert_eq!(file(&java, "assets/gems/textures/entity/equipment/humanoid/mask.png"), header(64, 32));
        assert_eq!(file(&java, "assets/gems/textures/entity/equipment/humanoid_baby/mask.png"), header(64, 64));
        assert_eq!(file(&java, "assets/gems/textures/entity/equipment/humanoid_leggings/jeans.png"), header(128, 64));
        // Its icon shows a trim in the material's colour, with the picture the game has for its own.
        let mask = &parsed(&java, "assets/gems/items/mask.json")["model"];
        let gold = mask["cases"].as_array().unwrap().iter().find(|c| c["when"] == "minecraft:gold").unwrap();
        assert_eq!((&mask["property"], &gold["model"]["model"]), (&"minecraft:trim_material".into(), &"gems:item/trim/mask_gold".into()));
        assert_eq!(mask["fallback"], serde_json::json!({ "type": "minecraft:model", "model": "gems:item/mask" }));
        assert_eq!(
            parsed(&java, "assets/gems/models/item/trim/mask_gold.json"),
            serde_json::json!({ "parent": "minecraft:item/generated", "textures": { "layer0": "gems:item/mask", "layer1": "minecraft:trims/items/helmet_trim_gold" } })
        );

        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let mask = &parsed(&bedrock, "attachables/flint_gems_mask.json")["minecraft:attachable"]["description"];
        assert_eq!(mask["textures"]["default"], "textures/models/armor/flint_gems_mask");
        assert_eq!(mask["geometry"]["default"], "geometry.humanoid.armor.helmet");
        assert_eq!(file(&bedrock, "textures/models/armor/flint_gems_mask.png"), header(64, 32));

        // A mask keeps no sun off; anything else on the head does.
        let (mask, jeans) = (reg.stack(reg.item("gems:mask").unwrap(), 1), reg.stack(reg.item("gems:jeans").unwrap(), 1));
        assert!(!reg.item("gems:mask").unwrap().behaviour.contains("texture"));
        let _content = with_content(reg);
        assert!(!super::super::item_uses::shades(&mask) && super::super::item_uses::shades(&jeans));
        assert!(super::super::item_uses::shades(&ItemStack::new(items::item_id("stone").unwrap(), 1)));
    }

    #[test]
    fn a_helmet_one_looks_through() {
        use crate::plugin::{ArmourLook, ArmourPiece, ArmourSpec, ItemBehaviour};
        let piece = |name: &str, piece, view: Vec<u8>| CustomItem {
            behaviour: ItemBehaviour::Armour(ArmourSpec {
                piece,
                look: ArmourLook::Copper,
                protection: None,
                toughness: None,
                knockback_resistance: None,
                durability: None,
                worn: None,
                view: Some(view),
                shades: true,
                glides: false,
                wings: None,
            }),
            ..item(name, name)
        };
        let declared = vec![
            ("gems".to_string(), piece("goggles", ArmourPiece::Helmet, header(320, 180))),
            ("gems".to_string(), piece("bowl", ArmourPiece::Helmet, header(640, 360))),
            ("gems".to_string(), piece("square", ArmourPiece::Helmet, header(256, 256))),
            ("gems".to_string(), piece("boots", ArmourPiece::Boots, header(320, 180))),
        ];
        let mut checked = check(Declared { items: declared, ..Default::default() });
        checked.looks_of_players = Some(serde_json::json!({ "minecraft:client_entity": { "description": {
            "materials": {}, "textures": {}, "geometry": {}, "render_controllers": [{ "a": "b" }]
        } } }));
        let reg = Registry::build(checked, 900).expect("content");
        assert_eq!(reg.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["gems:bowl", "gems:goggles"], "helmets with a picture of a screen's shape");
        assert!(reg.views_on_bedrock && !reg.own_body_on_bedrock);
        let goggles = reg.item("gems:goggles").unwrap();
        assert!(goggles.behaviour.contains("a view of its own") && goggles.behaviour.len() < 500);

        // Java: the game's own way.
        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(file(&java, "assets/gems/textures/misc/view/goggles.png"), header(320, 180));
        let equippable = crate::game::item::component_id("equippable").unwrap();
        let body = &goggles.uses.as_ref().unwrap().java().iter().find(|(id, _)| *id == equippable).unwrap().1;
        let named = b"\x01\x16gems:misc/view/goggles";
        assert!(body.windows(named.len()).any(|w| w == named));

        // Bedrock: a plate before the eyes, with the pictures in the order the server counts them in.
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let looks = &parsed(&bedrock, "entity/player.entity.json")["minecraft:client_entity"]["description"];
        assert_eq!(looks["textures"]["flint_view_1"], "textures/flint/view/flint_gems_goggles");
        assert_eq!(file(&bedrock, "textures/flint/view/flint_gems_goggles.png"), header(320, 180));
        let made = parsed(&bedrock, "textures/flint/view/flint_gems_goggles.texture_set.json");
        assert_eq!(made["minecraft:texture_set"]["color"], "flint_gems_goggles");
        assert!(looks["render_controllers"][1]["controller.render.flint_helmet_view"].as_str().unwrap().contains("v.is_first_person"));
        let (worn, bare) = (reg.stack(goggles, 1), ItemStack::new(items::item_id("stone").unwrap(), 1));
        let _content = with_content(reg);
        assert_eq!([worn, bare, ItemStack::EMPTY].map(|s| super::super::helmet_view::seen_through(|_| &s, 0)), [2, 0, 0]);
    }

    #[test]
    fn a_held_item_goes_through_its_pictures() {
        use crate::net::buf::Put;
        use crate::plugin::{HeldPose, HeldSpec, HeldStage, ItemBehaviour};
        let held = |name: &str, pose, after: &[u32]| CustomItem {
            behaviour: ItemBehaviour::Held(HeldSpec {
                pose,
                lasts: None,
                speed: 0.2,
                stages: after.iter().map(|&after| HeldStage { after, texture: png(16, [after as u8, 0, 0, 255]) }).collect(),
                durability: None,
            }),
            ..item(name, name)
        };
        let declared = vec![
            ("gems".to_string(), held("bow", HeldPose::Bow, &[0, 13])),
            ("gems".to_string(), held("horn", HeldPose::Still, &[])),
            ("gems".to_string(), held("back", HeldPose::Bow, &[13, 5])),
            ("gems".to_string(), held("many", HeldPose::Bow, &[0, 1, 2, 3, 4, 5, 6, 7, 8])),
        ];
        let reg = build(declared, 900).expect("content");
        assert_eq!(reg.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["gems:bow", "gems:horn"]);
        assert!(!reg.items[0].behaviour.contains("137"), "the pictures are not in the text: {}", reg.items[0].behaviour);
        let java = super::super::zip::read(&reg.java.zip);
        let model = |m: &str| serde_json::json!({ "type": "minecraft:model", "model": m });
        assert_eq!(
            parsed(&java, "assets/gems/items/bow.json")["model"],
            serde_json::json!({
                "type": "minecraft:condition",
                "property": "minecraft:using_item",
                "on_false": model("gems:item/bow"),
                "on_true": {
                    "type": "minecraft:range_dispatch",
                    "property": "minecraft:use_duration",
                    "entries": [
                        { "threshold": 0.0, "model": model("gems:item/held/bow_0") },
                        { "threshold": 13.0, "model": model("gems:item/held/bow_1") },
                    ],
                    "fallback": model("gems:item/bow"),
                },
            })
        );
        assert_eq!(
            parsed(&java, "assets/gems/models/item/held/bow_1.json"),
            serde_json::json!({ "parent": "minecraft:item/bow", "textures": { "layer0": "gems:item/held/bow_1" } })
        );
        assert_eq!(parsed(&java, "assets/gems/models/item/bow.json")["parent"], "minecraft:item/bow");
        assert_eq!(file(&java, "assets/gems/textures/item/held/bow_1.png"), png(16, [13, 0, 0, 255]));
        assert_eq!(parsed(&java, "assets/gems/items/horn.json")["model"], model("gems:item/horn"));

        // What clients are told about it does not come back as the stack's own.
        let (bow, horn) = (reg.stack(&reg.items[0], 1), reg.stack(&reg.items[1], 1));
        let _content = with_content(reg);
        let mut wire = Vec::new();
        bow.write_java(&mut wire);
        let mut sent = ItemStack::read_java(&mut crate::net::buf::Reader::new(&wire)).unwrap();
        assert_eq!(sent.component("use_cooldown").and_then(Tag::as_compound).and_then(|c| c.str("cooldown_group")), Some("gems:bow"));
        assert!(sent.component("consumable").is_some() && sent.component("use_effects").is_some());
        // (A creative player sends stacks with the length of each component.)
        sent.set_component("max_stack_size", Tag::Int(7));
        let mut back = Vec::new();
        let comps = &sent.components.as_ref().unwrap().0;
        [1, sent.id as i32, comps.len() as i32, 0].iter().for_each(|n| back.var(*n));
        for (k, v) in comps {
            let (name, mut body) = (k.strip_prefix("minecraft:").unwrap(), Vec::new());
            assert!(crate::game::item::encode_component(name, v, &mut body));
            back.var(crate::game::item::component_id(name).unwrap() as i32);
            back.var(body.len() as i32);
            back.extend(body);
        }
        let back = ItemStack::read_java_untrusted(&mut crate::net::buf::Reader::new(&back)).unwrap();
        let mut want = bow.clone();
        want.set_component("max_stack_size", Tag::Int(7));
        assert_eq!(back.to_nbt(), want.to_nbt());

        // Each has a cooldown of its own, apart from the vanilla item they are made of.
        let compass = ItemStack::new(bow.id, 1);
        let keys = [bow.cooldown_group(), horn.cooldown_group(), compass.cooldown_group()];
        assert_eq!(keys.clone().map(|k| cooldown_id(&k)), ["gems:bow", "gems:horn", "minecraft:recovery_compass"]);
        assert_eq!(["gems:bow", "shield", "chorus_fruit"].map(bedrock_cooldown_id), ["gems:bow", "minecraft:shield", "minecraft:chorusfruit"]);
        assert_eq!(["gems:bow", "gems:horn", "minecraft:recovery_compass"].map(|id| cooldown_named(id).unwrap()), keys);
        assert!(cooldown_named("gems:none").is_none() && cooldown_named("minecraft:air").is_none());
    }

    /// Every plugin has a category of its own in each tab it has something in, with its things
    /// in the order it declared them.
    #[test]
    fn plugins_have_categories_of_their_own() {
        let of = |plugin: &str, names: &[&str]| names.iter().map(|n| (plugin.to_string(), item(n, n))).collect::<Vec<_>>();
        let declared = Declared {
            names: vec![("zoo".into(), "Animals\nand more".into()), ("gems".into(), "gems".into())],
            items: [of("zoo", &["whip"]), of("gems", &["ruby", "amber"]), of("name-less", &["thing"])].concat(),
            blocks: vec![("gems".into(), block("ruby_block", "Block of Ruby")), ("gems".into(), block("altar", "Altar"))],
            ..Default::default()
        };
        let reg = Registry::build(check(declared), 900).expect("content");
        let seen: Vec<(Tab, &str, &str, Vec<&str>)> = reg
            .categories
            .iter()
            .map(|c| (c.tab, c.key.as_str(), c.display.as_str(), c.items.iter().map(|&i| reg.items[i].id.as_str()).collect()))
            .collect();
        assert_eq!(
            seen,
            [
                (Tab::Construction, "gems:itemGroup.name", "Gems", vec!["gems:ruby_block", "gems:altar"]),
                (Tab::Items, "zoo:itemGroup.name", "Animals and more", vec!["zoo:whip"]),
                (Tab::Items, "gems:itemGroup.name", "Gems", vec!["gems:ruby", "gems:amber"]),
                (Tab::Items, "name-less:itemGroup.name", "Name Less", vec!["name-less:thing"]),
            ]
        );
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let lang = String::from_utf8(file(&bedrock, "texts/en_US.lang").to_vec()).unwrap();
        assert_eq!(lang.matches("gems:itemGroup.name=Gems\n").count(), 1, "{lang}");
        assert!(lang.contains("zoo:itemGroup.name=Animals and more\n"), "{lang}");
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
        let reg = build(declared, 900).expect("content");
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

        assert!(build(vec![("gems".to_string(), item("Bad Name", "x"))], 900).is_none());
        assert!(build(Vec::new(), 900).is_none());
    }
    #[test]
    fn a_block_named_like_another_ones_side_keeps_its_own_picture() {
        let (red, blue) = (png(16, [200, 0, 0, 255]), png(16, [0, 0, 200, 255]));
        let crate_ = CustomBlock { top: Some(red.clone()), ..block("crate", "Crate") };
        let lid = CustomBlock { texture: blue.clone(), ..block("crate_top", "Crate Top") };
        let declared = Declared { blocks: vec![("gems".into(), crate_), ("gems".into(), lid)], ..Default::default() };
        let reg = Registry::build(check(declared), 900).expect("content");

        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(parsed(&java, "assets/gems/models/block/crate.json")["textures"]["top"], "gems:block/crate-top");
        assert_eq!(file(&java, "assets/gems/textures/block/crate-top.png"), red);
        assert_eq!(file(&java, "assets/gems/textures/block/crate_top.png"), blue);

        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        for (id, side, want) in [("gems:crate", 1, &red), ("gems:crate_top", 0, &blue), ("gems:crate_top", 1, &blue)] {
            let key = &reg.block(id).unwrap().drawn[0].textures[side];
            let path = terrain["texture_data"][key]["textures"].as_str().unwrap();
            assert_eq!(&file(&bedrock, &format!("{path}.png")), want, "{id}");
        }
        for pack in [&java, &bedrock] {
            let names: std::collections::HashSet<&String> = pack.iter().map(|(name, _)| name).collect();
            assert_eq!(names.len(), pack.len(), "a file is there twice");
        }
    }

    #[test]
    fn blocks_become_packs_for_both_editions() {
        let ruby = CustomBlock { top: Some(png(16, [255, 0, 0, 255])), material: BlockMaterial::Metal, ..block("ruby_block", "Block of Ruby") };
        let ore = CustomBlock { bottom: Some(png(16, [9, 9, 9, 255])), ..block("ore", "Ruby Ore") };
        let declared = Declared {
            items: vec![("gems".into(), item("ruby", "Ruby"))],
            blocks: vec![("gems".into(), ruby), ("gems".into(), ore), ("alpha".into(), block("crate", "Crate"))],
            icons: Vec::new(),
            recipes: Vec::new(),
            loot: Vec::new(),
            models: Vec::new(),
            ..Default::default()
        };
        let reg = Registry::build(check(declared), 900).expect("content");
        // blocks by id; every block has an item of the same id among the items
        let ids: Vec<&str> = reg.blocks.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["alpha:crate", "gems:ore", "gems:ruby_block"]);
        let items: Vec<(&str, i16, Option<usize>)> = reg.items.iter().map(|i| (i.id.as_str(), i.bedrock_id, i.block)).collect();
        assert_eq!(items, [("alpha:crate", -9745, Some(0)), ("gems:ore", -9746, Some(1)), ("gems:ruby", 902, None), ("gems:ruby_block", -9747, Some(2))]);
        for it in &reg.items {
            assert_eq!(reg.by_bedrock_id(it.bedrock_id).unwrap().id, it.id);
        }
        assert!([900, 901, 903, -9744, -9748, -1].iter().all(|&id| reg.by_bedrock_id(id).is_none()), "no item has these");
        for (k, b) in reg.blocks.iter().enumerate() {
            assert_eq!(reg.items[b.item].block, Some(k));
            assert_eq!(reg.items[b.item].display, b.display);
        }
        assert_eq!(reg.block("gems:ore").unwrap().display, "Ruby Ore");

        // Java: a cube model with the block's pictures, an item that shows the block, and
        // the block's model on the note block state that carries it.
        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(
            parsed(&java, "assets/alpha/models/block/crate.json"),
            serde_json::json!({ "parent": "minecraft:block/cube_all", "textures": { "all": "alpha:block/crate" } })
        );
        assert_eq!(
            parsed(&java, "assets/gems/models/block/ruby_block.json"),
            serde_json::json!({ "parent": "minecraft:block/cube_bottom_top", "textures": { "side": "gems:block/ruby_block", "top": "gems:block/ruby_block_top", "bottom": "gems:block/ruby_block" } })
        );
        assert_eq!(parsed(&java, "assets/gems/models/block/ore.json")["textures"]["bottom"], "gems:block/ore_bottom");
        assert_eq!(file(&java, "assets/gems/textures/block/ruby_block_top.png"), png(16, [255, 0, 0, 255]));
        assert_eq!(file(&java, "assets/gems/textures/block/ore.png"), png(16, [150, 20, 40, 255]));
        assert!(!java.iter().any(|(n, _)| n == "assets/gems/textures/block/ruby_block_bottom.png"));
        assert_eq!(
            parsed(&java, "assets/gems/items/ruby_block.json")["model"],
            serde_json::json!({ "type": "minecraft:model", "model": "gems:block/ruby_block" })
        );
        // Clients older than 1.21.4 find that by a number.
        let number = reg.look_number("gems:ruby_block").unwrap().0;
        let looks = &parsed(&java, "assets/minecraft/models/item/recovery_compass.json")["overrides"];
        let look = looks.as_array().unwrap().iter().find(|o| o["predicate"]["custom_model_data"] == number);
        assert_eq!(look.unwrap()["model"], "gems:block/ruby_block");
        let states = parsed(&java, "assets/minecraft/blockstates/note_block.json");
        let variants = states["variants"].as_object().unwrap();
        assert_eq!(variants.len(), 1350, "every note block state has a model");
        let models = |m: &str| variants.values().filter(|v| v["model"] == m).count();
        assert_eq!(models("minecraft:block/note_block"), 1347);
        assert_eq!((models("alpha:block/crate"), models("gems:block/ore"), models("gems:block/ruby_block")), (1, 1, 1));
        // real note blocks are sent as the harp, unpowered: those states stay note blocks
        for note in 0..25 {
            assert_eq!(variants[&format!("instrument=harp,note={note},powered=false")]["model"], "minecraft:block/note_block");
        }
        let carriers = java_blocks::carriers(bodies(&reg.blocks));
        assert_eq!(carriers.len(), 1, "leaves are left alone");
        for (k, b) in reg.blocks.iter().enumerate() {
            let on = carriers[0].variants.iter().find(|v| v.carries == Some(k)).unwrap();
            let (ns, name) = split(&b.id);
            assert_eq!(variants[&on.name]["model"], format!("{ns}:block/{name}"));
        }

        // A block that turns: one model with its front on the north, turned on each of its
        // states' carriers as vanilla turns a dispenser's (tested with the test content).
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        assert_eq!(
            parsed(&java, "assets/flint_test/models/block/crate.json"),
            serde_json::json!({
                "parent": "minecraft:block/orientable_with_bottom",
                "textures": { "side": "flint_test:block/crate", "front": "flint_test:block/crate_front", "top": "flint_test:block/crate", "bottom": "flint_test:block/crate" },
            })
        );
        assert!(java.iter().any(|(n, _)| n == "assets/flint_test/textures/block/crate_front.png"));
        let states = parsed(&java, "assets/minecraft/blockstates/note_block.json");
        let ways = plugin_states(&test.blocks);
        assert_eq!(ways.len(), 34 + 6 + 80 + 160 + 32 + 32 + 324 + (4 + 2 + 16 + 20 + 24 + 24) + 2 + 1 + 2 + 1 + 2 * 16 + 6 + 8 + 4 + 16 + 1 + 48 + 2 * 24 + 10 + 16, "those with the states of vanilla's come after the others");
        let carriers = java_blocks::carriers(bodies(&test.blocks));
        let note = carriers.iter().find(|c| c.name == java_blocks::CARRIER).unwrap();
        // (After the six states of the axle, which the note block does not carry.)
        let turned: Vec<serde_json::Value> =
            (6..12).map(|i| states["variants"][&note.variants.iter().find(|v| v.carries == Some(i)).unwrap().name].clone()).collect();
        let m = "flint_test:block/crate";
        assert_eq!(
            turned,
            [
                serde_json::json!({ "model": m }),
                serde_json::json!({ "model": m, "y": 90 }),
                serde_json::json!({ "model": m, "y": 180 }),
                serde_json::json!({ "model": m, "y": 270 }),
                serde_json::json!({ "model": m, "x": 270 }),
                serde_json::json!({ "model": m, "x": 90 }),
            ],
            "north, east, south, west, up, down"
        );
        assert_eq!(java_turn(blocks::Turn::Axis, 0), (90, 90), "a log along x");
        assert_eq!(java_turn(blocks::Turn::Axis, 2), (90, 0), "a log along z");
        assert_eq!(java_turn(blocks::Turn::Horizontal, 3), (0, 90), "a furnace facing east");

        // A block light goes through is on a leaf block's state; one that is not drawn has a
        // model of nothing there, but its item shows its pictures.
        let states = parsed(&java, "assets/minecraft/blockstates/spruce_leaves.json");
        let mut leaves: std::collections::BTreeMap<&str, usize> = Default::default();
        for v in states["variants"].as_object().unwrap().values() {
            *leaves.entry(v["model"].as_str().unwrap()).or_default() += 1;
            // (Of these only the bench turns.)
            assert!(v.as_object().unwrap().len() == 1 || v["model"] == "flint_test:block/zinc_bench", "{v}");
        }
        assert_eq!(
            leaves.into_iter().collect::<Vec<_>>(),
            [
                ("flint_test:block/unseen/shaft", 1),
                ("flint_test:block/window", 2),
                ("flint_test:block/yew_leaves", 2),
                ("flint_test:block/zinc_bench", 16),
                ("minecraft:block/spruce_leaves", 7)
            ]
        );
        assert_eq!(
            parsed(&java, "assets/flint_test/models/block/unseen/shaft.json"),
            serde_json::json!({ "textures": { "particle": "flint_test:block/shaft" } })
        );
        assert_eq!(parsed(&java, "assets/flint_test/items/shaft.json")["model"]["model"], "flint_test:block/shaft");
        assert_eq!(parsed(&java, "assets/flint_test/models/block/shaft.json")["textures"]["all"], "flint_test:block/shaft");
        // (One is of the rods that older games are shown: `earlier_pack`.)
        assert_eq!(java.iter().filter(|(n, _)| n.starts_with("assets/minecraft/blockstates/")).count(), 27);

        // Bedrock: the pictures in the block atlas, the sounds, the names.
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        assert_eq!(terrain["texture_data"][UNSEEN]["textures"], "textures/blocks/flint_unseen");
        let nothing = Image::decode_png(file(&bedrock, "textures/blocks/flint_unseen.png")).unwrap();
        assert_eq!((nothing.w, nothing.rgba.iter().max()), (16, Some(&0)));
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        assert_eq!(terrain["texture_name"], "atlas.terrain");
        let crate_block = reg.block("alpha:crate").unwrap();
        assert_eq!(crate_block.drawn[0].textures, ["flint_alpha_crate"; 7]);
        assert_eq!(terrain["texture_data"]["flint_alpha_crate"]["textures"], "textures/blocks/alpha/crate");
        let ruby = reg.block("gems:ruby_block").unwrap();
        assert_eq!(ruby.drawn[0].textures[..3], ["flint_gems_ruby_block", "flint_gems_ruby_block_top", "flint_gems_ruby_block"]);
        assert_eq!(terrain["texture_data"]["flint_gems_ruby_block_top"]["textures"], "textures/blocks/gems/ruby_block_top");
        assert_eq!(file(&bedrock, "textures/blocks/gems/ruby_block_top.png"), png(16, [255, 0, 0, 255]));
        let sounds = parsed(&bedrock, "blocks.json");
        assert_eq!(sounds["gems:ruby_block"]["sound"], "metal");
        assert_eq!(sounds["alpha:crate"]["sound"], "stone");
        let lang = String::from_utf8(file(&bedrock, "texts/en_US.lang").to_vec()).unwrap();
        assert!(lang.contains("tile.gems:ruby_block.name=Block of Ruby\n") && lang.contains("item.gems:ruby.name=Ruby\n"), "{lang}");
        assert!(!bedrock.iter().any(|(n, _)| n.contains("unseen")));
        // a block's item has no icon of its own
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert_eq!(atlas["texture_data"].as_object().unwrap().len(), 1);
        assert_eq!(reg.items[ruby.item].icon, "");
    }

    /// A block that gives light is drawn as bright as it is, like the game's own: the note block that carries it gives
    /// none. With two looks alike the darker one counts, as they share a model.
    #[test]
    fn blocks_that_give_light_look_lit_on_java() {
        let lamp = CustomBlock { light: 12, top: Some(png(16, [250, 250, 90, 255])), ..block("lamp", "Lamp") };
        let declared = Declared { blocks: vec![("gems".into(), lamp), ("gems".into(), block("stone", "Stone"))], ..Default::default() };
        let reg = Registry::build(check(declared), 900).expect("content");
        let java = super::super::zip::read(&reg.java.zip);
        let model = parsed(&java, "assets/gems/models/block/lamp.json");
        assert_eq!(model["parent"], "minecraft:block/cube_bottom_top");
        let cube = &model["elements"][0];
        assert_eq!((&cube["from"], &cube["to"]), (&serde_json::json!([0, 0, 0]), &serde_json::json!([16, 16, 16])));
        assert_eq!(cube["light_emission"], 12);
        let faces = cube["faces"].as_object().unwrap();
        assert_eq!(faces.len(), 6);
        // (Sides that nobody sees are left out, as with vanilla's own cube.)
        assert!(faces.iter().all(|(side, f)| f["cullface"] == **side && f["texture"] == format!("#{side}")), "{faces:?}");
        assert!(parsed(&java, "assets/gems/models/block/stone.json").get("elements").is_none());
    }

    /// Blocks drawn with a model of the plugin's, and blocks smaller than a cube.
    #[test]
    fn drawn_and_smaller_blocks_go_into_both_packs() {
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        // The model, with the block's own picture for its bits; its item is the same.
        let model = parsed(&java, "assets/flint_test/models/block/axle.json");
        assert_eq!(model, serde_json::json!({ "parent": "flint_test:model/wheel", "textures": { "particle": "flint_test:block/axle" } }));
        assert_eq!(parsed(&java, "assets/flint_test/models/model/wheel.json")["parent"], "minecraft:block/block");
        assert_eq!(parsed(&java, "assets/flint_test/items/axle.json")["model"]["model"], "flint_test:block/axle");
        // It is turned as a log is, on states of a waxed lightning rod; the others keep the
        // rod's own model.
        let rods = parsed(&java, "assets/minecraft/blockstates/waxed_lightning_rod.json");
        let of = |v: &str| rods["variants"][v].clone();
        let m = "flint_test:block/axle";
        assert_eq!(of("facing=up,powered=true,waterlogged=false"), serde_json::json!({ "model": m }));
        assert_eq!(of("facing=east,powered=true,waterlogged=false"), serde_json::json!({ "model": m, "x": 90, "y": 90 }));
        assert_eq!(of("facing=north,powered=true,waterlogged=false"), serde_json::json!({ "model": m, "x": 90 }));
        assert_eq!(of("facing=north,powered=true,waterlogged=true"), serde_json::json!({ "model": m, "x": 90 }), "the same in water");
        assert_eq!(of("facing=north,powered=false,waterlogged=true")["model"], "minecraft:block/lightning_rod");
        assert_eq!(of("facing=up,powered=false,waterlogged=true")["model"], "flint_test:block/fence_post/yard_fence", "one that joins nothing");
        assert_eq!(rods["variants"].as_object().unwrap().len(), 24);
        // Half a block high: its pictures on a box, turned as a furnace is, on states of a
        // sculk sensor, whose others look as they did.
        let step = parsed(&java, "assets/flint_test/models/block/step.json");
        assert_eq!(
            (step["elements"][0]["from"].clone(), step["elements"][0]["to"].clone()),
            (serde_json::json!([0.0, 0.0, 0.0]), serde_json::json!([16.0, 8.0, 16.0]))
        );
        assert_eq!(step["elements"][0]["faces"]["north"]["texture"], "#front");
        assert_eq!(
            (step["textures"]["front"].as_str(), step["textures"]["top"].as_str()),
            (Some("flint_test:block/step_front"), Some("flint_test:block/step"))
        );
        let sensors = parsed(&java, "assets/minecraft/blockstates/sculk_sensor.json");
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for v in sensors["variants"].as_object().unwrap().values() {
            *count.entry(v["model"].as_str().unwrap()).or_default() += 1;
        }
        assert_eq!(count, [("flint_test:block/step", 4), ("minecraft:block/sculk_sensor_active", 62), ("minecraft:block/sculk_sensor_inactive", 30)].into());

        // Bedrock: the geometry of each, once, and the model's pictures in the block atlas.
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        let geo = parsed(&bedrock, "models/blocks/flint_flint_test_wheel.geo.json");
        assert_eq!(geo["minecraft:geometry"][0]["description"]["identifier"], "geometry.flint_flint_test_wheel");
        assert_eq!(geo["minecraft:geometry"][0]["bones"][0]["cubes"][0]["uv"]["north"]["material_instance"], "rim");
        let geo = parsed(&bedrock, "models/blocks/flint_slab.geo.json");
        assert_eq!(geo["minecraft:geometry"][0]["bones"][0]["cubes"][0]["size"], serde_json::json!([16.0, 8.0, 16.0]));
        // (With 24 for stairs, the upper half of slabs, 8 for doors, 4 each for trapdoors and
        // gates, one each for fences, walls and panes, one each for the items of the first two, and
        // for what lies flat a sheet, two for plates and three for rails, nine for liquids, and five for a ladder,
        // a chain, a lantern in both ways and a board. And three for the places of the bench, six each for a
        // button and a lever, one for the item of the button, two for a torch and two for a bed.)
        assert_eq!(bedrock.iter().filter(|(n, _)| n.starts_with("models/blocks/")).count(), 2 + 25 + 16 + 5 + 6 + 9 + 5 + 3 + 6 + 6 + 1 + 2 + 2);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        assert_eq!(terrain["texture_data"]["flint_flint_test_wheel.rim"]["textures"], "textures/blocks/flint_test/model/wheel/rim");
        assert_eq!(file(&bedrock, "textures/blocks/flint_test/model/wheel/rim.png"), png(16, [60, 60, 60, 255]));
        assert_eq!(test.block("flint_test:axle").unwrap().drawn[0].render, "opaque");
        // The boxes the pack draws are the boxes the world has, upright and lying.
        for (id, shape) in [("axle", blocks::Shape::Rod), ("step", blocks::Shape::Slab)] {
            let def = blocks::registry().block(&format!("flint_test:{id}")).unwrap();
            let (from, to) = shape_box(shape, test.block(&def.id()).unwrap().turn);
            let real = crate::data::outlines::bounds(def.default, [0; 3]).unwrap();
            assert_eq!(real.map(|c| c as f32 * 16.0), [from[0], from[1], from[2], to[0], to[1], to[2]], "{id}");
        }
    }

    /// Of a block that takes several places Java draws all in the first and nothing in the others,
    /// and Bedrock in each what is in it. In a slot it is a picture of the model.
    #[test]
    fn a_block_of_several_places_goes_into_both_packs() {
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        let bench = blocks::registry().block(blocks::TEST_BENCH).unwrap();
        let states = parsed(&java, "assets/minecraft/blockstates/spruce_leaves.json");
        for (facing, turned) in [("north", None), ("east", Some(90)), ("south", Some(180)), ("west", Some(270))] {
            let state = bench.state(|k| (k == "facing").then_some(facing));
            let shown = &states["variants"][java_blocks::variant(blocks::registry(), java_blocks::shown(state))];
            assert_eq!((shown["model"].as_str(), shown["y"].as_u64()), (Some("flint_test:block/zinc_bench"), turned), "{facing}");
        }
        let model = parsed(&java, "assets/flint_test/models/model/zinc_bench.json");
        let reach = |to: &str| model["elements"].as_array().unwrap().iter().map(|e| e[to][0].as_f64().unwrap()).fold(0.0, f64::max);
        assert_eq!(reach("to"), 32.0, "all of it");
        assert!(!java.iter().any(|(n, _)| n.ends_with("blockstates/barrier.json")), "a barrier looks like nothing by itself");

        let b = test.block(blocks::TEST_BENCH).unwrap();
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        // (The first is the half of the seat over it, the second the other half and the lower part of
        // the post, the third the rest of the post.)
        for (part, boxes) in [vec![[16.0, 8.0, 16.0]], vec![[16.0, 8.0, 16.0], [8.0, 8.0, 8.0]], vec![[8.0, 16.0, 8.0]]].into_iter().enumerate() {
            assert_eq!(b.drawn[part].part, part);
            let id = &b.drawn[part].geometry;
            let mut all = bedrock.iter().filter(|(n, _)| n.starts_with("models/blocks/")).map(|(n, _)| parsed(&bedrock, n));
            let geo = all.find(|geo| geo["minecraft:geometry"][0]["description"]["identifier"] == **id).unwrap_or_else(|| panic!("no {id}"));
            let bones = geo["minecraft:geometry"][0]["bones"].as_array().unwrap();
            let mut sizes: Vec<_> = bones.iter().flat_map(|bone| bone["cubes"].as_array().into_iter().flatten()).map(|c| c["size"].clone()).collect();
            sizes.sort_by_key(|size| std::cmp::Reverse(size[0].as_f64().unwrap() as i32));
            assert_eq!(serde_json::json!(sizes), serde_json::json!(boxes), "{part}");
        }
        // The item: a picture on both.
        let item = &test.items[b.item];
        assert_eq!(parsed(&java, "assets/flint_test/items/zinc_bench.json")["model"]["type"], "minecraft:model");
        let picture = Image::decode_png(file(&java, "assets/flint_test/textures/item/zinc_bench.png")).unwrap();
        assert!(picture.w >= 64 && picture.rgba.chunks(4).filter(|p| p[3] == 255).count() > 500, "{}", picture.w);
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert!(!item.icon.is_empty() && atlas["texture_data"][&item.icon].is_object(), "{:?}", item.icon);
    }

    /// What the button of a form shows of a plugin's item or icon is there for both editions.
    #[test]
    fn pictures_for_buttons_are_in_both_packs() {
        let gems = Declared { items: vec![("gems".into(), item("ruby", "Ruby"))], icons: vec![("gems".into(), icon("coin", 16, 16, [255, 200, 0, 255]))], ..Default::default() };
        let gems = Registry::build(check(gems), 900).unwrap();
        for reg in [test_content(), &gems] {
            let (java, bedrock) = (super::super::zip::read(&reg.java.zip), super::super::zip::read(&reg.bedrock.zip));
            for it in &reg.items {
                let (sprite, path) = reg.slot_picture(&it.id).unwrap();
                let (ns, sprite) = sprite.split_once(':').unwrap();
                assert_eq!(file(&java, &format!("assets/{ns}/textures/{sprite}.png")), file(&bedrock, &format!("{path}.png")), "{}", it.id);
            }
            for ic in &reg.icons {
                assert!(!file(&bedrock, &format!("{}.png", reg.icon_picture(&ic.id).unwrap())).is_empty());
            }
        }
        assert_eq!(gems.slot_picture("gems:ruby").unwrap(), ("gems:item/ruby".into(), "textures/items/gems/ruby".into()));
        assert_eq!(gems.icon_picture("gems:coin").unwrap(), "textures/items/gems/icon/coin");
        assert_eq!((gems.slot_picture("gems:coin"), gems.icon_picture("gems:ruby")), (None, None));
        // A block with a model as one sees it in a slot, one without by its front.
        let test = test_content();
        let modelled = test.blocks.iter().find(|b| b.has_model() && test.items[b.item].icon.is_empty()).unwrap();
        assert!(test.slot_picture(&modelled.id).unwrap().0.contains(":item/slot/"), "{}", modelled.id);
        assert!(test.slot_picture("flint_test:crate").unwrap().0.starts_with("flint_test:block/crate"));
    }

    /// Stairs and slabs are drawn with the game's own models on Java, turned as it turns them,
    /// and with geometry for each way they stand on Bedrock.
    /// What lies flat has the game's own models with its pictures on Java, for each state that is
    /// shown as one of its own, and geometry of ours on Bedrock.
    #[test]
    fn sheets_plates_and_rails_go_into_both_packs() {
        use crate::data::blocks::{TEST_BOOSTER, TEST_DETECTOR, TEST_PAD, TEST_PLATE, TEST_RAIL, TEST_SCALE};
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        let reg = blocks::registry();
        let model = |name: &str| parsed(&java, &format!("assets/flint_test/models/block/{name}.json"));
        for (name, parent, key, top) in [
            ("yard_plate", "pressure_plate_up", "texture", ""),
            ("plate_pressed/yard_plate", "pressure_plate_down", "texture", "_top"),
            ("rail/yard_rail", "rail_flat", "rail", ""),
            ("rail_corner/yard_rail", "rail_curved", "rail", "_top"),
            ("rail_north/yard_rail", "template_rail_raised_ne", "rail", ""),
            ("rail_south_on/yard_rail_booster", "template_rail_raised_sw", "rail", "_top"),
        ] {
            let picture = format!("flint_test:block/{}{top}", split(name).1.rsplit('/').next().unwrap());
            assert_eq!(model(name), serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": { key: picture } }), "{name}");
        }
        for block in [TEST_PAD, TEST_PLATE, TEST_SCALE, TEST_RAIL, TEST_BOOSTER, TEST_DETECTOR] {
            let (def, b) = (reg.block(block).unwrap(), test.block(block).unwrap());
            for i in 0..def.state_count() as usize {
                let is = java_blocks::shown(def.base + i as u16);
                if java_blocks::is_apart(def.base + i as u16) {
                    continue;
                }
                let file = parsed(&java, &format!("assets/minecraft/blockstates/{}.json", reg.block_of(is).name));
                let of_this = |key: &str| key.split(',').all(|p| p.split_once('=').is_none_or(|(k, v)| reg.prop(is, k) == Some(v)));
                let found: Vec<_> = file["variants"].as_object().unwrap().iter().filter(|(key, _)| of_this(key)).collect();
                assert_eq!(found.len(), 1, "{block} {i}");
                let (folder, (x, y)) = match b.shape {
                    blocks::Shape::Thin => ("", java_turn(b.turn, i)),
                    shape => flats::java_model(shape, i),
                };
                let mut want = serde_json::json!({ "model": format!("flint_test:block/{folder}{}", split(block).1) });
                for (axis, turned) in [("x", x), ("y", y)] {
                    if turned != 0 {
                        want[axis] = turned.into();
                    }
                }
                assert_eq!(found[0].1, &want, "{block} {i}");
                model(&format!("{folder}{}", split(block).1));
            }
        }
        // The item of a rail is a flat picture, and those of a plate and a sheet look as they lie.
        let item = |name: &str| parsed(&java, &format!("assets/flint_test/items/{name}.json"))["model"]["model"].clone();
        assert_eq!((item("yard_plate"), item("yard_pad")), ("flint_test:block/yard_plate".into(), "flint_test:block/yard_pad".into()));
        assert_ne!(item("yard_rail"), "flint_test:block/yard_rail");
        // Bedrock: a slope is as much longer as it has to be, and leans half a right angle.
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        for name in ["flint_sheet", "flint_plate", "flint_platepressed", "flint_rail", "flint_railnorth", "flint_railsouth"] {
            let geo = parsed(&bedrock, &format!("models/blocks/{name}.geo.json"));
            assert_eq!(geo["minecraft:geometry"][0]["description"]["identifier"], format!("geometry.{name}"));
        }
        let north = parsed(&bedrock, "models/blocks/flint_railnorth.geo.json");
        let bone = &north["minecraft:geometry"][0]["bones"][0];
        assert!((bone["cubes"][0]["size"][2].as_f64().unwrap() - 16.0 * 2f64.sqrt()).abs() < 1e-3, "{bone}");
        assert!(bone.to_string().contains("45"), "{bone}");
    }

    #[test]
    fn stairs_and_slabs_go_into_both_packs() {
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        let model = |path: &str| parsed(&java, &format!("assets/flint_test/models/block/{path}.json"));
        let side = "flint_test:block/yard_stairs";
        let pictures = serde_json::json!({ "side": side, "top": side, "bottom": side });
        for (path, parent) in [("yard_stairs", "stairs"), ("inner_stairs/yard_stairs", "inner_stairs"), ("outer_stairs/yard_stairs", "outer_stairs")] {
            assert_eq!(model(path), serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": pictures }));
        }
        assert_eq!(model("slab_top/yard_slab")["parent"], "minecraft:block/slab_top");
        assert_eq!(model("double_slab/yard_slab")["textures"]["top"], "flint_test:block/yard_slab_top");
        assert_eq!(parsed(&java, "assets/flint_test/items/yard_stairs.json")["model"]["model"], side);
        // Every state of the copper stairs they borrow, as the game's `oak_stairs.json` has it.
        let stairs = parsed(&java, "assets/minecraft/blockstates/waxed_cut_copper_stairs.json")["variants"].clone();
        assert_eq!(stairs.as_object().unwrap().len(), 80);
        for (state, folder, x, y) in [
            ("facing=east,half=bottom,shape=straight", "", 0, 0),
            ("facing=north,half=bottom,shape=straight", "", 0, 270),
            ("facing=north,half=top,shape=straight", "", 180, 270),
            ("facing=east,half=bottom,shape=inner_left", "inner_stairs/", 0, 270),
            ("facing=south,half=top,shape=inner_right", "inner_stairs/", 180, 180),
            ("facing=south,half=bottom,shape=outer_left", "outer_stairs/", 0, 0),
            ("facing=north,half=top,shape=outer_right", "outer_stairs/", 180, 0),
        ] {
            let mut want = serde_json::json!({ "model": format!("flint_test:block/{folder}yard_stairs") });
            for (axis, turned) in [("x", x), ("y", y)] {
                if turned != 0 {
                    want[axis] = turned.into();
                    want["uvlock"] = true.into();
                }
            }
            for water in ["true", "false"] {
                assert_eq!(stairs[format!("{state},waterlogged={water}")], want, "{state}");
            }
        }
        let slab = parsed(&java, "assets/minecraft/blockstates/waxed_cut_copper_slab.json")["variants"].clone();
        assert_eq!(slab.as_object().unwrap().len(), 6);
        assert_eq!(slab["type=double,waterlogged=false"], serde_json::json!({ "model": "flint_test:block/double_slab/yard_slab" }));

        // Bedrock: a lower half and a step on it, whose underside is not drawn.
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        assert_eq!(test.block("flint_test:yard_stairs").unwrap().drawn[0].geometry, "geometry.flint_stairs3low");
        assert_eq!(test.block("flint_test:yard_slab").unwrap().drawn[0].geometry, "geometry.flint_slab");
        let geo = parsed(&bedrock, "models/blocks/flint_stairs3low.geo.json");
        assert_eq!(geo["minecraft:geometry"][0]["description"]["identifier"], "geometry.flint_stairs3low");
        let cubes = &geo["minecraft:geometry"][0]["bones"][0]["cubes"];
        assert_eq!((cubes[0]["origin"].clone(), cubes[0]["size"].clone()), (serde_json::json!([-8.0, 0.0, -8.0]), serde_json::json!([16.0, 8.0, 16.0])));
        assert_eq!((cubes[1]["origin"].clone(), cubes[1]["size"].clone()), (serde_json::json!([-8.0, 8.0, -8.0]), serde_json::json!([16.0, 8.0, 8.0])));
        assert!(cubes[1]["uv"].get("down").is_none() && cubes[1]["uv"].get("up").is_some());

        // Two slabs in one place drop two.
        let loot = test.loot_table("flint_test:blocks/yard_slab").unwrap();
        assert_eq!(loot["pools"].as_array().unwrap().len(), 1);
        let double = serde_json::json!({ "condition": "minecraft:block_state_property", "block": "flint_test:yard_slab", "properties": { "type": "double" } });
        let functions = loot["pools"][0]["entries"][0]["functions"].as_array().unwrap();
        assert_eq!(functions[1], serde_json::json!({ "function": "minecraft:set_count", "count": 2, "conditions": [double] }));
        assert_eq!(test.loot_table("flint_test:blocks/yard_stairs").unwrap()["pools"].as_array().unwrap().len(), 1);
    }

    /// So are doors, trapdoors and fence gates. A door's item is a flat picture.
    #[test]
    fn doors_go_into_both_packs() {
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        let json_of = |path: &str| parsed(&java, &format!("assets/flint_test/{path}.json"));
        let (door, gate, hatch) = ("flint_test:block/yard_door", "flint_test:block/yard_gate", "flint_test:block/yard_hatch");
        for (path, parent, textures) in [
            ("door_bottom_left/yard_door", "door_bottom_left", serde_json::json!({ "bottom": door, "top": format!("{door}_top") })),
            ("door_top_right_open/yard_door", "door_top_right_open", serde_json::json!({ "bottom": door, "top": format!("{door}_top") })),
            ("yard_gate", "template_fence_gate", serde_json::json!({ "texture": gate })),
            ("gate_wall_open/yard_gate", "template_fence_gate_wall_open", serde_json::json!({ "texture": gate })),
            ("yard_hatch", "template_orientable_trapdoor_bottom", serde_json::json!({ "texture": hatch })),
            ("trapdoor_open/yard_hatch", "template_orientable_trapdoor_open", serde_json::json!({ "texture": hatch })),
        ] {
            assert_eq!(json_of(&format!("models/block/{path}")), serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": textures }));
        }
        // Their items: the gate and the trapdoor as they stand, the door as a picture of both
        // halves on top of each other.
        assert_eq!((json_of("items/yard_gate")["model"]["model"].clone(), json_of("items/yard_hatch")["model"]["model"].clone()), (gate.into(), hatch.into()));
        assert_eq!(json_of("models/item/yard_door")["parent"], "minecraft:item/generated");
        let icon = Image::decode_png(file(&java, "assets/flint_test/textures/item/yard_door.png")).unwrap();
        assert_eq!((icon.w, icon.h, icon.get(16, 8), icon.get(16, 24), icon.get(2, 8)[3]), (32, 32, [120, 80, 40, 90], [150, 20, 40, 255], 0));
        // The states with redstone power carry them, and real ones keep the game's own look.
        let of = |carrier: &str| parsed(&java, &format!("assets/minecraft/blockstates/{carrier}.json"))["variants"].clone();
        let doors = of("oak_door");
        assert_eq!(doors.as_object().unwrap().len(), 64);
        let open = "facing=east,half=lower,hinge=left,open=true";
        assert_eq!(doors[format!("{open},powered=true")], serde_json::json!({ "model": "flint_test:block/door_bottom_left_open/yard_door", "y": 90 }));
        assert_eq!(doors[format!("{open},powered=false")], serde_json::json!({ "model": "minecraft:block/oak_door_bottom_left_open", "y": 90 }));
        let shut = "facing=west,in_wall=false,open=false";
        let gates = of("oak_fence_gate");
        assert_eq!(gates[format!("{shut},powered=true")], serde_json::json!({ "model": gate, "y": 90, "uvlock": true }));
        assert_eq!(gates[format!("{shut},powered=false")], serde_json::json!({ "model": "minecraft:block/oak_fence_gate", "y": 90, "uvlock": true }));
        let hatches = of("iron_trapdoor");
        for (state, model, x, y) in [("half=top,open=true", "trapdoor_open/", 180, 270), ("half=bottom,open=false", "", 0, 90)] {
            for water in ["true", "false"] {
                let mut want = serde_json::json!({ "model": format!("flint_test:block/{model}yard_hatch"), "y": y });
                if x != 0 {
                    want["x"] = x.into();
                }
                assert_eq!(hatches[format!("facing=east,{state},powered=true,waterlogged={water}")], want);
            }
        }

        // Bedrock: a plate with each half's picture, and an icon for the door. It finds the
        // sounds of opening in the same set as the others.
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        let sounds = parsed(&bedrock, "blocks.json");
        assert_eq!(["yard_door", "yard_gate", "yard_hatch"].map(|n| sounds[format!("flint_test:{n}")]["sound"].clone()), ["wood", "wood", "iron"]);
        let cubes = |name: &str| parsed(&bedrock, &format!("models/blocks/{name}.geo.json"))["minecraft:geometry"][0]["bones"][0]["cubes"].clone();
        let (low, top) = (cubes("flint_doorlowleft"), cubes("flint_doortopleft"));
        assert_eq!((low[0]["origin"].clone(), low[0]["size"].clone()), (serde_json::json!([-8.0, 0.0, 5.0]), serde_json::json!([16.0, 16.0, 3.0])));
        assert_eq!((low[0]["uv"]["south"].get("material_instance"), &top[0]["uv"]["south"]["material_instance"]), (None, &serde_json::json!("upper")));
        assert_eq!(cubes("flint_gate").as_array().unwrap().len(), 7);
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        assert_eq!(atlas["texture_data"]["flint_flint_test_yard_door"]["textures"], "textures/items/flint_test/yard_door");
        assert!(atlas["texture_data"].get("flint_flint_test_yard_gate").is_none());

        // A door drops from its lower half.
        let loot = test.loot_table("flint_test:blocks/yard_door").unwrap();
        let lower = serde_json::json!([{ "condition": "minecraft:block_state_property", "block": "flint_test:yard_door", "properties": { "half": "lower" } }]);
        assert_eq!(loot["pools"][0]["entries"][0]["conditions"], lower);
    }

    /// Fences, walls and panes are put together from the game's own models on Java: the states
    /// that carry them have their parts, and all others those of the block itself.
    #[test]
    fn fences_go_into_both_packs() {
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        let json_of = |path: &str| parsed(&java, &format!("assets/flint_test/{path}.json"));
        let (fence, wall, pane) = ("flint_test:block/yard_fence", "flint_test:block/yard_wall", "flint_test:block/yard_pane");
        for (path, parent, textures) in [
            ("yard_fence", "fence_inventory", serde_json::json!({ "texture": fence })),
            ("fence_side/yard_fence", "fence_side", serde_json::json!({ "texture": fence })),
            ("yard_wall", "wall_inventory", serde_json::json!({ "wall": wall })),
            ("wall_side_tall/yard_wall", "template_wall_side_tall", serde_json::json!({ "wall": wall })),
            ("pane_noside_alt/yard_pane", "template_glass_pane_noside_alt", serde_json::json!({ "pane": pane, "edge": format!("{pane}_top") })),
        ] {
            assert_eq!(json_of(&format!("models/block/{path}")), serde_json::json!({ "parent": format!("minecraft:block/{parent}"), "textures": textures }));
        }
        assert_eq!((json_of("items/yard_fence")["model"]["model"].clone(), json_of("models/item/yard_pane")["parent"].clone()), (fence.into(), "minecraft:item/generated".into()));

        // What the game draws a state with, from its file, as (model, turn about y).
        let reg = blocks::registry();
        let drawn = |file: &serde_json::Value, state: u16| -> Vec<(String, u64)> {
            let holds = |one: &serde_json::Value| one.as_object().unwrap().iter().all(|(k, v)| v.as_str().unwrap().split('|').any(|v| reg.prop(state, k) == Some(v)));
            let parts = file["multipart"].as_array().unwrap().iter();
            let there = parts.filter(|p| p.get("when").is_none_or(|when| when["OR"].as_array().unwrap().iter().any(holds)));
            let mut out: Vec<(String, u64)> =
                there.map(|p| (p["apply"]["model"].as_str().unwrap().to_string(), p["apply"].get("y").map_or(0, |y| y.as_u64().unwrap()))).collect();
            out.sort();
            out
        };
        let part = |ns: &str, model: String, y: u32| (format!("{ns}:block/{model}"), y as u64);
        let mut carried: BTreeMap<u16, Vec<(String, u64)>> = BTreeMap::new();
        for name in ["yard_fence", "yard_wall", "yard_pane"] {
            let b = reg.block(&format!("flint_test:{name}")).unwrap();
            let shape = test.block(&b.id()).unwrap().shape;
            for i in 0..b.state_count() {
                let mut want: Vec<_> = fences::java_parts(shape, java_blocks::drawn(shape, i as usize))
                    .into_iter()
                    .map(|(folder, y)| part("flint_test", format!("{folder}{name}"), y))
                    .collect();
                want.sort();
                let sent = java_blocks::shown(b.base + i);
                assert_eq!(carried.entry(sent).or_insert_with(|| want.clone()), &want, "states that look the same");
            }
        }
        let files: Vec<&str> = java.iter().filter_map(|(n, _)| n.strip_prefix("assets/minecraft/blockstates/")?.strip_suffix(".json")).collect();
        let joined: Vec<&str> = files.into_iter().filter(|n| n.ends_with("_wall") || n.ends_with("_bars")).collect();
        assert_eq!(joined.len(), 4);
        for name in joined {
            let file = parsed(&java, &format!("assets/minecraft/blockstates/{name}.json"));
            let b = reg.block(name).unwrap();
            for i in 0..b.state_count() {
                let state = b.base + i;
                let want = carried.remove(&state).unwrap_or_else(|| {
                    let mut own: Vec<_> = java_blocks::wall_models(i as usize).into_iter().map(|(m, y)| part("minecraft", format!("{name}{m}"), y)).collect();
                    own.sort();
                    own
                });
                assert_eq!(drawn(&file, state), want, "{name} {:?}", reg.props(state).collect::<Vec<_>>());
            }
            let turned = file["multipart"].as_array().unwrap().iter().filter(|p| p["apply"].get("y").is_some());
            assert!(turned.map(|p| p["apply"].get("uvlock").is_some()).all(|locked| locked == name.ends_with("_wall")), "the pictures of walls stay as they lie");
        }
        // (What is left is on rods: those that join nothing.)
        assert!(carried.len() == 4 && carried.values().all(|parts| parts.len() == 1 && parts[0].0.contains("_post/")));

        // Bedrock: a geometry with a bone for each part, and one for the items that have a form.
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        let bones = |name: &str| parsed(&bedrock, &format!("models/blocks/{name}.geo.json"))["minecraft:geometry"][0]["bones"].as_array().unwrap().clone();
        assert_eq!([bones("flint_fence").len(), bones("flint_wall").len(), bones("flint_pane").len(), bones("flint_fenceitem").len()], [5, 9, 9, 1]);
        assert_eq!(bones("flint_wall")[1]["name"], "north_low");
        // (The x axis runs the other way there.)
        let east = &bones("flint_fence")[2]["cubes"][0];
        assert_eq!((east["origin"].clone(), east["size"].clone()), (serde_json::json!([-8.0, 12.0, -1.0]), serde_json::json!([6.0, 3.0, 2.0])));
        assert_eq!(bones("flint_pane")[0]["cubes"][0]["uv"]["up"]["material_instance"], "edge");
        assert!(bones("flint_pane")[1]["cubes"][0]["uv"]["west"].get("material_instance").is_none());
        let atlas = parsed(&bedrock, "textures/item_texture.json");
        let has_icon = |name: &str| atlas["texture_data"].get(format!("flint_flint_test_{name}")).is_some();
        assert_eq!(["yard_fence", "yard_wall", "yard_pane"].map(has_icon), [false, false, true]);
    }

    /// There is room for sixteen fences and walls together, one of which is for all that come after.
    #[test]
    fn fences_that_make_no_sense_are_refused() {
        let of = |name: &str, shape| CustomBlock { shape, ..block(name, "B") };
        let picture = || Some(png(16, [1, 2, 3, 255]));
        for (b, why) in [
            (CustomBlock { turns: BlockTurn::Axis, ..of("a", BlockShape::Fence) }, "fences turn by themselves"),
            (CustomBlock { top: picture(), ..of("a", BlockShape::Wall) }, "walls have one picture only"),
            (CustomBlock { bottom: picture(), ..of("a", BlockShape::Pane) }, "panes have a picture for the pane"),
            (CustomBlock { model: Some("wheel".into()), ..of("a", BlockShape::Pane) }, "panes are drawn with the block's pictures"),
        ] {
            assert!(block_problem(&b).is_some_and(|w| w.starts_with(why)), "{why}: {:?}", block_problem(&b));
        }
        assert_eq!(block_problem(&CustomBlock { top: picture(), ..of("a", BlockShape::Pane) }), None);
        let many = (0..18).map(|i| ("gems".to_string(), of(&format!("w{i:02}"), if i % 2 == 0 { BlockShape::Wall } else { BlockShape::Fence })));
        let checked = check(Declared { blocks: many.collect(), ..Default::default() });
        assert_eq!((checked.blocks.len(), checked.left_out.len()), (18, 0));
        let bodies: Vec<_> = checked.blocks.iter().map(|(_, b)| body_of(b)).collect();
        assert!(bodies.iter().all(|b| b.wet && b.look == blocks::Look::SeeThrough));
        assert_eq!(java_blocks::find_room(&bodies).iter().filter(|room| room.is_whole()).count(), 15);
    }

    /// A bed is drawn in two halves by both games, with a model of the plugin's or one that is made
    /// of its pictures, and lies in a slot as a picture of all of it.
    #[test]
    fn a_bed_goes_into_both_packs() {
        let test = test_content();
        let b = test.block(blocks::TEST_BED).unwrap();
        assert_eq!((b.shape, b.waterlogs), (blocks::Shape::Bed(11), false));
        let java = super::super::zip::read(&test.java.zip);
        let reg = blocks::registry();
        let bed = reg.block(blocks::TEST_BED).unwrap();
        let old = parsed(&java, "assets/minecraft/blockstates/magenta_bed.json");
        assert_eq!(old["variants"][""]["model"], "minecraft:block/bed", "a game that draws beds like mobs");
        let states = parsed(&java, "beds/assets/minecraft/blockstates/magenta_bed.json");
        assert_eq!(states["variants"].as_object().unwrap().len(), 16);
        for (facing, turned) in [("north", None), ("east", Some(90)), ("south", Some(180)), ("west", Some(270))] {
            for (part, folder) in [("foot", "bed"), ("head", "bed_head")] {
                let state = reg.with_prop(reg.with_prop(bed.default, "facing", facing), "part", part);
                let drawn = |state: u16| &states["variants"][java_blocks::variant(reg, state)];
                let shown = drawn(java_blocks::shown(state));
                let want = format!("flint_test:block/{folder}/yard_bed");
                assert_eq!((shown["model"].as_str(), shown["y"].as_u64()), (Some(want.as_str()), turned), "{facing} {part}");
                let real = drawn(reg.state("magenta_bed", |k| [("facing", facing), ("part", part)].iter().find(|p| p.0 == k).map(|p| p.1)).unwrap());
                assert_eq!((real["model"].as_str(), real["y"].as_u64()), (Some(format!("minecraft:block/magenta_bed_{part}").as_str()), turned));
            }
        }
        let halves = ["bed", "bed_head"].map(|folder| parsed(&java, &format!("assets/flint_test/models/block/{folder}/yard_bed.json")));
        for (half, seen) in halves.iter().zip(["#foot", "#head"]) {
            let boxes = half["elements"].as_array().unwrap();
            assert!(boxes.len() == 3 && boxes[0]["faces"]["up"]["texture"] == seen, "{half}");
            assert!(boxes.iter().all(|b| b["from"][2].as_f64().unwrap() >= 0.0 && b["to"][2].as_f64().unwrap() <= 16.0));
            assert_eq!(half["textures"]["particle"], "flint_test:block/yard_bed");
            for (_, picture) in half["textures"].as_object().unwrap() {
                let file = picture.as_str().unwrap().strip_prefix("flint_test:").unwrap();
                assert!(java.iter().any(|(n, _)| *n == format!("assets/flint_test/textures/{file}.png")), "no {file}");
            }
        }
        let bedrock = super::super::zip::read(&test.bedrock.zip);
        let geometry = |id: &str| {
            let mut all = bedrock.iter().filter(|(n, _)| n.starts_with("models/blocks/")).map(|(n, _)| parsed(&bedrock, n));
            all.find(|geo| geo["minecraft:geometry"][0]["description"]["identifier"] == *id).unwrap_or_else(|| panic!("no {id}"))
        };
        assert_ne!(b.drawn[0].geometry, b.drawn[0].head);
        for id in [&b.drawn[0].geometry, &b.drawn[0].head] {
            let bones = geometry(id)["minecraft:geometry"][0]["bones"].as_array().unwrap().clone();
            assert_eq!(bones.iter().flat_map(|bone| bone["cubes"].as_array().into_iter().flatten()).count(), 3, "{id}");
        }
        // One in a slot, drawn from all of it.
        assert_eq!(test.items[b.item].max_stack, 1);
        let picture = Image::decode_png(file(&java, "assets/flint_test/textures/item/yard_bed.png")).unwrap();
        assert!(picture.w >= 64 && picture.rgba.chunks(4).filter(|p| p[3] == 255).count() > 500);
        // Its box is that of the game's.
        let real = crate::data::outlines::bounds(bed.default, [0; 3]).unwrap();
        let (from, to) = shape_box(b.shape, b.turn);
        assert_eq!(real.map(|c| c as f32 * 16.0), [from[0], from[1], from[2], to[0], to[1], to[2]]);
    }

    /// What makes no sense for a bed is said, and one without a model gets one, whatever else has its
    /// name.
    #[test]
    fn beds_that_make_no_sense_are_refused() {
        let of = |name: &str| CustomBlock { shape: BlockShape::Bed, ..block(name, "B") };
        let picture = || Some(png(16, [1, 2, 3, 255]));
        for (b, why) in [
            (CustomBlock { turns: BlockTurn::Horizontal, ..of("a") }, "beds turn by themselves"),
            (CustomBlock { bottom: picture(), ..of("a") }, "beds have a picture for the foot half"),
            (CustomBlock { look: BlockLook::Unseen, ..of("a") }, "beds cannot be unseen"),
            (CustomBlock { seats: vec![BlockSeat { at: Vec3 { x: 0.5, y: 0.5, z: 0.5 }, turned: 0.0 }], ..of("a") }, "beds are to lie down in"),
            (CustomBlock { properties: vec![BlockProperty { name: "lit".into(), values: Vec::new() }], ..of("a") }, "beds cannot have properties"),
        ] {
            assert!(block_problem(&b).is_some_and(|w| w.starts_with(why)), "{why}: {:?}", block_problem(&b));
        }
        let model = |name: &str, to: f32| {
            let boxes = format!(r##"{{"elements": [{{"from": [0, 0, -16], "to": [16, 4, {to}], "faces": {{"up": {{"texture": "#a"}}}}}}]}}"##);
            ("inn".to_string(), CustomModel { name: name.into(), model: boxes, textures: vec![("a".into(), png(16, [9, 9, 9, 255]))], moves: None })
        };
        let with = |name: &str, m: &str| ("inn".to_string(), CustomBlock { model: Some(m.into()), ..of(name) });
        let blocks = vec![("inn".to_string(), of("cot")), with("mat", "mat"), with("half", "head_alone"), with("lost", "nowhere")];
        let checked = check(Declared { blocks, models: vec![model("cot_bed", 16.0), model("mat", 16.0), model("head_alone", 0.0)], ..Default::default() });
        assert!(checked.left_out.is_empty(), "{:?}", checked.left_out);
        let drawn: BTreeMap<&str, &str> = checked.blocks.iter().map(|(_, b)| (b.name.as_str(), b.model.as_deref().unwrap())).collect();
        assert_eq!(drawn, [("cot", "cot_bed_"), ("half", "half_bed"), ("lost", "lost_bed"), ("mat", "mat")].into());
        assert!(drawn.values().all(|name| checked.models.iter().filter(|m| m.id == format!("inn:{name}")).count() == 1));
        let mut numbers: Vec<_> = checked.models.iter().map(|m| m.rid).collect();
        numbers.dedup();
        assert_eq!(numbers.len(), checked.models.len());
    }

    /// What makes no sense for a door is said, and past the last look there is on Java there can
    /// be more of them.
    #[test]
    fn doors_that_make_no_sense_are_refused() {
        let of = |name: &str, shape| CustomBlock { shape, ..block(name, "B") };
        let picture = || Some(png(16, [1, 2, 3, 255]));
        let wrong = [
            (CustomBlock { turns: BlockTurn::Horizontal, ..of("a", BlockShape::Door) }, "doors turn by themselves"),
            (CustomBlock { bottom: picture(), ..of("a", BlockShape::Door) }, "doors have a picture for the lower half"),
            (CustomBlock { top: picture(), ..of("a", BlockShape::Trapdoor) }, "trapdoors have one picture only"),
            (CustomBlock { look: BlockLook::Unseen, ..of("a", BlockShape::Gate) }, "fence gates cannot be unseen"),
            (CustomBlock { item_texture: Some(vec![1, 2]), ..of("a", BlockShape::Door) }, "its item's texture"),
        ];
        for (b, why) in wrong {
            assert!(block_problem(&b).is_some_and(|w| w.starts_with(why)), "{why}: {:?}", block_problem(&b));
        }
        assert_eq!(block_problem(&CustomBlock { top: picture(), item_texture: picture(), ..of("a", BlockShape::Door) }), None);
        // What one is made of says how it opens, and no water stands in a door.
        let made = |shape, material, redstone_only| CustomBlock { material, redstone_only, waterlogs: true, ..of("a", shape) };
        for (b, shape, wet) in [
            (made(BlockShape::Door, BlockMaterial::Stone, false), blocks::Shape::Door(blocks::Opens::Copper), false),
            (made(BlockShape::Door, BlockMaterial::Wool, false), blocks::Shape::Door(blocks::Opens::Wood), false),
            (made(BlockShape::Trapdoor, BlockMaterial::Wood, true), blocks::Shape::Trapdoor(blocks::Opens::Iron), true),
            (made(BlockShape::Gate, BlockMaterial::Metal, true), blocks::Shape::Gate, false),
        ] {
            let custom = &check(Declared { blocks: vec![("gems".into(), b)], ..Default::default() }).customs()[0];
            assert_eq!((custom.shape, custom.waterlogs, custom.look), (shape, wet, blocks::Look::SeeThrough));
        }
        let doors = (0..10).map(|i| ("gems".to_string(), CustomBlock { material: BlockMaterial::Wood, ..of(&format!("d{i}"), BlockShape::Door) }));
        let checked = check(Declared { blocks: doors.collect(), ..Default::default() });
        assert_eq!((checked.blocks.len(), checked.left_out.len()), (10, 0));
        let java = super::super::zip::read(&Registry::build(checked, 900).unwrap().java.zip);
        assert_eq!(java.iter().filter(|(n, _)| n.starts_with("assets/minecraft/blockstates/")).count(), 8);
        // Any block can have a flat picture for its item.
        let cube = CustomBlock { item_texture: picture(), ..block("cube", "Cube") };
        let reg = Registry::build(check(Declared { blocks: vec![("gems".into(), cube)], ..Default::default() }), 900).unwrap();
        assert_eq!((reg.items[0].icon.as_str(), reg.items[0].plant, reg.items[0].bedrock_id), ("flint_gems_cube", false, 900));
    }

    /// Four blocks of each kind have a look of their own on Java. More are not turned away, and
    /// what makes no sense for stairs is said.
    #[test]
    fn there_can_be_more_stairs_than_java_has_room_for() {
        let of = |name: &str, shape| CustomBlock { shape, ..block(name, "B") };
        let mut declared: Vec<CustomBlock> = (0..6).map(|i| of(&format!("s{i}"), BlockShape::Stairs)).collect();
        declared.push(CustomBlock { turns: BlockTurn::Horizontal, ..of("turned", BlockShape::Stairs) });
        declared.push(CustomBlock { model: Some("wheel".into()), ..of("modelled", BlockShape::Halves) });
        declared.push(CustomBlock { look: BlockLook::Unseen, ..of("unseen", BlockShape::Halves) });
        declared.push(CustomBlock { front: Some(png(16, [1, 2, 3, 255])), ..of("fronted", BlockShape::Stairs) });
        declared.push(CustomBlock { properties: vec![BlockProperty { name: "lit".into(), values: vec![value("a"), value("b")] }], ..of("lit", BlockShape::Stairs) });
        let of_gems = |blocks: Vec<CustomBlock>| Declared { blocks: blocks.into_iter().map(|b| ("gems".to_string(), b)).collect(), ..Default::default() };
        let checked = check(of_gems(declared));
        assert!(checked.left_out.is_empty());
        let customs = checked.customs();
        assert_eq!(customs.iter().map(|c| c.name).collect::<Vec<_>>(), (0..6).map(|i| format!("gems:s{i}")).collect::<Vec<_>>());
        assert!(customs.iter().all(|c| c.shape == blocks::Shape::Stairs && c.look == blocks::Look::SeeThrough && c.waterlogs && c.body().states() == 80));
        // Each has models in the pack, for its item. Three are on states of copper stairs, and the
        // fourth kind of those is where nothing is drawn, as entities hold the others.
        let reg = Registry::build(checked, 900).unwrap();
        let java = super::super::zip::read(&reg.java.zip);
        assert_eq!(java.iter().filter(|(n, _)| n.starts_with("assets/gems/models/block/inner_stairs/")).count(), 6);
        assert_eq!(java.iter().filter(|(n, _)| n.starts_with("assets/minecraft/blockstates/")).count(), 4);
        let hollow = parsed(&java, "assets/minecraft/blockstates/waxed_cut_copper_stairs.json");
        assert!(hollow["variants"].as_object().unwrap().values().all(|v| v["model"] == HOLLOW));
        assert_eq!(reg.looks, ["gems:look/s3", "gems:look/s4", "gems:look/s5"]);
        let item = parsed(&java, "assets/gems/items/look/s4.json");
        assert_eq!((&item["model"]["type"], item["model"]["models"].as_array().unwrap().len()), (&"minecraft:composite".into(), 10));
        let piece = item["model"]["models"][2]["on_true"]["model"].as_str().unwrap().strip_prefix("gems:block/").unwrap();
        let model = parsed(&java, &format!("assets/gems/models/block/{piece}.json"));
        assert_eq!(model["textures"]["side"], "gems:block/s4");
        assert!(parsed(&java, &format!("assets/flint/models/{}.json", model["parent"].as_str().unwrap().strip_prefix("flint:").unwrap()))["elements"].is_array());
        // There is a limit to the states of all blocks together.
        let many = check(of_gems((0..350).map(|i| of(&format!("s{i:03}"), BlockShape::Stairs)).collect()));
        assert_eq!((many.blocks.len(), many.left_out.len()), (blocks::MAX_CUSTOM / 80, 350 - blocks::MAX_CUSTOM / 80));
    }

    #[test]
    fn a_block_that_cannot_have_its_model_or_shape_is_a_cube() {
        let wheel = |name: &str, model: Option<&str>| CustomModel { name: name.into(), model: model.map_or(test_model().model, String::from), ..test_model() };
        let long = r##"{"elements": [{"from": [-16, 7, 7], "to": [32, 9, 9], "faces": {"up": {"texture": "#side"}}}]}"##;
        let with = |name: &str, model: &str| CustomBlock { model: Some(model.into()), ..block(name, "B") };
        let rod = |i: usize, turns| CustomBlock { shape: BlockShape::Rod, turns, ..block(&format!("r{i:02}"), "Rod") };
        let mut declared = vec![
            with("fine", "wheel"),
            with("long", "long"),
            with("none", "nothing"),
            with("theirs", "other"),
            CustomBlock { shape: BlockShape::Slab, turns: BlockTurn::Facing, ..block("tilted", "B") },
        ];
        // Java has sixteen states for rods along each axis, and a block that turns to face any
        // way takes two of each: there may be more of them all the same.
        declared.extend((0..9).map(|i| rod(i, BlockTurn::Facing)));
        declared.extend((9..10).map(|i| rod(i, BlockTurn::Fixed)));
        let checked = check(Declared {
            blocks: declared.into_iter().map(|b| ("gems".to_string(), b)).collect(),
            models: vec![("gems".into(), wheel("wheel", None)), ("gems".into(), wheel("long", Some(long))), ("m".into(), wheel("other", None))],
            ..Default::default()
        });
        let customs = checked.customs();
        let by = |n: &str| customs.iter().find(|c| c.name == format!("gems:{n}"));
        // A block drawn with a model lets light through; one whose model is no use is a cube
        // with its pictures, as solid as it was.
        assert_eq!(by("fine").unwrap().look, blocks::Look::SeeThrough);
        for name in ["long", "none", "theirs"] {
            assert_eq!(by(name).unwrap().look, blocks::Look::Solid, "{name}");
        }
        assert!(by("tilted").is_none(), "a slab cannot stand on its side");
        let rods: Vec<_> = (0..10).map(|i| by(&format!("r{i:02}")).unwrap()).map(|c| (c.shape, c.look)).collect();
        assert!(rods.iter().all(|r| *r == (blocks::Shape::Rod, blocks::Look::SeeThrough)), "{rods:?}");
        let reg = Registry::build(checked, 900).unwrap();
        let of = |n: &str| reg.block(&format!("gems:{n}")).unwrap();
        assert_eq!(
            (of("fine").drawn[0].geometry.as_str(), of("none").drawn[0].geometry.as_str(), of("r00").drawn[0].geometry.as_str()),
            ("geometry.flint_gems_wheel", FULL_CUBE, "geometry.flint_bar")
        );
        assert_eq!(of("r09").drawn[0].geometry, "geometry.flint_rod");
    }

    /// A block that can stand in water has each of its states twice, and needs as many
    /// places on Java for them; a solid cube leaves no room for water.
    #[test]
    fn a_block_can_ask_for_water_to_fill_its_place() {
        let wet = |name: &str, look, shape| CustomBlock { look, shape, waterlogs: true, turns: BlockTurn::Axis, ..block(name, "B") };
        let mut declared = vec![
            wet("a_cube", BlockLook::Solid, BlockShape::Cube),
            wet("grate", BlockLook::SeeThrough, BlockShape::Cube),
            wet("hidden", BlockLook::Unseen, BlockShape::Cube),
            // More rods than the sixteen that Java has states for, wet and dry each.
        ];
        declared.extend((0..17).map(|i| wet(&format!("r{i:02}"), BlockLook::Solid, BlockShape::Rod)));
        let checked = check(Declared { blocks: declared.into_iter().map(|b| ("gems".to_string(), b)).collect(), ..Default::default() });
        let customs = checked.customs();
        let of = |n: &str| {
            let c = customs.iter().find(|c| c.name == format!("gems:{n}")).unwrap();
            (c.waterlogs, c.shape, c.body().states())
        };
        assert_eq!(of("a_cube"), (false, blocks::Shape::Cube, 3));
        assert_eq!((of("grate"), of("hidden")), ((true, blocks::Shape::Cube, 6), (true, blocks::Shape::Cube, 6)));
        assert_eq!((of("r15"), of("r16")), ((true, blocks::Shape::Rod, 6), (true, blocks::Shape::Rod, 6)));
        // Its states: dry and wet in turn, each way it lies. Both look the same.
        let reg = Registry::build(checked, 900).unwrap();
        let k = reg.blocks.iter().position(|b| b.id == "gems:grate").unwrap();
        let stands: Vec<_> = plugin_states(&reg.blocks).into_iter().filter(|(b, _)| *b == k).map(|(_, s)| (s.way, s.wet)).collect();
        assert_eq!(stands, [(0, false), (0, true), (1, false), (1, true), (2, false), (2, true)]);
        let java = super::super::zip::read(&reg.java.zip);
        let leaves = parsed(&java, "assets/minecraft/blockstates/spruce_leaves.json");
        let of = |wet: &str| leaves["variants"].as_object().unwrap().iter().filter(|(n, v)| n.ends_with(wet) && v["model"] == "gems:block/grate").count();
        assert_eq!((of("waterlogged=true"), of("waterlogged=false")), (3, 3));
        // A property of its own cannot take the water's name.
        let named = BlockProperty { name: "waterlogged".into(), values: vec![value("false"), value("true")] };
        let odd = CustomBlock { properties: vec![named], look: BlockLook::SeeThrough, ..block("odd", "B") };
        assert!(check(Declared { blocks: vec![("gems".into(), odd)], ..Default::default() }).customs().is_empty());
    }

    #[test]
    fn block_facts_reach_the_block_tables_and_bad_blocks_are_left_out() {
        let declared = Declared {
            items: vec![("gems".into(), item("ruby", "Ruby")), ("gems".into(), item("ore", "An item named like a block"))],
            blocks: vec![
                (
                    "gems".into(),
                    CustomBlock {
                        hardness: 3.0,
                        blast_resistance: 3.0,
                        light: 4,
                        needs: ToolLevel::Iron,
                        drops: drop_of("gems:ruby", 1, 3),
                        ..block("ore", "Ruby Ore")
                    },
                ),
                (
                    "gems".into(),
                    CustomBlock { material: BlockMaterial::Wool, needs: ToolLevel::Diamond, drops: BlockDrops::Nothing, ..block("fluff", "Fluff") },
                ),
                (
                    "gems".into(),
                    CustomBlock { material: BlockMaterial::Wood, needs: ToolLevel::Wood, drops: drop_of("minecraft:stick", 4, 4), ..block("log", "Log") },
                ),
                ("gems".into(), CustomBlock { drops: drop_of("gems:nothing_like_it", 1, 1), ..block("odd", "Odd") }),
                ("gems".into(), CustomBlock { drops: drop_of("stick", 1, 1), ..block("odder", "Odder") }),
                ("gems".into(), CustomBlock { drops: drop_of("minecraft:stick", 3, 2), ..block("oddest", "Oddest") }),
                ("gems".into(), block("ore", "Second ore")),
                ("gems".into(), CustomBlock { light: 16, ..block("bright", "Too bright") }),
                ("gems".into(), CustomBlock { hardness: f32::NAN, ..block("nan", "NaN") }),
                ("gems".into(), CustomBlock { top: Some(b"junk".to_vec()), ..block("junk", "Junk") }),
                ("gems".into(), block("Bad Name", "x")),
                // a front is for a block that faces a way; a log has none
                ("gems".into(), CustomBlock { front: Some(png(16, [1, 2, 3, 255])), turns: BlockTurn::Axis, ..block("shaft", "Shaft") }),
                ("gems".into(), CustomBlock { front: Some(png(16, [1, 2, 3, 255])), turns: BlockTurn::Horizontal, ..block("press", "Press") }),
                ("gems".into(), CustomBlock { turns: BlockTurn::Axis, ..block("pillar", "Pillar") }),
            ],
            icons: Vec::new(),
            recipes: Vec::new(),
            loot: Vec::new(),
            models: Vec::new(),
            ..Default::default()
        };
        let checked = check(declared);
        let customs = checked.customs();
        let names: Vec<&str> = customs.iter().map(|c| c.name).collect();
        assert_eq!(names, ["gems:fluff", "gems:log", "gems:odd", "gems:odder", "gems:oddest", "gems:ore", "gems:pillar", "gems:press"]);
        assert_eq!((by_turn(&customs, "gems:pillar"), by_turn(&customs, "gems:press")), (blocks::Turn::Axis, blocks::Turn::Horizontal));
        let by = |n: &str| customs.iter().find(|c| c.name == n).unwrap();
        let ore = by("gems:ore");
        assert_eq!((ore.template, ore.tool, ore.tier, ore.requires_tool), ("stone", Some("pickaxe"), 2, true));
        assert_eq!((ore.hardness, ore.blast_resistance, ore.emission, ore.loot), (Some(3.0), Some(3.0), Some(4), "gems:blocks/ore"));
        // wool has no tool, so it cannot need one; it drops nothing: no loot table
        let fluff = by("gems:fluff");
        assert_eq!((fluff.template, fluff.tool, fluff.tier, fluff.requires_tool, fluff.loot), ("white_wool", None, 0, false, ""));
        let log = by("gems:log");
        assert_eq!((log.template, log.tool, log.tier, log.requires_tool), ("oak_planks", Some("axe"), 0, true));

        let reg = Registry::build(checked, 900).expect("content");
        // the item named like a block lost to the block's own item
        assert_eq!(reg.items.iter().filter(|i| i.id == "gems:ore").count(), 1);
        assert!(reg.item("gems:ore").unwrap().block.is_some());
        assert_eq!(reg.block("gems:fluff").unwrap().needs, ToolLevel::Hand);
        assert_eq!(reg.block("gems:ore").unwrap().drops, [Drops::Items { item: "gems:ruby".into(), min: 1, max: 3, chance: None }]);
        // drops that make no sense became the block itself
        for id in ["gems:odd", "gems:odder", "gems:oddest"] {
            assert_eq!(reg.block(id).unwrap().drops, [Drops::Itself], "{id}");
        }
        assert!(reg.loot_table("gems:blocks/fluff").is_none());
        assert!(reg.loot_table("gems:blocks/ore").is_some());
        assert!(reg.loot_table("blocks/ore").is_none());

        // how a block behaves is part of what a reload compares
        let again = |b: CustomBlock| Registry::build(check(Declared { blocks: vec![("gems".into(), b)], ..Default::default() }), 900).unwrap();
        let ore = || block("ore", "Ruby Ore");
        let open =
            |n: usize, look| (0..n).map(|i| ("m".to_string(), CustomBlock { look, turns: BlockTurn::Axis, ..block(&format!("b{i:03}"), "B") })).collect();
        // Java has fewer states to spare than that takes, and none is left out for it.
        for look in [BlockLook::SeeThrough, BlockLook::Unseen, BlockLook::Solid] {
            assert_eq!(check(Declared { blocks: open(600, look), ..Default::default() }).customs().len(), 600, "{look:?}");
        }
        let holds = |slots| Some(BlockHolds { slots, opens: true, takes: None, gives: None });
        assert!(again(ore()).same_as(&again(ore())));
        assert!(!again(ore()).same_as(&again(CustomBlock { hardness: 2.5, ..ore() })));
        assert!(!again(ore()).same_as(&again(CustomBlock { emits_redstone: true, ..ore() })));
        // so a plugin that only makes a block fireproof asks for a restart too
        assert!(!again(ore()).same_as(&again(CustomBlock { fireproof: true, ..ore() })));
        assert!(!again(ore()).same_as(&again(CustomBlock { holds: holds(9), ..ore() })));
        let lit = |light| {
            let values = vec![value("false"), BlockValue { light: Some(light), ..value("true") }];
            CustomBlock { properties: vec![BlockProperty { name: "lit".into(), values }], ..ore() }
        };
        assert!(again(lit(7)).same_as(&again(lit(7))) && !again(lit(7)).same_as(&again(lit(8))) && !again(lit(7)).same_as(&again(ore())));
        assert!(!again(CustomBlock { holds: holds(18), ..ore() }).same_as(&again(CustomBlock { holds: holds(9), ..ore() })));
    }

    #[test]
    fn a_block_drops_what_its_loot_table_says() {
        use crate::game::loot;
        let reg = test_content();
        let shard = reg.item("flint_test:shard").unwrap();
        // itself: the stack its item is, lost whole in some explosions
        let stone = reg.loot_table("flint_test:blocks/glow_stone").expect("a loot table");
        let got = loot::roll_json(&stone, &loot::Ctx::default());
        assert_eq!(got.len(), 1);
        let want = reg.block_item(reg.block("flint_test:glow_stone").unwrap());
        assert!(got[0].stacks_with(&want), "{:?} is not {:?}", got[0], want);
        assert_eq!(got[0].count, 1);
        assert_eq!(reg.of(&got[0]).map(|i| i.id.as_str()), Some("flint_test:glow_stone"));
        let blown = (0..200).filter(|_| loot::roll_json(&stone, &loot::Ctx { explosion_radius: Some(4.0), ..Default::default() }).is_empty()).count();
        assert!((100..200).contains(&blown), "a radius 4 explosion keeps one in four: {blown} of 200 lost");
        // a plugin item: the stack the item is (it stacks with one given by the server)
        let planks = reg.loot_table("flint_test:blocks/planks").expect("a loot table");
        let got = loot::roll_json(&planks, &loot::Ctx::default());
        assert_eq!(got.len(), 1);
        assert!(got[0].stacks_with(&reg.stack(shard, 1)), "{:?}", got[0]);
        assert_eq!((got[0].count, got[0].max_stack()), (2, 16));
    }

    /// Several things can drop, some only now and then. A chance that is none is said, and the
    /// block drops itself then.
    #[test]
    fn some_things_drop_now_and_then() {
        use crate::game::loot;
        let drop = |item: &str, chance: Option<f32>| BlockDrop { item: item.into(), min: 1, max: 1, chance };
        let bush = |name: &str, all: Vec<BlockDrop>| ("gems".to_string(), CustomBlock { drops: BlockDrops::Several(all), ..block(name, name) });
        let some = vec![drop("minecraft:stick", Some(0.25)), drop("minecraft:apple", Some(0.0)), drop("minecraft:coal", None)];
        let declared = Declared { blocks: vec![bush("bush", some), bush("odd", vec![drop("minecraft:stick", Some(1.5))]), bush("bare", vec![])], ..Default::default() };
        let reg = Registry::build(check(declared), 900).expect("content");
        let table = reg.loot_table("gems:blocks/bush").unwrap();
        let mut counts = BTreeMap::new();
        for stack in (0..1000).flat_map(|_| loot::roll_json(&table, &loot::Ctx::default())) {
            *counts.entry(stack.info().name).or_insert(0) += 1;
        }
        let sticks = counts.remove("stick").unwrap_or(0);
        assert!((180..320).contains(&sticks) && counts == BTreeMap::from([("coal", 1000)]), "{sticks} sticks, {counts:?}");
        assert_eq!(reg.block("gems:odd").unwrap().drops, [Drops::Itself]);
        assert!(reg.block("gems:bare").unwrap().drops.is_empty() && reg.loot_table("gems:blocks/bare").is_none());
    }

    /// What a plant two blocks high cannot have, and what bone meal can do.
    #[test]
    fn tall_plants_are_checked() {
        let plant = |tall, bone_meal| CustomBlock {
            plant: Some(crate::plugin::PlantSpec { grows_on: Vec::new(), replaceable: false, tall, bone_meal }),
            top: Some(png(16, [200, 30, 60, 0])),
            ..block("bush", "Bush")
        };
        let into = |id: &str| Some(PlantBoneMeal::Into(id.into()));
        assert_eq!(block_problem(&plant(true, Some(PlantBoneMeal::Another))), None);
        assert_eq!(block_problem(&plant(false, into("minecraft:tall_grass"))), None);
        let age = || vec![BlockProperty { name: "age".into(), values: vec![value("0"), value("1")] }];
        let growth = || Some(crate::plugin::BlockGrowth { property: "age".into(), one_in: 1, light: 0, bone_meal: false });
        for (wrong, why) in [
            (CustomBlock { properties: age(), ..plant(true, None) }, "properties of its own"),
            (CustomBlock { model: Some("cog".into()), ..plant(true, None) }, "not with a model"),
            (CustomBlock { front: Some(png(16, [1, 2, 3, 255])), ..plant(true, None) }, "one for the upper"),
            (plant(true, into("gems:rose")), "into no other"),
            (plant(false, into("rose")), "no id of a block"),
            (CustomBlock { properties: age(), growth: growth(), ..plant(false, into("gems:rose")) }, "is said there"),
        ] {
            let said = block_problem(&wrong).unwrap_or_default();
            assert!(said.contains(why), "{said:?} does not say {why:?}");
        }
    }

    /// One two blocks high has a picture for each half, on both editions, and drops what it drops
    /// once.
    #[test]
    fn tall_plants_go_into_both_packs() {
        let _content = with_test_blocks();
        let reg = get().unwrap();
        let b = reg.block("flint_test:yew_shrub").unwrap();
        let states: Vec<_> = plugin_states(std::slice::from_ref(b)).into_iter().map(|(_, stand)| b.shape.says(stand.way, "half")).collect();
        assert_eq!((b.shape, states.as_slice()), (blocks::Shape::TallPlant, &["upper", "lower"][..]));
        let java = crate::plugin::zip::read(&reg.java.zip);
        let read = |name: &str| -> serde_json::Value { serde_json::from_slice(&java.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name}")).1).unwrap() };
        for (folder, picture) in [("", "yew_shrub"), ("plant_top/", "yew_shrub_top")] {
            let model = read(&format!("assets/flint_test/models/block/{folder}yew_shrub.json"));
            assert_eq!(model, serde_json::json!({ "parent": "minecraft:block/cross", "textures": { "cross": format!("flint_test:block/{picture}") } }));
        }
        let shown = java.iter().filter(|(n, _)| n.starts_with("assets/minecraft/blockstates/")).map(|(_, d)| String::from_utf8_lossy(d).matches("yew_shrub\"").count()).sum::<usize>();
        assert_eq!(shown, 2, "a state for each half");
        // The item is a flat picture of the upper half.
        let (item, block) = (|n: &str| java.iter().find(|(name, _)| name == n).unwrap().1.clone(), "assets/flint_test/textures/block/yew_shrub_top.png");
        assert_eq!(item("assets/flint_test/textures/item/yew_shrub.png"), item(block));
        let lower = serde_json::json!([{ "condition": "minecraft:block_state_property", "block": "flint_test:yew_shrub", "properties": { "half": "lower" } }]);
        assert_eq!(reg.loot_table("flint_test:blocks/yew_shrub").unwrap()["pools"][0]["entries"][0]["conditions"], lower);
    }

    /// A liquid is as high as it stands on both editions, and its item is a bucket of it.
    #[test]
    fn liquids_go_into_both_packs() {
        let _content = with_test_blocks();
        let reg = test_content();
        let b = reg.block("flint_test:yolk").unwrap();
        assert_eq!((b.shape, plugin_states(std::slice::from_ref(b)).len()), (blocks::Shape::Fluid, 16));
        let java = crate::plugin::zip::read(&reg.java.zip);
        for (folder, high) in [("", 14.5), ("liquid_1/", 7.0 * 16.0 / 9.0), ("liquid_7/", 16.0 / 9.0), ("liquid_8/", 16.0)] {
            let model = parsed(&java, &format!("assets/flint_test/models/block/{folder}yolk.json"));
            let (from, to) = (&model["elements"][0]["from"], &model["elements"][0]["to"]);
            assert_eq!((model["elements"].as_array().unwrap().len(), from), (1, &serde_json::json!([0.0, 0.0, 0.0])));
            assert!((to[1].as_f64().unwrap() - high).abs() < 0.001 && to[0] == 16.0 && to[2] == 16.0, "{folder}: {to}");
            assert_eq!(model["textures"]["side"], "flint_test:block/yolk");
        }
        // The other one has a surface of its own.
        let model = parsed(&java, "assets/flint_test/models/block/zest.json");
        assert_eq!((&model["textures"]["side"], &model["textures"]["top"]), (&"flint_test:block/zest".into(), &"flint_test:block/zest_top".into()));
        assert_eq!(model["elements"][0]["faces"]["up"]["texture"], "#top");
        // The deep parts are shown on a kelp, and what flows on what lies flat.
        let shown = |block: &str| String::from_utf8_lossy(file(&java, &format!("assets/minecraft/blockstates/{block}.json"))).into_owned();
        let kelp = shown("kelp");
        assert!(kelp.contains("flint_test:block/yolk\"") && kelp.contains("flint_test:block/liquid_8/yolk\""), "{kelp}");
        let flat: Vec<String> = java.iter().filter(|(n, _)| n.starts_with("assets/minecraft/blockstates/") && !n.ends_with("/kelp.json")).map(|(_, d)| String::from_utf8_lossy(d).into_owned()).collect();
        for h in 1..=8 {
            assert!(flat.iter().any(|states| states.contains(&format!("flint_test:block/liquid_{h}/yolk\""))), "height {h}");
        }

        let bedrock = crate::plugin::zip::read(&reg.bedrock.zip);
        for (h, high) in [(0, 14.5), (8, 16.0)] {
            let geo = parsed(&bedrock, &format!("models/blocks/flint_liquid{h}.geo.json"));
            assert_eq!(geo["minecraft:geometry"][0]["description"]["identifier"], format!("geometry.flint_liquid{h}"));
            assert_eq!(geo["minecraft:geometry"][0]["bones"][0]["cubes"][0]["size"], serde_json::json!([16.0, high, 16.0]));
        }
        // Its item: a bucket with that colour in it, one to a slot.
        let item = reg.items.iter().find(|i| i.id == "flint_test:yolk").unwrap();
        assert_eq!((item.bucket, item.display.as_str()), (true, "Yolk Bucket"));
        let bucket = liquids::bucket(file(&java, "assets/flint_test/textures/block/yolk.png"));
        assert_eq!(file(&java, "assets/flint_test/textures/item/yolk.png"), bucket);
        assert!(bedrock.iter().any(|(_, d)| *d == bucket), "Bedrock has the same picture");
    }

    /// What a liquid cannot be besides.
    #[test]
    fn liquids_that_make_no_sense_are_refused() {
        let spec = || crate::plugin::FluidSpec { pace: 5, reach: 7, renews: false, hardens: Vec::new(), bucket_name: None };
        let of = |fluid| CustomBlock { fluid: Some(fluid), look: BlockLook::SeeThrough, ..block("oil", "Oil") };
        let meets = |with: &str, makes: &str| vec![crate::plugin::FluidMeeting { with: with.into(), makes: makes.into() }];
        assert_eq!(block_problem(&of(spec())), None);
        assert_eq!(block_problem(&of(crate::plugin::FluidSpec { hardens: meets("vats:honey", "minecraft:oak_log[axis=x]"), ..spec() })), None);
        for (wrong, why) in [
            (of(crate::plugin::FluidSpec { pace: 0, ..spec() }), "1 to 1200 ticks"),
            (of(crate::plugin::FluidSpec { reach: 8, ..spec() }), "0 to 7 blocks"),
            (of(crate::plugin::FluidSpec { hardens: meets("lava", "minecraft:stone"), ..spec() }), "both are ids"),
            (CustomBlock { shape: BlockShape::Slab, ..of(spec()) }, "no `shape`"),
            (CustomBlock { turns: BlockTurn::Facing, ..of(spec()) }, "cannot turn"),
            (CustomBlock { emits_redstone: true, ..of(spec()) }, "redstone"),
            (CustomBlock { decays: true, ..of(spec()) }, "neither a plant nor leaves"),
            (CustomBlock { bottom: Some(png(16, [0, 0, 0, 255])), ..of(spec()) }, "one picture"),
        ] {
            let said = block_problem(&wrong).unwrap_or_default();
            assert!(said.contains(why), "{said:?} does not say {why:?}");
        }
    }

    /// What a sapling and leaves have to say of themselves.
    #[test]
    fn saplings_and_leaves_are_checked() {
        let tree = |id: &str, weight: u32| (PluginTree::Template(id.into()), weight);
        let sapling = |trees: Vec<(PluginTree, u32)>, one_in: u32| CustomBlock {
            plant: Some(crate::plugin::PlantSpec { grows_on: Vec::new(), replaceable: false, tall: false, bone_meal: None }),
            sapling: Some(crate::plugin::SaplingSpec { trees, big_trees: Vec::new(), one_in, light: 9, bone_meal: true }),
            ..block("tree", "Tree")
        };
        assert_eq!(block_problem(&sapling(vec![tree("gems:tree", 1), tree("minecraft:igloo/top", 3)], 14)), None);
        for (wrong, why) in [
            (CustomBlock { plant: None, ..sapling(vec![tree("gems:tree", 1)], 14) }, "is a plant"),
            (sapling(vec![], 14), "1 to 64 trees"),
            (sapling(vec![tree("tree", 1)], 14), "no id of a tree"),
            (sapling(vec![tree("gems:tree", 0)], 14), "how often"),
            (sapling(vec![tree("gems:tree", 1)], 0), "at least 1"),
        ] {
            let said = block_problem(&wrong).unwrap_or_default();
            assert!(said.contains(why), "{said:?} does not say {why:?}");
        }
        let leaves = |values: &[&str]| CustomBlock {
            decays: true,
            look: BlockLook::SeeThrough,
            properties: vec![BlockProperty { name: "persistent".into(), values: values.iter().map(|v| value(v)).collect() }],
            ..block("leaves", "Leaves")
        };
        assert_eq!(block_problem(&leaves(&["false", "true"])), None);
        assert!(block_problem(&leaves(&["true", "false"])).is_some_and(|w| w.contains("persistent")));
    }

    fn icon(name: &str, w: u32, h: u32, rgba: [u8; 4]) -> CustomIcon {
        let mut img = Image::new(w, h);
        for px in img.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        CustomIcon { name: name.into(), texture: img.encode_png() }
    }

    #[test]
    fn icons_become_characters_with_pictures_in_both_packs() {
        let (gold, red, white) = ([230, 190, 40, 255], [220, 30, 30, 255], [255, 255, 255, 255]);
        let declared = Declared {
            icons: vec![
                ("gems".into(), icon("heart", 4, 8, red)),
                ("gems".into(), icon("coin", 16, 16, gold)),
                ("alpha".into(), icon("star", 8, 8, white)),
                // left out: wider than tall, too large, not a picture, a second coin, a bad name
                ("gems".into(), icon("banner", 16, 8, red)),
                ("gems".into(), icon("poster", 65, 65, red)),
                ("gems".into(), CustomIcon { name: "junk".into(), texture: b"junk".to_vec() }),
                ("gems".into(), icon("coin", 8, 8, red)),
                ("gems".into(), icon("Bad Name", 8, 8, red)),
            ],
            ..Default::default()
        };
        // icons alone are content
        let reg = Registry::build(check(declared), 900).expect("content");
        assert!(reg.items.is_empty() && reg.blocks.is_empty());
        // by id, one private-use character each, the same on both editions
        let got: Vec<(&str, char)> = reg.icons.iter().map(|i| (i.id.as_str(), i.ch)).collect();
        assert_eq!(got, [("alpha:star", '\u{E300}'), ("gems:coin", '\u{E301}'), ("gems:heart", '\u{E302}')]);
        assert_eq!(reg.icon("gems:coin"), Some('\u{E301}'));
        assert_eq!(reg.icon("gems:banner"), None);

        // Java: each picture as a file and a line in both of the game's fonts
        let java = super::super::zip::read(&reg.java.zip);
        for font in ["assets/minecraft/font/default.json", "assets/minecraft/font/uniform.json"] {
            let providers = parsed(&java, font)["providers"].as_array().cloned().expect("providers");
            assert_eq!(providers.len(), 3, "{font}");
            assert_eq!(providers[1], serde_json::json!({ "type": "bitmap", "file": "gems:font/coin.png", "ascent": 7, "height": 8, "chars": ["\u{E301}"] }));
            assert_eq!(providers[2]["file"], "gems:font/heart.png");
        }
        assert_eq!(file(&java, "assets/gems/textures/font/coin.png"), icon("coin", 16, 16, gold).texture);
        assert_eq!(file(&java, "assets/alpha/textures/font/star.png"), icon("star", 8, 8, white).texture);
        // and as a mark on the locator bar, square
        assert_eq!(parsed(&java, "assets/gems/waypoint_style/heart.json"), serde_json::json!({ "sprites": ["gems:heart"] }));
        let heart = Image::decode_png(file(&java, "assets/gems/textures/gui/sprites/hud/locator_bar_dot/heart.png")).expect("a picture");
        assert_eq!((heart.w, heart.h), (8, 8));
        assert_eq!([1, 2, 5, 6].map(|x| heart.get(x, 7) == red), [false, true, true, false]);

        // Bedrock: one sheet of 16 by 16 cells for U+E300 to U+E3FF, each cell as large
        // as the tallest picture, every picture as tall as its cell and at its left
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let sheet = Image::decode_png(file(&bedrock, "font/glyph_E3.png")).expect("a picture");
        assert_eq!((sheet.w, sheet.h), (256, 256));
        let none = [0, 0, 0, 0];
        assert_eq!((sheet.get(0, 8), sheet.get(7, 15), sheet.get(0, 7), sheet.get(8, 15)), (white, white, none, none), "the star is as high as a letter");
        assert_eq!((sheet.get(16, 8), sheet.get(23, 15), sheet.get(16, 7), sheet.get(24, 15)), (gold, gold, none, none), "the coin is half as large");
        assert_eq!((sheet.get(32, 8), sheet.get(35, 15), sheet.get(36, 15)), (red, red, none), "the heart is half as wide");
        assert_eq!((sheet.get(48, 15), sheet.get(0, 31)), (none, none), "the other cells are empty");
        assert!(!bedrock.iter().any(|(n, _)| n == "font/glyph_E4.png" || n == "textures/item_texture.json"));
        assert_eq!(super::super::marks::bedrock_texture("gems:coin"), "textures/flint/marks/gems/coin");
        assert_eq!(file(&bedrock, "textures/flint/marks/gems/coin.png"), icon("coin", 16, 16, gold).texture);

        // the 257th icon starts the next sheet
        let many = Declared { icons: (0..257).map(|i| ("m".to_string(), icon(&format!("i{i:03}"), 2, 2, red))).collect(), ..Default::default() };
        let reg = Registry::build(check(many), 900).expect("content");
        assert_eq!(reg.icon("m:i256"), Some('\u{E400}'));
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let second = Image::decode_png(file(&bedrock, "font/glyph_E4.png")).expect("a picture");
        assert_eq!((second.w, second.get(0, 15), second.get(7, 8), second.get(8, 15)), (256, red, red, none));
    }

    /// A block with a property of its own looks as each value says: in the packs, a model and
    /// pictures more where a value has some, and the block's own for the rest.
    #[test]
    fn a_block_looks_as_the_value_of_its_property_says() {
        let test = test_content();
        let java = super::super::zip::read(&test.java.zip);
        let bin = test.block("flint_test:wood_bin").unwrap();
        assert_eq!(bin.own, [("lit".into(), vec!["false".into(), "true".into()])]);
        assert_eq!((bin.drawn[0].light, bin.drawn[1].light), (0, 9));
        let model = |name: &str| parsed(&java, &format!("assets/flint_test/models/block/{name}.json"))["textures"].clone();
        let at = |end: &str| format!("flint_test:block/wood_bin{end}");
        assert_eq!(model("wood_bin"), serde_json::json!({ "side": at(""), "front": at("_front"), "top": at(""), "bottom": at("") }));
        assert_eq!(model("wood_bin-1"), serde_json::json!({ "side": at(""), "front": at("-1_front"), "top": at(""), "bottom": at("") }));
        assert_eq!(file(&java, "assets/flint_test/textures/block/wood_bin-1_front.png"), png(16, [250, 180, 60, 255]));
        assert_eq!(parsed(&java, "assets/flint_test/items/wood_bin.json")["model"]["model"], at(""));
        // Each state in the order of the registry: the four ways, dark then lit.
        let states = parsed(&java, "assets/minecraft/blockstates/note_block.json");
        let carriers = java_blocks::carriers(bodies(&test.blocks));
        let note = carriers.iter().find(|c| c.name == java_blocks::CARRIER).unwrap();
        let shown: Vec<_> = (26..34).map(|i| states["variants"][&note.variants.iter().find(|v| v.carries == Some(i)).unwrap().name].clone()).collect();
        assert_eq!(shown[0], serde_json::json!({ "model": at("") }));
        assert_eq!(shown[1], serde_json::json!({ "model": at("-1") }));
        assert_eq!(shown[7], serde_json::json!({ "model": at("-1"), "y": 90 }), "facing east, lit");

        let bedrock = super::super::zip::read(&test.bedrock.zip);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        assert_eq!(terrain["texture_data"][&bin.drawn[1].textures[3]]["textures"], "textures/blocks/flint_test/wood_bin-1_front");
        assert_eq!(file(&bedrock, "textures/blocks/flint_test/wood_bin-1_front.png"), png(16, [250, 180, 60, 255]));
        assert_eq!(bin.drawn[1].textures[0], bin.drawn[0].textures[0], "the sides are the block's");

        // A picture for the sides is one for the top too, unless the block has another there;
        // a value that only shines looks like the one before.
        let age = |values: Vec<BlockValue>| vec![BlockProperty { name: "age".into(), values }];
        let grown = BlockValue { texture: Some(png(16, [9, 9, 9, 255])), ..value("1") };
        let crop = CustomBlock {
            bottom: Some(png(16, [1, 1, 1, 255])),
            properties: age(vec![value("0"), grown, BlockValue { light: Some(3), ..value("2") }]),
            ..block("crop", "Crop")
        };
        let modelled = CustomBlock { properties: age(vec![value("0"), BlockValue { model: Some("wheel".into()), ..value("1") }]), ..block("frame", "Frame") };
        let of = |b: CustomBlock, models| check(Declared { blocks: vec![("gems".into(), b)], models, ..Default::default() });
        let reg = Registry::build(of(crop, Vec::new()), 900).unwrap();
        let crop = reg.block("gems:crop").unwrap();
        assert_eq!(crop.drawn[1].parts, ["-1", "-1", "_bottom", "-1", "-1", "-1", "-1"].map(String::from));
        assert_eq!((crop.java_model(0), crop.java_model(1), crop.java_model(2)), ("crop".into(), "crop-1".into(), "crop".into()));
        // Drawn with a model for one value, it lets light through for all.
        let checked = of(modelled, vec![("gems".into(), test_model())]);
        assert_eq!(checked.customs()[0].look, blocks::Look::SeeThrough);
        let reg = Registry::build(checked, 900).unwrap();
        let frame = reg.block("gems:frame").unwrap();
        assert_eq!((frame.drawn[0].model, frame.drawn[1].model), (None, Some(0)));
        assert_eq!(frame.drawn[1].geometry, "geometry.flint_gems_wheel");
        assert!(super::super::zip::read(&reg.bedrock.zip).iter().any(|(n, _)| n == "models/blocks/flint_gems_wheel.geo.json"));
    }

    /// Each side of a block can have a picture of its own, and several properties say
    /// together how it looks: the last that says something has the say.
    #[test]
    fn a_block_has_a_picture_for_each_side_and_several_properties() {
        let color = |n: u8| Some(png(16, [n, n, n, 255]));
        let property = |name: &str, values| BlockProperty { name: name.into(), values };
        let chest = CustomBlock {
            top: color(1),
            back: color(4),
            left: color(5),
            right: color(6),
            properties: vec![
                property("level", vec![value("0"), BlockValue { left: color(15), light: Some(2), ..value("1") }, BlockValue { light: Some(4), ..value("2") }]),
                property("lit", vec![value("false"), BlockValue { left: color(25), front: color(23), light: Some(9), ..value("true") }]),
            ],
            ..block("chest", "Chest")
        };
        let slab = CustomBlock { left: color(5), shape: BlockShape::Slab, look: BlockLook::SeeThrough, ..block("slab", "Slab") };
        let blocks = [chest, slab].map(|b| ("gems".to_string(), b)).into();
        let checked = check(Declared { blocks, ..Default::default() });
        let custom = checked.customs().remove(0);
        assert_eq!((custom.own.len(), custom.own[0].values, custom.body().states()), (2, &["0", "1", "2"][..], 6));
        assert_eq!(custom.lights, [0, 9, 2, 9, 4, 9].map(Some), "the last one named has the say");
        let reg = Registry::build(checked, 900).unwrap();
        let chest = reg.block("gems:chest").unwrap();
        assert_eq!(chest.values_in(3).collect::<Vec<_>>(), [("level", "1"), ("lit", "true")]);
        assert_eq!(chest.drawn[0].parts, ["", "_top", "", "", "_back", "_left", "_right"].map(String::from));
        assert_eq!(chest.drawn[2].parts, ["", "_top", "", "", "_back", "-1_left", "_right"].map(String::from));
        assert_eq!(chest.drawn[3].parts, ["", "_top", "", "-1-1_front", "_back", "-1-1_left", "_right"].map(String::from));

        let java = super::super::zip::read(&reg.java.zip);
        let at = |end: &str| format!("gems:block/chest{end}");
        assert_eq!(
            parsed(&java, "assets/gems/models/block/chest-1.json"),
            serde_json::json!({ "parent": "minecraft:block/cube", "textures": {
                "particle": at(""), "up": at("_top"), "down": at(""), "north": at("-1-1_front"), "south": at("_back"), "east": at("-1-1_left"), "west": at("_right"),
            }, "elements": models::java_glowing_cube(9) })
        );
        assert_eq!(file(&java, "assets/gems/textures/block/chest-1-1_left.png"), color(25).unwrap());
        assert_eq!(chest.java_model(3), "chest-1", "lit it looks the same at every level");
        assert_eq!(chest.java_model(4), "chest", "and a level that only shines like none");
        let slab = parsed(&java, "assets/gems/models/block/slab.json");
        assert_eq!((&slab["textures"]["left"], &slab["elements"][0]["faces"]["east"]["texture"]), (&"gems:block/slab_left".into(), &"#left".into()));

        // Bedrock: the same names for its sides, and one condition for each way they combine.
        let faces: Vec<_> = chest.drawn[0].pictures.iter().map(|(face, _)| face.as_str()).collect();
        assert_eq!(faces, ["*", "east", "south", "up", "west"]);
        assert_eq!(chest.drawn[0].pictures[1].1, "flint_gems_chest_left");
        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        assert_eq!(file(&bedrock, "textures/blocks/gems/chest-1-1_front.png"), color(23).unwrap());
    }

    /// A picture that is a column moves in the world, on both editions, and everything else takes its first one.
    #[test]
    fn pictures_that_move_are_in_both_packs() {
        let colors = [[200, 0, 0, 255], [0, 200, 0, 255], [0, 0, 200, 255]];
        let column = crate::plugin::moving::tests::column(16, &colors);
        let moves = Some(crate::plugin::PictureMoves { ticks: 6, blend: true, order: vec![0, 1, 2, 1] });
        let wheel = CustomModel {
            name: "wheel".into(),
            model: serde_json::json!({ "elements": [{ "from": [0, 0, 0], "to": [16, 8, 16], "faces": { "up": { "texture": "#rim" }, "north": { "texture": "#hub" } } }] }).to_string(),
            textures: vec![("rim".into(), column.clone()), ("hub".into(), png(16, [9, 9, 9, 255]))],
            moves: moves.clone(),
        };
        let lit = BlockProperty { name: "lit".into(), values: vec![value("false"), BlockValue { front: Some(column.clone()), ..value("true") }] };
        let blocks = vec![
            CustomBlock { moves: moves.clone(), properties: vec![lit], ..block("oven", "Oven") },
            CustomBlock { moves: moves.clone(), texture: column.clone(), top: Some(png(16, [1, 2, 3, 255])), ..block("lamp", "Lamp") },
            CustomBlock { moves, model: Some("wheel".into()), look: BlockLook::SeeThrough, ..block("mill", "Mill") },
            CustomBlock { texture: column.clone(), ..block("still", "Still") },
        ];
        let mut c = crate::plugin::moving::tests::content(blocks, vec![wheel]);
        let mut notes = Vec::new();
        crate::plugin::moving::cut("gems", &mut c, &mut notes);
        assert_eq!(notes, [""; 0]);
        let of = |b| ("gems".to_string(), b);
        let declared = Declared { blocks: c.blocks.into_iter().map(of).collect(), models: c.models.into_iter().map(|m| ("gems".to_string(), m)).collect(), ..Default::default() };
        let checked = check(declared);
        assert!(checked.blocks.iter().all(|b| b.1.name != "still"), "one that does not say that it moves has a picture that is not square");
        let reg = Registry::build(checked, 900).unwrap();

        let java = super::super::zip::read(&reg.java.zip);
        for name in ["oven-1_front", "lamp", "model/wheel/rim"] {
            assert_eq!(file(&java, &format!("assets/gems/textures/block/{name}.png")), column, "{name}");
            let how = parsed(&java, &format!("assets/gems/textures/block/{name}.png.mcmeta"));
            assert_eq!(how, serde_json::json!({ "animation": { "frametime": 6, "interpolate": true, "frames": [0, 1, 2, 1] } }));
        }
        assert_eq!(java.iter().filter(|(n, _)| n.ends_with(".png.mcmeta")).count(), 3);

        let bedrock = super::super::zip::read(&reg.bedrock.zip);
        let moving = parsed(&bedrock, "textures/flipbook_textures.json");
        let one = |tile: &str| moving.as_array().unwrap().iter().find(|m| m["atlas_tile"] == tile).unwrap_or_else(|| panic!("{tile} in {moving}")).clone();
        assert_eq!(moving.as_array().unwrap().len(), 3);
        assert_eq!(
            one("flint_gems_lamp"),
            serde_json::json!({ "flipbook_texture": "textures/blocks/gems/lamp", "atlas_tile": "flint_gems_lamp", "ticks_per_frame": 6, "blend_frames": true, "frames": [0, 1, 2, 1] })
        );
        assert_eq!(file(&bedrock, "textures/blocks/gems/lamp.png"), column);
        assert_eq!(file(&bedrock, "textures/blocks/gems/model/wheel/rim.png"), column);
        let terrain = parsed(&bedrock, "textures/terrain_texture.json");
        assert_eq!(terrain["texture_data"][one("flint_gems_oven-1_front")["atlas_tile"].as_str().unwrap()]["textures"], "textures/blocks/gems/oven-1_front");
        // A form shows one of them.
        let (sprite, path) = reg.slot_picture("gems:lamp").unwrap();
        assert_eq!((sprite.as_str(), path.as_str()), ("gems:block/lamp", "textures/blocks/gems/still/lamp"));
        assert_eq!(Image::decode_png(file(&bedrock, &format!("{path}.png"))).unwrap().get(3, 3), colors[0]);
        // The model on its own is an entity there, which shows one picture of all its sides after the other.
        let controller = parsed(&bedrock, "render_controllers/flint_gems_wheel.json");
        let controller = &controller["render_controllers"]["controller.render.flint.gems_wheel"];
        assert_eq!(controller["arrays"]["textures"]["Array.steps"], serde_json::json!(["Texture.default", "Texture.skin1", "Texture.skin2", "Texture.skin1"]));
        assert_eq!(controller["textures"][0], "Array.steps[math.mod(math.floor(q.life_time * 20 / 6), 4)]");
        let third = Image::decode_png(file(&bedrock, "textures/entity/flint/gems_wheel_2.png")).unwrap();
        assert_eq!((third.w, third.h, third.get(3, 3), third.get(3, 20)), (16, 32, colors[2], [9, 9, 9, 255]));
    }

    #[test]
    fn a_property_that_makes_no_sense_is_refused() {
        let with = |name: &str, values: Vec<BlockValue>| {
            let b = CustomBlock { properties: vec![BlockProperty { name: name.into(), values }], ..block("b", "B") };
            block_problem(&b).unwrap_or_default()
        };
        let two = || vec![value("false"), value("true")];
        assert_eq!(with("lit", two()), "");
        assert_eq!(with("n", (0..16).map(|i| value(&i.to_string())).collect()), "");
        assert!(with("n", (0..17).map(|i| value(&i.to_string())).collect()).contains("17 values"));
        assert!(with("lit", vec![value("true")]).contains("1 values"));
        assert!(with("lit", vec![value("a"), value("a")]).contains("twice"));
        assert!(with("Lit", two()).contains("lowercase") && with("lit", vec![value("a"), value("b=c")]).contains("lowercase"));
        for name in ["facing", "axis", "waterlogged"] {
            assert!(with(name, two()).contains("the game changes that one itself"), "{name}");
        }
        assert!(with("lit", vec![value("a"), BlockValue { light: Some(16), ..value("b") }]).contains("0 to 15"));
        assert!(with("lit", vec![value("a"), BlockValue { top: Some(vec![1, 2]), ..value("b") }]).contains("not a PNG"));
        // Several together: not two of a name, not seven, and no more than 64 ways.
        let these = |sizes: &[usize], twice: bool| {
            let values = |n: usize| (0..n).map(|v| value(&v.to_string())).collect();
            let name = |i: usize| if twice { "p".to_string() } else { format!("p{i}") };
            let properties = sizes.iter().enumerate().map(|(i, &n)| BlockProperty { name: name(i), values: values(n) }).collect();
            block_problem(&CustomBlock { properties, ..block("b", "B") }).unwrap_or_default()
        };
        assert_eq!((these(&[2; 6], false), these(&[16, 4], false)), (String::new(), String::new()));
        assert!(these(&[2, 2], true).contains("two properties called \"p\""));
        assert!(these(&[2; 7], false).contains("7 properties") && these(&[5, 13], false).contains("65 ways"));
        // A log has no front, nor any other side of its own; every other block has them.
        let side = Some(png(16, [1, 1, 1, 255]));
        let sided = |turns| block_problem(&CustomBlock { turns, left: side.clone(), ..block("b", "B") }).unwrap_or_default();
        assert!(sided(BlockTurn::Axis).contains("no front, back, left or right"));
        assert_eq!([BlockTurn::Fixed, BlockTurn::Horizontal, BlockTurn::Facing].map(sided), [(); 3].map(|_| String::new()));
        let values = vec![value("a"), BlockValue { back: side.clone(), ..value("b") }];
        let log = CustomBlock { turns: BlockTurn::Axis, properties: vec![BlockProperty { name: "lit".into(), values }], ..block("b", "B") };
        assert!(block_problem(&log).unwrap().contains("of the value \"b\" of its property \"lit\", a block that lies along an axis"));
        // Its states count against the room there is for those of all blocks: 96 each here.
        let many = |i: usize| {
            let values = (0..16).map(|i| value(&i.to_string())).collect();
            let turns = BlockTurn::Facing;
            ("m".to_string(), CustomBlock { turns, properties: vec![BlockProperty { name: "n".into(), values }], ..block(&format!("b{i:02}"), "B") })
        };
        assert_eq!(check(Declared { blocks: (0..300).map(many).collect(), ..Default::default() }).customs().len(), blocks::MAX_CUSTOM / 96);
    }

    #[test]
    fn a_block_holds_items_in_the_slots_it_has() {
        let bin = |name: &str, slots, opens, takes: Option<&[u8]>, gives: Option<&[u8]>| CustomBlock {
            holds: Some(BlockHolds { slots, opens, takes: takes.map(Into::into), gives: gives.map(Into::into) }),
            ..block(name, "Bin")
        };
        let blocks = [
            bin("all", 54, true, None, None),
            bin("one", 1, false, None, Some(&[])),
            bin("some", 5, false, Some(&[0, 2]), Some(&[4, 4])),
            // Left out: no slots, too many, rows that are not full, slots it does not have.
            bin("none", 0, false, None, None),
            bin("many", 63, true, None, None),
            bin("uneven", 10, true, None, None),
            bin("beyond", 9, true, None, Some(&[9])),
        ];
        let checked = check(Declared { blocks: blocks.map(|b| ("t".to_string(), b)).into(), ..Default::default() });
        let held: Vec<_> = checked.customs().into_iter().map(|c| (c.name, c.holds.unwrap())).collect();
        let holds = |slots, opens, takes, gives| blocks::Holds { slots, opens, takes, gives };
        let all = (1 << 54) - 1;
        assert_eq!(held, [("t:all", holds(54, true, all, all)), ("t:one", holds(1, false, 1, 0)), ("t:some", holds(5, false, 0b101, 0b10000))]);
        assert_eq!(
            holds_problem(&BlockHolds { slots: 9, opens: true, takes: None, gives: Some(vec![9]) }).unwrap(),
            "it names slot 9, and its 9 slots are counted from 0"
        );
    }

    /// A plant that bends in the wind is so in models of packs as well, and Bedrock still finds its picture for an
    /// item that is drawn as such a block is.
    #[test]
    fn an_item_drawn_as_a_block_with_plants_has_its_look() {
        let ferns = r##"{"textures":{"a":"minecraft:block/poppy"},"elements":[{"from":[1,0,8],"to":[15,16,8],"faces":{"north":{"texture":"#a"},"south":{"texture":"#a"}}}]}"##;
        let file = |path: &str, contents: &str| ("t".to_string(), super::super::PackFile { edition: super::super::PackEdition::Java, path: path.into(), contents: contents.into() });
        let pack_files = vec![file("t/models/block/ferns.json", ferns), file("t/models/item/ferns.json", r#"{"parent":"t:block/ferns"}"#), file("t/items/ferns.json", r#"{"model":{"type":"model","model":"t:item/ferns"}}"#)];
        let mut checked = check(Declared { pack_files, ..Default::default() });
        checked.plants = Some(Arc::new(super::super::plants::tests::made()));
        let _content = with_content(Registry::build(checked, 900).unwrap());
        let content = get().unwrap();
        assert!(content.item_looks.is_some(), "the picture is found");
        let java = BTreeMap::from_iter(super::super::zip::read(&content.java.zip));
        assert!(String::from_utf8_lossy(&java["assets/t/models/block/ferns.json"]).contains("flint:block/plant/poppy"));
        assert!(java.contains_key("assets/flint/textures/block/plant/poppy.png"));
    }
}
