//! Stairs, fences, walls and panes that an entity holds for Java's players: blocks of those shapes
//! past the last one that Java's game has a state for (`data::java_blocks::goes_on`).
//!
//! What an entity holds is an item, and such a block has up to 324 states. An item for each would
//! be a pack of thousands of files, so there is one for the block, put together from all the pieces
//! the shape can have, and the stack says which of them there are (the flags of its
//! `custom_model_data`). The pieces lie as they do in the world, and the entity is not turned: so
//! the pictures lie as on a full block beside it.
//!
//! Clients know such items since 1.21.4. Older ones see the first of the shape's models, which is
//! what the block looks like in a hand.

use super::cuts::{Fills, fills};
use super::fences;
use super::models::{Element, Face, box_elements, java_elements};
use crate::data::blocks::Shape;
use crate::data::java_blocks::drawn;
use serde_json::{Value as Json, json};

/// Whether an entity holds blocks of a shape in pieces.
pub fn has(shape: Shape) -> bool {
    shape == Shape::Stairs || fences::is_joined(shape)
}

/// A piece of a shape.
struct Piece {
    name: String,
    elements: Vec<Element>,
    /// What each picture of the elements is called in the block's models.
    pictures: &'static [&'static str],
    /// It is there in every state.
    always: bool,
}

/// The pieces of a shape, in the order `there` tells of them.
fn pieces(shape: Shape) -> Vec<Piece> {
    let pictures: &[&str] = match shape {
        Shape::Stairs => return steps(),
        Shape::Fence => &["texture"],
        Shape::Wall => &["wall"],
        _ => &["pane", "edge"],
    };
    let elements = |all: Vec<Element>| if shape == Shape::Pane { all.into_iter().map(with_its_edge).collect() } else { all };
    fences::bones(shape).into_iter().map(|b| Piece { name: b.name, elements: elements(b.elements), pictures, always: b.when.is_none() }).collect()
}

/// A part of a pane whose edge goes the way it runs, as the game turns the picture with the pane.
/// (Bedrock's is squeezed: `fences::pane`.)
fn with_its_edge(mut e: Element) -> Element {
    let [wide, _, deep] = [0, 1, 2].map(|i| e.to[i] - e.from[i]);
    for (face, tex) in e.faces.iter_mut().filter(|_| wide > deep) {
        match face {
            Face::Up => tex.rotation = 90,
            Face::Down => tex.rotation = 270,
            _ => {}
        }
    }
    e
}

/// The pieces of stairs: the two halves, then the quarters that stand on the lower one, then those
/// that hang from the upper one.
fn steps() -> Vec<Piece> {
    // (The game's own model of stairs is turned over for those that hang, and its pictures of the
    // top and the bottom with it.)
    const STANDS: &[&str] = &["top", "bottom", "side", "side", "side", "side"];
    const HANGS: &[&str] = &["bottom", "top", "side", "side", "side", "side"];
    let piece = |name: String, (from, to): ([f32; 3], [f32; 3]), hangs: bool, hidden: Option<Face>| {
        let mut elements = box_elements(from, to);
        elements.iter_mut().for_each(|e| e.faces.retain(|(face, _)| Some(*face) != hidden));
        Piece { name, elements, pictures: if hangs { HANGS } else { STANDS }, always: false }
    };
    let halves =
        [(Fills::Lower, false), (Fills::Upper, true)].map(|(half, hangs)| piece(if hangs { "upper" } else { "lower" }.into(), half.boxes()[0], hangs, None));
    let quarters = [false, true].into_iter().flat_map(|hangs| (0..4).map(move |q| (hangs, q))).map(|(hangs, q)| {
        let hidden = if hangs { Face::Up } else { Face::Down };
        piece(format!("{}{q}", if hangs { "hangs" } else { "stands" }), Fills::step(1 << q, !hangs), hangs, Some(hidden))
    });
    halves.into_iter().chain(quarters).collect()
}

/// Which of its pieces a block has in one of its states.
pub fn there(shape: Shape, state: usize) -> Vec<bool> {
    if let Fills::Steps { upper, quarters } = fills(shape, state)
        && shape == Shape::Stairs
    {
        let on = |hangs: bool| (0..4).map(move |q| hangs == upper && quarters >> q & 1 == 1);
        return [!upper, upper].into_iter().chain(on(false)).chain(on(true)).collect();
    }
    let state = drawn(shape, state);
    fences::bones(shape).iter().map(|b| b.when.is_none_or(|(name, value)| shape.says(state, name) == value)).collect()
}

/// The folder of the model that clients see in its place that do not know of pieces. The item is
/// called after it.
pub fn folder(shape: Shape) -> &'static str {
    if shape == Shape::Pane { "pane_post/" } else { "" }
}

/// What the folders of a shape's pieces begin with.
fn kind(shape: Shape) -> &'static str {
    match shape {
        Shape::Stairs => "stairs",
        Shape::Fence => "fence",
        Shape::Wall => "wall",
        _ => "pane",
    }
}

/// The folder of the models of one of its pieces. (That of a post is not the one of the post which the
/// blocks in the world have, `fence_post/`: see [`super::fences::java_models`].)
fn folder_of(shape: Shape, p: &Piece) -> String {
    format!("{}_piece_{}/", kind(shape), p.name)
}

/// The pieces' models, which all blocks of the shape take theirs from: the name of each file under
/// `models/block`, and what is in it.
pub fn java_templates(shape: Shape) -> Vec<(String, Json)> {
    let one = |p: Piece| {
        let model = json!({ "textures": { "particle": format!("#{}", p.pictures.last().filter(|_| shape == Shape::Stairs).unwrap_or(&p.pictures[0])) }, "elements": java_elements(&p.elements, p.pictures) });
        (format!("piece/{}_{}", kind(shape), p.name), model)
    };
    pieces(shape).into_iter().map(one).collect()
}

