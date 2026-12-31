//! What Java's resource pack has for games older than the newest (`java::older`), out of the same files.
//!
//! Every file of the pack comes by here on its way in (`Zip::for_java`), whoever made it, so what
//! plugins add is there for older games without a word about them anywhere else:
//!
//! - **What an item looks like.** An item, a model, a mob's bone or a block in an entity's hand is
//!   drawn by an item definition (`assets/<plugin>/items`), which the client finds by the name in
//!   `item_model`. Before 1.21.4 there are none. There an item has other models by the number in its
//!   `custom_model_data`, so each definition has one (`Looks::number`), and the item's own model says
//!   which number is which model. Without this the client draws what the item is made of: a compass.
//! - **What is tinted**, as a mob's bones are, which are red while it is hurt. In those games
//!   only certain items have a tint, one of which is a horse's leather armour in its dye. So
//!   what has a tint is one of those there (`java::older::items`).
//! - **Shelves**, which came with 1.21.9: a definition that says how an item lies on one is in the pack
//!   without that, too. So did the rods that carry plugins' (`Earlier::rods`).
//! - **Armour of babies**, which came after 1.21.11: older games draw no armour that has a picture for them.
//! - **Beds**, which are drawn like other blocks since 26.2, and like mobs before.
//! - **Boxes that are turned.** Since 1.21.11 a model's box may be turned by any angle about all axes,
//!   from 1.21.6 on by up to 45 degrees about one of them, and before that only by a multiple of
//!   22.5. A client that meets a box it does not know draws none of the model. Such
//!   models are in the pack up to three times: the oldest games find the boxes turned as nearly the
//!   same way as they can be, and the newer ones look into folders (`overlays`) that the oldest
//!   know nothing of.

use super::content::split;
use serde_json::{Map, Value as Json, json};
use std::sync::LazyLock;

/// The first of the numbers that tell older clients what an item looks like.
const FROM: i32 = 460_000;
/// The item that has a tint in all versions.
pub const DYED: &str = "leather_horse_armor";
/// Folders with files for games that can turn boxes by up to 45 degrees, that have shelves, that turn
/// boxes by any angle, in which babies wear armour, and whose beds have models, with the first resource
/// pack format of those games (1.21.6, 1.21.9, 1.21.11, past that one, and 26.2).
const FOLDERS: [(&str, u32); 5] = [("turned_somewhat", 63), ("shelved", 69), ("turned", 75), ("babies", 76), ("beds", 88)];
const SOMEWHAT: usize = 0;
const SHELVED: usize = 1;
const TURNED: usize = 2;
const BABIES: usize = 3;
const BEDS: usize = 4;
/// What a baby wears of an armour.
const BABY: &str = "humanoid_baby";
/// How the rods look that all games have.
const RODS: &str = "assets/minecraft/blockstates/lightning_rod.json";
/// A model that draws nothing, in all versions.
const NOTHING: &str = "minecraft:block/air";

/// What the pack's definitions look like in games that know of none.
#[derive(Default)]
pub struct Looks(Vec<Look>);

struct Look {
    /// The `item_model`.
    id: String,
    /// It has a tint (`DYED`).
    dyed: bool,
}

impl Looks {
    /// The `custom_model_data` for an `item_model`, and whether it is one of the `DYED`.
    pub fn number(&self, id: &str) -> Option<(i32, bool)> {
        let k = self.0.binary_search_by(|l| l.id.as_str().cmp(id)).ok()?;
        Some((FROM + k as i32, self.0[k].dyed))
    }
}

/// What the files of a pack said so far.
#[derive(Default)]
pub struct Earlier {
    /// The definitions: name, model, whether it is tinted.
    looks: Vec<(String, Option<String>, bool)>,
    /// Which of the `FOLDERS` have a file.
    folders: [bool; FOLDERS.len()],
}

