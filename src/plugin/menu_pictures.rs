//! Pictures of plugins' own behind the items of item menus (`content.menu-pictures`), for both
//! editions.
//!
//! Neither game lets a server choose what a chest's screen looks like. But both show the title the
//! server gives it, and that says which pictures there are.
//!
//! On Java a picture is a character of a font in the pack, and the title begins with it, pushed to
//! where the picture belongs. The game draws the title over its own grey screen and under the items.
//! Checked against the code of the 26.4.1 client: the title begins 8 pixels to the right and 6 below
//! the screen's corner, a glyph of a bitmap font starts `7 - ascent` below that, and it moves the pen
//! on by the columns that have something in them plus one.
//!
//! Bedrock's screens are drawn from files that a pack may add to. The title begins with marks that
//! nobody sees (`§` codes), and `ui/chest_screen.json` shows a screen of ours for a title that has
//! them: the parts of the game's own, but laid out as Java's, so that one picture fits both, with as
//! many rows as the menu has, and with the pictures the marks name between the cells and the items.
//! What a pack can tell of a title there is whether taking something out of it changes it. Packs made
//! for Geyser servers show their own chests in this way; this one has not been seen on a real game.
//! A plugin may do the same with a `ui/chest_screen.json` of its own, so that one becomes a part of ours.

use super::MenuPicture;
use super::content::{self, JavaFiles, MAX_TEXTURE_BYTES, name_problem, split};
use crate::nbt::{Compound, Tag};
use crate::skin::image::Image;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// The most there can be, and the most in one menu.
pub(super) const MAX_PICTURES: usize = 256;
const MOST_AT_ONCE: usize = 8;
/// As big as a glyph of Java's can be.
const MAX_SIDE: u32 = 256;
/// How far from the menu's corner one may start.
const NEAR: std::ops::RangeInclusive<i32> = -128..=255;
const MAX_LAYER: u8 = 7;

const FONT: &str = "flint:menus";
/// The characters of the first picture: the pen's way there, the picture, and the way back. (Of a
/// script that no client reorders or shapes.)
const THERE: u32 = 0x4E00;
const PICTURE: u32 = 0x5E00;
const BACK: u32 = 0x6E00;
/// Where the title begins, and how far below the screen's top a glyph with no ascent would.
const TITLE: i32 = 8;
const BASELINE: i32 = 13;

/// A picture of a plugin's own.
pub struct Own {
    /// `gems:shop`.
    pub id: String,
    left: i32,
    top: i32,
    layer: u8,
    size: (u32, u32),
    /// Up to the last column that has something in it.
    wide: u32,
    /// None once it is in the packs.
    png: Vec<u8>,
}

impl Own {
    pub fn packed(&mut self) {
        self.png = Vec::new();
    }
}

/// The pictures of one menu, by their places in the content's list, those at the bottom first.
pub type Shown = Arc<[u16]>;

fn read(p: &MenuPicture) -> Result<Image, String> {
    if let Some(why) = name_problem(&p.name) {
        return Err(why);
    }
    if p.texture.len() > MAX_TEXTURE_BYTES {
        return Err(format!("it is larger than {} KiB", MAX_TEXTURE_BYTES / 1024));
    }
    match content::png_size(&p.texture) {
        None => return Err("it is not a PNG file".into()),
        Some((w, h)) if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE => {
            return Err(format!("it is {w}x{h}: it can be {MAX_SIDE}x{MAX_SIDE} at most"));
        }
        Some(_) => {}
    }
    if !NEAR.contains(&p.left) || !NEAR.contains(&p.top) {
        return Err(format!("it begins at {}, {}: both can be {} to {}", p.left, p.top, NEAR.start(), NEAR.end()));
    }
    if p.layer > MAX_LAYER {
        return Err(format!("it is in layer {}: they are 0 to {MAX_LAYER}", p.layer));
    }
    Image::decode_png(&p.texture).map_err(|e| format!("it cannot be read: {e}"))
}

