//! Lookups over the generated interaction tables (`data/interact_gen.rs`): built once,
//! then one array read by item or block.

use crate::data::interact_gen::{Bv, COMPOSTABLE, DISCS, POTTED};
use crate::game::item::ItemStack;
use crate::game::item_ways::kept_sound;
use crate::data::items::{ITEMS, item_id};
use crate::nbt::{Compound, Tag};
use crate::data::blocks::registry;
use crate::text::Text;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The chance in percent that the item adds a layer to a composter (0: not compostable).
pub fn compost_chance(item: u16) -> u8 {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = vec![0; ITEMS.len()];
        for &(name, chance) in COMPOSTABLE {
            if let Some(i) = item_id(name) {
                t[i as usize] = chance;
            }
        }
        t
    });
    t.get(item as usize).copied().unwrap_or(0)
}

/// One potted plant.
#[derive(Clone, Copy)]
pub struct Potted {
    /// The potted block's state.
    pub state: u16,
    /// The item that goes in and comes out.
    pub item: u16,
    /// Its row in `POTTED` (the plant as a Bedrock block).
    row: usize,
}

struct Pots {
    /// By block index: the row + 1 of a potted plant.
    by_block: Vec<u8>,
    /// By item: the row + 1 of the plant it pots.
    by_item: Vec<u8>,
    rows: Vec<Potted>,
}

fn pots() -> &'static Pots {
    static T: OnceLock<Pots> = OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let mut p = Pots { by_block: vec![0; r.blocks.len()], by_item: vec![0; ITEMS.len()], rows: Vec::new() };
        for (row, &(block, item, _, _)) in POTTED.iter().enumerate() {
            let (Some(b), Some(item)) = (r.block(block), item_id(item)) else { continue };
            p.rows.push(Potted { state: b.default, item, row });
            p.by_block[r.block_index(b.default) as usize] = p.rows.len() as u8;
            p.by_item[item as usize] = p.rows.len() as u8;
        }
        p
    })
}

/// The plant a potted block holds.
pub fn potted(state: u16) -> Option<Potted> {
    let p = pots();
    match p.by_block[registry().block_index(state) as usize] {
        0 => None,
        i => Some(p.rows[i as usize - 1]),
    }
}

/// The potted plant an item makes in an empty flower pot (vanilla `POTTED_BY_CONTENT`).
pub fn potted_by_item(item: u16) -> Option<Potted> {
    let p = pots();
    match p.by_item.get(item as usize).copied().unwrap_or(0) {
        0 => None,
        i => Some(p.rows[i as usize - 1]),
    }
}

impl Potted {
    /// Bedrock's `PlantBlock` of a flower pot's block actor: the plant as a block state
    /// (none for a plant Bedrock does not have).
    pub fn bedrock_plant(&self) -> Option<Compound> {
        let (_, _, name, states) = POTTED[self.row];
        if name.is_empty() {
            return None;
        }
        let mut st = Compound::new();
        for &(k, v) in states {
            st.insert(k, match v {
                Bv::B(b) => Tag::Byte(b),
                Bv::I(i) => Tag::Int(i),
                Bv::S(s) => Tag::String(s.into()),
            });
        }
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("states", Tag::Compound(st));
        c.insert("version", Tag::Int(BEDROCK_BLOCK_VERSION));
        Some(c)
    }
}

/// One jukebox song (vanilla `JukeboxSong`, an entry of the `jukebox_song` registry).
pub struct Song {
    pub name: &'static str,
    /// `lengthInTicks`: its length in seconds times 20, rounded up.
    pub ticks: i64,
    /// What a comparator reads from a jukebox that holds the song's disc.
    pub comparator: u8,
    /// The sound it is, as Java has it ("music_disc.13", "gems:waltz").
    pub sound: &'static str,
    /// The Bedrock level sound that plays it ("record.13"). None: Bedrock has no record of it
    /// and is played the sound itself.
    pub bedrock: Option<&'static str>,
    /// What a data pack or a plugin calls it. None for the game's own songs.
    pub title: Option<Text>,
}

impl Song {
    /// `hasFinished`: a song is over a second after its last note.
    pub fn finished(&self, ticks: i64) -> bool {
        ticks >= self.ticks + 20
    }

    /// Its name as Bedrock players read it: their game's own text, or a data pack's.
    pub fn bedrock_name(&self) -> String {
        self.title.as_ref().map_or_else(|| format!("%item.record_{}.desc", self.name), Text::to_bedrock)
    }
}

