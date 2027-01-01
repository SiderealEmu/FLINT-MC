//! Items on a player's screen (`show-item`), drawn as a slot shows them: 16 by 16 pixels, and the bar that says how worn
//! they are.
//!
//! What they are drawn from is in the plugins' resource pack for Java or comes from Mojang (`vanilla::client`), so
//! another thread gets it, one picture after the other, and until then there is nothing to show. None of the game's
//! pictures is in Flint.

use super::pictures::{self, COLORS, solid};
use super::{ScreenCorner, ScreenPicture, content, pictured};
use crate::game::ItemStack;
use crate::nbt::Tag;
use crate::skin::image::Image;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How many a player has at most, and how far down they may be.
pub const MOST: usize = 12;
const DOWN: u8 = 200;
const SIDE: usize = 16;
/// What could not be had is asked for again after this long, if anybody still wants it.
const AGAIN: Duration = Duration::from_secs(60);
/// More pictures than this are not kept.
const KEPT: usize = 2048;
/// A shield has no picture of its own, only what its model is covered with: where its front is there, in 64ths, and where
/// that goes in a slot.
const SHIELD: &str = "entity/shield/shield_base_nopattern";
const SHIELD_FRONT: [[u32; 4]; 2] = [[1, 1, 12, 22], [3, 0, 9, 16]];

/// An item at its place.
pub struct OnScreen {
    look: Look,
    corner: ScreenCorner,
    x: i32,
    y: u8,
    /// It is among the player's pictures.
    pub drawn: bool,
}

/// All that makes it look as it does.
#[derive(Clone, PartialEq, Debug)]
struct Look {
    /// The pictures it is made of, one over the other, and the colour each is drawn in.
    layers: Vec<(Texture, Option<u32>)>,
    bar: Option<Bar>,
}

/// A picture by its name in a resource pack for Java (`item/stick`), and for a plugin's the pack that has it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Texture {
    name: String,
    pack: Option<Uuid>,
}

/// How long the bar below an item is, and its colour.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Bar {
    long: usize,
    color: u32,
}

impl Bar {
    /// As the game has it (`Item.getBarWidth`, `getBarColor`): from green over yellow to red.
    fn of(s: &ItemStack) -> Option<Bar> {
        let (most, worn) = (f32::from(s.max_damage()), f32::from(s.damage()));
        if !s.is_damageable() || worn == 0.0 {
            return None;
        }
        let left = ((most - worn) / most).clamp(0.0, 1.0);
        // (A third of the way round the colours: red to yellow, yellow to green.)
        let [r, g] = [(2.0 - left * 2.0).min(1.0), (left * 2.0).min(1.0)].map(|c| (c * 255.0) as u32);
        Some(Bar { long: (left * 13.0).round() as usize, color: 0xff00_0000 | r << 16 | g << 8 })
    }
}

impl Look {
    fn of(s: &ItemStack) -> Option<Look> {
        let bar = Bar::of(s);
        if let Some(own) = content::item_id_of(s) {
            let c = content::get()?;
            return Some(Look { layers: vec![(Texture { name: c.slot_picture(own)?.0, pack: Some(c.java.id) }, None)], bar });
        }
        let item = s.info().name;
        let (name, colour) = pictured::drawn_as(item)?;
        let layer = |name: String, colour| (Texture { name, pack: None }, colour);
        // Leather is dyed below and has its seams above.
        if item.starts_with("leather_") {
            let dyed = match s.component("dyed_color") {
                Some(Tag::Int(c)) => Some(*c as u32 & 0xff_ffff),
                _ => colour,
            };
            return Some(Look { layers: vec![layer(name.clone(), dyed), layer(format!("{name}_overlay"), None)], bar });
        }
        let name = if item == "shield" { SHIELD.into() } else { name };
        Some(Look { layers: vec![layer(name, colour)], bar })
    }

