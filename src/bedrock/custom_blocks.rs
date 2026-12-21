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

use crate::nbt::{Compound, Tag};
use crate::net::buf::{Put, Reader};
use crate::plugin::content::{self, Block};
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

/// One face's look: a picture of the block atlas, drawn solid.
fn material(texture: &str) -> Tag {
    compound(vec![
        ("ambient_occlusion", Tag::Float(1.0)),
        ("packed_bools", Tag::Byte(5)),
        ("render_method", text("opaque")),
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

/// A plugin block's definition; `k` is its place among the plugin blocks.
pub fn definition(b: &Block, k: usize) -> Compound {
    let [side, top, bottom] = &b.textures;
    let mut faces = vec![("*", material(side))];
    if bottom != side {
        faces.push(("down", material(bottom)));
    }
    if top != side {
        faces.push(("up", material(top)));
    }
    let mut components = vec![
        ("minecraft:destructible_by_mining", compound(vec![("value", Tag::Float(b.hardness))])),
        ("minecraft:destruction_particles", compound(vec![("particle_count", Tag::Int(100)), ("texture", text("")), ("tint_method", text("none"))])),
        (
            "minecraft:geometry",
            compound(vec![
                ("bone_visibility", compound(Vec::new())),
                ("culling", text("")),
                ("culling_layer", text("minecraft:culling_layer.undefined")),
                ("culling_shape", text("")),
                ("identifier", text("minecraft:geometry.full_block")),
                ("ignoreGeometryForIsSolid", flag(false)),
                ("isV1Fullblock", flag(false)),
                ("needsLegacyTopRotation", flag(false)),
                ("useBlockTypeLightAbsorption", flag(false)),
                ("uv_lock", flag(false)),
            ]),
        ),
        ("minecraft:light_dampening", compound(vec![("lightLevel", Tag::Byte(15))])),
    ];
    if b.light > 0 {
        components.push(("minecraft:light_emission", compound(vec![("emission", Tag::Byte(b.light as i8))])));
    }
    components.push(("minecraft:material_instances", compound(vec![("mappings", compound(Vec::new())), ("materials", compound(faces))])));
    components.push(("minecraft:redstone_conductivity", compound(vec![("allowsWireToStepDown", flag(true)), ("redstoneConductor", flag(true))])));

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
    root.insert("vanilla_block_data", compound(vanilla));
    root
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
            textures: ["snow_bricks".into(), "snow_bricks".into(), "snow_bricks".into()],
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
        assert_eq!(list.len(), 125 + 2);
        assert_eq!(list[124].0, "minecraft:green_concrete_stairs", "vanilla's come first, untouched");
        let (name, glow) = &list[125];
        let has = |lines: &[String], l: &str| assert!(lines.iter().any(|x| x == l), "no {l} in {lines:#?}");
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
            "/vanilla_block_data/block_id=10000",
            "/vanilla_block_data/requires_correct_tool_for_drops=1",
        ] {
            has(glow, want);
        }
        assert!(!glow.iter().any(|l| l.contains("/materials/down")), "the underside looks like the sides");
        let (name, planks) = &list[126];
        assert_eq!(name, "flint_test:planks");
        for want in [
            "/blockTags=[1 of 8]",
            "/blockTags/0=minecraft:is_axe_item_destructible",
            "/components/minecraft:destructible_by_mining/value=2",
            "/vanilla_block_data/block_id=10001",
        ] {
            has(planks, want);
        }
        assert!(!planks.iter().any(|l| l.contains("light_emission") || l.contains("requires_correct_tool")));

        // The block's network id is the hash of its name, in chunks and on its item.
        let reg = crate::data::blocks::registry();
        let block = c.block("flint_test:glow_stone").unwrap();
        let state = c.state_of(block).unwrap();
        let hash = crate::data::bedrock_block_hash("flint_test:glow_stone");
        assert_eq!(crate::data::java_to_bedrock()[state as usize], hash);
        assert!(reg.is_custom(state));
        let stack = c.block_item(block);
        assert_eq!(super::super::item::ids(&stack), (c.items[block.item].bedrock_id, 0, hash));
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