/// The sound a data pack's file names in `sound_event`, by its id or as a sound of its own
/// (`{"sound_id": ...}`), without `minecraft:`.
fn sound_event(file: &serde_json::Value) -> Option<&str> {
    let sound = &file["sound_event"];
    sound.as_str().or_else(|| sound["sound_id"].as_str()).map(|s| s.strip_prefix("minecraft:").unwrap_or(s))
}

fn kept(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// What a data pack or a plugin says a thing in `folder` is called.
fn title(folder: &str, name: &str) -> Option<Text> {
    let own = crate::data::start_files::get(&format!("{folder}/{name}")).flatten()?;
    Some(Text(crate::game::predicate::json_tag(own.get("description")?)))
}

struct Songs {
    /// In network order: a song's index is its registry id (the data of level event 1010).
    list: Vec<Song>,
    /// By item: the song + 1 its `jukebox_playable` component names.
    by_item: Vec<u16>,
}

fn song_table() -> &'static Songs {
    static T: OnceLock<Songs> = OnceLock::new();
    T.get_or_init(|| {
        let list: Vec<Song> = crate::data::java_registry("jukebox_song")
            .iter()
            .map(|&name| {
                // Lengths and comparator outputs are the data pack's (`jukebox_song/*.json`).
                let json = crate::data::items::datapack_json(&format!("jukebox_song/{name}"));
                let num = |k: &str| json.as_ref().and_then(|j| j[k].as_f64()).unwrap_or(0.0);
                // `Mth.ceil(lengthInSeconds * 20.0F)`, in float as vanilla does.
                let ticks = (num("length_in_seconds") as f32 * 20.0).ceil() as i64;
                // A data pack's song may play a vanilla disc's music under a name of its own.
                let sound = kept(json.as_ref().and_then(sound_event).map_or_else(|| format!("music_disc.{name}"), str::to_string));
                let bedrock = sound.strip_prefix("music_disc.").map(|disc| kept(format!("record.{disc}")));
                Song { name, ticks, comparator: num("comparator_output") as u8, sound, bedrock, title: title("jukebox_song", name) }
            })
            .collect();
        let mut by_item = vec![0; ITEMS.len()];
        for &(item, song) in DISCS {
            if let (Some(i), Some(s)) = (item_id(item), list.iter().position(|s| s.name == song)) {
                by_item[i as usize] = s as u16 + 1;
            }
        }
        Songs { list, by_item }
    })
}

/// A song by its registry id.
pub fn song(id: u16) -> Option<&'static Song> {
    song_table().list.get(id as usize)
}

/// A song's registry id by name ("minecraft:cat").
pub fn song_by_name(name: &str) -> Option<u16> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    song_table().list.iter().position(|s| s.name == n).map(|i| i as u16)
}

/// The song an item plays in a jukebox (`JukeboxSong.fromStack`): its `jukebox_playable`
/// component, which music discs have from the start and any item can be given, or what a
/// plugin says of its item.
pub fn song_of(stack: &ItemStack) -> Option<u16> {
    if stack.is_empty() {
        return None;
    }
    if let Some(c) = &stack.components {
        if let Some(t) = c.get("minecraft:jukebox_playable") {
            return song_by_name(t.as_str().or_else(|| t.as_compound().and_then(|c| c.str("song")))?);
        }
        if c.get("!minecraft:jukebox_playable").is_some() {
            return None;
        }
    }
    if let Some(song) = crate::plugin::content::get().and_then(|c| c.of(stack)).and_then(|it| it.song.as_deref()) {
        return song_by_name(song);
    }
    match song_table().by_item.get(stack.id as usize).copied().unwrap_or(0) {
        0 => None,
        i => Some(i - 1),
    }
}

/// What a goat horn sounds (vanilla `Instrument`).
#[derive(Clone)]
pub struct Horn {
    /// As Java has it ("item.goat_horn.sound.0").
    pub sound: &'static str,
    /// The Bedrock level sound for it. None: Bedrock is played the sound itself.
    pub bedrock: Option<&'static str>,
    /// How long it is held up, and until any horn sounds again.
    pub ticks: i32,
    /// In blocks.
    pub range: f32,
    /// How much a horn that can wear down does with each call.
    pub wear: i32,
    /// What a data pack or a plugin calls it. None for the game's own.
    pub title: Option<Text>,
}

