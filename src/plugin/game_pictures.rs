//! The game's own pictures in what plugins bring: where a plugin's content has a picture, the bytes of a PNG, it may
//! name one of the game's instead (`minecraft:block/oak_planks`, as in Java's resource packs, or `stick`, an item). Neither Flint nor the plugin has
//! those pictures in it. They come from Mojang's client jar, one by one, the first time that a plugin names them
//! (`vanilla::client`), and are the plugin's from then on, in the packs for both editions.

use super::{BlockValue, Content, ItemBehaviour, MobLook};
use crate::skin::image::Image;
use std::collections::BTreeMap;

/// What stands in the place of a picture's bytes.
const GAME: &str = "minecraft:";
/// More than any texture's name takes.
const LONGEST: usize = 200;

/// The name of the picture, if these are no picture's bytes but that.
pub fn named(bytes: &[u8]) -> Option<&str> {
    let name = std::str::from_utf8(bytes.get(..LONGEST.min(bytes.len()))?).ok()?.strip_prefix(GAME)?;
    Some(name).filter(|_| bytes.len() <= LONGEST)
}

/// The name of the picture that a plugin means: also `block/oak_planks`, and `stick`, which is what players see of that item.
fn called(bytes: &[u8], kind: Kind) -> Option<String> {
    let whole = named(bytes);
    let text = whole.or_else(|| std::str::from_utf8(bytes.get(..LONGEST.min(bytes.len()))?).ok().filter(|_| bytes.len() <= LONGEST))?;
    let of_item = || (!matches!(kind, Kind::Laid(..))).then(|| super::pictured::sprite(text)).flatten();
    let folder = |of: &str| text.starts_with(of) && !text.contains(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || "_/".contains(c)));
    of_item().or_else(|| (whole.is_some() || ["block/", "item/", "entity/"].into_iter().any(folder)).then(|| text.to_string()))
}

/// What a place for a picture takes besides one that is as wide as it is high.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Nothing: of a picture that moves, whose pictures lie below one another in the file, the first.
    Square,
    /// Those too.
    Strip,
    /// It has a layout of its own, this wide and high.
    Laid(u32, u32),
}

/// Goes through all pictures of a plugin's content.
fn each(c: &mut Content, see: &mut dyn FnMut(&mut Vec<u8>, Kind)) {
    use Kind::{Laid, Square, Strip};
    fn some<'a>(all: impl IntoIterator<Item = &'a mut Option<Vec<u8>>>, kind: Kind, see: &mut dyn FnMut(&mut Vec<u8>, Kind)) {
        all.into_iter().flatten().for_each(|png| see(png, kind));
    }
    for it in &mut c.items {
        see(&mut it.texture, Square);
        some(it.in_hand.as_mut().map(|h| &mut h.texture), Square, see);
        match &mut it.behaviour {
            ItemBehaviour::Armour(a) => {
                some([&mut a.view], Laid(640, 360), see);
                some([&mut a.wings], Laid(64, 32), see);
                if let Some(worn) = &mut a.worn {
                    see(&mut worn.texture, Laid(64, 32));
                    some([&mut worn.baby], Laid(64, 64), see);
                }
            }
            ItemBehaviour::Shield(s) => see(&mut s.texture, Laid(64, 64)),
            ItemBehaviour::Held(h) => h.stages.iter_mut().for_each(|s| see(&mut s.texture, Square)),
            ItemBehaviour::Plain | ItemBehaviour::Food(_) | ItemBehaviour::Tool(_) => {}
        }
    }
    for b in &mut c.blocks {
        let kind = if b.moves.is_some() { Strip } else { Square };
        see(&mut b.texture, kind);
        some([&mut b.top, &mut b.bottom, &mut b.front, &mut b.back, &mut b.left, &mut b.right], kind, see);
        some([&mut b.item_texture], Square, see);
        for BlockValue { texture, top, bottom, front, back, left, right, .. } in b.properties.iter_mut().flat_map(|p| &mut p.values) {
            some([texture, top, bottom, front, back, left, right], kind, see);
        }
    }
    c.icons.iter_mut().for_each(|i| see(&mut i.texture, Square));
    c.picture_changes.iter_mut().for_each(|p| see(&mut p.texture, if p.moves.is_some() { Strip } else { Square }));
    c.menu_pictures.iter_mut().for_each(|m| see(&mut m.texture, Laid(16, 16)));
    for m in &mut c.models {
        let kind = if m.moves.is_some() { Strip } else { Square };
        m.textures.iter_mut().for_each(|(_, png)| see(png, kind));
    }
    c.particles.iter_mut().for_each(|p| see(&mut p.texture, Strip));
    c.paintings.iter_mut().for_each(|p| see(&mut p.picture, Laid(16, 16)));
    c.skins.iter_mut().for_each(|s| see(&mut s.picture, Laid(64, 64)));
    for m in &mut c.mobs {
        some([&mut m.egg], Square, see);
        match &mut m.look {
            MobLook::Person(png) | MobLook::SlimPerson(png) => see(png, Laid(64, 64)),
            MobLook::Shape(s) => see(&mut s.texture, Laid(64, 64)),
            MobLook::Same => {}
        }
    }
}

