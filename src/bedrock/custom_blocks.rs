//! Blocks plugins add, as a Bedrock client is told about them.
//!
//! Bedrock has blocks of its own that the game only knows from the server: StartGame
//! carries a list of block definitions, which Bedrock Dedicated Server fills with
//! vanilla's data-driven blocks (snow bricks, polished calcite, ...). A plugin's block
//! is one more entry in that list, laid out as the server's own entry for a plain full
//! cube is (compare `minecraft:snow_bricks` in `src/assets/bedrock_block_definitions.bin`).
//! The client then knows the block by name, with the network id every block has: the
//! hash of its name and states (`data::bedrock_block_hash`). Its pictures and sounds come
//! from the resource pack (`plugin::content`).
//!
//! A block that turns has one property of its own (`flint:facing` or `flint:axis`, with
//! the Java property's values) and a permutation for each way but the first, which turns
//! the whole block as add-on blocks are turned (`minecraft:transformation`, laid out as
//! BDS lays out its shelf mushroom's). It turns the block's drawing and its boxes alike.
//!
//! Stairs and slabs as vanilla's have vanilla's own properties (`flint:facing`, `flint:half`,
//! `flint:shape`; `flint:type`) and a permutation for each state but the first, with geometry
//! and boxes of its own that lie as the state does (`plugin::cuts`). So have doors, trapdoors and
//! fence gates (`flint:facing`, `flint:half`, `flint:open` and so on), but theirs is for each way
//! one stands facing north, and is turned to the way it faces (`plugin::doors`).
//!
//! Pressure plates and rails have a permutation for each form and each way to lie, and one for
//! their other picture: while pressed, or with redstone power (`plugin::flats`).
//!
//! Fences, walls and panes have one geometry with a bone for each of their parts, and say in
//! which of their states each is seen, as BDS writes it (`bone_visibility`). They have a
//! permutation for each way to go on to their sides, with the boxes for it (`plugin::fences`).
//!
//! A block drawn with a model names geometry the resource pack holds, and one smaller than
//! a cube has boxes for what one walks against and points at, both laid out as BDS lays
//! them out for an add-on block.

use crate::data::blocks::{Look, Shape, flag as state_flag, registry};
use crate::data::outlines;
use crate::nbt::{Compound, Tag};
use crate::net::buf::{Put, Reader};
use crate::plugin::block_looks;
use crate::plugin::content::{self, Block, Drawn, FIRST_BLOCK_ID, FULL_CUBE};
use crate::plugin::cuts::{self, Fills};
use crate::plugin::doors;
use crate::plugin::fences;
use crate::plugin::fixed;
use crate::plugin::flats;
use crate::plugin::hung;
use crate::plugin::liquids;
use crate::plugin::{BlockMaterial, ToolLevel};

fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    let mut c = Compound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    Tag::Compound(c)
}

fn flag(v: bool) -> Tag {
    Tag::Byte(v as i8)
}

fn text(s: &str) -> Tag {
    Tag::String(s.to_string())
}

/// One face's look: a picture of the block atlas, and how it is drawn. All of a block's
/// faces have to be drawn alike.
fn material(texture: &str, method: &str) -> Tag {
    shaded(texture, method, 1.0)
}

/// The same with how much darker its corners get where blocks meet (nothing for a plant).
fn shaded(texture: &str, method: &str, occlusion: f32) -> Tag {
    tinted(texture, method, occlusion, "none")
}

/// The same, coloured by where the block stands.
fn tinted(texture: &str, method: &str, occlusion: f32, tint: &str) -> Tag {
    compound(vec![
        ("ambient_occlusion", Tag::Float(occlusion)),
        ("packed_bools", Tag::Byte(5)),
        ("render_method", text(method)),
        ("texture", text(texture)),
        ("tint_method", text(tint)),
    ])
}

/// How a block is coloured by where it stands: not at all, but for what stands in for leaves.
fn tint(b: &Block) -> &'static str {
    if let Look::Leaves(kind) = b.look { crate::data::leaves::KINDS[kind as usize].tint } else { "none" }
}

/// The tags that make Bedrock's tools treat a block as they treat vanilla's: which kind
/// of tool digs it quickly, and the least make of tool that does.
fn tags(b: &Block) -> Vec<Tag> {
    let mut out = Vec::new();
    match b.material {
        _ if b.shape.is_plant() => {}
        BlockMaterial::Stone | BlockMaterial::Metal => out.push(text("minecraft:is_pickaxe_item_destructible")),
        BlockMaterial::Wood => out.push(text("minecraft:is_axe_item_destructible")),
        BlockMaterial::Dirt => out.push(text("minecraft:is_shovel_item_destructible")),
        BlockMaterial::Leaves => out.push(text("minecraft:is_hoe_item_destructible")),
        BlockMaterial::Wool => {}
    }
    match b.needs {
        ToolLevel::Hand | ToolLevel::Wood => {}
        ToolLevel::Stone => out.push(text("minecraft:stone_tier_destructible")),
        ToolLevel::Iron => out.push(text("minecraft:iron_tier_destructible")),
        ToolLevel::Diamond => out.push(text("minecraft:diamond_tier_destructible")),
    }
    out
}

/// A block's geometry, by its name: one of the game's own, or one from the pack.
fn geometry(identifier: &str) -> Tag {
    geometry_of_bones(identifier, Vec::new(), "")
}

/// The same with the bones that are only seen when something holds, and with what of the pack says which faces a neighbour hides.
fn geometry_of_bones(identifier: &str, bones: Vec<(&str, Tag)>, culling: &str) -> Tag {
    compound(vec![
        ("bone_visibility", compound(bones)),
        ("culling", text(culling)),
        ("culling_layer", text("minecraft:culling_layer.undefined")),
        ("culling_shape", text("")),
        ("identifier", text(identifier)),
        ("ignoreGeometryForIsSolid", flag(false)),
        ("isV1Fullblock", flag(false)),
        ("needsLegacyTopRotation", flag(false)),
        ("useBlockTypeLightAbsorption", flag(false)),
        ("uv_lock", flag(false)),
    ])
}

/// A block's pictures on its faces, in one of the ways it is drawn.
fn pictures(b: &Block, d: &Drawn) -> Tag {
    materials(d.pictures.iter().map(|(name, texture)| (name.as_str(), tinted(texture, d.render, occlusion(b), tint(b)))).collect())
}

/// A plate's, a rail's or a tall plant's other picture: pressed, with power, round a corner, or that
/// of the upper half.
fn other_picture(b: &Block) -> Tag {
    let d = &b.drawn[0];
    materials(vec![("*", shaded(&d.textures[1], d.render, occlusion(b)))])
}

/// How much darker its corners get where blocks meet: nothing for what has no thickness.
fn occlusion(b: &Block) -> f32 {
    let thin = matches!(b.shape, Shape::Rail(_) | Shape::Fluid | Shape::Ladder | Shape::Chain | Shape::Lever | Shape::Torch);
    if b.shape.is_plant() || thin { 0.0 } else { 1.0 }
}

/// A rule for water at a block: whether it can stand in it, and what becomes of the block when
/// water comes.
fn water(stands: bool, touched: &str) -> Tag {
    let rule = compound(vec![
        ("canContainLiquid", flag(stands)),
        ("liquidType", text("water")),
        ("onLiquidTouches", text(touched)),
        ("stopsLiquidFromDirection", Tag::Byte(0)),
        ("use_liquid_clipping", flag(false)),
    ]);
    compound(vec![("detectionRules", Tag::List(10, vec![rule]))])
}

/// What one walks against and what one points at, for a block smaller than a cube, before
/// it is turned.
fn boxes(b: &Block) -> [Tag; 2] {
    let whole = content::shape_box(b.shape, b.turn);
    match b.shape {
        // (One points through a liquid at what is in it.)
        Shape::Fluid => {
            let [walked, mut pointed] = boxes_of(&[], whole);
            if let Tag::Compound(c) = &mut pointed {
                c.insert("enabled", flag(false));
            }
            [walked, pointed]
        }
        shape if shape.is_plant() || shape.is_flat() || shape.is_fixed() => boxes_of(&[], whole),
        Shape::Stairs | Shape::Halves => cut_boxes(cuts::fills(b.shape, cuts::dry_states(b.shape)[0])),
        shape if fences::is_joined(shape) => joined_boxes(shape, fences::ways(shape)[0].0),
        // (A Java client bumps into the ledges of the shelf it is shown.)
        Shape::Panel => boxes_of(&[whole, ([0.0, 0.0, 11.0], [16.0, 4.0, 13.0]), ([0.0, 12.0, 11.0], [16.0, 16.0, 13.0])], whole),
        shape if shape.is_hung() => hung::pose(shape, hung::dry_states(shape)[0]).map_or_else(|| boxes_of(&[], whole), |pose| hung_boxes(pose.form)),
        _ => match doors::looks(b.shape).first().and_then(|&s| doors::pose(b.shape, s)) {
            Some(pose) => boxes_of(&pose.walked(), pose.pointed()),
            None => boxes_of(&[whole], whole),
        },
    }
}

/// The same for a ladder, a chain or a lantern.
fn hung_boxes(form: hung::Form) -> [Tag; 2] {
    boxes_of(&form.walked(), form.pointed())
}

/// The same for a state of a fence, wall or pane.
fn joined_boxes(shape: Shape, state: usize) -> [Tag; 2] {
    let (walked, pointed) = fences::boxes(shape, state);
    boxes_of(&walked, pointed)
}

/// The same for a state of stairs or a slab. One points at stairs as at a full cube: there is
/// a single box for that.
fn cut_boxes(fills: Fills) -> [Tag; 2] {
    let walked = fills.boxes();
    boxes_of(&walked, if walked.len() == 1 { walked[0] } else { ([0.0; 3], [16.0; 3]) })
}

