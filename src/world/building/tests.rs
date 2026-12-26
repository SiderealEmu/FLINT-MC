use super::*;
use crate::nbt::write_root;

fn s(name: &str) -> u16 {
    let (n, p) = old::split(name);
    registry().state(n, |k| p.iter().find(|x| x.0 == k).map(|x| x.1)).unwrap_or_else(|| panic!("no {name}"))
}

fn named(state: u16) -> String {
    if state == NONE {
        return "-".into();
    }
    let props: Vec<String> = registry().props(state).map(|(k, v)| format!("{k}={v}")).collect();
    let name = registry().block_of(state).name;
    if props.is_empty() { name.into() } else { format!("{name}[{}]", props.join(",")) }
}

fn nbt(s: &str) -> Compound {
    crate::command::snbt::parse_str(s).ok().unwrap_or_else(|| panic!("bad nbt: {s}")).as_compound().unwrap().clone()
}

fn file(c: &Compound) -> Vec<u8> {
    let mut out = Vec::new();
    write_root(c, &mut out);
    out
}

/// A room with something of everything, in a box of 5 x 3 x 4 with a hole.
fn room() -> Building {
    let mut b = empty([5, 3, 4]).unwrap();
    b.cells.fill(s("air"));
    let put = |b: &mut Building, at: [i32; 3], block: &str| {
        let i = b.place(at).unwrap();
        b.cells[i] = s(block);
        i
    };
    for x in 0..5 {
        for z in 0..4 {
            put(&mut b, [x, 0, z], if (x + z) % 2 == 0 { "stone_bricks" } else { "oak_log[axis=x]" });
        }
    }
    put(&mut b, [0, 1, 0], "oak_stairs[facing=east,half=top,shape=straight,waterlogged=true]");
    put(&mut b, [1, 1, 0], "oak_fence[east=true,west=true]");
    put(&mut b, [2, 1, 0], "oak_fence[west=true]");
    let i = put(&mut b, [3, 1, 0], "chest[facing=south]");
    b.hold(
        i,
        nbt("{Items:[{Slot:3b,id:\"minecraft:bread\",count:5},{Slot:4b,id:\"minecraft:iron_sword\",count:1,components:{\"minecraft:damage\":7}}]}"),
        DATA_VERSION,
    );
    let i = put(&mut b, [0, 1, 1], "oak_sign[rotation=4]");
    b.hold(i, nbt("{front_text:{messages:[\"One\",\"Two\",\"\",\"\"],color:\"red\",has_glowing_text:1b},is_waxed:1b}"), DATA_VERSION);
    put(&mut b, [1, 1, 1], "lime_bed[facing=east,part=foot]");
    put(&mut b, [2, 1, 1], "lime_bed[facing=east,part=head]");
    put(&mut b, [3, 1, 1], "potted_poppy");
    put(&mut b, [4, 1, 1], "red_shulker_box[facing=west]");
    let i = put(&mut b, [0, 1, 2], "cyan_banner[rotation=6]");
    b.hold(i, nbt("{patterns:[{pattern:\"minecraft:creeper\",color:\"yellow\"}]}"), DATA_VERSION);
    put(&mut b, [2, 1, 2], "oak_door[facing=west,half=lower,hinge=right,open=true]");
    put(&mut b, [2, 2, 2], "oak_door[facing=west,half=upper,hinge=right,open=true]");
    put(&mut b, [3, 1, 2], "note_block[note=9]");
    for (y, block) in ["weeping_vines", "weeping_vines_plant"].into_iter().enumerate() {
        put(&mut b, [1, 1 + y as i32, 3], block);
    }
    for (y, block) in ["kelp_plant", "kelp_plant", "kelp"].into_iter().enumerate() {
        put(&mut b, [0, y as i32, 3], block);
    }
    put(&mut b, [2, 1, 3], "creeper_head[rotation=11]");
    let i = b.place([4, 2, 3]).unwrap();
    b.cells[i] = NONE;
    b.offset = [-2, 0, 7];
    b.name = "Room".into();
    b.author = "Flint".into();
    b.entities.push(([1.5, 1.0, 2.5], nbt("{id:\"minecraft:cow\",Rotation:[90.0f,0.0f]}")));
    b.entities
        .push(([4.5, 1.5, 2.03125], nbt("{id:\"minecraft:item_frame\",Facing:3b,block_pos:[I;4,1,2],Item:{id:\"minecraft:clock\",count:1},ItemRotation:2b}")));
    b
}

