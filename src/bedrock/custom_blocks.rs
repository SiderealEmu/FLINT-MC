//! Blocks plugins add, as a Bedrock client is told about them.
//!
//! Bedrock has blocks of its own that the game only knows from the server: StartGame
//! carries a list of block definitions, which Bedrock Dedicated Server fills with
//! vanilla's data-driven blocks (snow bricks, polished calcite, ...). A plugin's block
//! is one more entry in that list, laid out as the server's own entry for a plain full
//! cube is (compare `minecraft:snow_bricks` in `assets/bedrock_block_definitions.bin`).
//! The client then knows the block by name, with the network id every block has: the
//! hash of its name and states (`data::bedrock_block_hash`). Its pictures and sounds come
//! from the resource pack (`plugin::content`).
//!
//! A block that turns has one property of its own (`flint:facing` or `flint:axis`, with
//! the Java property's values) and a permutation for each way but the first, which turns
//! the whole block as add-on blocks are turned (`minecraft:transformation`, laid out as
//! BDS lays out its shelf mushroom's). It turns the block's drawing and its boxes alike.
//!
//! A block drawn with a model names geometry the resource pack holds, and one smaller than
//! a cube has boxes for what one walks against and points at, both laid out as BDS lays
//! them out for an add-on block.

use crate::data::blocks::{Look, Shape};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{Put, Reader};
use crate::plugin::content::{self, Block, FULL_CUBE};
use crate::plugin::{BlockMaterial, ToolLevel};

/// Vanilla's own block ids end far below this; a plugin block needs one no other has.
const FIRST_BLOCK_ID: i32 = 10_000;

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
    compound(vec![
        ("ambient_occlusion", Tag::Float(1.0)),
        ("packed_bools", Tag::Byte(5)),
        ("render_method", text(method)),
        ("texture", text(texture)),
        ("tint_method", text("none")),
    ])
}