/// Boxes in sixteenths of a block, between two corners each: those one walks against, which
/// are told from the block's corner, and the one one points at, told from the middle of its
/// underside.
fn boxes_of(walked: &[([f32; 3], [f32; 3])], (from, to): ([f32; 3], [f32; 3])) -> [Tag; 2] {
    let floats = |v: [f32; 3]| Tag::List(5, v.map(Tag::Float).to_vec());
    let edges = |&(from, to): &([f32; 3], [f32; 3])| {
        compound(["maxX", "maxY", "maxZ", "minX", "minY", "minZ"].into_iter().zip(to.into_iter().chain(from).map(Tag::Float)).collect())
    };
    let is_walked = !walked.is_empty();
    [
        compound(vec![
            ("boxes", if is_walked { Tag::List(10, walked.iter().map(edges).collect()) } else { Tag::List(0, Vec::new()) }),
            ("enabled", flag(is_walked)),
            ("shape", text("")),
            ("useVoxelShapes", flag(false)),
        ]),
        compound(vec![
            ("enabled", flag(true)),
            ("origin", floats([from[0] - 8.0, from[1], from[2] - 8.0])),
            ("size", floats([to[0] - from[0], to[1] - from[1], to[2] - from[2]])),
        ]),
    ]
}

fn materials(faces: Vec<(&str, Tag)>) -> Tag {
    compound(vec![("mappings", compound(Vec::new())), ("materials", compound(faces))])
}

/// The experiment Mojang's server has to have on before a block of a pack can be climbed (1.26.71),
/// and which it then tells its clients of.
pub const EXPERIMENT: &str = "upcoming_creator_features";

/// Whether there are blocks one climbs in, which need it.
pub fn needs_experiment() -> bool {
    content::get().is_some_and(|c| c.blocks.iter().any(|b| b.climbs))
}

/// A plugin block's definition; `k` is its place among the plugin blocks.
pub fn definition(b: &Block, k: usize) -> Compound {
    // A block that is not drawn has holes for faces; its item and its bits have its pictures
    // (laid out as BDS writes the components `item_visual` and `destruction_particles`).
    let unseen = b.look == Look::Unseen;
    let first = &b.drawn[0];
    let faces = if unseen { materials(vec![("*", material(content::UNSEEN, content::HOLES))]) } else { pictures(b, first) };
    // Light loses one level in a cube one can see through and none in anything smaller, as on
    // Java (see `data::blocks::Look`).
    let small = b.shape != Shape::Cube;
    let plant = b.shape.is_plant();
    let dampening = match b.look {
        Look::Solid => 15,
        _ => (!small || b.shape == Shape::Fluid) as i8,
    };
    let [collision, selection] = boxes(b);
    let mut components = Vec::new();
    if b.climbs {
        // (Mojang's server sends this only with an experiment on: see `EXPERIMENT`.)
        components.push(("minecraft:climbable", compound(vec![("can_climb", flag(true)), ("can_hold_position_while_sneaking", flag(true))])));
    }
    if small {
        components.push(("minecraft:collision_box", collision));
    }
    // Whether the game's fences, walls and panes beside it reach for it, which a client decides
    // by itself. (It has no word for fences of wood and others, nor for walls and panes alone.)
    let from = match b.shape {
        Shape::Fence if b.material == BlockMaterial::Wood => Some("only_fences"),
        Shape::Plant | Shape::TallPlant | Shape::Door(_) | Shape::Trapdoor(_) | Shape::Fence | Shape::Thin | Shape::Plate(_) | Shape::Rail(_) => Some("none"),
        Shape::Ladder | Shape::Chain | Shape::Lantern | Shape::Panel => Some("none"),
        Shape::Button(_) | Shape::Lever | Shape::Torch | Shape::Bed(_) => Some("none"),
        _ => None,
    };
    if let Some(from) = from {
        let sides = ["south", "north", "east", "west"].map(text).to_vec();
        let rule = vec![("accepts_connections_from", text(from)), ("enabled_directions", Tag::List(8, sides))];
        components.push(("minecraft:connection_rule", compound(rule)));
    }
    components.extend([
        ("minecraft:destructible_by_mining", compound(vec![("value", Tag::Float(b.hardness))])),
        ("minecraft:destruction_particles", bits(b, first)),
        ("minecraft:geometry", if fences::is_joined(b.shape) { joined_geometry(b.shape) } else { geometry(if unseen { FULL_CUBE } else { &first.geometry }) }),
    ]);
    let of_item = if fixed::item(b.shape).is_some() { Some(fixed::ITEM_GEOMETRY.to_string()) } else { fences::item(b.shape).map(|_| fences::item_geometry(b.shape)) };
    if let Some(name) = of_item {
        let item = geometry(&format!("geometry.{name}"));
        components.push(("minecraft:item_visual", compound(vec![("geometryDescription", item), ("materialInstancesDescription", pictures(b, first))])));
    }
    if unseen {
        components.push((
            "minecraft:item_visual",
            compound(vec![("geometryDescription", geometry(&first.geometry)), ("materialInstancesDescription", pictures(b, first))]),
        ));
    }
    components.push(("minecraft:light_dampening", compound(vec![("lightLevel", Tag::Byte(dampening))])));
    if first.light > 0 {
        components.push(("minecraft:light_emission", emission(first)));
    }
    if b.waterlogs || b.shape == Shape::Fluid {
        // The water is a second block in its place (`world::encode::bedrock_water_layer`).
        components.push(("minecraft:liquid_detection", water(true, "blocking")));
    } else if plant || b.shape.is_fixed() {
        components.push(("minecraft:liquid_detection", water(false, "popped")));
    }
    components.push(("minecraft:material_instances", faces));
    if !plant {
        components.push(("minecraft:redstone_conductivity", conductivity(!b.look.open())));
    }
    if b.shape == Shape::Fluid || b.plant.as_ref().is_some_and(|(_, replaceable, _)| *replaceable) {
        components.push(("minecraft:replaceable", compound(Vec::new())));
    }
    if small {
        components.push(("minecraft:selection_box", selection));
    }

    let mut vanilla = vec![("block_id", Tag::Int(FIRST_BLOCK_ID + k as i32)), ("material", text(if plant { "plant" } else { "solid" }))];
    if b.needs != ToolLevel::Hand {
        vanilla.push(("requires_correct_tool_for_drops", flag(true)));
    }
    let mut root = Compound::new();
    let tags = tags(b);
    if !tags.is_empty() {
        root.insert("blockTags", Tag::List(8, tags));
    }
    root.insert("components", compound(components));
    // (Nobody is offered what stands in for leaves.)
    let menu = if matches!(b.look, Look::Leaves(_)) { "none" } else if plant { "nature" } else { "construction" };
    root.insert(
        "menu_category",
        compound(vec![("category", text(menu)), ("group", text("")), ("is_hidden_in_commands", flag(false))]),
    );
    root.insert("molangVersion", Tag::Int(13));
    // Its states: the way it is turned, and the properties of its own. What is different
    // with a way, or with some values of those, is a permutation, and those for both hold at
    // once.
    let (mut permutations, mut properties) = (Vec::new(), Vec::new());
    let mut permutation = |components: Vec<(&'static str, Tag)>, when: &dyn Fn() -> String| {
        if !components.is_empty() {
            permutations.push(compound(vec![("components", compound(components)), ("condition", text(&when()))]));
        }
    };
    let property = |name: &str, values: Vec<&str>| {
        compound(vec![("enum", Tag::List(8, values.into_iter().map(text).collect())), ("name", text(&format!("flint:{name}")))])
    };
    // Vanilla's properties, for a block that has those, each with the value of the first state
    // first. (See `Registry::bedrock_props` for those that are left out.)
    let door = b.shape.has_power();
    let vanillas: Vec<_> = b.shape.properties().unwrap_or_default().iter().filter(|(name, _)| b.shape.told_to_bedrock(name)).collect();
    let joined = fences::is_joined(b.shape);
    let states = match b.shape {
        _ if door => doors::looks(b.shape),
        _ if joined => fences::ways(b.shape).into_iter().map(|(state, _)| state).collect(),
        shape if flats::is_laid(shape) => flats::dry_states(shape),
        shape if shape.is_hung() => hung::dry_states(shape),
        Shape::Button(_) | Shape::Lever => fixed::states(b.shape),
        // (The lower half first.)
        Shape::TallPlant => vec![b.shape.with(0, "half", "lower"), b.shape.with(0, "half", "upper")],
        Shape::Fluid => liquids::states().collect(),
        // (The foot half first, facing north.)
        Shape::Bed(_) => vec![b.shape.with(b.shape.with(0, "facing", "north"), "part", "foot")],
        shape => cuts::dry_states(shape),
    };
    let says = |state: usize, name: &str| b.shape.says(state, name);
    for (name, values) in &vanillas {
        let mut values = values.to_vec();
        values.sort_by_key(|value| *value != says(states[0], name));
        properties.push(property(name, values));
    }
    let states_say = |state: usize, names: &[&str]| names.iter().map(|name| is(name, says(state, name))).collect::<Vec<_>>().join(" && ");
    if door {
        for way in ["east", "south", "west"] {
            permutation(vec![("minecraft:transformation", transformation(turn(way)))], &|| is("facing", way));
        }
        let names: Vec<&str> = vanillas.iter().map(|(name, _)| *name).filter(|name| *name != "facing").collect();
        for (state, pose) in states[1..].iter().filter_map(|&s| Some((s, doors::pose(b.shape, s)?))) {
            let [collision, selection] = boxes_of(&pose.walked(), pose.pointed());
            let components = vec![
                ("minecraft:collision_box", collision),
                ("minecraft:geometry", geometry(&format!("geometry.{}", pose.geometry()))),
                ("minecraft:selection_box", selection),
            ];
            permutation(components, &|| states_say(state, &names));
        }
    } else if joined {
        for (state, when) in &fences::ways(b.shape)[1..] {
            let [collision, selection] = joined_boxes(b.shape, *state);
            let either = |(name, values): &(&'static str, Vec<&'static str>)| match &values[..] {
                [value] => is(name, value),
                values => format!("({})", values.iter().map(|value| is(name, value)).collect::<Vec<_>>().join(" || ")),
            };
            permutation(vec![("minecraft:collision_box", collision), ("minecraft:selection_box", selection)], &|| {
                when.iter().map(either).collect::<Vec<_>>().join(" && ")
            });
        }
    } else if flats::is_laid(b.shape) {
        // The states without power each lie some way, and the others lie as those do.
        for &state in states.iter().filter(|&&s| !b.shape.is_on(s)) {
            let Some(pose) = flats::pose(b.shape, state).filter(|pose| pose.turns > 0 || pose.other || pose.form != flats::Form::Rail) else { continue };
            let mut components = Vec::new();
            if let flats::Form::Slope { .. } = pose.form {
                components.push(("minecraft:geometry", geometry(&format!("geometry.{}", pose.form.geometry()))));
            }
            if pose.other {
                components.push(("minecraft:material_instances", other_picture(b)));
            }
            if let flats::Form::Slope { .. } = pose.form {
                components.push(("minecraft:selection_box", boxes_of(&[], pose.form.pointed())[1].clone()));
            }
            if pose.turns > 0 {
                components.push(("minecraft:transformation", transformation([0, 4 - pose.turns as i32, 0])));
            }
            permutation(components, &|| is("shape", says(state, "shape")));
        }
        let mut on = vec![("minecraft:material_instances", other_picture(b))];
        match b.shape {
            Shape::Plate(_) => {
                let form = flats::Form::Plate { pressed: true };
                on.insert(0, ("minecraft:geometry", geometry(&format!("geometry.{}", form.geometry()))));
                on.push(("minecraft:selection_box", boxes_of(&[], form.pointed())[1].clone()));
            }
            Shape::Rail(crate::data::blocks::Rails::Plain) => on.clear(),
            _ => {}
        }
        permutation(on, &|| if says(0, "power").is_empty() { is("powered", "true") } else { "query.block_state('flint:power') != '0'".into() });
    } else if b.shape.is_hung() {
        let names: Vec<&str> = vanillas.iter().map(|(name, _)| *name).collect();
        for (state, pose) in states[1..].iter().filter_map(|&s| Some((s, hung::pose(b.shape, s)?))) {
            let components = match pose.form {
                hung::Form::Lantern { .. } => {
                    let [collision, selection] = hung_boxes(pose.form);
                    vec![
                        ("minecraft:collision_box", collision),
                        ("minecraft:geometry", geometry(&format!("geometry.{}", pose.form.geometry()))),
                        ("minecraft:selection_box", selection),
                    ]
                }
                _ => vec![("minecraft:transformation", transformation(turn(pose.way)))],
            };
            permutation(components, &|| states_say(state, &names));
        }
    } else if b.shape.is_fixed() && !vanillas.is_empty() {
        let names: Vec<&str> = vanillas.iter().map(|(name, _)| *name).collect();
        for (state, pose) in states[1..].iter().filter_map(|&s| Some((s, fixed::pose(b.shape, s)?))) {
            permutation(fixed_so(pose), &|| states_say(state, &names));
        }
    } else if b.shape == Shape::Fluid {
        for &state in &states[1..] {
            let height = liquids::height(state);
            let full = || format!("{} || {}", is("level", "8"), is("level", crate::data::blocks::COVERED));
            let when = || if height == 8 { full() } else { is("level", says(state, "level")) };
            permutation(vec![("minecraft:geometry", geometry(&format!("geometry.{}", liquids::geometry(height))))], &when);
        }
    } else if let Shape::Bed(_) = b.shape {
        permutation(vec![("minecraft:geometry", geometry(&first.head))], &|| is("part", "head"));
        for way in ["east", "south", "west"] {
            permutation(vec![("minecraft:transformation", transformation(turn(way)))], &|| is("facing", way));
        }
    } else if b.shape == Shape::TallPlant {
        permutation(vec![("minecraft:material_instances", other_picture(b))], &|| is("half", "upper"));
    } else if !vanillas.is_empty() {
        let names: Vec<&str> = vanillas.iter().map(|(name, _)| *name).collect();
        for &state in &states[1..] {
            let fills = cuts::fills(b.shape, state);
            let [collision, selection] = cut_boxes(fills);
            let mut components = vec![
                ("minecraft:collision_box", collision),
                ("minecraft:geometry", geometry(&cuts::bedrock_geometry(fills))),
                ("minecraft:selection_box", selection),
            ];
            if fills == Fills::All {
                // Two slabs in one place are as any solid block.
                components.insert(2, ("minecraft:light_dampening", compound(vec![("lightLevel", Tag::Byte(15))])));
                components.insert(3, ("minecraft:redstone_conductivity", conductivity(true)));
            }
            permutation(components, &|| states_say(state, &names));
        }
    }
    if let Some((name, values, _)) = b.turn.property() {
        for (i, way) in values.iter().enumerate() {
            if let Some(pose) = fixed::pose(b.shape, i).filter(|_| b.shape == Shape::Torch) {
                if i > 0 {
                    permutation(fixed_so(pose), &|| is(name, way));
                }
                continue;
            }
            let turned = turn(way);
            if turned != [0, 0, 0] {
                permutation(vec![("minecraft:transformation", transformation(turned))], &|| is(name, way));
            }
        }
        properties.push(property(name, values.to_vec()));
    }
    for (i, d) in b.drawn.iter().enumerate() {
        let mut components = Vec::new();
        if !unseen && !d.looks_like_on_bedrock(first) {
            components.push(("minecraft:destruction_particles", bits(b, d)));
            // (That of a torch says how it stands.)
            if b.shape != Shape::Torch {
                components.push(("minecraft:geometry", geometry(&d.geometry)));
            }
            components.push(("minecraft:material_instances", pictures(b, d)));
        }
        if d.light != first.light {
            components.push(("minecraft:light_emission", emission(d)));
        }
        permutation(components, &|| b.values_in(i).map(|(name, value)| is(name, value)).collect::<Vec<_>>().join(" && "));
    }
    properties.extend(b.own.iter().map(|(name, values)| property(name, values.iter().map(String::as_str).collect())));
    if !properties.is_empty() {
        root.insert("permutations", Tag::List(10, permutations));
        root.insert("properties", Tag::List(10, properties));
    }
    root.insert("vanilla_block_data", compound(vanilla));
    root
}