impl Earlier {
    /// A file on its way into the pack: the files that go there in its place, if it is not this one
    /// as it is.
    pub fn file(&mut self, name: &str, data: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
        let (ns, path) = name.strip_prefix("assets/")?.strip_suffix(".json")?.split_once('/')?;
        if let Some(item) = path.strip_prefix("items/").filter(|_| ns != "minecraft") {
            let shown = serde_json::from_slice::<Json>(data).map_or(Json::Null, |v| v["model"].clone());
            let (model, dyed) = plain(&shown).map_or((None, false), |m| (m["model"].as_str().map(str::to_string), is_dyed(m)));
            self.looks.push((format!("{ns}:{item}"), model, dyed));
            let mut unshelved = shown;
            if !unshelve(&mut unshelved) {
                return None;
            }
            self.folders[SHELVED] = true;
            let base = serde_json::to_vec(&json!({ "model": unshelved })).unwrap_or_default();
            return Some(vec![(name.to_string(), base), (format!("{}/{name}", FOLDERS[SHELVED].0), data.to_vec())]);
        }
        if ns == "minecraft" && path.starts_with("blockstates/") && path.ends_with("_bed") {
            // (Of the model there, only the crumbs are seen.)
            self.folders[BEDS] = true;
            let base = br#"{"variants":{"":{"model":"minecraft:block/bed"}}}"#.to_vec();
            return Some(vec![(name.to_string(), base), (format!("{}/{name}", FOLDERS[BEDS].0), data.to_vec())]);
        }
        // (1.21.2 and 1.21.3 have it beside the models, and nothing newer looks there.)
        let oldest = path.starts_with("models/equipment/");
        if oldest || path.starts_with("equipment/") {
            let mut worn: Json = serde_json::from_slice(data).ok()?;
            worn.get_mut("layers")?.as_object_mut()?.remove(BABY)?;
            let base = serde_json::to_vec(&worn).unwrap_or_default();
            if oldest {
                return Some(vec![(name.to_string(), base)]);
            }
            self.folders[BABIES] = true;
            return Some(vec![(name.to_string(), base), (format!("{}/{name}", FOLDERS[BABIES].0), data.to_vec())]);
        }
        // (Most models have no such box, and need not be read.)
        if !path.starts_with("models/") || !data.windows(10).any(|w| w == b"\"rotation\"") {
            return None;
        }
        let exact: Json = serde_json::from_slice(data).ok()?;
        let [oldest, some] = [Can::Steps, Can::Some].map(|can| model(&exact, can));
        let oldest = oldest?;
        let at = |k: usize| format!("{}/{name}", FOLDERS[k].0);
        let bytes = |v: &Json| serde_json::to_vec(v).unwrap_or_default();
        let mut out = vec![(name.to_string(), bytes(&oldest))];
        self.folders[SOMEWHAT] = true;
        match some {
            None => out.push((at(SOMEWHAT), data.to_vec())),
            Some(some) => {
                self.folders[TURNED] = true;
                out.extend([(at(SOMEWHAT), bytes(&some)), (at(TURNED), data.to_vec())]);
            }
        }
        Some(out)
    }

    /// The numbers, and the files that say what they are. `carrier`: what everything without a tint is
    /// made of. `has`: whether the pack has a file.
    pub fn looks(&mut self, carrier: &str, has: impl Fn(&str) -> bool) -> (Looks, Vec<(String, Json)>) {
        let mut all = std::mem::take(&mut self.looks);
        if all.is_empty() {
            return Default::default();
        }
        all.sort();
        // Vanilla's own needle: 32 pictures, the first for a sixty-fourth to either side.
        let needle = |i: u32| if i % 32 == 16 { format!("item/{carrier}") } else { format!("item/{carrier}_{:02}", i % 32) };
        let mut plain = vec![json!({ "predicate": { "angle": 0.0 }, "model": needle(16) })];
        plain.extend((1..=32).map(|i| json!({ "predicate": { "angle": (2 * i - 1) as f32 / 64.0 }, "model": needle(16 + i) })));
        let mut tinted = Vec::new();
        for (i, (id, model, dyed)) in all.iter().enumerate() {
            // An item with a picture of its own is that picture, whatever it is in a hand.
            let (ns, name) = split(id);
            let own = has(&format!("assets/{ns}/models/item/{name}.json")).then(|| format!("{ns}:item/{name}"));
            let model = own.or(model.clone()).unwrap_or(NOTHING.into());
            let shown = json!({ "predicate": { "custom_model_data": FROM + i as i32 }, "model": model });
            if *dyed { &mut tinted } else { &mut plain }.push(shown);
        }
        let item = |name: &str| format!("assets/minecraft/models/item/{name}.json");
        let mut files = vec![(item(carrier), json!({ "parent": "item/generated", "textures": { "layer0": format!("item/{carrier}_16") }, "overrides": plain }))];
        if !tinted.is_empty() {
            let picture = format!("item/{DYED}");
            files.push((item(DYED), json!({ "parent": "item/generated", "textures": { "layer0": picture }, "overrides": tinted })));
            // (The newest games open this file too, for the armour itself, which has a second picture there.)
            let now = json!({ "parent": "item/generated", "textures": { "layer0": picture, "layer1": format!("{picture}_overlay") } });
            files.push((format!("{}/{}", FOLDERS[TURNED].0, item(DYED)), now));
            self.folders[TURNED] = true;
        }
        (Looks(all.into_iter().map(|(id, _, dyed)| Look { id, dyed }).collect()), files)
    }

