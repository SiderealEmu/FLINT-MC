//! Places for items on the screens that plugins draw for Java players (`content.item-boards`).
//!
//! A dialog can show items only one below the other. But the look of an item may be made of several,
//! each moved to where it belongs, and be larger than its place (`oversized_in_gui`). So a board is
//! the look of one item below the text, which reaches up over it: for each place it has a list of
//! all items there are, and the stack says which of them is there (`custom_model_data`). Seen in the
//! 26.4.1 client: a board of 60 places costs it some 40 MB, and about a second when it joins.
//!
//! The client has no way to say "as that item looks", so the names of the game's own models are in
//! `assets/item_models.txt`. How a model is turned and how large it is in an inventory comes after
//! what moves it here, so items whose models say the same of that are moved together.

use super::content::{self, JavaFiles, name_problem, split};
use super::{BoardItems, ItemBoard};
use crate::nbt::{Compound, Tag};
use serde_json::json;
use std::collections::HashMap;

/// The most places of one board, and of all together.
const MOST_PLACES: usize = 64;
pub(super) const MAX_PLACES: usize = 256;
const SIDES: std::ops::RangeInclusive<u32> = 1..=1024;
const SIZES: std::ops::RangeInclusive<f32> = 4.0..=128.0;
/// How high a line of text is.
pub const LINE: u32 = 9;
/// Where the middle of an item below a text lies, from the middle of the text's width and from its
/// end (as Java lays a dialog out).
const MIDDLE: [f32; 2] = [6.5, 30.5];

/// The board of a plugin.
pub struct Own {
    /// `gems:shelf`.
    pub id: String,
    /// The first one that is like this. They have one look: plugins that share a library bring the same
    /// boards.
    like: String,
    size: [u32; 2],
    /// Left, top and size of each.
    places: Vec<[f32; 3]>,
}

fn read(b: &ItemBoard) -> Result<Vec<[f32; 3]>, String> {
    if let Some(why) = name_problem(&b.name) {
        return Err(why);
    }
    if !SIDES.contains(&b.width) || !SIDES.contains(&b.height) || b.height % LINE != 0 {
        return Err(format!("it lies over a text of {}x{}: that has 1 to 1024 each way, and {LINE} for each of its lines", b.width, b.height));
    }
    if b.places.is_empty() || b.places.len() > MOST_PLACES {
        return Err(format!("it has {} places: there can be 1 to {MOST_PLACES}", b.places.len()));
    }
    let place = |p: &super::ItemPlace| {
        if !SIZES.contains(&p.size) {
            return Err(format!("an item is {} wide on it: that can be {} to {}", p.size, SIZES.start(), SIZES.end()));
        }
        if p.x.unsigned_abs() > *SIDES.end() || p.y.unsigned_abs() > *SIDES.end() {
            return Err(format!("a place is at {}, {}, far off the text", p.x, p.y));
        }
        Ok([p.x as f32, p.y as f32, p.size])
    };
    b.places.iter().map(place).collect()
}