/// What is different in a state of a button, a lever or a torch from the one its item looks like.
fn fixed_so(pose: fixed::Pose) -> Vec<(&'static str, Tag)> {
    let mut components = vec![
        ("minecraft:geometry", geometry(&format!("geometry.{}", pose.geometry()))),
        ("minecraft:selection_box", boxes_of(&[], pose.pointed())[1].clone()),
    ];
    if pose.turns > 0 {
        components.push(("minecraft:transformation", transformation([0, 4 - pose.turns as i32, 0])));
    }
    components
}

/// A condition: a property of the block has a value.
fn is(name: &str, value: &str) -> String {
    format!("query.block_state('flint:{name}') == '{value}'")
}

/// The geometry of a fence, wall or pane, and when each of its parts is seen.
fn joined_geometry(shape: Shape) -> Tag {
    let bones = fences::bones(shape);
    let seen = bones.iter().filter_map(|bone| Some((bone.name.as_str(), text(&bone.when.map(|(name, value)| is(name, value))?))));
    geometry_of_bones(&format!("geometry.{}", fences::geometry(shape)), seen.collect(), "")
}

/// Whether redstone goes through a block as through stone.
fn conductivity(conducts: bool) -> Tag {
    compound(vec![("allowsWireToStepDown", flag(true)), ("redstoneConductor", flag(conducts))])
}

/// The bits that fly when a block breaks: a picture of its own where its faces do not say.
fn bits(b: &Block, d: &Drawn) -> Tag {
    let texture = if b.look == Look::Unseen || d.model.is_some() { d.textures[0].as_str() } else { "" };
    compound(vec![("particle_count", Tag::Int(100)), ("texture", text(texture)), ("tint_method", text(tint(b)))])
}

fn emission(d: &Drawn) -> Tag {
    compound(vec![("emission", Tag::Byte(d.light as i8))])
}

/// How a block turned to a way is turned on Bedrock, in quarter turns about x, y and z: the
/// block has its front on the north and its top up, and is turned as add-on blocks are
/// (west is a quarter turn about y, as BDS turns its shelf mushroom; up a quarter turn
/// about x).
fn turn(way: &str) -> [i32; 3] {
    match way {
        "west" => [0, 1, 0],
        "south" => [0, 2, 0],
        "east" => [0, 3, 0],
        "up" => [1, 0, 0],
        "down" => [3, 0, 0],
        // An axis: a log lying east to west, or north to south.
        "x" => [0, 0, 1],
        "z" => [1, 0, 0],
        _ => [0, 0, 0],
    }
}

/// `minecraft:transformation` as BDS writes it, with only a turn.
fn transformation([rx, ry, rz]: [i32; 3]) -> Tag {
    compound(vec![
        ("RX", Tag::Int(rx)),
        ("RXP", Tag::Float(0.0)),
        ("RY", Tag::Int(ry)),
        ("RYP", Tag::Float(0.0)),
        ("RZ", Tag::Int(rz)),
        ("RZP", Tag::Float(0.0)),
        ("SX", Tag::Float(1.0)),
        ("SXP", Tag::Float(0.0)),
        ("SY", Tag::Float(1.0)),
        ("SYP", Tag::Float(0.0)),
        ("SZ", Tag::Float(1.0)),
        ("SZP", Tag::Float(0.0)),
        ("TX", Tag::Float(0.0)),
        ("TY", Tag::Float(0.0)),
        ("TZ", Tag::Float(0.0)),
        ("hasJsonVersionBeforeValidation", flag(false)),
    ])
}

/// StartGame's block definitions: `vanilla` (the list Bedrock Dedicated Server sends,
/// a count and then each block's name and definition) and the plugins' blocks after it.
pub fn write_definitions(b: &mut Vec<u8>, vanilla: &[u8]) {
    let blocks = content::get().map_or(&[][..], |c| &c.blocks);
    let looks = content::get().and_then(|c| c.block_looks.as_ref()).map_or(&[][..], |l| &l.blocks);
    if blocks.is_empty() && looks.is_empty() {
        b.extend_from_slice(vanilla);
        return;
    }
    let mut r = Reader::new(vanilla);
    let count = r.uvar().unwrap_or(0);
    b.uvar(count + (blocks.len() + looks.len()) as u32);
    b.bytes(r.rest());
    for (k, block) in blocks.iter().enumerate() {
        b.str(&block.id);
        crate::nbt::write_bedrock_network(&definition(block, k), b);
    }
    for (id, says) in looks {
        b.str(id);
        b.bytes(says);
    }
}