    /// The files that hide a lightning rod with redstone power (`hollow`: a model of nothing) from games that
    /// have no other rods, where it is what plugins' rods are shown as (`data::java_blocks`).
    pub fn rods(&mut self, hollow: &str) -> Vec<(String, Json)> {
        self.folders[SHELVED] = true;
        // (As the game turns them.)
        let ways = [("down", 180, 0), ("east", 90, 90), ("north", 90, 0), ("south", 90, 180), ("up", 0, 0), ("west", 90, 270)];
        [(RODS.to_string(), hollow), (format!("{}/{RODS}", FOLDERS[SHELVED].0), "minecraft:block/lightning_rod_on")]
            .map(|(file, on)| {
                let one = |power: bool| {
                    ways.map(|(way, x, y)| {
                        let model = if power { on } else { "minecraft:block/lightning_rod" };
                        (format!("facing={way},powered={power}"), json!({ "model": model, "x": x, "y": y }))
                    })
                };
                let all: Map<String, Json> = one(false).into_iter().chain(one(true)).collect();
                (file, json!({ "variants": all }))
            })
            .into()
    }

    /// What `pack.mcmeta` says of the folders.
    pub fn overlays(&self) -> Option<Json> {
        let newest = crate::java::RESOURCE_PACK_FORMAT;
        let one = |((folder, from), _): (&(&str, u32), _)| {
            json!({ "directory": folder, "formats": { "min_inclusive": from, "max_inclusive": newest }, "min_format": from, "max_format": newest })
        };
        // `formats` is for games before 1.21.9, which read no pack without it. Newer games refuse a pack that says it
        // while no folder is for a format below 65, so the first one is always named, with files in it or not.
        let any = self.folders.contains(&true);
        let all: Vec<Json> = FOLDERS.iter().zip(self.folders).enumerate().filter(|(i, (_, used))| *used || *i == SOMEWHAT).map(|(_, f)| one(f)).collect();
        any.then(|| json!({ "entries": all }))
    }
}

/// Whether it is a file that may have to say something else to older games than to newer ones
/// (`Earlier::looks`, `Earlier::rods`), so that what a plugin's own file of that name says is for the newer.
pub fn is_shared(path: &str, carrier: &str) -> bool {
    path == RODS || path.strip_prefix("assets/minecraft/models/item/").and_then(|p| p.strip_suffix(".json")).is_some_and(|item| item == DYED || item == carrier)
}

/// The one model that is most like a definition's: what it shows of an item that lies in a slot and is
/// not in use. None: nothing.
fn plain(shown: &Json) -> Option<&Json> {
    match shown["type"].as_str()?.trim_start_matches("minecraft:") {
        "model" => Some(shown),
        "composite" => shown["models"].as_array()?.iter().find_map(plain),
        "condition" => plain(&shown["on_false"]).or_else(|| plain(&shown["on_true"])),
        "select" => {
            let slot = |case: &&Json| case["when"] == "gui" || case["when"].as_array().is_some_and(|w| w.iter().any(|w| w == "gui"));
            let here = shown["property"].as_str().is_some_and(|p| p.ends_with("display_context")).then(|| shown["cases"].as_array()?.iter().find(slot)).flatten();
            here.and_then(|case| plain(&case["model"])).or_else(|| plain(&shown["fallback"]))
        }
        "range_dispatch" => plain(&shown["fallback"]).or_else(|| shown["entries"].as_array()?.iter().find_map(|e| plain(&e["model"]))),
        _ => None,
    }
}

