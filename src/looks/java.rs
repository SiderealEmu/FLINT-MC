//! Bedrock's look for Java players: what goes into the pack, and what the server tells the
//! game besides.
//!
//! - Buttons, sliders, text fields, tooltips and the experience bar have Bedrock's pictures,
//!   which come from Mojang's own resource pack for people who make packs.
//! - Water has the colours it has in each of Bedrock's biomes, from above and below. That needs
//!   no pack: the server tells Java clients what its biomes look like (`water`).
//! - A weapon's tooltip says what the weapon does under the server's rules, the way Bedrock
//!   writes it: "+7 Attack Damage", with Sharpness counted in, and nothing of an attack speed.
//!   Armour likewise. The lines go out with the items and are taken off again when a creative
//!   player's game sends one back (`tooltip`, `without_tooltip`).

use crate::game::combat::{bedrock_attack_damage, sharpness_bonus, Flavor};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use crate::plugin::content::JavaPack;
use crate::skin::image::Image;
use serde_json::json;

/// Where Bedrock's pictures come from: a PNG by its path in Mojang's samples
/// (`vanilla::bedrock::picture`).
pub type Pictures<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;

/// Java's sprite, Bedrock's picture for it, and how many of its pixels are the edge that is not
/// stretched. Java writes white on its buttons, so they are Bedrock's dark ones.
const SPRITES: [(&str, &str, u32); 9] = [
    ("widget/button", "button_borderless_dark", 1),
    ("widget/button_highlighted", "button_borderless_darkhover", 1),
    ("widget/button_disabled", "disabledButtonNoBorder", 0),
    ("widget/slider", "slider_background", 1),
    ("widget/slider_highlighted", "slider_background", 1),
    ("widget/slider_handle", "slider_button_default", 2),
    ("widget/slider_handle_highlighted", "slider_button_hover", 2),
    ("widget/text_field", "edit_box_indent", 2),
    ("widget/text_field_highlighted", "edit_box_indent_hover", 2),
];

/// Java draws its bars from pictures of this size, cut off where the bar ends.
const BAR: (u32, u32) = (182, 5);
/// What a tooltip's picture has around the box itself (`TooltipRenderUtil`).
const TOOLTIP_MARGIN: u32 = 9;

/// The pack.
pub fn build(picture: Pictures) -> Result<JavaPack, String> {
    let ui = |name: &str| Image::decode_png(&picture(&format!("resource_pack/textures/ui/{name}.png"))?).map_err(|e| format!("Bedrock's picture {name}: {e}"));
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |sprite: &str, img: Image, scaling: Option<serde_json::Value>| {
        let name = format!("assets/minecraft/textures/gui/sprites/{sprite}.png");
        if let Some(s) = scaling {
            files.push((format!("{name}.mcmeta"), json!({ "gui": { "scaling": s } }).to_string().into_bytes()));
        }
        files.push((name, img.encode_png()));
    };
    for (sprite, name, edge) in SPRITES {
        let img = ui(name)?;
        let scaling = match edge {
            0 => json!({ "type": "stretch" }),
            // (Java's own say so too where the middle is more than one colour.)
            _ => json!({ "type": "nine_slice", "width": img.w, "height": img.h, "border": edge, "stretch_inner": true }),
        };
        add(sprite, img, Some(scaling));
    }
    let boxed = ui("purpleBorder")?;
    let (w, h) = (boxed.w + 2 * TOOLTIP_MARGIN, boxed.h + 2 * TOOLTIP_MARGIN);
    let mut tooltip = Image::new(w, h);
    tooltip.blit(&boxed, [0, 0, boxed.w, boxed.h], [TOOLTIP_MARGIN, TOOLTIP_MARGIN, boxed.w, boxed.h], false);
    let scaling = json!({ "type": "nine_slice", "width": w, "height": h, "border": TOOLTIP_MARGIN + 4, "stretch_inner": true });
    add("tooltip/background", tooltip, Some(scaling.clone()));
    // The frame is part of that picture.
    add("tooltip/frame", Image::new(w, h), Some(scaling));
    add("hud/experience_bar_background", bar(&ui("experiencebarempty")?, 6), None);
    add("hud/experience_bar_progress", bar(&ui("experiencebarfull")?, 1), None);
    files.push(("pack.png".into(), include_bytes!("../../docs/logo/flint-icon-512.png").to_vec()));
    Ok(JavaPack::seal("Bedrock's look (Flint): this server plays by Bedrock's rules", &files))
}