/// Leave out what is wrong with those the plugins declared; the others by id.
pub fn check(declared: Vec<(String, ItemBoard)>, left_out: &mut Vec<String>) -> Vec<Own> {
    let mut out: Vec<Own> = Vec::new();
    for (plugin, b) in declared {
        let id = format!("{plugin}:{}", b.name);
        match read(&b) {
            Err(why) => log::error!("plugin {plugin}: the item board \"{}\" is left out: {why}", b.name),
            Ok(_) if out.iter().any(|o| o.id == id) => log::error!("plugin {plugin}: the item board \"{}\" is declared twice; the first one counts", b.name),
            Ok(places) => {
                let size = [b.width, b.height];
                let like = out.iter().find(|o| o.size == size && o.places == places).map(|o| o.like.clone());
                if like.is_none() && self::places(&out) + places.len() > MAX_PLACES {
                    left_out.push(format!("the item board {id}: all of them can have {MAX_PLACES} places"));
                    continue;
                }
                out.push(Own { like: like.unwrap_or_else(|| id.clone()), id, size, places });
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// How many places there are on all boards, with those alike counted once.
pub fn places(boards: &[Own]) -> usize {
    boards.iter().filter(|b| b.id == b.like).map(|b| b.places.len()).sum()
}

/// An item as the lists name it.
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn find(id: &str) -> Option<&'static Own> {
    let all = content::get()?.item_boards();
    all.binary_search_by(|b| b.id.as_str().cmp(id)).ok().map(|at| &all[at])
}

/// Whether these items can lie over a text so large.
pub fn fits(shown: &BoardItems, size: [u32; 2]) -> Result<(), String> {
    let board = find(&shown.board).ok_or_else(|| format!("there is no item board {}", shown.board))?;
    if board.size != size {
        let [[w, h], [tw, th]] = [board.size, size];
        return Err(format!("the item board {} is for a text of {w}x{h}, and this one has {tw}x{th}", board.id));
    }
    if shown.items.len() > board.places.len() {
        return Err(format!("the item board {} has {} places, not {}", board.id, board.places.len(), shown.items.len()));
    }
    Ok(())
}

/// The look of the item that is a board, and what its stack says of what lies there.
pub fn stack(shown: &BoardItems) -> (String, Compound) {
    let (ns, name) = split(find(&shown.board).map_or(&*shown.board, |b| &b.like));
    let mut told = Compound::new();
    told.insert("strings", Tag::List(8, shown.items.iter().map(|id| Tag::String(short(id).into())).collect()));
    (format!("{ns}:board/{name}"), told)
}

/// How a model lies in an inventory: turned about x, y and z, moved, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lies {
    turned: [f32; 3],
    moved: [f32; 3],
    large: [f32; 3],
}

const FLAT: Lies = Lies { turned: [0.0; 3], moved: [0.0; 3], large: [1.0; 3] };
/// As the game's own blocks do (`block/block`).
const BLOCK: Lies = Lies { turned: [30.0, 225.0, 0.0], moved: [0.0; 3], large: [0.625; 3] };

impl Lies {
    /// What a model has to be moved by before it is laid like this, so that it is `z` times as large in
    /// the end, with its middle `to` from the item's.
    ///
    /// A point `p` of a model comes to `moved + turned(large * (p - 0.5))`.
    fn before(&self, to: [f32; 2], z: f32) -> [f32; 3] {
        let along = [to[0], to[1], 0.0];
        let mut v: [f32; 3] = std::array::from_fn(|i| along[i] + (z - 1.0) * self.moved[i] / 16.0);
        // (Turned about z, then y, then x: so back in the other order.)
        for (axis, [a, b]) in [(0, [1, 2]), (1, [2, 0]), (2, [0, 1])] {
            let (sin, cos) = (-self.turned[axis].to_radians()).sin_cos();
            (v[a], v[b]) = (v[a] * cos - v[b] * sin, v[a] * sin + v[b] * cos);
        }
        std::array::from_fn(|i| v[i] / self.large[i] + 0.5 * (1.0 - z))
    }
}

/// How the game's own items lie, but for those that lie flat.
fn lying() -> HashMap<&'static str, Lies> {
    let mut out = HashMap::new();
    for line in include_str!("../../assets/item_looks.txt").lines() {
        let Some((ways, items)) = line.split_once(" | ") else {
            continue;
        };
        let Some(gui) = ways.split(' ').find_map(|w| w.strip_prefix("gui=")) else {
            continue;
        };
        let mut of = gui.split('/').map(|three| {
            let mut n = three.split(',').map(|n| n.parse().unwrap_or(0.0));
            [(); 3].map(|_| n.next().unwrap_or(0.0))
        });
        let mut next = || of.next().unwrap_or([0.0; 3]);
        let lies = Lies { turned: next(), moved: next(), large: next() };
        out.extend(items.split_whitespace().map(|i| (i.split(':').next().unwrap_or(i), lies)));
    }
    out
}

/// Every item that can lie on a board: the ways they lie, with a case for each item that does.
/// `own`: the plugins', and whether they are blocks.
fn cases<'a>(own: impl Iterator<Item = (&'a str, bool)>) -> Vec<(Lies, String)> {
    let mut out: Vec<(Lies, String)> = Vec::new();
    let mut add = |lies: Lies, item: &str, look: &str| {
        let at = out.iter().position(|(l, _)| *l == lies).unwrap_or_else(|| {
            out.push((lies, String::new()));
            out.len() - 1
        });
        let all = &mut out[at].1;
        if !all.is_empty() {
            all.push(',');
        }
        all.extend(["{\"when\":\"", item, "\",\"model\":", look, "}"]);
    };
    let lying = lying();
    let model = |path: &str| format!("{{\"type\":\"model\",\"model\":\"{path}\"}}");
    for line in include_str!("../../assets/item_models.txt").lines() {
        let Some((look, items)) = line.split_once(" | ") else {
            continue;
        };
        for item in items.split(' ') {
            let (item, word) = item.split_once(':').unwrap_or((item, item));
            let look = match look {
                "i" => model(&format!("item/{item}")),
                "b" => model(&format!("block/{item}")),
                _ if look.starts_with('{') => look.replace('$', word),
                _ => model(look),
            };
            add(lying.get(item).copied().unwrap_or(FLAT), item, &look);
        }
    }
    for (id, block) in own {
        let (ns, name) = split(id);
        match block {
            true => add(BLOCK, id, &model(&format!("flint:board/{ns}/{name}"))),
            false => add(FLAT, id, &model(&format!("{ns}:item/{name}"))),
        }
    }
    out
}