/// Take the shelf out of a definition, a place that games before 1.21.9 do not know: they draw nothing of
/// what names it. False if it is not there.
fn unshelve(shown: &mut Json) -> bool {
    let is_shelf = |v: &Json| v == "on_shelf";
    let mut any = false;
    if let Some(cases) = shown.get_mut("cases").and_then(Json::as_array_mut) {
        for when in cases.iter_mut().filter_map(|case| case.get_mut("when")?.as_array_mut()) {
            let was = when.len();
            when.retain(|v| !is_shelf(v));
            any |= when.len() != was;
        }
        let was = cases.len();
        cases.retain(|case| !is_shelf(&case["when"]) && case["when"].as_array().is_none_or(|w| !w.is_empty()));
        any |= cases.len() != was;
    }
    let inner: Vec<&mut Json> = match shown {
        Json::Object(o) => o.values_mut().collect(),
        Json::Array(a) => a.iter_mut().collect(),
        _ => Vec::new(),
    };
    inner.into_iter().fold(any, |any, v| unshelve(v) | any)
}

/// Whether a model has a tint that the stack says.
fn is_dyed(model: &Json) -> bool {
    model["tints"][0]["type"].as_str().is_some_and(|t| t.ends_with("custom_model_data"))
}

/// How a game can turn a box about one axis.
#[derive(Clone, Copy, PartialEq)]
enum Can {
    /// By a multiple of 22.5 degrees up to 45.
    Steps,
    /// By up to 45 degrees.
    Some,
}

/// A model with all its boxes turned in ways that a game can, None if they are already.
fn model(exact: &Json, can: Can) -> Option<Json> {
    let boxes = exact["elements"].as_array()?;
    let known = |b: &Json| b.get("rotation").is_none_or(|r| r.is_null() || is_known(r, can));
    if boxes.iter().all(known) {
        return None;
    }
    let mut out = exact.clone();
    out["elements"] = boxes.iter().map(|b| if known(b) { b.clone() } else { turned(b, can).unwrap_or_else(|| unturned(b)) }).collect();
    Some(out)
}

fn is_known(rotation: &Json, can: Can) -> bool {
    let angle = rotation["angle"].as_f64().unwrap_or(0.0).abs();
    rotation["axis"].is_string() && angle <= 45.0 && (can == Can::Some || angle % 22.5 == 0.0)
}

fn unturned(b: &Json) -> Json {
    let mut out = b.clone();
    out.as_object_mut().map(|o| o.remove("rotation"));
    out
}

type V = [f64; 3];
/// By columns: where each axis goes.
type M = [V; 3];

const ONE: M = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const AXES: [&str; 3] = ["x", "y", "z"];

fn go(m: &M, v: V) -> V {
    [0, 1, 2].map(|i| (0..3).map(|k| m[k][i] * v[k]).sum())
}

/// First `b`, then `a`.
fn after(a: &M, b: &M) -> M {
    b.map(|c| go(a, c))
}

fn about(axis: usize, degrees: f64) -> M {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = ONE;
    (m[a][a], m[a][b], m[b][a], m[b][b]) = (cos, sin, -sin, cos);
    m
}

fn numbers(v: &Json) -> Option<V> {
    let l = v.as_array().filter(|l| l.len() == 3)?;
    Some([l[0].as_f64()?, l[1].as_f64()?, l[2].as_f64()?])
}

/// The angles a game can turn a box by, with sine and cosine: by `Can`.
static ANGLES: LazyLock<[Vec<[f64; 3]>; 2]> = LazyLock::new(|| {
    let of = |angle: f64| [angle, angle.to_radians().sin(), angle.to_radians().cos()];
    [(-2..=2).map(|n| of(n as f64 * 22.5)).collect(), (-45..=45).map(|n| of(n as f64)).collect()]
});

/// The ways a box can stand with its sides along the axes, as it is first.
static STANDS: LazyLock<Vec<M>> = LazyLock::new(|| {
    let mut all = Vec::with_capacity(24);
    for up in [[0, 0], [1, 0], [2, 0], [3, 0], [0, 1], [0, 3]] {
        for y in 0..4 {
            let m = after(&after(&about(0, up[0] as f64 * 90.0), &about(2, up[1] as f64 * 90.0)), &about(1, y as f64 * 90.0));
            all.push(m.map(|c| c.map(f64::round)));
        }
    }
    all
});