/// Where the pictures are: none for one that the game does not have, an error if that could not be found out. The second
/// word is whether to ask who may keep us waiting.
pub type Source<'a> = &'a dyn Fn(&str, bool) -> Result<Option<Vec<u8>>, String>;

/// Puts the game's pictures where a plugin names them. What cannot be had is pink and black, as in the game itself. Once
/// Mojang could not be reached (`away`) nobody waits for it again: what is missing then comes with the next start.
pub fn fill(id: &str, c: &mut Content, source: Source, away: &mut bool, notes: &mut Vec<String>) {
    let mut had: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    let mut why = None;
    let mut find = |name: &str| match source(name, !*away) {
        Ok(Some(png)) => Some(png),
        Ok(None) => {
            notes.push(format!("{id}: the game has no picture {name}"));
            None
        }
        Err(e) => {
            why.get_or_insert(e);
            *away = true;
            None
        }
    };
    each(c, &mut |bytes, kind| {
        let Some(name) = called(bytes, kind) else { return };
        let png = had.entry(name).or_insert_with_key(|name| find(name));
        *bytes = png.as_deref().and_then(|png| fitting(png, kind)).unwrap_or_else(|| missing(kind));
    });
    if let Some(why) = why {
        notes.push(format!("{id}: pictures of the game's that it uses are not there yet, they are looked for again at the next start: {why}"));
    }
}

/// The picture as this place takes it.
fn fitting(png: &[u8], kind: Kind) -> Option<Vec<u8>> {
    let (w, h) = super::content::png_size(png)?;
    if kind != Kind::Square || h <= w || h % w != 0 {
        return Some(png.to_vec());
    }
    let all = Image::decode_png(png).ok()?;
    Image::from_rgba(w, w, &all.rgba[..(w * w * 4) as usize]).map(|first| first.encode_png())
}

