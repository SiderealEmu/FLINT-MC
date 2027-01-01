//! Pictures on the buttons of forms: an item as one sees it in a slot, an icon of a plugin's, the
//! face of a player. A plugin names what it wants, and each edition is told where its game finds it:
//! Java as a part of the button's words (a sprite of an atlas, a character, a head), Bedrock as the
//! path of a picture in a resource pack.
//!
//! Which of the game's own pictures stands for an item is in `src/assets/item_pictures.txt`
//! (`tools/gen_item_pictures.py`). None of them is in Flint: the players' games have them.

use super::content;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use std::collections::HashMap;
use std::sync::OnceLock;

/// What a button shows beside its words.
#[derive(Debug, Clone, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Picture {
    /// An item by its id, the game's or a plugin's.
    Item(String),
    /// An icon of a plugin's (`gems:coin`).
    Icon(String),
    /// An item with a look that a resource pack gives it, by where Bedrock's pack has the picture.
    Look(String),
}

/// One of the game's own items: Java's sprite, the colour it is drawn in, and Bedrock's path.
struct Shown {
    sprite: &'static str,
    colour: Option<&'static str>,
    path: &'static str,
}

/// The items whose pictures are not simply called as they are (see the generator).
fn listed(name: &str) -> Option<&'static Shown> {
    static LIST: OnceLock<HashMap<&'static str, Shown>> = OnceLock::new();
    let list = LIST.get_or_init(|| {
        let line = |line: &'static str| {
            let mut words = line.split(' ');
            Some((words.next()?, Shown { sprite: words.next()?, path: words.next()?, colour: words.next() }))
        };
        include_str!("../assets/item_pictures.txt").lines().filter_map(line).collect()
    });
    list.get(name)
}

/// The sprite, its colour and the path for an item of the game's.
fn of_the_game(name: &str) -> (String, Option<&'static str>, String) {
    let shown = listed(name);
    let called = |what: &str, item: &str, block: &str| match what {
        "i" => format!("{item}/{name}"),
        "b" => format!("{block}/{name}"),
        other => other.to_string(),
    };
    let (sprite, path) = shown.map_or(("i", "i"), |s| (s.sprite, s.path));
    (format!("minecraft:{}", called(sprite, "item", "block")), shown.and_then(|s| s.colour), format!("textures/{}", called(path, "items", "blocks")))
}

/// Where Bedrock's pack has the picture of an item that is drawn flat and in no colour but its own (`textures/items/bow_standby`).
pub fn flat_picture(name: &str) -> Option<String> {
    // (Drawn in the colour of what is in them.)
    const COLOURED: [&str; 7] = ["potion", "splash_potion", "lingering_potion", "tipped_arrow", "firework_star", "filled_map", "wolf_armor"];
    let (_, colour, path) = of_the_game(name);
    (colour.is_none() && !COLOURED.contains(&name) && path.starts_with("textures/items/")).then_some(path)
}

/// The picture in Java's packs of what one sees of an item of the game's in a slot: `item/stick`, `block/stone`.
pub fn sprite(item: &str) -> Option<String> {
    let is = crate::data::items::ITEMS.iter().any(|one| one.name == item);
    is.then(|| of_the_game(item).0.trim_start_matches("minecraft:").to_string())
}

/// The same, and the colour it is drawn in (`a06540`) if that is not its own.
pub fn drawn_as(item: &str) -> Option<(String, Option<u32>)> {
    let colour = of_the_game(item).1.and_then(|c| u32::from_str_radix(c, 16).ok());
    Some((sprite(item).filter(|_| item != "air")?, colour))
}

/// The game's items (by number) that a sprite of Java's stands for, `block/stone`.
pub fn shown_by(sprite: &str) -> &'static [u16] {
    static ITEMS: OnceLock<HashMap<String, Vec<u16>>> = OnceLock::new();
    let items = ITEMS.get_or_init(|| {
        let mut all: HashMap<String, Vec<u16>> = HashMap::new();
        for (i, item) in crate::data::items::ITEMS.iter().enumerate() {
            let sprite = of_the_game(item.name).0;
            all.entry(sprite.trim_start_matches("minecraft:").to_string()).or_default().push(i as u16);
        }
        all
    });
    items.get(sprite).map_or(&[], |l| l)
}

fn text(s: &str) -> Tag {
    Tag::String(s.to_string())
}

/// A part of a line that is drawn as it is: no colour of the words around it, no shadow.
fn part(entries: Vec<(&str, Tag)>, colour: Option<&str>) -> Tag {
    let mut c = Compound::new();
    entries.into_iter().for_each(|(k, v)| c.insert(k, v));
    c.insert("color", colour.map_or_else(|| text("white"), |c| Tag::String(format!("#{c}"))));
    c.insert("shadow_color", Tag::Int(0));
    Tag::Compound(c)
}

impl From<super::ButtonPicture> for Picture {
    fn from(p: super::ButtonPicture) -> Picture {
        match p {
            super::ButtonPicture::Item(id) => Picture::Item(super::recipes::full_id(&id)),
            super::ButtonPicture::Icon(id) => Picture::Icon(id),
        }
    }
}