/// A bar as long as Java's, from a short one whose ends (`edge` pixels) stay as they are.
fn bar(short: &Image, edge: u32) -> Image {
    let mut out = Image::new(BAR.0, BAR.1);
    let edge = edge.min(short.w.saturating_sub(1) / 2);
    for y in 0..BAR.1 {
        let sy = y * short.h / BAR.1;
        for x in 0..BAR.0 {
            let sx = match (x < edge, BAR.0 - 1 - x < edge) {
                (true, _) => x,
                (_, true) => short.w - (BAR.0 - x),
                _ => edge + (x - edge) * (short.w - 2 * edge) / (BAR.0 - 2 * edge),
            };
            out.set(x, y, short.get(sx, sy));
        }
    }
    out
}

/// What water looks like in a biome of Bedrock's: its colour, the colour of the fog under it
/// and how far one sees there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Water {
    surface: u32,
    fog: u32,
    end: f32,
}

fn water(biome: &str) -> Option<Water> {
    let line = include_str!("../../assets/looks/bedrock_on_java/water.txt").lines().find(|l| l.split(' ').next() == Some(biome))?;
    let mut f = line.split(' ').skip(1);
    let mut colour = || u32::from_str_radix(f.next()?, 16).ok();
    let (surface, fog) = (colour()?, colour()?);
    Some(Water { surface, fog, end: f.next()?.parse().ok()? })
}

/// One of Java's biomes (its file) with Bedrock's water. False: Bedrock has nothing to say of it.
pub fn bedrock_water(biome: &str, json: &mut serde_json::Value) -> bool {
    let (Some(w), Some(o)) = (water(biome), json.as_object_mut()) else { return false };
    let hex = |c: u32| json!(format!("#{c:06x}"));
    let mut set = |part: &str, k: &str, v: serde_json::Value| {
        if let Some(p) = o.entry(part).or_insert_with(|| json!({})).as_object_mut() {
            p.insert(k.into(), v);
        }
    };
    set("effects", "water_color", hex(w.surface));
    set("attributes", "minecraft:visual/water_fog_color", hex(w.fog));
    set("attributes", "minecraft:visual/water_fog_start_distance", json!(0.0));
    set("attributes", "minecraft:visual/water_fog_end_distance", json!(w.end));
    true
}

/// Bedrock's blue for what an item does.
const BLUE: &str = "#447FFF";
const PLUS: &str = "attribute.modifier.plus.0";
const ATTRIBUTES: &str = "minecraft:attribute_modifiers";

/// What an item does, line by line: the attribute's name (a key of Java's texts, and English
/// for what Java has no word for) and the number.
fn does(s: &ItemStack, damage: Flavor) -> Vec<(&'static str, Option<&'static str>, f32)> {
    let info = s.info();
    let mut out = Vec::new();
    if info.attack_damage != 0.0 || info.attack_speed != 0.0 {
        let own = match damage {
            // The hand's one is not the weapon's doing.
            Flavor::Bedrock => bedrock_attack_damage(info.name).map(|d| d - 1.0),
            Flavor::Java => None,
        };
        let n = own.unwrap_or(info.attack_damage) + sharpness_bonus(damage, s.enchantment("sharpness"));
        if n > 0.0 {
            out.push(("attribute.name.attack_damage", None, n));
        }
    }
    let efficiency = s.enchantment("efficiency") as f32;
    if efficiency > 0.0 && info.tool.is_some() {
        let (key, english) = match info.name.rsplit('_').next() {
            Some("axe") => ("flint.chop_efficiency", Some("Chop Efficiency")),
            Some("shovel") => ("flint.dig_efficiency", Some("Dig Efficiency")),
            _ => ("attribute.name.mining_efficiency", None),
        };
        out.push((key, english, efficiency * efficiency + 1.0));
    }
    for (key, n) in [
        ("attribute.name.armor", info.armor),
        ("attribute.name.armor_toughness", info.toughness),
        // (Java's tooltips count it in tenths.)
        ("attribute.name.knockback_resistance", info.knockback_resistance * 10.0),
    ] {
        if n > 0.0 {
            out.push((key, None, n));
        }
    }
    out
}