/// Leave out what is wrong with those the plugins declared; the others by id.
pub fn check(declared: Vec<(String, MenuPicture)>, left_out: &mut Vec<String>) -> Vec<Own> {
    let mut out: Vec<Own> = Vec::new();
    for (plugin, p) in declared {
        let id = format!("{plugin}:{}", p.name);
        let picture = match read(&p) {
            Ok(picture) => picture,
            Err(why) => {
                log::error!("plugin {plugin}: the menu picture \"{}\" is left out: {why}", p.name);
                continue;
            }
        };
        let painted = |x: &u32| (0..picture.h).any(|y| picture.get(*x, y)[3] != 0);
        let Some(last) = (0..picture.w).rev().find(painted) else {
            log::error!("plugin {plugin}: the menu picture \"{}\" is left out: there is nothing on it", p.name);
            continue;
        };
        if out.iter().any(|o| o.id == id) {
            log::error!("plugin {plugin}: the menu picture \"{}\" is declared twice; the first one counts", p.name);
        } else if out.len() >= MAX_PICTURES {
            left_out.push(format!("the menu picture {id}: there can be {MAX_PICTURES} in all"));
        } else {
            out.push(Own { id, left: p.left, top: p.top, layer: p.layer, size: (picture.w, picture.h), wide: last + 1, png: p.texture });
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The pictures a menu names.
pub fn find(names: &[String]) -> Result<Shown, String> {
    if names.len() > MOST_AT_ONCE {
        return Err(format!("a menu has {MOST_AT_ONCE} pictures at most, not {}", names.len()));
    }
    let all = content::get().map_or(&[][..], |c| c.menu_pictures());
    let mut found = Vec::with_capacity(names.len());
    for name in names {
        let at = all.binary_search_by(|p| p.id.as_str().cmp(name)).map_err(|_| format!("there is no menu picture {name}"))?;
        if !found.contains(&(at as u16)) {
            found.push(at as u16);
        }
    }
    found.sort_by_key(|&at| all[at as usize].layer);
    Ok(found.into())
}

/// What they are called.
pub fn names(shown: &[u16]) -> Vec<String> {
    let all = content::get().map_or(&[][..], |c| c.menu_pictures());
    shown.iter().filter_map(|&at| Some(all.get(at as usize)?.id.clone())).collect()
}

// ----- Java -----

fn char_of(first: u32, at: usize) -> char {
    char::from_u32(first + at as u32).unwrap_or(' ')
}

/// The title of a menu with pictures: they come first, and take the pen back to where it was.
pub fn java_title(title: &Tag, shown: &[u16]) -> Tag {
    let text = |s: String| {
        let mut part = Compound::new();
        part.insert("text", Tag::String(s));
        part
    };
    let mut glyphs = text(shown.iter().flat_map(|&at| [THERE, PICTURE, BACK].map(|first| char_of(first, at as usize))).collect());
    glyphs.insert("font", Tag::String(FONT.into()));
    glyphs.insert("color", Tag::String("white".into()));
    let title = match title {
        Tag::Compound(c) => c.clone(),
        Tag::String(s) => text(s.clone()),
        _ => text(String::new()),
    };
    let mut all = text(String::new());
    all.insert("extra", Tag::List(10, vec![Tag::Compound(glyphs), Tag::Compound(title)]));
    Tag::Compound(all)
}

/// The font and its pictures.
pub fn java_files(pictures: &[Own], zip: &mut dyn JavaFiles) {
    if pictures.is_empty() {
        return;
    }
    let mut ways = Map::new();
    let mut providers = Vec::new();
    for (i, p) in pictures.iter().enumerate() {
        let (ns, name) = split(&p.id);
        let ascent = BASELINE - p.top;
        // No glyph rises higher than it is tall: one that begins far above the menu gets some clear
        // rows below it.
        let tall = (p.size.1 as i32).max(ascent);
        let padded = (tall as u32 > p.size.1).then(|| Image::decode_png(&p.png).ok()).flatten().map(|picture| {
            let mut all = Image::new(p.size.0, tall as u32);
            for (x, y) in (0..p.size.1).flat_map(|y| (0..p.size.0).map(move |x| (x, y))) {
                all.set(x, y, picture.get(x, y));
            }
            all.encode_png()
        });
        zip.file(&format!("assets/{ns}/textures/font/menu/{name}.png"), padded.as_deref().unwrap_or(&p.png));
        let there = p.left - TITLE;
        ways.insert(char_of(THERE, i).to_string(), json!(there));
        ways.insert(char_of(BACK, i).to_string(), json!(-there - p.wide as i32 - 1));
        providers.push(json!({
            "type": "bitmap",
            "file": format!("{ns}:font/menu/{name}.png"),
            "ascent": ascent,
            "height": tall,
            "chars": [char_of(PICTURE, i).to_string()],
        }));
    }
    providers.push(json!({ "type": "space", "advances": ways }));
    zip.file("assets/flint/font/menus.json", &serde_json::to_vec(&json!({ "providers": providers })).unwrap_or_default());
}

// ----- Bedrock -----

/// How every mark begins. No two marks have one another in them, whatever stands between.
const MARK: &str = "§k§r§k§r";

fn rows_mark(rows: u8) -> String {
    format!("{MARK}§l§{rows}")
}

fn picture_mark(at: usize) -> String {
    format!("{MARK}§{:x}§{:x}", at >> 4 & 15, at & 15)
}

/// The name of the chest a menu with pictures opens on.
pub fn bedrock_title(title: &str, rows: u8, shown: &[u16]) -> String {
    let marks: String = shown.iter().map(|&at| picture_mark(at as usize)).collect();
    format!("{}{marks}§r{title}", rows_mark(rows))
}

/// The file of chests' screens. A pack has one, so a plugin's own is made a part of ours.
pub const SCREENS: &str = "ui/chest_screen.json";

/// The pack's part: the pictures, and the screens that show them, with what a plugin's own file
/// of [`SCREENS`] does to chests (`theirs`).
pub fn bedrock_files(pictures: &[Own], theirs: Option<&[u8]>, files: &mut Vec<(String, Vec<u8>)>) {
    if pictures.is_empty() {
        return;
    }
    let mut ui = Map::new();
    ui.insert("namespace".into(), json!("chest"));
    ui.insert("small_chest_screen@common.inventory_screen_common".into(), screen("small_chest_panel", 1..=3));
    ui.insert("large_chest_screen@common.inventory_screen_common".into(), screen("large_chest_panel", 4..=6));
    // A slot without a cell of its own: that is below the pictures.
    ui.insert("flint_menu_nothing".into(), json!({ "type": "panel" }));
    for of in ["container", "inventory", "hotbar"] {
        let slot = json!({ "$item_collection_name": format!("{of}_items"), "$background_images": "chest.flint_menu_nothing" });
        ui.insert(format!("flint_menu_{of}_slot@common.container_item"), slot);
    }
    ui.insert("flint_menu_cell".into(), json!({ "type": "image", "texture": "textures/ui/cell_image", "size": [18, 18] }));
    for rows in 1..=6 {
        ui.insert(format!("flint_menu_back_{rows}"), back(rows));
        ui.insert(format!("flint_menu_{rows}"), panel(rows));
    }
    let mut all = Vec::new();
    for (i, p) in pictures.iter().enumerate() {
        let (ns, name) = split(&p.id);
        let texture = format!("textures/flint/menus/{ns}/{name}");
        files.push((format!("{texture}.png"), p.png.clone()));
        let picture = json!({
            "type": "image",
            "texture": texture,
            "size": [p.size.0, p.size.1],
            "offset": [p.left, p.top],
            "anchor_from": "top_left",
            "anchor_to": "top_left",
            "layer": p.layer,
            "ignored": format!("(($flint_title - '{0}') = $flint_title)", picture_mark(i)),
        });
        all.push(json!({ format!("flint_menu_picture_{i}"): picture }));
    }
    ui.insert("flint_menu_pictures".into(), json!({ "type": "panel", "controls": all }));
    if let Some(Value::Object(theirs)) = theirs.and_then(|t| serde_json::from_slice(t).ok()) {
        join(&mut ui, theirs);
    }
    files.push((SCREENS.into(), serde_json::to_vec(&Value::Object(ui)).unwrap_or_default()));
}

/// A part's name without what it is made from.
fn bare(name: &str) -> &str {
    name.split('@').next().unwrap_or(name)
}

/// Puts a plugin's own file of chests' screens into ours: its parts stand beside ours, and what it
/// has a chest's screen look like for some titles counts unless the title has marks of ours.
fn join(ui: &mut Map<String, Value>, theirs: Map<String, Value>) {
    if theirs.get("namespace").is_some_and(|n| n != "chest") {
        log::error!("plugins: the Bedrock pack file \"{SCREENS}\" is left out: its namespace is not \"chest\"");
        return;
    }
    for (name, part) in theirs {
        let ours = ui.keys().find(|k| bare(k) == bare(&name)).cloned();
        match (ours, part) {
            (None, part) => _ = ui.insert(name, part),
            (Some(ours), Value::Object(part)) if ours.contains("_chest_screen@") => join_screen(&mut ui[&ours], part),
            (Some(ours), _) if ours == "namespace" => {}
            _ => log::error!("plugins: \"{name}\" in the Bedrock pack file \"{SCREENS}\" is left out: Flint has a part of that name"),
        }
    }
}

/// The same for one screen: its variables are looked at before those for our marks, and the rest of
/// it is taken unless ours says it too.
fn join_screen(ours: &mut Value, theirs: Map<String, Value>) {
    let mut variables = Vec::new();
    let mut add = |v: Value| match v {
        Value::Array(all) => variables.extend(all),
        one => variables.push(one),
    };
    for (key, value) in theirs {
        match (key.as_str(), value) {
            ("variables", value) => add(value),
            ("modifications", Value::Array(all)) => {
                let mut others = Vec::new();
                for mut change in all {
                    let adds = change["array_name"] == "variables" && change["operation"].as_str().is_some_and(|o| o.starts_with("insert_"));
                    if adds { add(change["value"].take()) } else { others.push(change) }
                }
                if !others.is_empty() {
                    ours["modifications"] = others.into();
                }
            }
            (_, value) => {
                let name = |k: &str| k.split('|').next().unwrap_or(k).to_string();
                if !ours.as_object().is_some_and(|o| o.keys().any(|k| name(k) == name(&key))) {
                    ours[&key] = value;
                }
            }
        }
    }
    if let Some(all) = ours["variables"].as_array_mut() {
        all.splice(GAMES_OWN..GAMES_OWN, variables);
    }
}

/// How many of a screen's variables are the game's own: for computers, and for phones.
const GAMES_OWN: usize = 2;

/// The screen of a chest: the game's own, or ours when the title has the mark for so many rows. (The
/// last that fits counts.)
fn screen(vanilla: &str, rows: std::ops::RangeInclusive<u8>) -> Value {
    let desktop = |content: String, requires: String| {
        json!({
            "requires": requires,
            "$use_custom_pocket_toast": false,
            "$screen_content": content,
            "$screen_bg_content": "common.screen_background",
            "$screen_background_alpha": 0.4,
        })
    };
    let games_own: [Value; GAMES_OWN] = [
        desktop(format!("chest.{vanilla}"), "$desktop_screen".into()),
        json!({ "requires": "$pocket_screen", "$use_custom_pocket_toast": true, "$screen_content": format!("pocket_containers.{vanilla}") }),
    ];
    let mut variables = Vec::from(games_own);
    variables.extend(rows.map(|n| desktop(format!("chest.flint_menu_{n}"), format!("(not (($flint_title - '{}') = $flint_title))", rows_mark(n)))));
    json!({
        "$close_on_player_hurt|default": true,
        "$use_custom_pocket_toast|default": false,
        "close_on_player_hurt": "$close_on_player_hurt",
        "use_custom_pocket_toast": "$use_custom_pocket_toast",
        "$flint_title": "$container_title",
        "variables": variables,
    })
}

/// A block of slots, or of what is painted below them, from this far below the menu's top.
fn grid(template: &str, of: &str, rows: u8, top: i32) -> Value {
    json!({
        "type": "grid",
        "size": [162, 18 * rows as i32],
        "offset": [7, top],
        "anchor_from": "top_left",
        "anchor_to": "top_left",
        "grid_dimensions": [9, rows],
        "grid_item_template": format!("chest.flint_menu_{template}"),
        "collection_name": format!("{of}_items"),
    })
}

/// The three blocks of slots of a menu, and where Java has them.
fn grids(rows: u8) -> [(&'static str, u8, i32); 3] {
    let below = 18 * rows as i32;
    [("container", rows, 17), ("inventory", 3, 30 + below), ("hotbar", 1, 88 + below)]
}

/// What is behind the items: the game's grey, its cells, the pictures. The slots begin with layer 5
/// above this, their items with 12, and the pictures end with 9.
fn back(rows: u8) -> Value {
    let mut controls = vec![json!({ "grey@common.dialog_background_opaque": { "layer": 0 } })];
    controls.extend(grids(rows).map(|(of, n, top)| {
        let mut cells = grid("cell", of, n, top);
        cells["layer"] = json!(1);
        json!({ format!("{of}_cells"): cells })
    }));
    controls.push(json!({ "pictures@chest.flint_menu_pictures": { "layer": 2 } }));
    json!({ "type": "panel", "controls": controls })
}

/// The whole screen, of the parts the game's own chest has.
fn panel(rows: u8) -> Value {
    let label = |text: &str, top: i32| {
        json!({
            "type": "label",
            "layer": 6,
            "offset": [8, top],
            "size": [160, "default"],
            "anchor_from": "top_left",
            "anchor_to": "top_left",
            "color": "$title_text_color",
            "text": text,
            "localize": !text.starts_with('$'),
        })
    };
    let below = 18 * rows as i32;
    let mut slots = vec![json!({ "title": label("$container_title", 6) }), json!({ "inventory_title": label("container.inventory", 20 + below) })];
    slots.extend(grids(rows).map(|(of, n, top)| json!({ of: grid(&format!("{of}_slot"), of, n, top) })));
    slots.push(json!({ "inventory_take_progress_icon_button@common.inventory_take_progress_icon_button": {} }));
    slots.push(json!({ "flying_item_renderer@common.flying_item_renderer": { "layer": 15 } }));
    let root = json!({
        "size": [176, 114 + below],
        "layer": 1,
        "controls": [
            { "common_panel@common.common_panel": { "$dialog_background": format!("chest.flint_menu_back_{rows}"), "$close_button_layer": 25 } },
            { "slots": { "type": "panel", "layer": 5, "controls": slots } },
            { "inventory_selected_icon_button@common.inventory_selected_icon_button": {} },
            { "gamepad_cursor@common.gamepad_cursor_button": {} },
        ],
    });
    json!({
        "type": "panel",
        "controls": [
            { "container_gamepad_helpers@common.container_gamepad_helpers": {} },
            { "selected_item_details_factory@common.selected_item_details_factory": {} },
            { "item_lock_notification_factory@common.item_lock_notification_factory": {} },
            { "root_panel@common.root_panel": root },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::content::{Declared, Registry, check as check_all};
    use crate::plugin::{PackEdition, PackFile};
    use std::collections::BTreeMap;

    /// A picture with something in its first `painted` columns.
    fn png(w: u32, h: u32, painted: u32) -> Vec<u8> {
        let mut picture = Image::new(w, h);
        (0..painted).for_each(|x| picture.set(x, h / 2, [10, 200, 30, 255]));
        picture.encode_png()
    }

    fn declared(name: &str, texture: Vec<u8>, at: [i32; 2], layer: u8) -> (String, MenuPicture) {
        ("gems".into(), MenuPicture { name: name.into(), texture, left: at[0], top: at[1], layer })
    }

    fn packs(pictures: Vec<(String, MenuPicture)>) -> [BTreeMap<String, Vec<u8>>; 2] {
        packs_with(pictures, vec![])
    }

    fn packs_with(menu_pictures: Vec<(String, MenuPicture)>, pack_files: Vec<(String, PackFile)>) -> [BTreeMap<String, Vec<u8>>; 2] {
        let reg = Registry::build(check_all(Declared { menu_pictures, pack_files, ..Default::default() }), 900).unwrap();
        [&reg.java_pack().unwrap().zip, &reg.bedrock_pack().unwrap().zip].map(|zip| crate::plugin::zip::read(zip).into_iter().collect())
    }

    #[test]
    fn a_picture_lies_where_it_belongs_on_java() {
        let [java, _] = packs(vec![declared("shop", png(176, 168, 176), [0, 0], 0), declared("awning", png(40, 20, 30), [-4, -28], 1)]);
        let font: Value = serde_json::from_slice(&java["assets/flint/font/menus.json"]).unwrap();
        // (By id: the awning is the first.) It begins 28 above the menu, so 41 above the lowest
        // line of the title's letters, and a glyph that rises so high is as tall.
        let glyph = |i: usize| &font["providers"][i];
        assert_eq!(glyph(0), &json!({ "type": "bitmap", "file": "gems:font/menu/awning.png", "ascent": 41, "height": 41, "chars": ["\u{5e00}"] }));
        assert_eq!(glyph(1), &json!({ "type": "bitmap", "file": "gems:font/menu/shop.png", "ascent": 13, "height": 168, "chars": ["\u{5e01}"] }));
        let tall = Image::decode_png(&java["assets/gems/textures/font/menu/awning.png"]).unwrap();
        assert_eq!((tall.w, tall.h, tall.get(0, 10)[3], tall.get(0, 30)[3]), (40, 41, 255, 0));
        // The pen comes back to where the title begins: over 30 painted columns and one more.
        assert_eq!(glyph(2)["advances"], json!({ "\u{4e00}": -12, "\u{6e00}": 12 - 31, "\u{4e01}": -8, "\u{6e01}": 8 - 177 }));
        let title = java_title(&Tag::String("§8Shop".into()), &[1, 0]);
        let parts = title.as_compound().and_then(|c| c.list("extra")).unwrap();
        let says = |part: usize, key: &str| match parts[part].as_compound().and_then(|c| c.get(key)) {
            Some(Tag::String(s)) => s.clone(),
            _ => String::new(),
        };
        assert_eq!(["text", "font", "color"].map(|k| says(0, k)), ["\u{4e01}\u{5e01}\u{6e01}\u{4e00}\u{5e00}\u{6e00}", "flint:menus", "white"]);
        assert_eq!((says(1, "text"), says(1, "font"), parts.len()), ("§8Shop".into(), String::new(), 2));
    }

    /// Whether a rule of the pack holds for a chest's title: the two shapes there are.
    fn holds(rule: &str, title: &str) -> bool {
        let lacks = |r: &str| {
            let mark = r.strip_prefix("(($flint_title - '").and_then(|r| r.strip_suffix("') = $flint_title)")).expect(rule);
            !title.contains(mark)
        };
        match rule.strip_prefix("(not ").and_then(|r| r.strip_suffix(')')) {
            Some(r) => !lacks(r),
            None => lacks(rule),
        }
    }

    /// What a Bedrock game shows for a title, in a chest of so many blocks: the screen and the
    /// pictures. (On a computer.)
    fn shown(ui: &Value, title: &str, small: bool) -> (String, Vec<String>) {
        let screen = &ui[format!("{}_chest_screen@common.inventory_screen_common", if small { "small" } else { "large" })];
        let fits = |v: &&Value| match v["requires"].as_str().unwrap() {
            "$desktop_screen" => true,
            "$pocket_screen" => false,
            rule => holds(rule, title),
        };
        let content = screen["variables"].as_array().unwrap().iter().filter(fits).last().unwrap()["$screen_content"].as_str().unwrap().to_string();
        let pictures = ui["flint_menu_pictures"]["controls"].as_array().unwrap().iter().flat_map(|c| c.as_object().unwrap().values());
        let there = pictures.filter(|p| !holds(p["ignored"].as_str().unwrap(), title));
        (content, there.map(|p| p["texture"].as_str().unwrap().into()).collect())
    }

    #[test]
    fn a_title_says_which_pictures_bedrock_shows() {
        let many = (0..MAX_PICTURES).map(|i| declared(&format!("p{i:03}"), png(4, 4, 4), [i as i32 - 100, 5], (i % 8) as u8)).collect();
        let [_, bedrock] = packs(many);
        let ui: Value = serde_json::from_slice(&bedrock["ui/chest_screen.json"]).unwrap();
        // The game's own chests, whatever they are called, look as ever.
        for title in ["", "Chest", "§r§l§6Shop", "§k§r§0§1", "it's 5 - 3"] {
            assert_eq!(shown(&ui, title, true), ("chest.small_chest_panel".into(), vec![]));
            assert_eq!(shown(&ui, title, false), ("chest.large_chest_panel".into(), vec![]));
        }
        let texture = |i: u16| format!("textures/flint/menus/gems/p{i:03}");
        for (rows, pictures) in [(1, vec![0]), (3, vec![1, 16]), (4, vec![255, 0, 17]), (6, vec![171, 186]), (2, vec![])] {
            let title = bedrock_title("§k§0§1Shop", rows, &pictures);
            assert!(title.ends_with("§r§k§0§1Shop"));
            let (screen, mut there) = shown(&ui, &title, rows <= 3);
            let mut meant: Vec<String> = pictures.iter().map(|p| texture(*p)).collect();
            (there.sort(), meant.sort());
            assert_eq!((screen, there), (format!("chest.flint_menu_{rows}"), meant));
        }
        // Every one of them has its file, and its place.
        for (i, c) in ui["flint_menu_pictures"]["controls"].as_array().unwrap().iter().enumerate() {
            let p = c.as_object().unwrap().values().next().unwrap();
            assert!(bedrock.contains_key(&format!("{}.png", p["texture"].as_str().unwrap())));
            assert_eq!((&p["offset"], &p["size"], &p["layer"]), (&json!([i as i32 - 100, 5]), &json!([4, 4]), &json!(i % 8)));
        }
    }

    /// A plugin that draws chests of its own for its titles does so beside another's pictures.
    #[test]
    fn a_plugins_own_chest_screen_is_joined_with_ours() {
        let theirs = json!({
            "namespace": "chest",
            "panels_box": { "type": "image", "texture": "textures/panels/box" },
            "panels_small@chest.small_chest_panel": { "$dialog_background": "chest.panels_box" },
            "flint_menu_cell": { "type": "panel" },
            "small_chest_screen": {
                "$flint_title|default": "$container_title",
                "$panels": true,
                "modifications": [
                    { "array_name": "variables", "operation": "insert_back", "value": [
                        { "requires": "(not (($flint_title - '§r§f§r') = $flint_title))", "$screen_content": "chest.panels_small" },
                    ] },
                    { "array_name": "bindings", "operation": "insert_back", "value": [] },
                ],
            },
        });
        let file = |path: &str, contents: Vec<u8>| ("panels".to_string(), PackFile { edition: PackEdition::Bedrock, path: path.into(), contents });
        let files = || vec![file(SCREENS, theirs.to_string().into_bytes()), file("ui/other.json", b"{}".to_vec())];
        let [_, bedrock] = packs_with(vec![declared("shop", png(176, 168, 176), [0, 0], 0)], files());
        assert!(bedrock.contains_key("ui/other.json"));
        let ui: Value = serde_json::from_slice(&bedrock[SCREENS]).unwrap();
        for (title, screen, pictures) in [
            ("Chest".to_string(), "chest.small_chest_panel", 0),
            ("§r§f§rBackpack".to_string(), "chest.panels_small", 0),
            // Both have marks on it: a menu with pictures is what shows them.
            (bedrock_title("§f§rShop", 3, &[0]), "chest.flint_menu_3", 1),
        ] {
            let (shows, there) = shown(&ui, &title, true);
            assert_eq!((shows.as_str(), there.len()), (screen, pictures), "{title}");
        }
        let screen = &ui["small_chest_screen@common.inventory_screen_common"];
        assert_eq!((&screen["$flint_title"], &screen["$flint_title|default"], &screen["$panels"]), (&json!("$container_title"), &Value::Null, &json!(true)));
        assert_eq!(screen["modifications"], json!([{ "array_name": "bindings", "operation": "insert_back", "value": [] }]));
        assert_eq!((&ui["panels_box"], &ui["flint_menu_cell"]["type"]), (&theirs["panels_box"], &json!("image")));
        assert!(ui.get("small_chest_screen").is_none() && ui.get("panels_small@chest.small_chest_panel").is_some());

        // Without pictures of menus there is nothing to join: the file stays as it is.
        let [_, bedrock] = packs_with(vec![], files());
        assert_eq!(serde_json::from_slice::<Value>(&bedrock[SCREENS]).unwrap(), theirs);
    }

    /// What the screens are made of is there: ours in the file, the rest among the game's.
    #[test]
    fn bedrocks_screens_have_all_their_parts() {
        let [_, bedrock] = packs(vec![declared("shop", png(176, 168, 176), [0, 0], 0)]);
        let ui: Value = serde_json::from_slice(&bedrock["ui/chest_screen.json"]).unwrap();
        let ours: Vec<&str> = ui.as_object().unwrap().keys().map(|k| k.split('@').next().unwrap()).collect();
        let games = [
            "chest.small_chest_panel",
            "chest.large_chest_panel",
            "pocket_containers.small_chest_panel",
            "pocket_containers.large_chest_panel",
            "common.inventory_screen_common",
            "common.screen_background",
            "common.container_item",
            "common.root_panel",
            "common.common_panel",
            "common.dialog_background_opaque",
            "common.container_gamepad_helpers",
            "common.selected_item_details_factory",
            "common.item_lock_notification_factory",
            "common.inventory_take_progress_icon_button",
            "common.flying_item_renderer",
            "common.inventory_selected_icon_button",
            "common.gamepad_cursor_button",
        ];
        fn walk(v: &Value, names: &mut Vec<String>) {
            match v {
                Value::Object(o) => o.iter().for_each(|(k, v)| {
                    names.extend(k.split_once('@').map(|(_, of)| of.to_string()));
                    walk(v, names);
                }),
                Value::Array(a) => a.iter().for_each(|v| walk(v, names)),
                Value::String(s) if ["chest.", "common.", "pocket_containers."].iter().any(|p| s.starts_with(p)) => names.push(s.clone()),
                _ => {}
            }
        }
        let mut names = Vec::new();
        walk(&ui, &mut names);
        for name in names {
            let own = name.strip_prefix("chest.").is_some_and(|n| ours.contains(&n));
            assert!(own || games.contains(&&*name), "{name}");
        }
        // The slots are where Java has them.
        let slots = &ui["flint_menu_4"]["controls"][3]["root_panel@common.root_panel"];
        assert_eq!(slots["size"], json!([176, 186]));
        let offsets: Vec<&Value> = slots["controls"][1]["slots"]["controls"].as_array().unwrap()[2..5]
            .iter()
            .map(|c| &c.as_object().unwrap().values().next().unwrap()["offset"])
            .collect();
        assert_eq!(offsets, [&json!([7, 17]), &json!([7, 102]), &json!([7, 160])]);
    }

    #[test]
    fn what_is_wrong_with_a_picture_is_said() {
        let why = |p: (String, MenuPicture)| read(&p.1).err().unwrap();
        assert_eq!(why(declared("a", b"no".to_vec(), [0, 0], 0)), "it is not a PNG file");
        assert_eq!(why(declared("a", png(257, 4, 4), [0, 0], 0)), "it is 257x4: it can be 256x256 at most");
        assert_eq!(why(declared("a", png(4, 4, 4), [0, 256], 0)), "it begins at 0, 256: both can be -128 to 255");
        assert_eq!(why(declared("a", png(4, 4, 4), [0, 0], 8)), "it is in layer 8: they are 0 to 7");
        assert!(read(&declared("Shop", png(4, 4, 4), [0, 0], 0).1).is_err());
        let kept = check(
            vec![declared("clear", png(4, 4, 0), [0, 0], 0), declared("a", png(4, 4, 1), [0, 0], 0), declared("a", png(8, 8, 1), [0, 0], 0)],
            &mut Vec::new(),
        );
        assert_eq!(kept.iter().map(|p| (p.id.as_str(), p.size, p.wide)).collect::<Vec<_>>(), [("gems:a", (4, 4), 1)]);
    }
}