/// The definition of the block that a state of the game's own is to Bedrock's players where a resource pack gives it a look
/// of its own (`plugin::block_looks`): as hard, as bright and as large as that state is. (Its number comes with `numbered`.)
pub fn look(state: u16, d: &block_looks::Drawn) -> Compound {
    let r = registry();
    // (Water that stands in it is a block of its own there, and takes its own light.)
    let state = if r.prop(state, "waterlogged").is_some() { r.with_prop(state, "waterlogged", "false") } else { state };
    let info = r.info(state);
    let sixteenths = |b: &[f32; 6]| ([b[0], b[1], b[2]].map(|v| v * 16.0), [b[3], b[4], b[5]].map(|v| v * 16.0));
    let around = |all: &[[f32; 6]]| all.iter().copied().reduce(|a, b| std::array::from_fn(|i| if i < 3 { a[i].min(b[i]) } else { a[i].max(b[i]) }));
    let walked = &r.shapes[info.shape as usize];
    // (More boxes than these the game does not take.)
    let walked = if walked.len() > MOST_BOXES { around(walked).into_iter().collect() } else { walked.clone() };
    let full = |b: &[f32; 6]| *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let cube = walked.len() == 1 && full(&walked[0]);
    let pointed = around(outlines::unmoved(state));
    let [collision, mut selection] = boxes_of(&walked.iter().map(sixteenths).collect::<Vec<_>>(), sixteenths(&pointed.unwrap_or([0.0, 0.0, 0.0, 1.0, 1.0, 1.0])));
    if let (None, Tag::Compound(c)) = (pointed, &mut selection) {
        c.insert("enabled", flag(false));
    }
    let tags = crate::data::items::tags();
    let tagged = |tag: &str| tags.block(tag).is_some_and(|b| b.contains(r.block_index(state)));
    let hardness = super::blocks::hardness(state).unwrap_or(info.hardness);

    let mut components = Vec::new();
    if !cube {
        components.push(("minecraft:collision_box", collision));
        // (Whether fences and panes beside it reach for it; see `definition`.)
        let from = if tagged("wooden_fences") { "only_fences" } else { "none" };
        let sides = ["south", "north", "east", "west"].map(text).to_vec();
        let rule = vec![("accepts_connections_from", text(from)), ("enabled_directions", Tag::List(8, sides))];
        components.push(("minecraft:connection_rule", compound(rule)));
    }
    let bits = compound(vec![("particle_count", Tag::Int(100)), ("texture", text(&d.bits.0)), ("tint_method", text(d.bits.1))]);
    components.extend([
        ("minecraft:destructible_by_mining", compound(vec![("value", Tag::Float(hardness))])),
        ("minecraft:destruction_particles", bits),
        ("minecraft:geometry", geometry_of_bones(&d.geometry, Vec::new(), &d.culling)),
        ("minecraft:light_dampening", compound(vec![("lightLevel", Tag::Byte(info.dampening.min(15) as i8))])),
    ]);
    if info.emission > 0 {
        components.push(("minecraft:light_emission", compound(vec![("emission", Tag::Byte(info.emission as i8))])));
    }
    if info.has(state_flag::HAS_FLUID) || r.prop(state, "waterlogged").is_some() {
        components.push(("minecraft:liquid_detection", water(true, "blocking")));
    } else if walked.is_empty() {
        components.push(("minecraft:liquid_detection", water(false, "popped")));
    }
    let corners = if d.corners { 1.0 } else { 0.0 };
    let faces = d.pictures.iter().map(|(name, picture, by)| (name.as_str(), tinted(picture, d.render, corners, by))).collect();
    components.push(("minecraft:material_instances", materials(faces)));
    components.push(("minecraft:redstone_conductivity", conductivity(info.has(state_flag::CONDUCTOR))));
    if info.has(state_flag::REPLACEABLE) {
        components.push(("minecraft:replaceable", compound(Vec::new())));
    }
    if pointed.is_none_or(|b| !full(&b)) {
        components.push(("minecraft:selection_box", selection));
    }

    let mut vanilla = vec![("block_id", Tag::Int(0)), ("material", text(if walked.is_empty() { "plant" } else { "solid" }))];
    if info.has(state_flag::REQUIRES_TOOL) {
        vanilla.push(("requires_correct_tool_for_drops", flag(true)));
    }
    let tools = ["pickaxe", "axe", "shovel", "hoe"].into_iter().filter(|tool| tagged(&format!("mineable/{tool}"))).map(|tool| format!("minecraft:is_{tool}_item_destructible"));
    let tiers = ["stone", "iron", "diamond"].into_iter().filter(|tier| tagged(&format!("needs_{tier}_tool"))).map(|tier| format!("minecraft:{tier}_tier_destructible"));
    let tags: Vec<Tag> = tools.chain(tiers).map(|tag| text(&tag)).collect();
    let mut root = Compound::new();
    if !tags.is_empty() {
        root.insert("blockTags", Tag::List(8, tags));
    }
    root.insert("components", compound(components));
    root.insert("menu_category", compound(vec![("category", text("none")), ("group", text("")), ("is_hidden_in_commands", flag(true))]));
    root.insert("molangVersion", Tag::Int(13));
    root.insert("vanilla_block_data", compound(vanilla));
    root
}

/// The same definition with a block's number.
pub fn numbered(says: &Compound, number: i32) -> Compound {
    let mut out = says.clone();
    if let Some(Tag::Compound(vanilla)) = out.get_mut("vanilla_block_data") {
        vanilla.insert("block_id", Tag::Int(number));
    }
    out
}

/// The property that says which look a block with several has.
pub const LOOK: &str = "flint:look";

/// Several looks of one of the game's blocks as one block with a property, `LOOK`, whose values are their places here. None:
/// they are not alike enough for that.
pub fn in_one(looks: &[&Compound]) -> Option<Compound> {
    let (first, others) = looks.split_first()?;
    let rest = |c: &Compound| {
        let mut c = c.clone();
        c.remove("components");
        c
    };
    if others.iter().any(|c| rest(c) != rest(first)) {
        return None;
    }
    let all: Vec<&Compound> = looks.iter().filter_map(|c| c.compound("components")).collect();
    // The block itself has what all have, and is else like the first; each look says what is another in it.
    let mut shared = Compound::new();
    for (name, says) in all.first()?.0.iter().filter(|(name, _)| all.iter().all(|c| c.get(name).is_some())) {
        shared.insert(name.clone(), says.clone());
    }
    let mut ways = Vec::new();
    for (n, components) in all.iter().enumerate() {
        let mut own = Compound::new();
        for (name, says) in components.0.iter().filter(|(name, says)| shared.get(name) != Some(says)) {
            own.insert(name.clone(), says.clone());
        }
        if !own.0.is_empty() {
            ways.push(compound(vec![("components", Tag::Compound(own)), ("condition", text(&format!("query.block_state('{LOOK}') == '{n}'")))]));
        }
    }
    let values = (0..looks.len()).map(|n| text(&n.to_string())).collect();
    let mut out = Compound::new();
    for (name, says) in first.0.iter() {
        if name == "vanilla_block_data" {
            out.insert("permutations", Tag::List(10, std::mem::take(&mut ways)));
            out.insert("properties", Tag::List(10, vec![compound(vec![("enum", Tag::List(8, values)), ("name", text(LOOK))])]));
            out.insert(name.clone(), says.clone());
            break;
        }
        out.insert(name.clone(), if name == "components" { Tag::Compound(shared.clone()) } else { says.clone() });
    }
    Some(out)
}