/// A number as Java's tooltips write one: up to two decimals.
fn number(n: f32) -> String {
    let n = (n as f64 * 100.0).round() / 100.0;
    n.to_string()
}

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

fn line(key: &str, english: Option<&str>, n: f32) -> Tag {
    let mut name = Compound::new();
    name.insert("translate", text(key));
    if let Some(e) = english {
        name.insert("fallback", text(e));
    }
    let mut number_text = Compound::new();
    number_text.insert("text", text(&number(n)));
    let mut c = Compound::new();
    c.insert("translate", text(PLUS));
    c.insert("with", Tag::List(10, vec![Tag::Compound(number_text), Tag::Compound(name)]));
    c.insert("color", text(BLUE));
    c.insert("italic", Tag::Byte(0));
    Tag::Compound(c)
}

/// What goes under an item's other lines: an empty one, then what it does.
fn lines(s: &ItemStack, damage: Flavor) -> Vec<Tag> {
    let mut out: Vec<Tag> = does(s, damage).into_iter().map(|(key, english, n)| line(key, english, n)).collect();
    if !out.is_empty() {
        let mut blank = Compound::new();
        blank.insert("text", text(""));
        out.insert(0, Tag::Compound(blank));
    }
    out
}

/// The components (`tooltip_display`, `lore`) a stack goes out with so that its tooltip says
/// what it does as Bedrock's would. None: it does nothing, or what it does is not the item's own
/// (attributes set on the stack keep Java's lines) or is hidden.
pub fn tooltip(s: &ItemStack, damage: Flavor) -> Option<Vec<(&'static str, Tag)>> {
    let info = s.info();
    if info.attack_damage == 0.0 && info.attack_speed == 0.0 && info.armor == 0.0 {
        return None;
    }
    let own = |c: &Compound| c.get(ATTRIBUTES).is_none() && c.get("!minecraft:attribute_modifiers").is_none();
    if !s.components.as_deref().is_none_or(own) {
        return None;
    }
    let mut display = match s.component("tooltip_display") {
        Some(Tag::Compound(c)) => c.clone(),
        Some(_) => return None,
        None => Compound::new(),
    };
    let mut hidden = display.list("hidden_components").unwrap_or_default().to_vec();
    if hidden.iter().any(|h| h.as_str() == Some(ATTRIBUTES)) {
        return None;
    }
    hidden.push(text(ATTRIBUTES));
    display.insert("hidden_components", Tag::List(8, hidden));
    let mut out = vec![("tooltip_display", Tag::Compound(display))];
    let lines = lines(s, damage);
    if !lines.is_empty() {
        let mut lore = s.component("lore").and_then(Tag::as_list).unwrap_or_default().to_vec();
        lore.extend(lines);
        out.push(("lore", Tag::List(10, lore)));
    }
    Some(out)
}