fn missing(kind: Kind) -> Vec<u8> {
    let (w, h) = if let Kind::Laid(w, h) = kind { (w, h) } else { (16, 16) };
    let mut out = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let pink = (x * 2 / w.min(h)).is_multiple_of(2) == (y * 2 / w.min(h)).is_multiple_of(2);
            out.set(x, y, if pink { [248, 0, 248, 255] } else { [0, 0, 0, 255] });
        }
    }
    out.encode_png()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::moving::tests::{column, content};

    /// Every place for bytes that a plugin's content has is one for a picture, which `each` sees, or it is named here.
    #[test]
    fn no_picture_is_forgotten() {
        let api = include_str!("../../plugin-sdk/wit/flint.wit");
        let (before, content) = api.split_once("    record content {").unwrap();
        let mut held: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut within = "";
        for line in before.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix("record ").or_else(|| line.strip_prefix("variant ")) {
                within = name.trim_end_matches(" {");
            } else if line.contains("list<u8>") && !line.starts_with("///") {
                held.entry(within).or_default().push(line.split([':', '(']).next().unwrap());
            }
        }
        assert!(content.contains("blocks: list<custom-block>"));
        let mut all: Vec<String> = held.iter().flat_map(|(of, fields)| fields.iter().map(move |f| format!("{of}.{f}"))).collect();
        // Slots of a block that holds items, biomes, waves, sounds and files.
        let others = [
            "block-holds.gives",
            "block-holds.takes",
            "covered-sea.cover",
            "custom-particle.file",
            "custom-sound.files",
            "made-chunk.biomes",
            "pack-file.contents",
            "world-file.contents",
        ];
        let pictures = [
            "armour-spec.view wings",
            "block-value.texture top bottom front back left right",
            "custom-block.texture top bottom front back left right item-texture",
            "custom-icon.texture",
            "custom-item.texture",
            "custom-mob.egg",
            "custom-model.textures",
            "custom-painting.picture",
            "custom-particle.texture",
            "custom-skin.picture",
            "held-stage.texture",
            "in-hand.texture",
            "menu-picture.texture",
            "mob-look.person slim-person",
            "mob-shape.texture",
            "picture-change.texture",
            "shield-spec.texture",
            "worn-look.texture baby",
        ];
        let of_one = |line: &str| {
            let (of, fields) = line.split_once('.').unwrap();
            fields.split(' ').map(|f| format!("{of}.{f}")).collect::<Vec<_>>()
        };
        let mut known: Vec<String> = pictures.into_iter().chain(others).flat_map(of_one).collect();
        (known.sort(), all.sort());
        assert_eq!(all, known, "a new field with bytes: is it a picture? Then `each` has to see it");
    }

    fn block(c: &mut Content, name: &str, texture: &[u8]) {
        let png = |bytes: &[u8]| Some(bytes.to_vec());
        c.blocks.push(crate::plugin::content::tests::block(name, "B"));
        let b = c.blocks.last_mut().unwrap();
        (b.texture, b.top) = (texture.to_vec(), png(b"minecraft:block/far"));
    }

    #[test]
    fn names_of_pictures_become_them() {
        let (red, blue) = ([200, 0, 0, 255], [0, 0, 200, 255]);
        let own = column(16, &[blue]);
        let mut c = content(Vec::new(), Vec::new());
        block(&mut c, "plain", b"minecraft:block/planks");
        block(&mut c, "first", b"minecraft:block/fire");
        block(&mut c, "moves", b"minecraft:block/fire");
        block(&mut c, "own", &own);
        c.blocks[2].moves = Some(crate::plugin::PictureMoves { ticks: 1, blend: false, order: Vec::new() });
        let asked = std::cell::RefCell::new(Vec::new());
        let source = |name: &str, ask: bool| {
            asked.borrow_mut().push(format!("{name} {ask}"));
            match name {
                "block/planks" => Ok(Some(column(16, &[red]))),
                "block/fire" => Ok(Some(column(16, &[red, blue]))),
                "block/none" => Ok(None),
                _ => Err("no net".to_string()),
            }
        };
        let (mut notes, mut away) = (Vec::new(), false);
        c.blocks[1].bottom = Some(b"minecraft:block/none".to_vec());
        fill("gems", &mut c, &source, &mut away, &mut notes);
        assert!(away);
        let textures: Vec<&[u8]> = c.blocks.iter().map(|b| b.texture.as_slice()).collect();
        assert_eq!(textures, [column(16, &[red]), column(16, &[red]), column(16, &[red, blue]), own.clone()]);
        let away = Image::decode_png(c.blocks[0].top.as_ref().unwrap()).unwrap();
        assert_eq!((away.w, away.h, away.get(0, 0), away.get(8, 0), away.get(8, 8)), (16, 16, [248, 0, 248, 255], [0, 0, 0, 255], [248, 0, 248, 255]));
        assert_eq!(*asked.borrow(), ["block/planks true", "block/far true", "block/fire false", "block/none false"], "each once");
        assert_eq!(notes.len(), 2);
        assert!(notes[0] == "gems: the game has no picture block/none" && notes[1].ends_with("next start: no net"));
        assert_eq!((named(b"minecraft:item/apple"), named(b"gems:item/apple"), named(&own)), (Some("item/apple"), None, None));
        let of = |text: &str| called(text.as_bytes(), Kind::Square);
        assert_eq!(["stick", "minecraft:stick", "bow", "netherite_block", "compass"].map(|t| of(t).unwrap()), ["item/stick", "item/stick", "item/bow", "block/netherite_block", "item/compass_16"]);
        assert_eq!(["block/dirt", "minecraft:gui/x", "minecraft:nothing"].map(|t| of(t).unwrap()), ["block/dirt", "gui/x", "nothing"]);
        assert_eq!(["ruby", "stick.png", "block/dirt.png", "", "gems:stick"].map(of), [const { None }; 5]);
        assert_eq!((called(&own, Kind::Square), called(b"stick", Kind::Laid(64, 64))), (None, None));
    }
}