/// The tags that make Bedrock's tools treat a block as they treat vanilla's: which kind
/// of tool digs it quickly, and the least make of tool that does.
fn tags(b: &Block) -> Vec<Tag> {
    let mut out = Vec::new();
    match b.material {
        BlockMaterial::Stone | BlockMaterial::Metal => out.push(text("minecraft:is_pickaxe_item_destructible")),
        BlockMaterial::Wood => out.push(text("minecraft:is_axe_item_destructible")),
        BlockMaterial::Dirt => out.push(text("minecraft:is_shovel_item_destructible")),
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
    compound(vec![
        ("bone_visibility", compound(Vec::new())),
        ("culling", text("")),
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

/// A block's pictures on its faces.
fn pictures(b: &Block) -> Tag {
    materials(b.pictures.iter().map(|(name, texture)| (name.as_str(), material(texture, b.render))).collect())
}

/// What one walks against and what one points at, for a block smaller than a cube, before
/// it is turned: boxes in sixteenths of a block, the first from the block's corner, the
/// second from the middle of its underside.
fn boxes(b: &Block) -> [Tag; 2] {
    let (from, to) = content::shape_box(b.shape, b.turn);
    let floats = |v: [f32; 3]| Tag::List(5, v.map(Tag::Float).to_vec());
    let edges = ["maxX", "maxY", "maxZ", "minX", "minY", "minZ"].into_iter().zip(to.into_iter().chain(from).map(Tag::Float));
    [
        compound(vec![
            ("boxes", Tag::List(10, vec![compound(edges.collect())])),
            ("enabled", flag(true)),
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

/// A plugin block's definition; `k` is its place among the plugin blocks.
pub fn definition(b: &Block, k: usize) -> Compound {
    // A block that is not drawn has holes for faces; its item and its bits have its pictures
    // (laid out as BDS writes the components `item_visual` and `destruction_particles`).
    let unseen = b.look == Look::Unseen;
    let faces = if unseen { materials(vec![("*", material(content::UNSEEN, "alpha_test_single_sided"))]) } else { pictures(b) };
    let bits = if unseen || b.model.is_some() { b.textures[0].as_str() } else { "" };
    // Light loses one level in a cube one can see through and none in anything smaller, as on
    // Java (see `data::blocks::Look`).
    let small = b.shape != Shape::Cube;
    let dampening = match b.look {
        Look::Solid => 15,
        _ => !small as i8,
    };
    let [collision, selection] = boxes(b);
    let mut components = Vec::new();
    if small {
        components.push(("minecraft:collision_box", collision));
    }
    components.extend([
        ("minecraft:destructible_by_mining", compound(vec![("value", Tag::Float(b.hardness))])),
        ("minecraft:destruction_particles", compound(vec![("particle_count", Tag::Int(100)), ("texture", text(bits)), ("tint_method", text("none"))])),
        ("minecraft:geometry", geometry(if unseen { FULL_CUBE } else { &b.geometry })),
    ]);
    if unseen {
        components
            .push(("minecraft:item_visual", compound(vec![("geometryDescription", geometry(&b.geometry)), ("materialInstancesDescription", pictures(b))])));
    }
    components.push(("minecraft:light_dampening", compound(vec![("lightLevel", Tag::Byte(dampening))])));
    if b.light > 0 {
        components.push(("minecraft:light_emission", compound(vec![("emission", Tag::Byte(b.light as i8))])));
    }
    components.push(("minecraft:material_instances", faces));
    components.push(("minecraft:redstone_conductivity", compound(vec![("allowsWireToStepDown", flag(true)), ("redstoneConductor", flag(!b.look.open()))])));
    if small {
        components.push(("minecraft:selection_box", selection));
    }

    let mut vanilla = vec![("block_id", Tag::Int(FIRST_BLOCK_ID + k as i32)), ("material", text("solid"))];
    if b.needs != ToolLevel::Hand {
        vanilla.push(("requires_correct_tool_for_drops", flag(true)));
    }
    let mut root = Compound::new();
    let tags = tags(b);
    if !tags.is_empty() {
        root.insert("blockTags", Tag::List(8, tags));
    }
    root.insert("components", compound(components));
    root.insert("menu_category", compound(vec![("category", text("construction")), ("group", text("")), ("is_hidden_in_commands", flag(false))]));
    root.insert("molangVersion", Tag::Int(13));
    if let Some((name, values, _)) = b.turn.property() {
        let name = format!("flint:{name}");
        let permutations = values
            .iter()
            .filter(|v| turn(v) != [0, 0, 0])
            .map(|v| {
                compound(vec![
                    ("components", compound(vec![("minecraft:transformation", transformation(turn(v)))])),
                    ("condition", text(&format!("query.block_state('{name}') == '{v}'"))),
                ])
            })
            .collect();
        root.insert("permutations", Tag::List(10, permutations));
        let values = values.iter().map(|v| text(v)).collect();
        root.insert("properties", Tag::List(10, vec![compound(vec![("enum", Tag::List(8, values)), ("name", text(&name))])]));
    }
    root.insert("vanilla_block_data", compound(vanilla));
    root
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
    if blocks.is_empty() {
        b.extend_from_slice(vanilla);
        return;
    }
    let mut r = Reader::new(vanilla);
    let count = r.uvar().unwrap_or(0);
    b.uvar(count + blocks.len() as u32);
    b.bytes(r.rest());
    for (k, block) in blocks.iter().enumerate() {
        b.str(&block.id);
        crate::nbt::write_bedrock_network(&definition(block, k), b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::content::tests::{test_content, with_test_blocks};

    /// What Bedrock Dedicated Server 1.26.71 sends in StartGame.
    static VANILLA: &[u8] = include_bytes!("../../assets/bedrock_block_definitions.bin");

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
            material: BlockMaterial::Dirt,
            hardness: 0.5,
            blast_resistance: 0.5,
            light: 0,
            needs: ToolLevel::Wood,
            drops: content::Drops::Itself,
            textures: ["snow_bricks".into(), "snow_bricks".into(), "snow_bricks".into(), "snow_bricks".into()],
            turn: crate::data::blocks::Turn::Fixed,
            emits_redstone: false,
            fireproof: false,
            look: Look::Solid,
            shape: Shape::Cube,
            model: None,
            geometry: FULL_CUBE.into(),
            pictures: vec![("*".into(), "snow_bricks".into())],
            render: "opaque",
            item: 0,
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
        assert_eq!(list.len(), 125 + 7);
        assert_eq!(list[124].0, "minecraft:green_concrete_stairs", "vanilla's come first, untouched");
        let has = |lines: &[String], l: &str| assert!(lines.iter().any(|x| x == l), "no {l} in {lines:#?}");
        // A block that turns: a property of its own with the Java values, and a turn for
        // each way but the first (laid out as BDS's shelf mushroom's).
        let (name, krate) = &list[126];
        assert_eq!(name, "flint_test:crate");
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
        let (name, glow) = &list[127];
        assert_eq!(name, "flint_test:glow_stone");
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
        let (name, planks) = &list[128];
        assert_eq!(name, "flint_test:planks");
        for want in [
            "/blockTags=[1 of 8]",
            "/blockTags/0=minecraft:is_axe_item_destructible",
            "/components/minecraft:destructible_by_mining/value=2",
            "/vanilla_block_data/block_id=10003",
        ] {
            has(planks, want);
        }
        assert!(!planks.iter().any(|l| l.contains("light_emission") || l.contains("requires_correct_tool")));

        // A block that is not drawn: a picture of nothing on it, its own pictures on its item
        // and its bits, and light goes through. The keys are the ones BDS 1.26.71 writes for
        // an add-on block with these components.
        let (name, shaft) = &list[129];
        assert_eq!(name, "flint_test:shaft");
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
        let (name, window) = &list[131];
        assert_eq!(name, "flint_test:window");
        for want in [
            "/components/minecraft:destruction_particles/texture=",
            "/components/minecraft:light_dampening/lightLevel=1",
            "/components/minecraft:material_instances/materials/*/texture=flint_flint_test_window",
            "/components/minecraft:material_instances/materials/*/render_method=alpha_test_single_sided",
        ] {
            has(window, want);
        }
        assert!(!window.iter().any(|l| l.contains("item_visual") || l.contains("_box")));

        // One drawn with a model, and a thin rod to walk against, upright until it is turned
        // (the keys are again the ones BDS writes).
        let (name, axle) = &list[125];
        assert_eq!(name, "flint_test:axle");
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
        let (name, step) = &list[130];
        assert_eq!(name, "flint_test:step");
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
            crate::data::bedrock_state_hash("minecraft:furnace", Some(("minecraft:cardinal_direction", "east")))
        );
        let krate = reg.block("flint_test:crate").unwrap();
        let hashes: Vec<u32> = (krate.base..krate.base + 6).map(|s| crate::data::java_to_bedrock()[s as usize]).collect();
        assert_eq!(hashes[4], crate::data::bedrock_state_hash("flint_test:crate", Some(("flint:facing", "up"))));
        assert_eq!(hashes.iter().collect::<std::collections::BTreeSet<_>>().len(), 6);
        let crate_item = c.block_item(c.block("flint_test:crate").unwrap());
        assert_eq!(super::super::item::ids(&crate_item).2, hashes[0], "its item places it facing north, as it is by default");
        // and its item is listed as vanilla's block items are: no components
        let body = super::super::item::registry_body();
        let at = body.windows(21).rposition(|w| w == b"flint_test:glow_stone").expect("the item is in the registry") + 21;
        let mut r = Reader::new(&body[at..]);
        assert_eq!(r.i16_le().unwrap(), c.items[block.item].bedrock_id);
        assert!(!r.bool().unwrap(), "not made of components");
        assert_eq!(r.zz32().unwrap(), 2);
        assert_eq!(r.take(3).unwrap(), [10, 0, 0], "an empty compound");
    }
}