/// A stack a Java client sent back, without what `tooltip` had put on it.
pub fn without_tooltip(s: ItemStack, damage: Flavor) -> ItemStack {
    let Some(Tag::Compound(display)) = s.component("tooltip_display") else { return s };
    let mut display = display.clone();
    let hidden = display.list("hidden_components").unwrap_or_default();
    let kept: Vec<Tag> = hidden.iter().filter(|h| h.as_str() != Some(ATTRIBUTES)).cloned().collect();
    if kept.len() == hidden.len() {
        return s;
    }
    let mut plain = s.clone();
    if kept.is_empty() {
        display.0.retain(|(k, _)| k != "hidden_components");
    } else {
        display.insert("hidden_components", Tag::List(8, kept));
    }
    if display.0.is_empty() {
        plain.remove_component("tooltip_display");
    } else {
        plain.set_component("tooltip_display", Tag::Compound(display));
    }
    // Only the lines this very stack goes out with are ours to take off.
    let ours = lines(&plain, damage);
    if !ours.is_empty() {
        let lore = s.component("lore").and_then(Tag::as_list).unwrap_or_default();
        let kept = lore.len().saturating_sub(ours.len());
        if lore.len() < ours.len() || !lore[kept..].iter().zip(&ours).all(|(a, b)| same_text(a, b)) {
            return s;
        }
        match kept {
            0 => plain.remove_component("lore"),
            n => plain.set_component("lore", Tag::List(lore[0].id(), lore[..n].to_vec())),
        }
    }
    plain
}