fn same(a: &Building, b: &Building) {
    assert_eq!(a.size, b.size);
    for i in 0..a.cells.len() {
        assert_eq!(named(a.cells[i]), named(b.cells[i]), "at {:?}", a.position(i));
    }
    assert!(b.unknown.is_empty(), "{:?}", b.unknown);
}

/// What is written is read back as it was, in every format, and each is told by itself.
#[test]
fn every_format_there_and_back() {
    let room = room();
    for (format, told) in [(Format::Structure, "nbt"), (Format::Schematic, "schem"), (Format::Litematic, "litematic")] {
        let (b, kind) = read(&write(&room, format)).unwrap();
        assert_eq!(kind, told);
        same(&room, &b);
        assert_eq!(b.data, room.data, "{told}");
        assert_eq!(b.entities.len(), 2, "{told}");
        assert_eq!(b.entities[0].0, [1.5, 1.0, 2.5]);
        assert_eq!(b.entities[0].1.str("id"), Some("minecraft:cow"));
        if format == Format::Schematic {
            assert_eq!((b.offset, b.name.as_str(), b.author.as_str()), ([-2, 0, 7], "Room", "Flint"));
        }
    }
}

/// Bedrock's format knows less of some blocks and keeps much beside them: all of it comes back.
#[test]
fn bedrocks_structures() {
    let room = room();
    let (b, kind) = read(&write(&room, Format::Bedrock)).unwrap();
    assert_eq!(kind, "mcstructure");
    same(&room, &b);
    let held = |at: [i32; 3]| b.data.get(&(b.place(at).unwrap() as u32)).unwrap_or_else(|| panic!("nothing at {at:?}"));
    let items = held([3, 1, 0]).list("Items").unwrap();
    let item = |i: usize| items[i].as_compound().unwrap();
    assert_eq!((item(0).str("id"), item(0).int("count"), item(0).int("Slot")), (Some("minecraft:bread"), Some(5), Some(3)));
    assert_eq!(item(1).compound("components").and_then(|c| c.int("minecraft:damage")), Some(7));
    let front = held([0, 1, 1]).compound("front_text").unwrap();
    assert_eq!((front.list("messages").unwrap()[1].as_str(), front.str("color"), front.int("has_glowing_text")), (Some("Two"), Some("red"), Some(1)));
    assert_eq!(held([0, 1, 1]).int("is_waxed"), Some(1));
    assert_eq!(held([0, 1, 2]).get("patterns"), nbt("{patterns:[{pattern:\"minecraft:creeper\",color:\"yellow\"}]}").get("patterns"));
    let of = |id: &str| b.entities.iter().find(|e| e.1.str("id") == Some(id)).unwrap_or_else(|| panic!("no {id}"));
    assert_eq!(of("minecraft:cow").0, [1.5, 1.0, 2.5]);
    let frame = of("minecraft:item_frame");
    assert_eq!((frame.0, frame.1.int("Facing"), frame.1.int("ItemRotation")), ([4.5, 1.5, 2.03125], Some(3), Some(2)));
    assert_eq!(frame.1.compound("Item").unwrap().str("id"), Some("minecraft:clock"));
}

/// Blocks as older Bedrock versions called them.
#[test]
fn an_old_structure_of_bedrock() {
    let c = nbt(
        "{format_version:1,size:[3,1,1],structure_world_origin:[10,64,10],structure:{block_indices:[[0,1,2],[-1,-1,3]],entities:[],palette:{default:{block_palette:[\
         {name:\"minecraft:wool\",states:{color:\"red\"},version:17879555},{name:\"minecraft:planks\",states:{wood_type:\"birch\"},version:17879555},\
         {name:\"minecraft:fence\",states:{wood_type:\"oak\"},version:17879555},{name:\"minecraft:water\",states:{liquid_depth:0},version:17879555}],block_position_data:{}}}}}",
    );
    let mut raw = Vec::new();
    crate::bedrock::le::write_root(&c, &mut raw);
    let (b, _) = read(&raw).unwrap();
    assert_eq!(
        b.cells.iter().map(|&s| named(s)).collect::<Vec<_>>(),
        ["red_wool", "birch_planks", "oak_fence[east=false,north=false,south=false,waterlogged=true,west=true]"]
    );
}