/// The looks of the boards. `own`: the plugins' items, and for one that is a block whether it
/// stands in an inventory as the game's blocks do (or, as a plant does, flat).
pub fn java_files<'a>(boards: &[Own], own: impl Iterator<Item = (&'a str, Option<bool>)> + Clone, zip: &mut dyn JavaFiles) {
    if boards.is_empty() {
        return;
    }
    // (A model of a plugin's block can have any of the game's to begin with, so here it is said how
    // it lies.)
    for (id, stands) in own.clone().filter_map(|(id, block)| Some((id, block?))) {
        let (ns, name) = split(id);
        let lies = if stands { BLOCK } else { FLAT };
        let laid = json!({
            "parent": format!("{ns}:block/{name}"),
            "display": { "gui": { "rotation": lies.turned, "translation": lies.moved, "scale": lies.large } },
        });
        zip.file(&format!("assets/flint/models/board/{ns}/{name}.json"), &serde_json::to_vec(&laid).unwrap_or_default());
    }
    let cases = cases(own.map(|(id, block)| (id, block.is_some())));
    for board in boards.iter().filter(|b| b.id == b.like) {
        let [w, h] = board.size.map(|n| n as f32);
        let mut places = Vec::with_capacity(board.places.len() * cases.len());
        for (i, [x, y, size]) in board.places.iter().enumerate() {
            // (In blocks, and up is up.)
            let to = [x + size / 2.0 - w / 2.0 - MIDDLE[0], h + MIDDLE[1] - y - size / 2.0].map(|n| n / 16.0);
            let z = size / 16.0;
            for (lies, cases) in &cases {
                let [tx, ty, tz] = lies.before(to, z);
                places.push(format!(
                    "{{\"type\":\"composite\",\"transformation\":{{\"translation\":[{tx:.4},{ty:.4},{tz:.4}],\"scale\":[{z},{z},{z}],\"left_rotation\":[0,0,0,1],\"right_rotation\":[0,0,0,1]}},\"models\":[{{\"type\":\"select\",\"property\":\"custom_model_data\",\"index\":{i},\"fallback\":{{\"type\":\"empty\"}},\"cases\":[{cases}]}}]}}"
                ));
            }
        }
        let (ns, name) = split(&board.id);
        let look = format!("{{\"oversized_in_gui\":true,\"model\":{{\"type\":\"composite\",\"models\":[{}]}}}}", places.join(","));
        zip.file(&format!("assets/{ns}/items/board/{name}.json"), look.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::ItemPlace;
    use crate::plugin::content::tests::{item, with_content};
    use crate::plugin::content::{Declared, Registry, check as check_all};
    use serde_json::Value;

    fn board(name: &str, places: usize) -> (String, ItemBoard) {
        let place = |i: usize| ItemPlace { x: 10 + 4 * i as i32, y: 9, size: 32.0 };
        ("gems".into(), ItemBoard { name: name.into(), width: 200, height: 90, places: (0..places).map(place).collect() })
    }

    /// Where a point of a model comes to that lies like this, in blocks from the item's middle.
    fn laid(lies: &Lies, p: [f32; 3]) -> [f32; 3] {
        let mut v: [f32; 3] = std::array::from_fn(|i| (p[i] - 0.5) * lies.large[i]);
        for (axis, [a, b]) in [(2, [0, 1]), (1, [2, 0]), (0, [1, 2])] {
            let (sin, cos) = lies.turned[axis].to_radians().sin_cos();
            (v[a], v[b]) = (v[a] * cos - v[b] * sin, v[a] * sin + v[b] * cos);
        }
        std::array::from_fn(|i| v[i] + lies.moved[i] / 16.0)
    }

    #[test]
    fn however_an_item_lies_it_comes_to_its_place() {
        let mut ways: Vec<Lies> = lying().into_values().collect();
        ways.push(FLAT);
        assert!(ways.iter().any(|l| l.moved != [0.0; 3]) && ways.contains(&BLOCK));
        for lies in ways {
            let (to, z) = ([-4.25, 7.5], 1.5);
            let before = lies.before(to, z);
            for p in [[0.5, 0.5, 0.5], [0.0, 1.0, 0.25]] {
                let there = laid(&lies, std::array::from_fn(|i| before[i] + z * p[i]));
                // As in an inventory, but so much larger and moved.
                let meant: [f32; 3] = std::array::from_fn(|i| [to[0], to[1], 0.0][i] + z * laid(&lies, p)[i]);
                assert!(there.iter().zip(meant).all(|(a, b)| (a - b).abs() < 1e-4), "{lies:?}: {there:?}, not {meant:?}");
            }
        }
    }

    #[test]
    fn every_item_there_is_can_lie_in_every_place() {
        let items = vec![("gems".to_string(), item("ruby", "Ruby"))];
        let mut left = Vec::new();
        // (One like another costs nothing.)
        let mut like = |name: &str, size: f32| {
            let mut b = board(name, 64);
            b.1.places[0].size = size;
            b
        };
        let boards = vec![like("a", 20.0), like("b", 21.0), like("c", 22.0), like("d", 23.0), like("e", 21.0), like("f", 24.0)];
        let boards = check(boards, &mut left);
        assert_eq!((boards.len(), left.len(), places(&boards)), (5, 1, 256));
        assert_eq!(boards[4].like, "gems:b");

        let boards = vec![board("shelf", 2), board("Bad", 1), board("none", 0)];
        let reg = Registry::build(check_all(Declared { items, item_boards: boards, ..Default::default() }), 900).unwrap();
        let files: HashMap<String, Vec<u8>> = crate::plugin::zip::read(&reg.java_pack().unwrap().zip).into_iter().collect();
        let look: Value = serde_json::from_slice(&files["assets/gems/items/board/shelf.json"]).unwrap();
        assert_eq!(look["oversized_in_gui"], true);
        let ways = look["model"]["models"].as_array().unwrap();
        let mut there: [HashMap<&str, usize>; 2] = Default::default();
        for w in ways {
            let list = &w["models"][0];
            let place = list["index"].as_u64().unwrap() as usize;
            list["cases"].as_array().unwrap().iter().for_each(|c| *there[place].entry(c["when"].as_str().unwrap()).or_default() += 1);
        }
        assert_eq!(there[0], there[1]);
        assert!(there[0].values().all(|n| *n == 1), "an item is there twice");
        // The game's items, all of them, and the plugin's.
        let games = (0u16..).map_while(|i| crate::data::items::ITEMS.get(i as usize)).map(|i| i.name).filter(|n| *n != "air");
        let missing: Vec<&str> = games.filter(|n| !there[0].contains_key(n)).collect();
        assert!(missing.is_empty(), "tools/gen_item_models.py is to be run again: {missing:?}");
        assert_eq!(there[0]["gems:ruby"], 1);

        let _content = with_content(reg);
        let shown = |items: &[&str]| BoardItems { board: "gems:shelf".into(), items: items.iter().map(|i| i.to_string()).collect() };
        assert_eq!(fits(&shown(&["minecraft:stone"]), [200, 90]), Ok(()));
        assert!(fits(&shown(&["", "", "a"]), [200, 90]).unwrap_err().contains("2 places"));
        assert!(fits(&shown(&[]), [200, 99]).unwrap_err().contains("200x90"));
        let (look, says) = stack(&shown(&["minecraft:stone", "gems:ruby"]));
        assert_eq!(look, "gems:board/shelf");
        assert_eq!(says.list("strings").unwrap(), [Tag::String("stone".into()), Tag::String("gems:ruby".into())]);
    }
}