/// Whether two texts are the same however they are written: games write their parts in any
/// order, and one that is nothing but words as a plain string.
pub fn same_text(a: &Tag, b: &Tag) -> bool {
    fn plain(t: &Tag) -> &Tag {
        match t {
            // (A value among others of another kind is saved as `{"": value}`.)
            Tag::Compound(c) if c.0.len() == 1 && matches!(c.0[0].0.as_str(), "" | "text") => plain(&c.0[0].1),
            _ => t,
        }
    }
    match (plain(a), plain(b)) {
        (Tag::Compound(a), Tag::Compound(b)) => a.0.len() == b.0.len() && a.0.iter().all(|(k, v)| b.get(k).is_some_and(|w| same_text(v, w))),
        (Tag::List(_, a), Tag::List(_, b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_text(a, b)),
        (a, b) => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, components: &[(&str, Tag)]) -> ItemStack {
        let mut s = ItemStack::new(crate::data::items::item_id(name).unwrap(), 1);
        for (k, v) in components {
            s.set_component(k, v.clone());
        }
        s
    }

    fn enchanted(name: &str, what: &str, level: i32) -> ItemStack {
        let mut e = Compound::new();
        e.insert(format!("minecraft:{what}"), Tag::Int(level));
        item(name, &[("enchantments", Tag::Compound(e))])
    }

    fn said(s: &ItemStack, damage: Flavor) -> Vec<String> {
        does(s, damage).into_iter().map(|(k, e, n)| format!("+{} {}", number(n), e.unwrap_or(k.rsplit('.').next().unwrap()))).collect()
    }

    fn by_the_game(t: &Tag) -> Tag {
        match t {
            Tag::Compound(c) if c.0.len() == 1 && c.get("text").is_some() => c.get("text").unwrap().clone(),
            Tag::Compound(c) => Tag::Compound(Compound::of(c.0.iter().rev().map(|(k, v)| (k.clone(), by_the_game(v))).collect())),
            Tag::List(ty, l) => Tag::List(*ty, l.iter().map(by_the_game).collect()),
            t => t.clone(),
        }
    }

    /// "+13 attack damage" on a diamond sword with Sharpness V is what Bedrock says (Mojang's
    /// bug tracker, MCPE-34066).
    #[test]
    fn tooltips_count_as_bedrock_does() {
        use Flavor::{Bedrock, Java};
        assert_eq!(said(&item("diamond_sword", &[]), Bedrock), ["+7 attack_damage"]);
        assert_eq!(said(&enchanted("diamond_sword", "sharpness", 5), Bedrock), ["+13 attack_damage"]);
        assert_eq!(said(&enchanted("diamond_sword", "sharpness", 5), Java), ["+9 attack_damage"]);
        assert_eq!(said(&item("iron_shovel", &[]), Java), ["+3.5 attack_damage"]);
        assert_eq!(said(&enchanted("golden_axe", "efficiency", 5), Bedrock), ["+3 attack_damage", "+26 Chop Efficiency"]);
        assert_eq!(said(&item("netherite_helmet", &[]), Bedrock), ["+3 armor", "+3 armor_toughness", "+1 knockback_resistance"]);
        assert!(tooltip(&item("stick", &[]), Bedrock).is_none());
    }

    #[test]
    fn what_a_creative_player_sends_back_is_the_item_alone() {
        let note = Tag::List(8, vec![text("mine")]);
        let mut display = Compound::new();
        display.insert("hidden_components", Tag::List(8, vec![text("minecraft:enchantments")]));
        for s in [
            item("diamond_sword", &[]),
            enchanted("netherite_pickaxe", "efficiency", 3),
            item("iron_chestplate", &[("lore", note.clone()), ("damage", Tag::Int(4))]),
            item("mace", &[("lore", note.clone()), ("tooltip_display", Tag::Compound(display))]),
        ] {
            let mut sent = s.clone();
            for (k, v) in tooltip(&s, Flavor::Bedrock).unwrap() {
                sent.set_component(k, v);
            }
            assert_ne!(sent, s);
            // The game writes the texts its own way (seen in the official one).
            if let Some(Tag::List(_, l)) = sent.component("lore").cloned() {
                sent.set_component("lore", Tag::List(10, l.iter().map(by_the_game).collect()));
            }
            assert_eq!(without_tooltip(sent.clone(), Flavor::Bedrock), s);
            // Someone else's lines stay.
            let mut other = sent;
            other.set_component("lore", note.clone());
            assert_eq!(without_tooltip(other.clone(), Flavor::Bedrock), other);
        }
        // Attributes of the stack's own keep the lines Java writes for them.
        let own = item("diamond_sword", &[("attribute_modifiers", Tag::List(10, vec![]))]);
        assert!(tooltip(&own, Flavor::Bedrock).is_none());
    }

    #[test]
    fn water_is_bedrocks_in_every_biome() {
        for name in crate::vanilla::datapack().names().filter_map(|n| n.strip_prefix("worldgen/biome/")) {
            let mut j = crate::data::items::datapack_json(&format!("worldgen/biome/{name}")).unwrap();
            assert_eq!(bedrock_water(name, &mut j), name != "the_void", "{name}");
        }
        let mut plains = crate::data::items::datapack_json("worldgen/biome/plains").unwrap();
        bedrock_water("plains", &mut plains);
        assert_eq!(plains["effects"]["water_color"], "#44aff5");
        assert_eq!(plains["attributes"]["minecraft:visual/water_fog_color"], "#44aff5");
    }

    #[test]
    fn the_pack_has_every_picture() {
        let picture = |path: &str| {
            let (w, h) = if path.contains("experience") { (13, 5) } else { (16, 16) };
            let mut img = Image::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    img.set(x, y, [x as u8, y as u8, 0, 255]);
                }
            }
            Ok(img.encode_png())
        };
        let pack = build(&picture).unwrap();
        assert_eq!(pack.sha1.len(), 40);
        for name in SPRITES.iter().map(|s| s.0).chain(["tooltip/background", "tooltip/frame", "hud/experience_bar_progress"]) {
            let name = format!("assets/minecraft/textures/gui/sprites/{name}.png");
            assert!(pack.zip.read().unwrap().windows(name.len()).any(|w| w == name.as_bytes()), "{name}");
        }
        let long = bar(&Image::decode_png(&picture("experience").unwrap()).unwrap(), 6);
        let xs = [0, 5, 6, 175, 176, 181].map(|x| long.get(x, 2)[0]);
        assert_eq!((long.w, long.h, xs), (182, 5, [0, 5, 6, 6, 7, 12]));
        assert!(build(&|_| Err("gone".into())).is_err());
    }
}