/// Jigsaw blocks of Bedrock's say what they become as Java does. A state that does not fit counts for nothing, and what is no block is air.
#[test]
fn jigsaw_blocks_of_bedrock() {
    let becomes = |text: &str| {
        let c = nbt(&format!(
            "{{format_version:1,size:[1,1,1],structure_world_origin:[0,0,0],structure:{{block_indices:[[0],[-1]],entities:[],palette:{{default:{{block_palette:[\
             {{name:\"minecraft:jigsaw\",states:{{facing_direction:5,rotation:0}},version:18168865}}],block_position_data:{{\"0\":{{block_entity_data:{{id:\"JigsawBlock\",\
             name:\"a:in\",target:\"\",target_pool:\"a:pool\",final_state:'{text}',joint:\"rollable\",placement_priority:2,selection_priority:1}}}}}}}}}}}}}}"
        ));
        let mut raw = Vec::new();
        crate::bedrock::le::write_root(&c, &mut raw);
        let (b, _) = read(&raw).unwrap();
        assert_eq!(named(b.cells[0]), "jigsaw[orientation=east_up]");
        let t = b.template();
        let data = t.palettes[0].get(0).unwrap().nbt.unwrap();
        let text = |k: &str| data.str(k).unwrap_or("?").to_string();
        assert_eq!([text("name"), text("target"), text("pool"), text("joint")], ["a:in", "minecraft:empty", "a:pool", "rollable"]);
        assert_eq!((data.int("placement_priority"), data.int("selection_priority")), (Some(2), Some(1)));
        text("final_state")
    };
    assert_eq!(becomes("minecraft:quartz_pillar[axis=x]"), "minecraft:quartz_pillar[axis=x]");
    assert_eq!(becomes("birch_planks"), "minecraft:birch_planks");
    // (One that only Bedrock calls so.)
    assert_eq!(becomes("minecraft:grass_path"), "minecraft:dirt_path");
    assert!(becomes("minecraft:oak_stairs[\"weirdo_direction\"=2,half=top]").contains("facing=north,half=top"));
    assert_eq!(becomes("minecraft:no_such_block"), "minecraft:air");
}

/// A schematic of WorldEdit's for 1.13, whose names have changed since, with a chest of then.
#[test]
fn a_schematic_of_1_13() {
    let c = nbt(
        "{Version:2,DataVersion:1631,Width:4s,Height:1s,Length:1s,Offset:[I;100,64,200],Metadata:{WEOffsetX:-1,WEOffsetY:0,WEOffsetZ:-3},PaletteMax:4,\
         Palette:{\"minecraft:sign[rotation=2,waterlogged=false]\":0,\"minecraft:cobblestone_wall[east=true,north=false,south=false,up=true,waterlogged=false,west=false]\":1,\
         \"minecraft:chest[facing=north,type=single,waterlogged=false]\":2,\"mods:lamp[lit=true]\":3},BlockData:[B;0b,1b,2b,3b],\
         BlockEntities:[{Id:\"minecraft:sign\",Pos:[I;0,0,0],Text1:'{\"text\":\"Hello\"}',Text2:'{\"text\":\"\"}',Text3:'{\"text\":\"\"}',Text4:'{\"text\":\"\"}'},\
         {Id:\"minecraft:chest\",Pos:[I;2,0,0],Items:[{Slot:0b,id:\"minecraft:rose_red\",Count:3b},{Slot:1b,id:\"minecraft:diamond_sword\",Count:1b,tag:{Damage:5,Enchantments:[{id:\"minecraft:sharpness\",lvl:2s}]}}]}],\
         Entities:[{Id:\"minecraft:painting\",Pos:[101.0d,64.5d,200.03125d],Motive:\"minecraft:kebab\",Facing:0b,TileX:101,TileY:64,TileZ:200}]}",
    );
    let (b, kind) = read(&file(&c)).unwrap();
    assert_eq!((kind, b.offset), ("schem", [-1, 0, -3]));
    assert_eq!(
        b.cells.iter().map(|&s| named(s)).collect::<Vec<_>>()[..2],
        ["oak_sign[rotation=2,waterlogged=false]", "cobblestone_wall[east=low,north=none,south=none,up=true,waterlogged=false,west=none]"]
    );
    assert_eq!((b.cells[3], b.unknown.clone()), (NONE, BTreeMap::from([("mods:lamp".to_string(), 1)])));
    let sign = &b.data[&0];
    assert_eq!(sign.compound("front_text").and_then(|t| t.list("messages")).map(|m| crate::text::Text(m[0].clone()).to_plain()), Some("Hello".into()));
    let items = b.data[&2].list("Items").unwrap();
    let item = |i: usize| crate::game::item::ItemStack::from_nbt(items[i].as_compound().unwrap());
    assert_eq!((item(0).info().name, item(0).count), ("red_dye", 3));
    assert_eq!((item(1).info().name, item(1).component("damage").and_then(Tag::as_i64)), ("diamond_sword", Some(5)));
    assert!(item(1).component("enchantments").is_some());
    let picture = &b.entities[0];
    assert_eq!((picture.0, picture.1.str("variant"), picture.1.int("facing")), ([1.0, 0.5, 0.03125], Some("minecraft:kebab"), Some(0)));
}