    /// None while a picture is on its way.
    fn pixels(&self) -> Option<Vec<u32>> {
        let layers = self.layers.iter().map(|(t, colour)| Some((get(t)?, *colour))).collect::<Option<Vec<_>>>()?;
        let mut out = vec![0; SIDE * SIDE];
        for (picture, colour) in layers {
            // (What nobody has is left out: then there is the bar at least.)
            for (to, from) in out.iter_mut().zip(picture.iter().flat_map(|p| p.iter())).filter(|(_, from)| solid(**from)) {
                *to = colour.map_or(*from, |c| tinted(*from, c));
            }
        }
        few_colors(&mut out);
        if let Some(bar) = self.bar {
            for x in 0..13 {
                out[13 * SIDE + 2 + x] = if x < bar.long { bar.color } else { 0xff00_0000 };
                out[14 * SIDE + 2 + x] = 0xff00_0000;
            }
        }
        Some(out)
    }
}

fn tinted(argb: u32, by: u32) -> u32 {
    let part = |shift: u32| ((argb >> shift & 0xff) * (by >> shift & 0xff) / 255) << shift;
    0xff00_0000 | part(16) | part(8) | part(0)
}

/// Ever coarser until a picture takes them, with room for the three of a bar.
fn few_colors(pixels: &mut [u32]) {
    for bits in 1..8 {
        let mut all: Vec<u32> = pixels.iter().copied().filter(|c| solid(*c)).collect();
        all.sort_unstable();
        all.dedup();
        if all.len() <= COLORS - 3 {
            return;
        }
        let keep = (0xffu32 << bits & 0xff) * 0x01_0101 | 0xff00_0000;
        pixels.iter_mut().for_each(|c| *c &= keep);
    }
}

impl OnScreen {
    pub fn new(s: &ItemStack, corner: ScreenCorner, x: i32, y: u8) -> Result<OnScreen, String> {
        if matches!(corner, ScreenCorner::Hearts | ScreenCorner::HungerBar) {
            return Err("an item is not shown over the hearts or the hunger bar".into());
        }
        if y > DOWN {
            return Err(format!("an item is at most {DOWN} pixels from the top, not {y}"));
        }
        if let Some([w, h]) = pictures::room(corner)
            && !((0..=i32::from(w) - SIDE as i32).contains(&x) && usize::from(y) + SIDE <= usize::from(h))
        {
            return Err(format!("an item beside the hotbar lies within {w}x{h} pixels, not at {x} {y}"));
        }
        let look = Look::of(s).ok_or("there is no picture of this item")?;
        Ok(OnScreen { look, corner, x, y, drawn: false })
    }

    pub fn same(&self, o: &OnScreen) -> bool {
        (self.corner as u8, self.x, self.y) == (o.corner as u8, o.x, o.y) && self.look == o.look
    }

    pub fn draw(&self) -> Option<ScreenPicture> {
        let pixels = self.look.pixels()?;
        Some(ScreenPicture { width: SIDE as u8, height: SIDE as u8, pixels, corner: self.corner, x: self.x, y: self.y })
    }
}

/// The pixels of a picture; none if there is no such picture.
type Pixels = Option<Arc<[u32]>>;

#[derive(Default)]
struct Shelf {
    have: HashMap<Texture, Pixels>,
    /// What could not be had, and when.
    failed: HashMap<Texture, Instant>,
    /// What the other thread has to get, the next one last, and whether there is such a thread.
    wanted: Vec<Texture>,
    at_work: bool,
}

static SHELF: Mutex<Option<Shelf>> = Mutex::new(None);

/// None: it is not there yet, and on its way.
fn get(t: &Texture) -> Option<Pixels> {
    let mut shelf = SHELF.lock();
    let shelf = shelf.get_or_insert_default();
    if let Some(have) = shelf.have.get(t) {
        return Some(have.clone());
    }
    if shelf.failed.get(t).is_some_and(|at| at.elapsed() < AGAIN) || shelf.wanted.contains(t) {
        return None;
    }
    shelf.wanted.insert(0, t.clone());
    if !shelf.at_work {
        shelf.at_work = std::thread::Builder::new().name("item-pictures".into()).spawn(fetch).is_ok();
    }
    None
}