/// The models of the pieces of one block, called `file` in the pack of the plugin `ns`, with these
/// pictures: the name of each under `models/block`, and what is in it.
pub fn java_models(shape: Shape, file: &str, pictures: &Json) -> Vec<(String, Json)> {
    let one = |p: Piece| {
        let parent = format!("flint:block/piece/{}_{}", kind(shape), p.name);
        (format!("{}{file}", folder_of(shape, &p)), json!({ "parent": parent, "textures": pictures }))
    };
    pieces(shape).into_iter().map(one).collect()
}

/// The item an entity holds of it.
pub fn java_item(shape: Shape, ns: &str, file: &str) -> Json {
    let one = |(k, p): (usize, Piece)| {
        let model = json!({ "type": "minecraft:model", "model": format!("{ns}:block/{}{file}", folder_of(shape, &p)) });
        if p.always {
            return model;
        }
        json!({ "type": "minecraft:condition", "property": "minecraft:custom_model_data", "index": k, "on_true": model, "on_false": { "type": "minecraft:empty" } })
    };
    json!({ "model": { "type": "minecraft:composite", "models": pieces(shape).into_iter().enumerate().map(one).collect::<Vec<_>>() } })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Shape; 4] = [Shape::Stairs, Shape::Fence, Shape::Wall, Shape::Pane];

    fn count(shape: Shape) -> usize {
        shape.properties().unwrap().iter().map(|p| p.1.len()).product()
    }

    /// The boxes one is put together from in a state.
    fn boxes(shape: Shape, state: usize) -> Vec<([f32; 3], [f32; 3])> {
        let there = there(shape, state);
        let pieces = pieces(shape);
        assert_eq!(there.len(), pieces.len());
        let some = pieces.into_iter().zip(there).filter(|(p, there)| {
            assert!(*there || !p.always);
            *there
        });
        some.flat_map(|(p, _)| p.elements).map(|e| (e.from, e.to)).collect()
    }

    /// The pieces that are there in a state are what the block is drawn as.
    #[test]
    fn the_pieces_make_up_the_block() {
        // Stairs fill what they fill, each eighth of the block once.
        for s in 0..count(Shape::Stairs) {
            let has = |boxes: &[([f32; 3], [f32; 3])]| -> Vec<usize> {
                let middle = |i: usize, bit: usize| if i >> bit & 1 == 1 { 12.0 } else { 4.0 };
                (0..8).map(|i| boxes.iter().filter(|(from, to)| (0..3).all(|a| (from[a]..to[a]).contains(&middle(i, a)))).count()).collect()
            };
            assert_eq!(has(&boxes(Shape::Stairs, s)), has(&fills(Shape::Stairs, s).boxes()), "{s}");
        }
        // The others go on to the sides they join.
        for shape in &ALL[1..] {
            for s in 0..count(*shape) {
                let ends = |(from, to): &([f32; 3], [f32; 3])| [from[2] == 0.0, to[0] == 16.0, to[2] == 16.0, from[0] == 0.0];
                let boxes = boxes(*shape, s);
                let sides = [0, 1, 2, 3].map(|i| boxes.iter().any(|b| ends(b)[i]));
                assert_eq!(sides, shape.joins(s), "{shape:?} {s}");
            }
        }
    }

    /// The files name one another and the pictures that the block's models have.
    #[test]
    fn the_files_fit_together() {
        for shape in ALL {
            let pictures = json!({ "side": "m:block/a", "top": "m:block/b", "bottom": "m:block/c", "texture": "m:block/a", "wall": "m:block/a", "pane": "m:block/a", "edge": "m:block/b" });
            let (templates, models) = (java_templates(shape), java_models(shape, "a", &pictures));
            let item = java_item(shape, "m", "a").to_string();
            assert_eq!((templates.len(), models.len()), (pieces(shape).len(), pieces(shape).len()));
            for ((template, t), (model, m)) in templates.iter().zip(&models) {
                assert_eq!(m["parent"], format!("flint:block/{template}"));
                assert!(item.contains(&format!("\"m:block/{model}\"")), "{model} in {item}");
                let mut said = vec![t["textures"]["particle"].as_str().unwrap()];
                said.extend(
                    t["elements"].as_array().unwrap().iter().flat_map(|e| e["faces"].as_object().unwrap().values()).map(|f| f["texture"].as_str().unwrap()),
                );
                assert!(said.iter().all(|key| pictures.get(key.strip_prefix('#').unwrap()).is_some()), "{said:?}");
            }
        }
        // Stairs that hang have the picture of their bottom on top, as the game turns its own over.
        let templates = java_templates(Shape::Stairs);
        let up = |k: usize| templates[k].1["elements"][0]["faces"]["up"]["texture"].clone();
        assert_eq!((up(0), up(1), up(2), up(6)), (json!("#top"), json!("#bottom"), json!("#top"), Json::Null));
        assert_eq!(templates[2].1["elements"][0]["faces"].get("down"), None, "nobody sees what it stands on");
        // The edge of a pane goes the way it runs: post, north, no_north, east, and so on.
        let templates = java_templates(Shape::Pane);
        let edge = |k: usize, face: &str| templates[k].1["elements"][0]["faces"][face]["rotation"].clone();
        assert_eq!([0, 1, 5].map(|k| (edge(k, "up"), edge(k, "down"))), [const { (Json::Null, Json::Null) }; 3]);
        assert_eq!([3, 7].map(|k| (edge(k, "up"), edge(k, "down"))), [(); 2].map(|_| (json!(90), json!(270))));
    }
}