/// Numbers: what stands beside a block tells what it is, and blocks reach for each other again.
#[test]
fn a_schematic_of_before_1_13() {
    // A row of 12: two fences, a bed, two chests, a head, a banner, a pot, stone, a number nobody knows.
    let blocks = [85, 85, 26, 26, 54, 54, 144, 176, 140, 1, 200u8.wrapping_add(100), 35];
    let data = [0, 0, 3, 11, 2, 2, 1, 4, 0, 5, 0, 14];
    let numbers = |v: &[u8]| Tag::ByteArray(v.to_vec());
    let mut c = nbt("{Width:12s,Height:1s,Length:1s,Materials:\"Alpha\",Entities:[],TileEntities:[\
         {id:\"minecraft:bed\",x:2,y:0,z:0,color:5},{id:\"minecraft:bed\",x:3,y:0,z:0,color:5},\
         {id:\"minecraft:chest\",x:4,y:0,z:0,Items:[{Slot:0b,id:\"minecraft:wool\",Damage:14s,Count:2b},{Slot:1b,id:\"minecraft:iron_pickaxe\",Damage:9s,Count:1b,tag:{ench:[{id:32s,lvl:3s}],display:{Name:\"Old \\\"one\\\"\"}}},{Slot:2b,id:263s,Damage:1s,Count:4b}]},\
         {id:\"minecraft:skull\",x:6,y:0,z:0,SkullType:3b,Rot:4b,Owner:{Id:\"069a79f4-44e9-4726-a5be-fca90e38aaf5\",Name:\"Notch\"}},\
         {id:\"minecraft:banner\",x:7,y:0,z:0,Base:1,Patterns:[{Pattern:\"cre\",Color:11}]},\
         {id:\"minecraft:flower_pot\",x:8,y:0,z:0,Item:\"minecraft:red_flower\",Data:1}]}");
    c.insert("Blocks", numbers(&blocks));
    c.insert("Data", numbers(&data));
    // The eleventh is 300: its high bits are kept apart.
    c.insert("AddBlocks", numbers(&[0, 0, 0, 0, 0, 1]));
    let (b, kind) = read(&file(&c)).unwrap();
    assert_eq!(kind, "schematic");
    let is: Vec<String> = b.cells.iter().map(|&s| named(s)).collect();
    assert_eq!(is[0], "oak_fence[east=true,north=false,south=false,waterlogged=false,west=false]");
    assert!(is[2].starts_with("lime_bed[facing=east") && is[3].contains("part=head"), "{} {}", is[2], is[3]);
    // They look north: the left one has the other to its right, which is east.
    assert_eq!((&is[4][..], &is[5][..]), ("chest[facing=north,type=left,waterlogged=false]", "chest[facing=north,type=right,waterlogged=false]"));
    assert!(is[6].starts_with("player_head[") && is[6].contains("rotation=4"), "{}", is[6]);
    assert_eq!((&is[7][..], &is[8][..], &is[9][..], &is[10][..], &is[11][..]), ("red_banner[rotation=4]", "potted_blue_orchid", "andesite", "-", "red_wool"));
    assert_eq!(b.unknown, BTreeMap::from([("number 300:0".to_string(), 1)]));
    let items = b.data[&4].list("Items").unwrap();
    let item = |i: usize| crate::game::item::ItemStack::from_nbt(items[i].as_compound().unwrap());
    assert_eq!((item(0).info().name, item(0).count, item(1).info().name, item(2).info().name), ("red_wool", 2, "iron_pickaxe", "charcoal"));
    assert_eq!(item(1).component("damage").and_then(Tag::as_i64), Some(9));
    assert_eq!(item(1).component("custom_name").map(|t| crate::text::Text(t.clone()).to_plain()), Some("Old \"one\"".into()));
    assert!(item(1).component("enchantments").and_then(Tag::as_compound).is_some_and(|c| c.int("minecraft:efficiency") == Some(3)));
    assert_eq!(b.data[&6].compound("profile").and_then(|p| p.str("name")), Some("Notch"));
    assert_eq!(b.data[&7].get("patterns"), nbt("{p:[{pattern:\"minecraft:creeper\",color:\"yellow\"}]}").get("p"));
}