/// A box turned as nearly the same way as a game can turn it: put to stand on another side if that
/// brings it closer, and turned about one axis from there. Its middle is where it was.
fn turned(b: &Json, can: Can) -> Option<Json> {
    let r = &b["rotation"];
    let (from, to, origin) = (numbers(&b["from"])?, numbers(&b["to"])?, numbers(&r["origin"])?);
    let angle = |k: &str| r[k].as_f64().unwrap_or(0.0);
    let exact = match r["axis"].as_str() {
        Some(axis) => about(AXES.iter().position(|a| *a == axis)?, angle("angle")),
        None => after(&about(2, angle("z")), &after(&about(1, angle("y")), &about(0, angle("x")))),
    };
    // What is long is seen to be turned wrong, and what is thin hardly. (But never on its head for nothing.)
    let weight = [0, 1, 2].map(|i| (to[i] - from[i]).max(0.5).powi(2));
    let mut best = (f64::MIN, ONE, 0, 0.0);
    for &stand in STANDS.iter() {
        for axis in 0..3 {
            // How much of each side goes where it should, the more the nearer: `still` whatever the angle, and
            // of the rest so much by its cosine and its sine. (There are thousands of boxes in some packs.)
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let sum = |of: &dyn Fn(V, V) -> f64| (0..3).map(|k| weight[k] * of(stand[k], exact[k])).sum::<f64>();
            let (still, by_cos, by_sin) = (sum(&|s, e| s[axis] * e[axis]), sum(&|s, e| s[a] * e[a] + s[b] * e[b]), sum(&|s, e| s[a] * e[b] - s[b] * e[a]));
            for &[angle, sin, cos] in &ANGLES[can as usize] {
                let near = still + by_cos * cos + by_sin * sin;
                if near > best.0 + 1e-6 {
                    best = (near, stand, axis, angle);
                }
            }
        }
    }
    let (_, stand, axis, angle) = best;
    let half = go(&stand, [0, 1, 2].map(|i| (to[i] - from[i]) / 2.0)).map(f64::abs);
    let middle = go(&exact, [0, 1, 2].map(|i| (to[i] + from[i]) / 2.0 - origin[i]));
    let middle = [0, 1, 2].map(|i| middle[i] + origin[i]);
    let at = |side: f64| [0, 1, 2].map(|i| ((middle[i] + side * half[i]).clamp(-16.0, 32.0) * 1e4).round() / 1e4);
    let mut out = b.clone();
    (out["from"], out["to"]) = (json!(at(-1.0)), json!(at(1.0)));
    out["rotation"] = json!({ "origin": middle.map(|v| (v * 1e4).round() / 1e4), "axis": AXES[axis], "angle": angle });
    out["faces"] = faces(b["faces"].as_object()?, from, to, &stand);
    Some(out)
}

/// The sides of a box: the way each looks, and which ways its picture goes to the right and down.
const SIDES: [(&str, [V; 3]); 6] = [
    ("down", [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]]),
    ("up", [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]),
    ("north", [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]]),
    ("south", [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]]),
    ("west", [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]),
    ("east", [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]]),
];

/// The way to the right in a picture that is turned by so many quarters, clockwise.
fn right([_, right, down]: [V; 3], quarters: usize) -> V {
    let back = |v: V| v.map(|n| -n);
    [right, down, back(right), back(down)][quarters % 4]
}

/// The picture a side has if it does not say.
fn usual(side: &str, [x1, y1, z1]: V, [x2, y2, z2]: V) -> [f64; 4] {
    match side {
        "down" => [x1, 16.0 - z2, x2, 16.0 - z1],
        "up" => [x1, z1, x2, z2],
        "north" => [16.0 - x2, 16.0 - y2, 16.0 - x1, 16.0 - y1],
        "south" => [x1, 16.0 - y2, x2, 16.0 - y1],
        "west" => [z1, 16.0 - y2, z2, 16.0 - y1],
        _ => [16.0 - z2, 16.0 - y2, 16.0 - z1, 16.0 - y1],
    }
}