/// More boxes than these a block cannot have to walk against.
const MOST_BOXES: usize = 16;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::plugin::content::tests::{test_content, with_test_blocks};

    /// What Bedrock Dedicated Server 1.26.71 sends in StartGame.
    static VANILLA: &[u8] = include_bytes!("../assets/bedrock_block_definitions.bin");

    /// Network NBT read the way a Bedrock client reads it, as `path=value` lines.
    fn walk(r: &mut Reader, tag: u8, path: &str, out: &mut Vec<String>) {
        match tag {
            1 => out.push(format!("{path}={}", r.u8().unwrap())),
            3 => out.push(format!("{path}={}", r.zz32().unwrap())),
            5 => out.push(format!("{path}={}", r.f32_le().unwrap())),
            8 => out.push(format!("{path}={}", r.str(32767).unwrap())),
            9 => {
                let (of, n) = (r.u8().unwrap(), r.zz32().unwrap());
                out.push(format!("{path}=[{n} of {of}]"));
                (0..n).for_each(|i| walk(r, of, &format!("{path}/{i}"), out));
            }
            10 => {
                out.push(format!("{path}={{}}"));
                loop {
                    let t = r.u8().unwrap();
                    if t == 0 {
                        break;
                    }
                    let name = r.str(32767).unwrap().to_string();
                    walk(r, t, &format!("{path}/{name}"), out);
                }
            }
            other => panic!("unexpected tag {other} at {path}"),
        }
    }

    /// The definitions in a StartGame list, by block name.
    fn read_list(list: &[u8]) -> Vec<(String, Vec<String>)> {
        let mut r = Reader::new(list);
        let n = r.uvar().unwrap();
        let out = (0..n)
            .map(|_| {
                let name = r.str(256).unwrap().to_string();
                assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""), "a compound without a name");
                let mut lines = Vec::new();
                walk(&mut r, 10, "", &mut lines);
                (name, lines)
            })
            .collect();
        assert_eq!(r.remaining(), 0, "nothing after the list");
        out
    }

    /// A plugin block's definition has the layout of the server's own for a plain full
    /// cube: every key and type the same, the values the block's.
    #[test]
    fn a_plugin_block_is_defined_as_the_servers_own_full_cubes_are() {
        let vanilla = read_list(VANILLA);
        let (_, snow_bricks) = vanilla.iter().find(|(n, _)| n == "minecraft:snow_bricks").expect("snow bricks are data-driven");
        // What a plugin would say to get snow bricks: dirt-like (a shovel digs it),
        // hardness 0.5, drops only with the shovel.
        let twin = Block {
            id: "minecraft:snow_bricks".into(),
            display: "Snow Bricks".into(),
            moves: false,
            material: BlockMaterial::Dirt,
            hardness: 0.5,
            blast_resistance: 0.5,
            needs: ToolLevel::Wood,
            drops: vec![content::Drops::Itself],
            turn: crate::data::blocks::Turn::Fixed,
            emits_redstone: false,
            fireproof: false,
            look: Look::Solid,
            shape: Shape::Cube,
            holds: None,
            keeps_data: false,
            plant: None,
            fluid: None,
            growth: None,
            sapling: None,
            decays: false,
            drops_when: Vec::new(),
            own: Vec::new(),
            waterlogs: false,
            drawn: vec![Drawn::cube("snow_bricks")],
            item: 0,
            climbs: false,
            sounds: None,
            places: Vec::new(),
            seats: Vec::new(),
        };
        let mut b = Vec::new();
        crate::nbt::write_bedrock_network(&definition(&twin, 0), &mut b);
        let mut r = Reader::new(&b);
        assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""));
        let mut ours = Vec::new();
        walk(&mut r, 10, "", &mut ours);
        assert_eq!(r.remaining(), 0);
        // Ours is in the creative inventory's construction tab and has an id of its own.
        let same = |l: &String| {
            l.replace("/menu_category/category=nature", "/menu_category/category=construction")
                .replace("/vanilla_block_data/block_id=1516", "/vanilla_block_data/block_id=10000")
        };
        let theirs: Vec<String> = snow_bricks.iter().map(same).collect();
        assert_eq!(ours, theirs);
    }

    /// A plant is defined as Mojang's own shrub is, but that no snow lies in it and that it is
    /// as wide to point at as on Java.
    #[test]
    fn a_plant_is_defined_as_the_servers_own_shrub_is() {
        let vanilla = read_list(VANILLA);
        let (_, shrub) = vanilla.iter().find(|(n, _)| n == "minecraft:red_shrub").expect("the red shrub is data-driven");
        let _content = with_test_blocks();
        let mut twin = test_content().block("flint_test:herb").unwrap().clone();
        twin.drawn.truncate(1);
        twin.own.clear();
        twin.plant.as_mut().unwrap().1 = true;
        let mut b = Vec::new();
        crate::nbt::write_bedrock_network(&definition(&twin, 0), &mut b);
        let mut r = Reader::new(&b);
        assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""));
        let mut ours = Vec::new();
        walk(&mut r, 10, "", &mut ours);
        let left_out = |l: &&String| {
            !["minecraft:precipitation_interactions", "/block_archetype", "selection_box/origin", "selection_box/size"].iter().any(|k| l.contains(k))
        };
        let same = |l: &String| {
            l.replace("block_id=1403", "block_id=10000")
                .replace("texture=red_shrub", "texture=flint_flint_test_herb")
                .replace("particle_count=48", "particle_count=100")
        };
        let theirs: Vec<String> = shrub.iter().filter(left_out).map(same).collect();
        let mut without: Vec<String> = ours.iter().filter(left_out).cloned().collect();
        // (Light goes through the shrub because of what kind of vanilla block it is.)
        without.retain(|l| !l.contains("minecraft:light_dampening"));
        assert_eq!(without, theirs);
        let boxes: Vec<&str> = ours.iter().filter_map(|l| l.strip_prefix("/components/minecraft:selection_box/")).collect();
        assert_eq!(boxes, ["enabled=1", "origin=[3 of 5]", "origin/0=-6", "origin/1=0", "origin/2=-6", "size=[3 of 5]", "size/0=12", "size/1=16", "size/2=12"]);
        assert!(ours.contains(&"/components/minecraft:light_dampening/lightLevel=0".to_string()));
    }

    /// The kind of tag at each place in one, below `path`. A component is the same in a
    /// permutation as in the block itself, and a block's faces are all described alike.
    pub(crate) fn kinds_in(r: &mut Reader, tag: u8, path: &str, out: &mut std::collections::BTreeMap<String, u8>) {
        let path = path.rfind("/minecraft:").map_or(path, |at| &path[at..]);
        if let Some(before) = out.insert(path.to_string(), tag) {
            assert_eq!(before, tag, "{path} is of two kinds");
        }
        let inside = |name: &str| if path.ends_with("/materials") { format!("{path}/*") } else { format!("{path}/{name}") };
        match tag {
            1 => drop(r.u8().unwrap()),
            2 => drop(r.i16_le().unwrap()),
            3 => drop(r.zz32().unwrap()),
            5 => drop(r.f32_le().unwrap()),
            8 => drop(r.str(32767).unwrap()),
            9 => {
                let (of, n) = (r.u8().unwrap(), r.zz32().unwrap());
                (0..n).for_each(|_| kinds_in(r, of, &inside("[]"), out));
            }
            10 => loop {
                let t = r.u8().unwrap();
                if t == 0 {
                    break;
                }
                let name = r.str(32767).unwrap().to_string();
                kinds_in(r, t, &inside(&name), out);
            },
            other => panic!("unexpected tag {other} at {path}"),
        }
    }

    /// What a list's definitions are made of: the kind of tag at each place in a component,
    /// whichever block it is of.
    fn kinds(list: &[u8]) -> std::collections::BTreeMap<String, u8> {
        let mut r = Reader::new(list);
        let mut out = Default::default();
        for _ in 0..r.uvar().unwrap() {
            r.str(256).unwrap();
            assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""), "a compound without a name");
            kinds_in(&mut r, 10, "", &mut out);
        }
        out
    }

    /// The game reads a number only as the kind it expects (a consoles' player is sent away
    /// over one that is not): every field is of the kind the server's own list has it in.
    #[test]
    fn fields_are_of_the_kind_the_servers_own_are() {
        let _content = with_test_blocks();
        let mut b = Vec::new();
        write_definitions(&mut b, &[0]);
        let (ours, vanilla) = (kinds(&b), kinds(VANILLA));
        let (known, new): (Vec<_>, Vec<_>) = ours.iter().partition(|(path, _)| vanilla.contains_key(*path));
        let wrong: Vec<_> = known.into_iter().filter(|(path, kind)| vanilla[*path] != **kind).collect();
        assert!(wrong.is_empty(), "not as in Mojang's list: {wrong:?}");
        // What Mojang's own blocks have none of, as its server writes it for an add-on's.
        println!("{new:#?}");
    }

    #[test]
    fn plugin_blocks_follow_vanillas_in_start_game() {
        // without plugin blocks the list is the server's own, byte for byte
        let mut plain = Vec::new();
        write_definitions(&mut plain, VANILLA);
        assert_eq!(plain, VANILLA);

        let _content = with_test_blocks();
        let c = test_content();
        let mut b = Vec::new();
        write_definitions(&mut b, VANILLA);
        let list = read_list(&b);
        assert_eq!(list.len(), 125 + 39);
        assert_eq!(list[124].0, "minecraft:green_concrete_stairs", "vanilla's come first, untouched");
        let of = |name: &str| &list.iter().find(|(n, _)| n.strip_prefix("flint_test:") == Some(name)).unwrap().1;
        let has = |lines: &[String], l: &str| assert!(lines.iter().any(|x| x == l), "no {l} in {lines:#?}");
        // A block that turns: a property of its own with the Java values, and a turn for
        // each way but the first (laid out as BDS's shelf mushroom's).
        let krate = of("crate");
        for want in [
            "/properties=[1 of 10]",
            "/properties/0/name=flint:facing",
            "/properties/0/enum=[6 of 8]",
            "/properties/0/enum/0=north",
            "/properties/0/enum/4=up",
            "/permutations=[5 of 10]",
            "/permutations/0/condition=query.block_state('flint:facing') == 'east'",
            "/permutations/0/components/minecraft:transformation/RY=3",
            "/permutations/2/condition=query.block_state('flint:facing') == 'west'",
            "/permutations/2/components/minecraft:transformation/RY=1",
            "/permutations/3/condition=query.block_state('flint:facing') == 'up'",
            "/permutations/3/components/minecraft:transformation/RX=1",
            "/permutations/3/components/minecraft:transformation/SX=1",
            "/components/minecraft:material_instances/materials/north/texture=flint_flint_test_crate_front",
            "/vanilla_block_data/block_id=10001",
        ] {
            has(krate, want);
        }
        let vanilla = read_list(VANILLA);
        let (_, shelf) = vanilla.iter().find(|(n, _)| n == "minecraft:shelf_mushroom").expect("BDS turns its shelf mushroom");
        let fields = |lines: &[String]| -> Vec<String> {
            let mut out: Vec<String> =
                lines.iter().filter_map(|l| l.split_once("minecraft:transformation/").map(|(_, f)| f.split('=').next().unwrap().to_string())).collect();
            out.sort();
            out.dedup();
            out
        };
        assert_eq!(fields(krate), fields(shelf), "a turn is written with the fields BDS writes");
        let glow = of("glow_stone");
        for want in [
            "/blockTags=[2 of 8]",
            "/blockTags/0=minecraft:is_pickaxe_item_destructible",
            "/blockTags/1=minecraft:iron_tier_destructible",
            "/components/minecraft:destructible_by_mining/value=3",
            "/components/minecraft:light_emission/emission=7",
            "/components/minecraft:geometry/identifier=minecraft:geometry.full_block",
            "/components/minecraft:material_instances/materials/*/texture=flint_flint_test_glow_stone",
            "/components/minecraft:material_instances/materials/up/texture=flint_flint_test_glow_stone_top",
            "/vanilla_block_data/block_id=10002",
            "/vanilla_block_data/requires_correct_tool_for_drops=1",
        ] {
            has(glow, want);
        }
        assert!(!glow.iter().any(|l| l.contains("/materials/down")), "the underside looks like the sides");
        assert!(!glow.iter().any(|l| l.contains("/properties") || l.contains("/permutations")), "a block that does not turn has one state");
        let planks = of("planks");
        for want in [
            "/blockTags=[1 of 8]",
            "/blockTags/0=minecraft:is_axe_item_destructible",
            "/components/minecraft:destructible_by_mining/value=2",
            "/vanilla_block_data/block_id=10004",
        ] {
            has(planks, want);
        }
        assert!(!planks.iter().any(|l| l.contains("light_emission") || l.contains("requires_correct_tool")));

        // A block that is not drawn: a picture of nothing on it, its own pictures on its item
        // and its bits, and light goes through. The keys are the ones BDS 1.26.71 writes for
        // an add-on block with these components.
        let shaft = of("shaft");
        for want in [
            "/components/minecraft:destruction_particles/texture=flint_flint_test_shaft",
            "/components/minecraft:item_visual/geometryDescription/identifier=minecraft:geometry.full_block",
            "/components/minecraft:item_visual/materialInstancesDescription/materials/*/texture=flint_flint_test_shaft",
            "/components/minecraft:item_visual/materialInstancesDescription/materials/*/render_method=opaque",
            "/components/minecraft:light_dampening/lightLevel=1",
            "/components/minecraft:material_instances/materials/*/texture=flint_unseen",
            "/components/minecraft:material_instances/materials/*/render_method=alpha_test_single_sided",
            "/components/minecraft:redstone_conductivity/redstoneConductor=0",
            "/properties/0/name=flint:axis",
        ] {
            has(shaft, want);
        }
        // One that can be seen through: its own picture, holes and all.
        let window = of("window");
        for want in [
            "/components/minecraft:destruction_particles/texture=",
            "/components/minecraft:light_dampening/lightLevel=1",
            "/components/minecraft:material_instances/materials/*/texture=flint_flint_test_window",
            "/components/minecraft:material_instances/materials/*/render_method=alpha_test_single_sided",
        ] {
            has(window, want);
        }
        assert!(!window.iter().any(|l| l.contains("item_visual") || l.contains("_box")));
        // Water can stand in it: the rule as BDS writes it, and no property for it.
        for want in [
            "/components/minecraft:liquid_detection/detectionRules=[1 of 10]",
            "/components/minecraft:liquid_detection/detectionRules/0/canContainLiquid=1",
            "/components/minecraft:liquid_detection/detectionRules/0/liquidType=water",
            "/components/minecraft:liquid_detection/detectionRules/0/onLiquidTouches=blocking",
            "/components/minecraft:liquid_detection/detectionRules/0/stopsLiquidFromDirection=0",
            "/components/minecraft:liquid_detection/detectionRules/0/use_liquid_clipping=0",
        ] {
            has(window, want);
        }
        assert!(!window.iter().any(|l| l.contains("waterlogged") || l.contains("/properties/")), "{window:?}");
        let wet = ["window", "axle", "herb", "yard_fence", "yard_hatch", "yard_pane", "yard_slab", "yard_stairs", "yard_wall"].into_iter();
        let wet: Vec<String> = wet
            .chain(["yard_button", "yard_chain", "yard_ladder", "yard_lantern", "yard_lever", "yard_panel", "yard_torch"])
            .chain(["yard_rail", "yard_rail_booster", "yard_rail_detector", "yew_sapling", "yew_shrub", "yew_sprout", "yew_vine", "yolk", "zest", "zinc_bench"])
            .map(|n| format!("flint_test:{n}"))
            .collect();
        assert!(list.iter().all(|(n, l)| l.iter().any(|l| l.contains("liquid_detection")) == wet.contains(n) || !n.starts_with("flint_test:")));

        // One drawn with a model, and a thin rod to walk against, upright until it is turned
        // (the keys are again the ones BDS writes).
        let axle = of("axle");
        for want in [
            "/components/minecraft:collision_box/boxes=[1 of 10]",
            "/components/minecraft:collision_box/boxes/0/minX=6",
            "/components/minecraft:collision_box/boxes/0/maxX=10",
            "/components/minecraft:collision_box/boxes/0/minY=0",
            "/components/minecraft:collision_box/boxes/0/maxY=16",
            "/components/minecraft:collision_box/enabled=1",
            "/components/minecraft:collision_box/shape=",
            "/components/minecraft:collision_box/useVoxelShapes=0",
            "/components/minecraft:selection_box/enabled=1",
            "/components/minecraft:selection_box/origin/0=-2",
            "/components/minecraft:selection_box/origin/1=0",
            "/components/minecraft:selection_box/size/1=16",
            "/components/minecraft:selection_box/size/2=4",
            "/components/minecraft:geometry/identifier=geometry.flint_flint_test_wheel",
            "/components/minecraft:material_instances/materials/rim/texture=flint_flint_test_wheel.rim",
            "/components/minecraft:material_instances/materials/side/texture=flint_flint_test_wheel.side",
            "/components/minecraft:material_instances/materials/*/render_method=opaque",
            "/components/minecraft:destruction_particles/texture=flint_flint_test_axle",
            "/components/minecraft:light_dampening/lightLevel=0",
            "/permutations/0/condition=query.block_state('flint:axis') == 'x'",
            "/permutations/0/components/minecraft:transformation/RZ=1",
        ] {
            has(axle, want);
        }
        // One half a block high, with its own pictures on the sides they belong to.
        let step = of("step");
        for want in [
            "/components/minecraft:collision_box/boxes/0/maxX=16",
            "/components/minecraft:collision_box/boxes/0/maxY=8",
            "/components/minecraft:selection_box/origin/2=-8",
            "/components/minecraft:selection_box/size/1=8",
            "/components/minecraft:geometry/identifier=geometry.flint_slab",
            "/components/minecraft:material_instances/materials/north/texture=flint_flint_test_step_front",
            "/components/minecraft:light_dampening/lightLevel=0",
        ] {
            has(step, want);
        }

        // A plant with ages: another picture for each.
        let herb = of("herb");
        for want in [
            "/properties/0/name=flint:age",
            "/permutations=[2 of 10]",
            "/permutations/1/condition=query.block_state('flint:age') == '2'",
            "/permutations/1/components/minecraft:geometry/identifier=minecraft:geometry.cross",
            "/permutations/1/components/minecraft:material_instances/materials/*/texture=flint_flint_test_herb-2",
            "/permutations/1/components/minecraft:material_instances/materials/*/ambient_occlusion=0",
        ] {
            has(herb, want);
        }

        // One with a property of its own beside the way it turns: what is different when it
        // is lit is a permutation, which holds whichever way it is turned.
        let bin = of("wood_bin");
        for want in [
            "/properties=[2 of 10]",
            "/properties/0/name=flint:facing",
            "/properties/1/name=flint:lit",
            "/properties/1/enum/0=false",
            "/properties/1/enum/1=true",
            "/permutations=[4 of 10]",
            "/permutations/2/condition=query.block_state('flint:facing') == 'east'",
            "/permutations/3/condition=query.block_state('flint:lit') == 'true'",
            "/permutations/3/components/minecraft:light_emission/emission=9",
            "/permutations/3/components/minecraft:geometry/identifier=minecraft:geometry.full_block",
            "/permutations/3/components/minecraft:material_instances/materials/north/texture=flint_flint_test_wood_bin-1_front",
            "/permutations/3/components/minecraft:material_instances/materials/*/texture=flint_flint_test_wood_bin",
            "/components/minecraft:material_instances/materials/north/texture=flint_flint_test_wood_bin_front",
        ] {
            has(bin, want);
        }
        assert!(!bin.iter().any(|l| l.starts_with("/components/minecraft:light_emission")), "dark by itself");

        // Stairs and slabs with vanilla's states: a permutation for each but the first, with the
        // boxes and the geometry of that state.
        let slab = of("yard_slab");
        for want in [
            "/properties=[1 of 10]",
            "/properties/0/name=flint:type",
            "/properties/0/enum=[3 of 8]",
            "/properties/0/enum/0=bottom",
            "/components/minecraft:geometry/identifier=geometry.flint_slab",
            "/components/minecraft:selection_box/size/1=8",
            "/components/minecraft:light_dampening/lightLevel=0",
            "/permutations=[2 of 10]",
            "/permutations/0/condition=query.block_state('flint:type') == 'top'",
            "/permutations/0/components/minecraft:geometry/identifier=geometry.flint_slabtop",
            "/permutations/0/components/minecraft:collision_box/boxes/0/minY=8",
            "/permutations/0/components/minecraft:selection_box/origin/1=8",
            "/permutations/1/condition=query.block_state('flint:type') == 'double'",
            "/permutations/1/components/minecraft:geometry/identifier=minecraft:geometry.full_block",
            "/permutations/1/components/minecraft:light_dampening/lightLevel=15",
            "/permutations/1/components/minecraft:redstone_conductivity/redstoneConductor=1",
        ] {
            has(slab, want);
        }
        let stairs = of("yard_stairs");
        for want in [
            "/properties=[3 of 10]",
            "/properties/0/name=flint:facing",
            "/properties/0/enum/0=north",
            "/properties/1/name=flint:half",
            "/properties/1/enum/0=bottom",
            "/properties/2/name=flint:shape",
            "/properties/2/enum/0=straight",
            "/properties/2/enum=[5 of 8]",
            "/permutations=[39 of 10]",
            "/components/minecraft:geometry/identifier=geometry.flint_stairs3low",
            "/components/minecraft:collision_box/boxes=[2 of 10]",
            "/components/minecraft:collision_box/boxes/0/maxY=8",
            "/components/minecraft:collision_box/boxes/1/minY=8",
            "/components/minecraft:collision_box/boxes/1/maxZ=8",
            "/components/minecraft:selection_box/size/1=16",
            "/components/minecraft:light_dampening/lightLevel=0",
        ] {
            has(stairs, want);
        }
        let corner =
            "query.block_state('flint:facing') == 'east' && query.block_state('flint:half') == 'top' && query.block_state('flint:shape') == 'inner_left'";
        let at = stairs.iter().find_map(|l| l.strip_suffix(corner)?.strip_suffix("/condition=")).expect("a permutation for each corner");
        has(stairs, &format!("{at}/components/minecraft:geometry/identifier=geometry.flint_stairs11top"));
        has(stairs, &format!("{at}/components/minecraft:collision_box/boxes=[3 of 10]"));

        // Doors, trapdoors and gates: a permutation for each way they face, which turns them, and
        // one for each other way they stand.
        let door = of("yard_door");
        for want in [
            "/properties=[4 of 10]",
            "/properties/0/name=flint:facing",
            "/properties/0/enum/0=north",
            "/properties/1/name=flint:half",
            "/properties/1/enum/0=lower",
            "/properties/2/name=flint:hinge",
            "/properties/2/enum/0=left",
            "/properties/3/name=flint:open",
            "/properties/3/enum/0=false",
            "/permutations=[10 of 10]",
            "/permutations/0/condition=query.block_state('flint:facing') == 'east'",
            "/permutations/0/components/minecraft:transformation/RY=3",
            "/components/minecraft:geometry/identifier=geometry.flint_doorlowleft",
            "/components/minecraft:collision_box/boxes=[1 of 10]",
            "/components/minecraft:collision_box/boxes/0/minZ=13",
            "/components/minecraft:selection_box/origin/2=5",
            "/components/minecraft:selection_box/size/2=3",
            "/components/minecraft:connection_rule/accepts_connections_from=none",
            "/components/minecraft:material_instances/materials/*/texture=flint_flint_test_yard_door",
            "/components/minecraft:material_instances/materials/upper/texture=flint_flint_test_yard_door_top",
            "/components/minecraft:material_instances/materials/upper/render_method=blend",
        ] {
            has(door, want);
        }
        assert!(!door.iter().any(|l| l.contains("flint:powered") || l.contains("liquid_detection")));
        let open = "query.block_state('flint:half') == 'upper' && query.block_state('flint:hinge') == 'right' && query.block_state('flint:open') == 'true'";
        let at = door.iter().find_map(|l| l.strip_suffix(open)?.strip_suffix("/condition=")).expect("a permutation for each way it stands");
        has(door, &format!("{at}/components/minecraft:geometry/identifier=geometry.flint_doortoprightopen"));
        has(door, &format!("{at}/components/minecraft:collision_box/boxes/0/minX=13"));
        let gate = of("yard_gate");
        for want in [
            "/properties=[3 of 10]",
            "/permutations=[6 of 10]",
            "/components/minecraft:geometry/identifier=geometry.flint_gate",
            "/components/minecraft:collision_box/boxes/0/maxY=24",
            "/components/minecraft:selection_box/size/1=16",
            "/permutations/3/condition=query.block_state('flint:in_wall') == 'true' && query.block_state('flint:open') == 'true'",
            "/permutations/3/components/minecraft:collision_box/enabled=0",
            "/permutations/3/components/minecraft:collision_box/boxes=[0 of 0]",
            "/permutations/3/components/minecraft:selection_box/size/1=13",
        ] {
            has(gate, want);
        }
        let hatch = of("yard_hatch");
        for want in [
            "/properties=[3 of 10]",
            "/permutations=[6 of 10]",
            "/components/minecraft:geometry/identifier=geometry.flint_trapdoorlow",
            "/components/minecraft:collision_box/boxes/0/maxY=3",
            "/components/minecraft:liquid_detection/detectionRules/0/canContainLiquid=1",
        ] {
            has(hatch, want);
        }

        // Buttons and levers: a permutation for each state but the first. Nobody bumps into them.
        let button = of("yard_button");
        for want in [
            "/properties=[3 of 10]",
            "/properties/0/name=flint:face",
            "/properties/0/enum/0=floor",
            "/properties/1/name=flint:facing",
            "/properties/1/enum/0=north",
            "/properties/2/name=flint:powered",
            "/properties/2/enum/0=false",
            "/permutations=[23 of 10]",
            "/components/minecraft:collision_box/enabled=0",
            "/components/minecraft:connection_rule/accepts_connections_from=none",
            "/components/minecraft:geometry/identifier=geometry.flint_button",
            "/components/minecraft:item_visual/geometryDescription/identifier=geometry.flint_buttonitem",
            "/components/minecraft:liquid_detection/detectionRules/0/onLiquidTouches=popped",
            "/components/minecraft:selection_box/origin/0=-3",
            "/components/minecraft:selection_box/size/0=6",
            "/components/minecraft:selection_box/size/1=2",
        ] {
            has(button, want);
        }
        let on_wall = |lines: &Vec<String>, facing: &str, powered: &str| {
            let when = format!("query.block_state('flint:face') == 'wall' && query.block_state('flint:facing') == '{facing}' && query.block_state('flint:powered') == '{powered}'");
            let at = lines.iter().find_map(|l| l.strip_suffix(&when)?.strip_suffix("/condition=")).expect("a permutation for each state");
            format!("{at}/components")
        };
        let at = on_wall(button, "east", "true");
        has(button, &format!("{at}/minecraft:geometry/identifier=geometry.flint_buttonpressedwall"));
        has(button, &format!("{at}/minecraft:selection_box/size/2=1"));
        has(button, &format!("{at}/minecraft:selection_box/origin/2=7"));
        has(button, &format!("{at}/minecraft:transformation/RY=3"));
        let lever = of("yard_lever");
        for want in [
            "/permutations=[23 of 10]",
            "/components/minecraft:geometry/identifier=geometry.flint_lever",
            "/components/minecraft:light_dampening/lightLevel=0",
            "/components/minecraft:material_instances/materials/*/texture=flint_flint_test_yard_lever",
            "/components/minecraft:material_instances/materials/foot/texture=flint_flint_test_yard_lever_top",
        ] {
            has(lever, want);
        }
        let at = on_wall(lever, "south", "false");
        has(lever, &format!("{at}/minecraft:geometry/identifier=geometry.flint_leverwall"));
        has(lever, &format!("{at}/minecraft:transformation/RY=2"));
        // A torch stands or leans four ways, and its other picture and light come beside that.
        let torch = of("yard_torch");
        for want in [
            "/properties=[2 of 10]",
            "/properties/0/name=flint:facing",
            "/properties/0/enum/0=up",
            "/properties/1/name=flint:lit",
            "/permutations=[5 of 10]",
            "/components/minecraft:geometry/identifier=geometry.flint_torch",
            "/components/minecraft:light_emission/emission=12",
            "/permutations/0/condition=query.block_state('flint:facing') == 'north'",
            "/permutations/0/components/minecraft:geometry/identifier=geometry.flint_torchleaning",
            "/permutations/3/condition=query.block_state('flint:facing') == 'east'",
            "/permutations/3/components/minecraft:transformation/RY=3",
            "/permutations/4/condition=query.block_state('flint:lit') == 'false'",
            "/permutations/4/components/minecraft:light_emission/emission=0",
            "/permutations/4/components/minecraft:material_instances/materials/*/texture=flint_flint_test_yard_torch-1",
        ] {
            has(torch, want);
        }
        assert!(!torch.iter().any(|l| l.contains("/permutations/4/components/minecraft:geometry")), "it leans when it is out too");

        // A bed: its head half has a geometry of its own, and it lies four ways. It does not say
        // whether somebody is in it, as another block stands there then.
        let bed = of("yard_bed");
        for want in [
            "/properties=[2 of 10]",
            "/properties/0/name=flint:facing",
            "/properties/0/enum/0=north",
            "/properties/1/name=flint:part",
            "/properties/1/enum/0=foot",
            "/permutations=[4 of 10]",
            "/components/minecraft:collision_box/boxes/0/maxY=9",
            "/components/minecraft:connection_rule/accepts_connections_from=none",
            "/components/minecraft:geometry/identifier=geometry.flint_flint_test_yard_bed_bed.flint_flint_test_yard_bed.foot",
            "/components/minecraft:selection_box/size/1=9",
            "/permutations/0/condition=query.block_state('flint:part') == 'head'",
            "/permutations/0/components/minecraft:geometry/identifier=geometry.flint_flint_test_yard_bed_bed.flint_flint_test_yard_bed.head",
            "/permutations/1/condition=query.block_state('flint:facing') == 'east'",
            "/permutations/1/components/minecraft:transformation/RY=3",
        ] {
            has(bed, want);
        }

        // Fences, walls and panes: one geometry, whose bones say when they are seen, and a
        // permutation with other boxes for each way to go on to their sides but none.
        let fence = of("yard_fence");
        for want in [
            "/properties=[4 of 10]",
            "/properties/0/name=flint:east",
            "/properties/0/enum/0=false",
            "/permutations=[15 of 10]",
            "/components/minecraft:geometry/identifier=geometry.flint_fence",
            "/components/minecraft:geometry/bone_visibility/north=query.block_state('flint:north') == 'true'",
            "/components/minecraft:item_visual/geometryDescription/identifier=geometry.flint_fenceitem",
            "/components/minecraft:item_visual/materialInstancesDescription/materials/*/texture=flint_flint_test_yard_fence",
            "/components/minecraft:collision_box/boxes/0/maxY=16",
            "/components/minecraft:collision_box/boxes/0/minX=6",
            "/components/minecraft:connection_rule/accepts_connections_from=only_fences",
            "/components/minecraft:liquid_detection/detectionRules/0/canContainLiquid=1",
            "/permutations/0/components/minecraft:collision_box/boxes/0/maxY=24",
            "/permutations/0/components/minecraft:collision_box/boxes/0/minZ=0",
            "/permutations/0/components/minecraft:selection_box/origin/2=-8",
        ] {
            has(fence, want);
        }
        assert!(!fence.iter().any(|l| l.contains("bone_visibility/post")), "its post is always there");
        let when = |sides: [&str; 4]| {
            let [east, north, south, west] = sides;
            [("east", east), ("north", north), ("south", south), ("west", west)]
                .map(|(side, v)| format!("query.block_state('flint:{side}') == '{v}'"))
                .join(" && ")
        };
        has(fence, &format!("/permutations/0/condition={}", when(["false", "true", "false", "false"])));
        let wall = of("yard_wall");
        for want in [
            "/properties=[5 of 10]",
            "/properties/0/enum=[3 of 8]",
            "/properties/0/enum/0=none",
            "/properties/3/name=flint:up",
            "/properties/3/enum/0=true",
            "/permutations=[15 of 10]",
            "/components/minecraft:geometry/bone_visibility/post=query.block_state('flint:up') == 'true'",
            "/components/minecraft:geometry/bone_visibility/west_tall=query.block_state('flint:west') == 'tall'",
        ] {
            has(wall, want);
        }
        assert!(!wall.iter().any(|l| l.contains("connection_rule")));
        let either = "(query.block_state('flint:north') == 'low' || query.block_state('flint:north') == 'tall')";
        assert!(wall.iter().any(|l| l.starts_with("/permutations/0/condition=") && l.contains(either)), "{wall:#?}");
        let pane = of("yard_pane");
        for want in [
            "/components/minecraft:geometry/bone_visibility/no_south=query.block_state('flint:south') == 'false'",
            "/components/minecraft:material_instances/materials/edge/texture=flint_flint_test_yard_pane_top",
            "/components/minecraft:collision_box/boxes/0/maxX=9",
        ] {
            has(pane, want);
        }
        assert!(!pane.iter().any(|l| l.contains("item_visual")), "its item is an item of its own");

        // With two of its own there is one for each way they go together that looks or
        // shines differently: the last property's values follow each other.
        let mut two = c.block("flint_test:wood_bin").unwrap().clone();
        two.own.push(("full".into(), vec!["no".into(), "yes".into()]));
        let [dark, lit] = [0, 1].map(|i| two.drawn[i].clone());
        two.drawn = vec![dark.clone(), dark, lit.clone(), lit];
        let mut b = Vec::new();
        crate::nbt::write_bedrock_network(&definition(&two, 0), &mut b);
        let mut r = Reader::new(&b);
        assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""));
        let mut lines = Vec::new();
        walk(&mut r, 10, "", &mut lines);
        for want in [
            "/properties=[3 of 10]",
            "/properties/2/name=flint:full",
            "/permutations=[5 of 10]",
            "/permutations/3/condition=query.block_state('flint:lit') == 'true' && query.block_state('flint:full') == 'no'",
            "/permutations/4/condition=query.block_state('flint:lit') == 'true' && query.block_state('flint:full') == 'yes'",
        ] {
            has(&lines, want);
        }

        // The block's network id is the hash of its name, in chunks and on its item.
        let reg = crate::data::blocks::registry();
        let block = c.block("flint_test:glow_stone").unwrap();
        let state = c.state_of(block).unwrap();
        let hash = crate::data::bedrock_block_hash("flint_test:glow_stone");
        assert_eq!(crate::data::java_to_bedrock()[state as usize], hash);
        assert!(reg.is_custom(state));
        let stack = c.block_item(block);
        assert_eq!(super::super::item::ids(&stack), (c.items[block.item].bedrock_id, 0, hash));
        // A state of a block that turns is the hash of its name and its one state, laid out
        // as vanilla's are (the furnace's `minecraft:cardinal_direction` checks the layout).
        let furnace = reg.state("furnace", |k| Some(if k == "facing" { "east" } else { "false" })).unwrap();
        assert_eq!(
            crate::data::java_to_bedrock()[furnace as usize],
            crate::data::bedrock_state_hash("minecraft:furnace", &[("minecraft:cardinal_direction", "east")])
        );
        let krate = reg.block("flint_test:crate").unwrap();
        let hashes: Vec<u32> = (krate.base..krate.base + 6).map(|s| crate::data::java_to_bedrock()[s as usize]).collect();
        assert_eq!(hashes[4], crate::data::bedrock_state_hash("flint_test:crate", &[("flint:facing", "up")]));
        assert_eq!(hashes.iter().collect::<std::collections::BTreeSet<_>>().len(), 6);
        // With a property of its own, of both, in the order of their names.
        let lit = reg.state("flint_test:wood_bin", |k| Some(if k == "facing" { "west" } else { "true" })).unwrap();
        let both = [("flint:lit", "true"), ("flint:facing", "west")];
        assert_eq!(crate::data::java_to_bedrock()[lit as usize], crate::data::bedrock_state_hash("flint_test:wood_bin", &both));
        assert_eq!(crate::data::bedrock_state_hash("a:b", &both), crate::data::bedrock_state_hash("a:b", &[both[1], both[0]]));
        let crate_item = c.block_item(c.block("flint_test:crate").unwrap());
        assert_eq!(super::super::item::ids(&crate_item).2, hashes[0], "its item places it facing north, as it is by default");
        // and its item is listed as vanilla's block items are: no components
        let body = super::super::item::registry_body("en_us");
        let at = body.windows(21).rposition(|w| w == b"flint_test:glow_stone").expect("the item is in the registry") + 21;
        let mut r = Reader::new(&body[at..]);
        assert_eq!(r.i16_le().unwrap(), c.items[block.item].bedrock_id);
        assert_eq!(c.items[block.item].bedrock_id as i32, 255 - 10_002, "the game looks for it at 255 less the block's number");
        assert!(!r.bool().unwrap(), "not made of components");
        assert_eq!(r.zz32().unwrap(), 2);
        assert_eq!(r.take(3).unwrap(), [10, 0, 0], "an empty compound");
    }

    /// A liquid is as high as its state says, gives way to blocks, and nobody runs into it.
    #[test]
    fn a_liquid_is_as_high_as_it_stands() {
        use crate::data::blocks::TEST_SYRUP;
        let _content = with_test_blocks();
        let mut b = Vec::new();
        crate::nbt::write_bedrock_network(&definition(test_content().block(TEST_SYRUP).unwrap(), 0), &mut b);
        let mut r = Reader::new(&b);
        assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""));
        let mut lines = Vec::new();
        walk(&mut r, 10, "", &mut lines);
        let get = |path: &str| lines.iter().find_map(|l| l.strip_prefix(path)?.strip_prefix('='));
        assert_eq!(get("/components/minecraft:geometry/identifier"), Some("geometry.flint_liquid0"));
        for what in ["collision_box", "selection_box"] {
            assert_eq!(get(&format!("/components/minecraft:{what}/enabled")), Some("0"), "{what}");
        }
        assert!(lines.iter().any(|l| l.starts_with("/components/minecraft:replaceable")), "{lines:#?}");
        assert_eq!((get("/properties"), get("/permutations")), (Some("[1 of 10]"), Some("[8 of 10]")));
        // One permutation holds for each state but that of a source, and has its height.
        let reg = crate::data::blocks::registry();
        let def = reg.block(TEST_SYRUP).unwrap();
        for i in 0..10 {
            let (_, level) = reg.bedrock_props(def.base + i as u16).find(|(k, _)| *k == "level").unwrap();
            let holds = |k: &usize| {
                get(&format!("/permutations/{k}/condition")).unwrap().split(" || ").any(|one| one == format!("query.block_state('flint:level') == '{level}'"))
            };
            let found: Vec<usize> = (0..8).filter(holds).collect();
            assert_eq!(found.len(), (i > 0) as usize, "level {level}");
            for k in found {
                let want = format!("geometry.{}", liquids::geometry(liquids::height(i)));
                assert_eq!(get(&format!("/permutations/{k}/components/minecraft:geometry/identifier")), Some(&*want), "level {level}");
            }
        }
    }

    /// Plates and rails: every state looks and turns as it is to, whichever permutations it has.
    #[test]
    fn what_lies_flat_is_drawn_in_each_state() {
        use crate::data::blocks::{TEST_BOOSTER, TEST_DETECTOR, TEST_PAD, TEST_PLATE, TEST_RAIL, TEST_SCALE};
        let _content = with_test_blocks();
        let c = test_content();
        let lines_of = |name: &str| {
            let mut b = Vec::new();
            crate::nbt::write_bedrock_network(&definition(c.block(name).unwrap(), 0), &mut b);
            let mut r = Reader::new(&b);
            assert_eq!((r.u8().unwrap(), r.str(8).unwrap()), (10, ""));
            let mut lines = Vec::new();
            walk(&mut r, 10, "", &mut lines);
            lines
        };
        // A sheet is an ordinary block of another form.
        let pad = lines_of(TEST_PAD);
        for want in [
            "/components/minecraft:geometry/identifier=geometry.flint_sheet",
            "/components/minecraft:collision_box/enabled=0",
            "/components/minecraft:selection_box/size/1=1",
            "/components/minecraft:connection_rule/accepts_connections_from=none",
            "/components/minecraft:material_instances/materials/*/render_method=opaque",
            "/properties=[1 of 10]",
            "/permutations=[3 of 10]",
        ] {
            assert!(pad.iter().any(|l| l == want), "{want} in {pad:#?}");
        }
        let reg = crate::data::blocks::registry();
        for (block, permutations) in [(TEST_PLATE, 1), (TEST_SCALE, 1), (TEST_RAIL, 9), (TEST_BOOSTER, 6), (TEST_DETECTOR, 6)] {
            let lines = lines_of(block);
            let get = |path: &str| lines.iter().find_map(|l| l.strip_prefix(path)?.strip_prefix('='));
            assert_eq!(get("/permutations"), Some(&*format!("[{permutations} of 10]")), "{block}");
            assert_eq!(get("/components/minecraft:collision_box/enabled"), Some("0"));
            let shape = c.block(block).unwrap().shape;
            let def = reg.block(block).unwrap();
            for i in 0..def.state_count() as usize {
                let state = def.base + i as u16;
                let is = |property: &str| reg.bedrock_props(state).find(|(k, _)| *k == property).unwrap().1;
                let holds = |k: &usize| {
                    let when = get(&format!("/permutations/{k}/condition")).unwrap().strip_prefix("query.block_state('flint:").unwrap();
                    let (property, value) = when.split_once("') ").unwrap();
                    let (same, value) = value.split_at(3);
                    (is(property) == value.trim_matches('\'')) == (same == "== ")
                };
                let roots: Vec<String> = (0..permutations).filter(holds).map(|k| format!("/permutations/{k}")).collect();
                let has = |what: &str| roots.iter().rev().map(String::as_str).chain([""]).find_map(|root| get(&format!("{root}/components/minecraft:{what}")));
                let pose = flats::pose(shape, i).unwrap();
                let texture = format!("flint_{}{}", block.replace(':', "_"), if pose.other { "_top" } else { "" });
                assert_eq!(has("geometry/identifier"), Some(&*format!("geometry.{}", pose.form.geometry())), "{block} {i}");
                assert_eq!(has("material_instances/materials/*/texture"), Some(&*texture), "{block} {i}");
                assert_eq!(has("transformation/RY").unwrap_or("0"), ((4 - pose.turns) % 4).to_string(), "{block} {i}");
                assert_eq!(has("selection_box/size/1"), Some(&*pose.form.pointed().1[1].to_string()), "{block} {i}");
            }
        }
    }
}