/// Files that are none, or that end too soon, are told and nothing breaks.
#[test]
fn broken_files() {
    assert!(read(b"").is_err() && read(b"hello").is_err() && read(&[10, 0, 0, 0]).is_err());
    for format in [Format::Structure, Format::Schematic, Format::Litematic, Format::Bedrock] {
        let whole = unpacked(&write(&room(), format)).unwrap();
        let mut dice = fastrand::Rng::with_seed(7);
        for _ in 0..100 {
            let mut f = whole.clone();
            for _ in 0..dice.usize(1..6) {
                let i = dice.usize(..f.len());
                f[i] = dice.u8(..);
            }
            if dice.bool() {
                f.truncate(dice.usize(..f.len()));
            }
            let _ = read(&f);
        }
    }
    let c = nbt("{Version:2,DataVersion:3000,Width:30000s,Height:30000s,Length:30000s,Palette:{},BlockData:[B;]}");
    assert!(read(&file(&c)).unwrap_err().contains("too many"));
}

/// Every state there is comes back from each of Java's formats, and from Bedrock's what Bedrock knows.
#[test]
fn every_block_there_and_back() {
    let all: Vec<u16> = (0..registry().vanilla_states as u16).filter(|&s| registry().block_of(s).name != "structure_void").collect();
    let mut b = empty([all.len().div_ceil(64) as u32, 8, 8]).unwrap();
    b.cells[..all.len()].copy_from_slice(&all);
    for format in [Format::Structure, Format::Schematic, Format::Litematic] {
        let (r, _) = read(&write(&b, format)).unwrap();
        assert!(r.cells == b.cells, "{format:?}");
    }
    let (r, _) = read(&write(&b, Format::Bedrock)).unwrap();
    // Those that Bedrock does not have at all.
    let mut lost: Vec<&str> = r.cells.iter().zip(&b.cells).filter(|(r, b)| **r == NONE && **b != NONE).map(|(_, b)| registry().block_of(*b).name).collect();
    lost.dedup();
    assert_eq!(lost, ["test_block", "test_instance_block"]);
    let mut other: Vec<(&str, &str)> = r
        .cells
        .iter()
        .zip(&b.cells)
        .filter(|(r, b)| **r != NONE && registry().block_index(**r) != registry().block_index(**b))
        .map(|(r, b)| (registry().block_of(*b).name, registry().block_of(*r).name))
        .collect();
    other.sort_unstable();
    other.dedup();
    // One and the same there; what is inside a tall plant shows by what is beside it (`settle`).
    assert_eq!(
        other,
        [
            ("cave_air", "air"),
            ("cave_vines_plant", "cave_vines"),
            ("kelp_plant", "kelp"),
            ("twisting_vines_plant", "twisting_vines"),
            ("void_air", "air"),
            ("weeping_vines_plant", "weeping_vines")
        ]
    );
}

/// Blocks of plugins keep their names and what they are like.
#[test]
fn a_plugins_blocks_there_and_back() {
    let _content = crate::plugin::content::tests::with_test_blocks();
    let all: Vec<u16> =
        (registry().vanilla_states..registry().state_count()).map(|s| s as u16).filter(|&s| registry().block_of(s).name.starts_with("flint_test:")).collect();
    assert!(all.len() > 40);
    let mut b = empty([all.len().div_ceil(16) as u32, 4, 4]).unwrap();
    b.cells[..all.len()].copy_from_slice(&all);
    for format in [Format::Structure, Format::Schematic, Format::Litematic, Format::Bedrock] {
        let (r, _) = read(&write(&b, format)).unwrap();
        // Bedrock is not told all of a block (whether a door has power): as much of it comes back.
        let same =
            |a: u16, b: u16| a == b || format == Format::Bedrock && b != NONE && crate::data::bedrock_states::named(a) == crate::data::bedrock_states::named(b);
        let other: Vec<(String, String)> = b.cells.iter().zip(&r.cells).filter(|(b, r)| !same(**b, **r)).map(|(b, r)| (named(*b), named(*r))).collect();
        assert!(other.is_empty(), "{format:?}: {} of {}: {:?}", other.len(), all.len(), &other[..other.len().min(12)]);
    }
}