/// The sides of a box that stands another way, each with its picture.
fn faces(all: &Map<String, Json>, from: V, to: V, stand: &M) -> Json {
    let mut out = Map::new();
    for (name, face) in all {
        let Some((_, ways)) = SIDES.iter().find(|s| s.0 == name) else { continue };
        let quarters = (face["rotation"].as_i64().unwrap_or(0).rem_euclid(360) / 90) as usize;
        let (looks, runs) = (go(stand, ways[0]), go(stand, right(*ways, quarters)));
        let same = |a: V, b: V| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6);
        let Some((there, ways)) = SIDES.iter().find(|s| same(s.1[0], looks)) else { continue };
        let quarters = (0..4).find(|&q| same(right(*ways, q), runs)).unwrap_or(0);
        let Some(mut face) = face.as_object().cloned() else { continue };
        if !face.contains_key("uv") {
            face.insert("uv".into(), json!(usual(name, from, to)));
        }
        face.remove("cullface");
        face.remove("rotation");
        if quarters > 0 {
            face.insert("rotation".into(), json!(quarters * 90));
        }
        out.insert(there.to_string(), Json::Object(face));
    }
    Json::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V, b: V) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3)
    }

    /// Where a corner of a box is that has this part of the way on each axis.
    fn corner(b: &Json, part: V) -> V {
        let (from, to, r) = (numbers(&b["from"]).unwrap(), numbers(&b["to"]).unwrap(), &b["rotation"]);
        let origin = numbers(&r["origin"]).unwrap();
        let turn = about(AXES.iter().position(|a| r["axis"] == **a).unwrap(), r["angle"].as_f64().unwrap());
        let at = go(&turn, [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * part[i] - origin[i]));
        [0, 1, 2].map(|i| at[i] + origin[i])
    }

    /// Where the picture's first corner is on a side of a box, and the one to the right of it.
    fn hangs(b: &Json, name: &str) -> [V; 2] {
        let ways = SIDES.iter().find(|s| s.0 == name).unwrap().1;
        let quarters = (b["faces"][name]["rotation"].as_i64().unwrap_or(0) / 90) as usize;
        let (r, d) = (right(ways, quarters), right(ways, quarters + 1));
        [-1.0, 1.0].map(|side| corner(b, [0, 1, 2].map(|i| (1.0 + ways[0][i] + side * r[i] - d[i]) / 2.0)))
    }

    fn one(rotation: Json) -> Json {
        let face = |n: i32| json!({ "texture": "#a", "uv": [n, 0, n + 1, 2] });
        let faces = json!({ "down": face(0), "up": face(1), "north": face(2), "south": face(3), "west": face(4), "east": face(5) });
        json!({ "from": [4, 0, 6], "to": [12, 3, 8], "rotation": rotation, "faces": faces })
    }

    #[test]
    fn a_box_on_its_side_is_the_same_box() {
        // By quarter turns and what a game can do all of it is as it was, the pictures too.
        for (axis, more) in [(0, 90.0), (1, 180.0), (2, -90.0), (0, 180.0), (1, 90.0)] {
            for angle in [0.0, 22.5, -45.0] {
                let b = one(json!({ "origin": [8, 8, 8], "axis": AXES[axis], "angle": angle + more }));
                let out = turned(&b, Can::Steps).unwrap();
                assert!(is_known(&out["rotation"], Can::Steps), "{out}");
                for (name, _) in SIDES {
                    let picture = &b["faces"][name]["uv"];
                    let (there, _) = out["faces"].as_object().unwrap().iter().find(|(_, f)| f["uv"] == *picture).unwrap();
                    let (was, is) = (hangs(&b, name), hangs(&out, there));
                    assert!(close(was[0], is[0]) && close(was[1], is[1]), "{name} about {axis} by {angle} + {more}: {was:?} {is:?}");
                }
            }
        }
    }

    #[test]
    fn a_box_is_turned_as_nearly_as_can_be() {
        let near = |r: Json, can| turned(&one(r), can).unwrap()["rotation"].clone();
        let angle = |r: Json| (r["axis"].as_str().unwrap().to_string(), r["angle"].as_f64().unwrap());
        assert_eq!(angle(near(json!({ "origin": [8, 8, 8], "axis": "y", "angle": 10 }), Can::Steps)), ("x".into(), 0.0));
        assert_eq!(angle(near(json!({ "origin": [8, 8, 8], "axis": "y", "angle": 20 }), Can::Steps)), ("y".into(), 22.5));
        assert_eq!(angle(near(json!({ "origin": [8, 8, 8], "x": 3, "y": 30, "z": 0 }), Can::Some)), ("y".into(), 30.0));
        // Nothing a game can do is nearer than what is taken.
        for (x, y, z) in [(10.0, 20.0, 30.0), (-80.0, 15.0, 100.0), (44.0, -44.0, 44.0), (179.0, 3.0, -91.0), (0.0, 61.0, 0.0)] {
            let exact = after(&about(2, z), &after(&about(1, y), &about(0, x)));
            let weight = [64.0, 9.0, 4.0];
            let off = |m: &M| -> f64 { (0..3).map(|k| weight[k] * (0..3).map(|i| (m[k][i] - exact[k][i]).powi(2)).sum::<f64>()).sum() };
            for can in [Can::Steps, Can::Some] {
                let way = angle(near(json!({ "origin": [8, 8, 8], "x": x, "y": y, "z": z }), can));
                let axis = AXES.iter().position(|a| *a == way.0).unwrap();
                let least = |all: &mut dyn Iterator<Item = M>| all.map(|m| off(&m)).fold(f64::MAX, f64::min);
                let mut mine = STANDS.iter().map(|s| after(&about(axis, way.1), s));
                let ways = |s| (0..3).flat_map(move |axis| ANGLES[can as usize].iter().map(move |a| after(&about(axis, a[0]), s)));
                let mut any = STANDS.iter().flat_map(ways);
                assert!((least(&mut mine) - least(&mut any)).abs() < 1e-4, "{x} {y} {z}");
            }
        }
        // Its middle stays where it is.
        let b = one(json!({ "origin": [0, 0, 0], "axis": "z", "angle": 33 }));
        assert!(close(corner(&b, [0.5; 3]), corner(&turned(&b, Can::Steps).unwrap(), [0.5; 3])));
    }

    #[test]
    fn models_for_each_age() {
        let mut e = Earlier::default();
        let file = |r: Json| serde_json::to_vec(&json!({ "elements": [one(r)] })).unwrap();
        let names = |l: Option<Vec<(String, Vec<u8>)>>| l.map(|l| l.into_iter().map(|f| f.0).collect::<Vec<_>>());
        let at = "assets/gems/models/block/a.json";
        assert_eq!(names(e.file(at, &file(json!({ "origin": [8, 8, 8], "axis": "y", "angle": -22.5 })))), None);
        assert!(e.overlays().is_none());
        let somewhat = format!("turned_somewhat/{at}");
        assert_eq!(names(e.file(at, &file(json!({ "origin": [8, 8, 8], "axis": "y", "angle": 10 })))), Some(vec![at.to_string(), somewhat.clone()]));
        assert_eq!(e.overlays().unwrap()["entries"].as_array().unwrap().len(), 1);
        let free = file(json!({ "origin": [8, 8, 8], "x": 10, "y": 20, "z": 30 }));
        let all = e.file(at, &free).unwrap();
        assert_eq!(all[2], (format!("turned/{at}"), free));
        assert_eq!(names(Some(all)), Some(vec![at.to_string(), somewhat, format!("turned/{at}")]));
        assert_eq!(e.overlays().unwrap()["entries"][1]["formats"]["min_inclusive"], 75);
    }

    /// Files that plugins bring as they are may say anything.
    #[test]
    fn files_with_nonsense_are_let_be() {
        let turned = json!({ "origin": [8, 8, 8], "x": 10, "y": 20, "z": 30 });
        let of = |faces: Json| json!({ "elements": [{ "from": [0, 0, 0], "to": [1, 2, 3], "rotation": turned, "faces": faces }] });
        let bad = [json!(null), json!(3), json!("a"), json!([1, "rotation"]), json!({}), json!([{ "when": 5 }]), json!({ "up": 5, "down": null, "north": [1], "east": "a", "x": {} })];
        let mut all: Vec<Json> = bad.iter().cloned().chain(bad.iter().map(|b| of(b.clone()))).collect();
        for key in ["model", "layers", "elements", "cases", "rotation", "from", "faces", "uv"] {
            all.extend(bad.iter().map(|b| json!({ key: b, "rotation": 1 })));
            all.extend(bad.iter().map(|b| json!({ "model": { "type": "select", key: b }, "elements": [b, { key: b, "rotation": turned }] })));
        }
        for v in all {
            let mut e = Earlier::default();
            for path in ["items/a", "models/block/a", "equipment/a", "models/equipment/a"] {
                e.file(&format!("assets/gems/{path}.json"), &serde_json::to_vec(&v).unwrap());
                e.file(&format!("assets/gems/{path}.json"), b"\"rotation\" {");
            }
            assert!(e.looks("recovery_compass", |_| false).0.number("gems:a").is_some());
        }
    }

    #[test]
    fn shelves_are_for_games_that_have_them() {
        let is = |m: &str| json!({ "type": "minecraft:model", "model": m });
        let file = serde_json::to_vec(&json!({ "model": super::super::in_hand::java_item(is("a"), is("b")) })).unwrap();
        let out = Earlier::default().file("assets/gems/items/axe.json", &file).unwrap();
        assert_eq!((out[1].0.as_str(), &out[1].1), ("shelved/assets/gems/items/axe.json", &file));
        let base: Json = serde_json::from_slice(&out[0].1).unwrap();
        assert!(!base.to_string().contains("on_shelf") && base["model"]["cases"][0]["when"].as_array().unwrap().iter().any(|w| w == "gui"));
    }

    #[test]
    fn armour_has_no_babies_where_they_wear_none() {
        let mut e = Earlier::default();
        let armour = |layers: Json| serde_json::to_vec(&json!({ "layers": layers })).unwrap();
        let grown = armour(json!({ "humanoid": [] }));
        assert_eq!(e.file("assets/gems/equipment/a.json", &grown), None);
        let all = armour(json!({ "humanoid": [], "humanoid_baby": [] }));
        assert_eq!(e.file("assets/gems/models/equipment/a.json", &all).unwrap().len(), 1);
        assert!(e.overlays().is_none());
        let out = e.file("assets/gems/equipment/a.json", &all).unwrap();
        assert_eq!(out, [("assets/gems/equipment/a.json".to_string(), grown), ("babies/assets/gems/equipment/a.json".to_string(), all)]);
    }

    #[test]
    fn rods_with_power_are_hidden_where_there_are_no_others() {
        let mut e = Earlier::default();
        let files = e.rods("flint:block/hollow");
        let on = |k: usize| files[k].1["variants"]["facing=west,powered=true"].clone();
        assert_eq!((on(0)["model"].as_str(), on(1)["model"].as_str(), on(1)["y"].as_i64()), (Some("flint:block/hollow"), Some("minecraft:block/lightning_rod_on"), Some(270)));
        assert!(files[1].0.starts_with("shelved/assets/") && e.overlays().unwrap()["entries"][1]["min_format"] == 69);
        assert_eq!(e.overlays().unwrap()["entries"][0]["min_format"], 63, "without it the newest game refuses the pack");
    }

    #[test]
    fn every_definition_has_a_number() {
        let mut e = Earlier::default();
        let mut add = |id: &str, model: Json| {
            let (ns, name) = split(id);
            e.file(&format!("assets/{ns}/items/{name}.json"), &serde_json::to_vec(&json!({ "model": model })).unwrap());
        };
        let is = |m: &str| json!({ "type": "minecraft:model", "model": m });
        let mut bone = is("gems:mob/bat/0");
        bone["tints"] = json!([{ "type": "minecraft:custom_model_data", "index": 0, "default": 0xffffff }]);
        let armour = json!({ "type": "minecraft:select", "property": "minecraft:custom_model_data", "cases": [], "fallback": { "type": "minecraft:empty" } });
        add("gems:mob/bat/0", json!({ "type": "minecraft:composite", "models": [bone, armour] }));
        add("gems:mob/bat/1", json!({ "type": "minecraft:composite", "models": [armour] }));
        add("gems:model/cog", is("gems:model/cog"));
        add("gems:axe", super::super::in_hand::java_item(is("gems:item/axe"), is("gems:item/hand/axe")));
        add("gems:bow", is("gems:item/held/bow_1"));
        let (looks, files) = e.looks("recovery_compass", |f| f == "assets/gems/models/item/bow.json");
        let shows = |k: usize, id: &str| {
            let n = looks.number(id).unwrap().0;
            let all = files[k].1["overrides"].as_array().unwrap();
            all.iter().find(|o| o["predicate"]["custom_model_data"] == n).unwrap()["model"].as_str().unwrap().to_string()
        };
        assert_eq!(["gems:axe", "gems:bow", "gems:model/cog", "gems:mob/bat/1"].map(|id| shows(0, id)), ["gems:item/axe", "gems:item/bow", "gems:model/cog", NOTHING]);
        assert!(looks.number("gems:mob/bat/0").unwrap().1 && !looks.number("gems:axe").unwrap().1);
        assert_eq!((shows(1, "gems:mob/bat/0"), looks.number("gems:none")), ("gems:mob/bat/0".into(), None));
        assert!(files[1].0.ends_with("leather_horse_armor.json") && files[2].0.starts_with("turned/"));
    }
}