fn fetch() {
    loop {
        let next = {
            let mut shelf = SHELF.lock();
            let shelf = shelf.get_or_insert_default();
            // (It stays among the wanted until it is there, so that nobody asks for it again.)
            let Some(next) = shelf.wanted.last().cloned() else {
                shelf.at_work = false;
                return;
            };
            next
        };
        let found = read(&next);
        let mut shelf = SHELF.lock();
        let shelf = shelf.get_or_insert_default();
        shelf.wanted.retain(|w| *w != next);
        match found {
            Ok(pixels) => {
                // Those of packs that are no more.
                let pack = content::get().map(|c| c.java.id);
                if shelf.have.len() >= KEPT {
                    shelf.have.clear();
                }
                shelf.have.retain(|t, _| t.pack.is_none() || t.pack == pack);
                shelf.failed.remove(&next);
                shelf.have.insert(next, pixels);
            }
            Err(e) => {
                if shelf.failed.is_empty() {
                    log::warn!("The picture of an item for a player's screen is not there yet, it is looked for again in a minute: {e}");
                }
                shelf.failed.insert(next, Instant::now());
            }
        }
    }
}

fn read(t: &Texture) -> Result<Pixels, String> {
    let png = match t.pack {
        // (Tests bring their own: `put`.)
        None if cfg!(test) => return Err("no pictures of the game's in tests".into()),
        None => crate::vanilla::client::find(&t.name, true)?,
        Some(_) => {
            let c = content::get().ok_or("the plugins are gone")?;
            let (of, name) = t.name.split_once(':').unwrap_or(("minecraft", &t.name));
            crate::vanilla::file_in(&c.java.zip.read().map_err(|e| e.to_string())?, &format!("assets/{of}/textures/{name}.png"))
        }
    };
    Ok(png.and_then(|png| Image::decode_png(&png).ok()).and_then(|img| if t.name == SHIELD { front_of(&img) } else { pixels_of(&img) }))
}

/// One that moves lies in the file as a column of pictures: the first of them.
fn pixels_of(img: &Image) -> Pixels {
    if img.w == 0 || img.h < img.w {
        return None;
    }
    let mut out = Image::new(SIDE as u32, SIDE as u32);
    out.blit(img, [0, 0, img.w, img.w], [0, 0, SIDE as u32, SIDE as u32], false);
    Some(opaque(&out))
}

fn front_of(img: &Image) -> Pixels {
    let mut out = Image::new(SIDE as u32, SIDE as u32);
    let [from, to] = SHIELD_FRONT;
    out.blit(img, from.map(|n| n * img.w / 64), to, false);
    Some(opaque(&out))
}

fn opaque(img: &Image) -> Arc<[u32]> {
    img.rgba.chunks_exact(4).map(|p| if p[3] < 0x80 { 0 } else { u32::from_be_bytes([0xff, p[0], p[1], p[2]]) }).collect()
}