impl Horn {
    fn read(file: &serde_json::Value, title: Option<Text>) -> Horn {
        const CALLS: [&str; 8] = ["horn_call0", "horn_call1", "horn_call2", "horn_call3", "horn_call4", "horn_call5", "horn_call6", "horn_call7"];
        let sound = sound_event(file).and_then(kept_sound).unwrap_or_default();
        let number = sound.strip_prefix("item.goat_horn.sound.").and_then(|n| n.parse::<usize>().ok());
        let num = |k: &str| file[k].as_f64().unwrap_or(0.0) as f32;
        Horn {
            sound,
            bedrock: number.and_then(|n| CALLS.get(n).copied()),
            ticks: (num("use_duration") * 20.0).floor() as i32,
            range: num("range"),
            wear: num("durability_damage") as i32,
            title,
        }
    }
}

/// What a goat horn sounds (its `instrument` component; the first of all where it says nothing).
/// None: nothing, or an instrument that is not there.
pub fn horn_of(stack: &ItemStack) -> Option<Cow<'static, Horn>> {
    static T: OnceLock<HashMap<&'static str, Horn>> = OnceLock::new();
    if stack.components.as_ref().is_some_and(|c| c.get("!minecraft:instrument").is_some()) {
        return None;
    }
    let name = match stack.component("instrument") {
        Some(Tag::Compound(own)) => {
            let file = crate::game::predicate::tag_json(&Tag::Compound(own.clone()));
            return Some(Cow::Owned(Horn::read(&file, own.get("description").cloned().map(Text))));
        }
        Some(t) => t.as_str()?,
        None => "ponder_goat_horn",
    };
    let table = T.get_or_init(|| {
        let read = |&name: &&'static str| Some((name, Horn::read(&crate::data::items::datapack_json(&format!("instrument/{name}"))?, title("instrument", name))));
        crate::data::java_registry("instrument").iter().filter_map(read).collect()
    });
    table.get(name.strip_prefix("minecraft:").unwrap_or(name)).map(Cow::Borrowed)
}

/// The block state version of the Bedrock 1.26.70 block table these states come from.
const BEDROCK_BLOCK_VERSION: i32 = crate::data::bedrock_states::VERSION;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_resolve() {
        assert_eq!(compost_chance(item_id("wheat_seeds").unwrap()), 30);
        assert_eq!(compost_chance(item_id("cake").unwrap()), 100);
        assert_eq!(compost_chance(item_id("stone").unwrap()), 0);
        // Every row names a block and an item this version has.
        assert_eq!(pots().rows.len(), POTTED.len());
        let r = registry();
        let poppy = potted_by_item(item_id("poppy").unwrap()).unwrap();
        assert_eq!(r.block_of(poppy.state).name, "potted_poppy");
        assert_eq!(potted(poppy.state).unwrap().item, item_id("poppy").unwrap());
        assert!(potted(r.block("flower_pot").unwrap().default).is_none());
        let azalea = potted(r.block("potted_azalea_bush").unwrap().default).unwrap();
        assert_eq!(azalea.item, item_id("azalea").unwrap());
        let plant = potted_by_item(item_id("oak_sapling").unwrap()).unwrap().bedrock_plant().unwrap();
        assert_eq!(plant.str("name"), Some("minecraft:oak_sapling"));
        assert_eq!(plant.compound("states").and_then(|s| s.int("age_bit")), Some(0));
    }

    #[test]
    fn songs_resolve() {
        // Every disc names a song of the registry, and every song has a length.
        assert_eq!(DISCS.iter().filter(|(i, _)| song_of(&ItemStack::new(item_id(i).unwrap(), 1)).is_some()).count(), DISCS.len());
        assert!(song_table().list.iter().all(|s| s.ticks > 0 && s.comparator > 0));
        let thirteen = song(song_of(&ItemStack::new(item_id("music_disc_13").unwrap(), 1)).unwrap()).unwrap();
        assert_eq!((thirteen.name, thirteen.ticks, thirteen.comparator, thirteen.bedrock), ("13", 3560, 1, Some("record.13")));
        assert_eq!((thirteen.sound, thirteen.bedrock_name().as_str()), ("music_disc.13", "%item.record_13.desc"));
        assert!(!thirteen.finished(3579) && thirteen.finished(3580));
        // Any item can be made playable, and a disc can lose its song.
        let mut stick = ItemStack::new(item_id("stick").unwrap(), 1);
        assert_eq!(song_of(&stick), None);
        stick.set_component("jukebox_playable", Tag::String("minecraft:cat".into()));
        assert_eq!(song_of(&stick), song_by_name("cat"));
        let mut disc = ItemStack::new(item_id("music_disc_cat").unwrap(), 1);
        disc.components.get_or_insert_with(Default::default).insert("!minecraft:jukebox_playable", Tag::Compound(Compound::new()));
        assert_eq!(song_of(&disc), None);
    }
}