impl Picture {
    /// What a stack looks like in a slot.
    pub fn of(s: &ItemStack) -> Picture {
        if let Some(id) = content::item_id_of(s) {
            return Picture::Item(id.into());
        }
        match super::item_looks::of(s).and_then(super::item_looks::own_picture) {
            Some(path) => Picture::Look(path),
            None => Picture::Item(format!("minecraft:{}", s.info().name)),
        }
    }

    /// Why there can be no such picture.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Picture::Item(id) => {
                let known = match id.strip_prefix("minecraft:") {
                    Some(name) => name != "air" && crate::data::items::item_id(name).is_some(),
                    None => content::get().is_some_and(|c| c.slot_picture(id).is_some()),
                };
                if known { Ok(()) } else { Err(format!("a button cannot show \"{id}\": there is no such item")) }
            }
            // (Another plugin's may be there or not, as in text.)
            Picture::Icon(_) | Picture::Look(_) => Ok(()),
        }
    }

    /// The picture as a part of a line on Java.
    pub fn java(&self) -> Option<Tag> {
        let sprite = |id: String, colour| {
            let atlas = if id.split(':').next_back().is_some_and(|p| p.starts_with("block/")) { "minecraft:blocks" } else { "minecraft:items" };
            part(vec![("object", text("atlas")), ("atlas", text(atlas)), ("sprite", Tag::String(id))], colour)
        };
        match self {
            Picture::Item(id) => Some(match id.strip_prefix("minecraft:") {
                Some(name) => {
                    let (id, colour, _) = of_the_game(name);
                    sprite(id, colour)
                }
                None => sprite(content::get()?.slot_picture(id)?.0, None),
            }),
            Picture::Icon(id) => Some(part(vec![("text", Tag::String(content::get()?.icon(id)?.to_string()))], None)),
            Picture::Look(_) => None,
        }
    }

    /// Where a Bedrock client finds it.
    pub fn bedrock(&self) -> Option<String> {
        match self {
            Picture::Item(id) => match id.strip_prefix("minecraft:") {
                Some(name) => Some(of_the_game(name).2),
                None => Some(content::get()?.slot_picture(id)?.1),
            },
            Picture::Icon(id) => content::get()?.icon_picture(id),
            Picture::Look(path) => Some(path.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items;

    fn java(p: &Picture) -> [Option<String>; 4] {
        let Some(Tag::Compound(c)) = p.java() else { return [const { None }; 4] };
        assert_eq!(c.int("shadow_color"), Some(0));
        ["atlas", "sprite", "text", "color"].map(|k| c.str(k).map(String::from))
    }

    fn item(id: &str) -> Picture {
        Picture::Item(id.into())
    }

    #[test]
    fn items_of_the_game_are_shown_by_its_own_pictures() {
        let some = |words: [&str; 3]| [Some(words[0].into()), Some(words[1].into()), None, Some(words[2].into())];
        assert_eq!(java(&item("minecraft:diamond")), some(["minecraft:items", "minecraft:item/diamond", "white"]));
        assert_eq!(item("minecraft:diamond").bedrock().unwrap(), "textures/items/diamond");
        assert_eq!(java(&item("minecraft:oak_planks")), some(["minecraft:blocks", "minecraft:block/oak_planks", "white"]));
        assert_eq!(item("minecraft:oak_planks").bedrock().unwrap(), "textures/blocks/planks_oak");
        // What is grey in the picture has the colour that the game gives it.
        assert_eq!(java(&item("minecraft:oak_leaves")), some(["minecraft:blocks", "minecraft:block/oak_leaves", "#48b518"]));
        // Bedrock's older names, and what the game draws by code.
        assert_eq!(item("minecraft:golden_apple").bedrock().unwrap(), "textures/items/apple_golden");
        assert_eq!(item("minecraft:chest").bedrock().unwrap(), "textures/blocks/chest_front");
        // (Every item that is listed is one, and is there once.)
        let list: Vec<&str> = include_str!("../assets/item_pictures.txt").lines().map(|l| l.split(' ').next().unwrap()).collect();
        assert!(list.iter().all(|name| items::item_id(name).is_some()), "run tools/gen_item_pictures.py again");
        assert_eq!(list.iter().collect::<std::collections::HashSet<_>>().len(), list.len());
    }

    #[test]
    fn a_picture_of_what_nobody_has_is_refused() {
        assert_eq!(item("minecraft:stone").check(), Ok(()));
        // (`diamond` will do, as everywhere.)
        assert_eq!(Picture::from(super::super::ButtonPicture::Item("diamond".into())), item("minecraft:diamond"));
        for id in ["minecraft:nothing", "minecraft:air", "stone", "gems:nothing", ""] {
            assert_eq!(item(id).check().unwrap_err(), format!("a button cannot show \"{id}\": there is no such item"));
        }
        let icon = Picture::Icon("nobody:nothing".into());
        assert_eq!((icon.check(), icon.java(), icon.bedrock()), (Ok(()), None, None));
    }
}