/// For tests, which have none of the game's pictures: this one is there.
#[cfg(test)]
pub fn put(name: &str, pixels: Pixels) {
    SHELF.lock().get_or_insert_default().have.insert(Texture { name: name.into(), pack: None }, pixels);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;

    fn stack(name: &str, damage: u16) -> ItemStack {
        let mut s = ItemStack::new(item_id(name).unwrap(), 1);
        s.set_damage(damage);
        s
    }

    #[test]
    fn the_bar_is_the_games() {
        let bar = |damage| Bar::of(&stack("iron_helmet", damage));
        assert_eq!(bar(0), None);
        assert_eq!(bar(1), Some(Bar { long: 13, color: 0xff03_ff00 }));
        assert_eq!(bar(165 / 2 + 1).map(|b| b.long), Some(6));
        assert_eq!(bar(165), Some(Bar { long: 0, color: 0xffff_0000 }));
        assert_eq!(Bar::of(&stack("stick", 0)), None);
    }

    #[test]
    fn leather_has_its_colour_and_its_seams() {
        let mut s = stack("leather_boots", 0);
        let layers = |s: &ItemStack| Look::of(s).unwrap().layers.into_iter().map(|(t, c)| (t.name, c)).collect::<Vec<_>>();
        assert_eq!(layers(&s), [("item/leather_boots".into(), Some(0xa0_6540)), ("item/leather_boots_overlay".into(), None)]);
        s.set_component("dyed_color", Tag::Int(0x12_3456));
        assert_eq!(layers(&s)[0].1, Some(0x12_3456));
        assert_eq!(layers(&stack("iron_helmet", 3)), [("item/iron_helmet".to_string(), None)]);
        // The grey of the lower one in that colour, and the upper one over it.
        let whole = |first: u32| Some(std::iter::once(first).chain([0xff80_8080; 255]).collect());
        put("item/leather_boots", whole(0xffff_ffff));
        put("item/leather_boots_overlay", Some([0, 0xff01_0203].into_iter().chain([0; 254]).collect()));
        s.set_damage(1);
        let p = Look::of(&s).unwrap().pixels().unwrap();
        assert_eq!((p[0], p[1], p[2]), (0xff12_3456, 0xff01_0203, 0xff09_1a2b));
        assert_eq!((p[13 * 16 + 1], p[13 * 16 + 14], p[14 * 16 + 2]), (0xff09_1a2b, 0xff00_0000 | p[13 * 16 + 14], 0xff00_0000));
    }

    #[test]
    fn pictures_are_brought_to_their_size() {
        // A strip of two, twice as fine as the game's: the upper one.
        let mut img = Image::new(32, 64);
        for (x, y) in (0..64).flat_map(|y| (0..32).map(move |x| (x, y))) {
            img.set(x, y, [x as u8, y as u8, 7, if x < 2 { 20 } else { 255 }]);
        }
        let p = pixels_of(&img).unwrap();
        assert_eq!((p.len(), p[0], p[255] >> 8 & 0xff), (256, 0, 31));
        assert!(pixels_of(&Image::new(32, 16)).is_none());
        let mut many: Vec<u32> = (0..256).map(|i| 0xff00_0000 | i * 0x01_0305).collect();
        few_colors(&mut many);
        many.sort_unstable();
        many.dedup();
        assert!(many.len() <= COLORS - 3 && many.len() > 40, "{}", many.len());
    }

    #[test]
    fn a_shield_shows_its_front() {
        assert_eq!(Look::of(&stack("shield", 0)).unwrap().layers[0].0.name, SHIELD);
        let mut img = Image::new(128, 128);
        for (x, y) in (0..128).flat_map(|y| (0..128).map(move |x| (x, y))) {
            img.set(x, y, [x as u8, y as u8, 7, 255]);
        }
        let p = front_of(&img).unwrap();
        assert_eq!((p[2], p[3], p[12]), (0, 0xff03_0307, 0));
        assert!(p[11] >> 16 & 0xff < 26 && p[11] != 0 && p[15 * 16 + 3] >> 8 & 0xff < 46);
    }

    #[test]
    fn places_that_cannot_be() {
        let at = |corner, y| OnScreen::new(&stack("stick", 0), corner, 0, y).err();
        assert_eq!(at(ScreenCorner::Top, DOWN), None);
        assert!(at(ScreenCorner::Top, DOWN + 1).unwrap().contains("200 pixels"));
        assert!(at(ScreenCorner::Hearts, 0).is_some() && OnScreen::new(&ItemStack::EMPTY, ScreenCorner::Top, 0, 0).is_err());
        let beside = |x, y| OnScreen::new(&stack("stick", 0), ScreenCorner::BesideHotbar, x, y).is_ok();
        assert!(beside(0, 0) && beside(18, 0) && !beside(19, 0) && !beside(-1, 0) && !beside(0, 1));
    }
}
