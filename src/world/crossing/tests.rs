//! A small Bedrock world written by hand, and what becomes of it.

use super::*;
use crate::bedrock::le;
use crate::command::snbt;
use crate::data::blocks::registry;
use crate::data::{bedrock_states, generated::WATER};
use crate::game::player;
use crate::nbt::{Compound, Tag};
use crate::world::chunk::Chunk;
use crate::world::dim::Dim;
use crate::world::region::RegionStore;
use leveldb::Maker;

pub fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flint-crossing-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn nbt(s: &str) -> Compound {
    match snbt::parse_str(s).unwrap() {
        Tag::Compound(c) => c,
        _ => panic!("{s}"),
    }
}

fn bytes(c: &Compound) -> Vec<u8> {
    let mut out = Vec::new();
    le::write_root(c, &mut out);
    out
}

fn state(s: &str) -> u16 {
    {
    let (name, props) = s.trim_end_matches(']').split_once('[').unwrap_or((s, ""));
    let props: Vec<(&str, &str)> = props.split(',').filter_map(|p| p.split_once('=')).collect();
    registry().state(name, |k| props.iter().find(|p| p.0 == k).map(|p| p.1)).unwrap()
}
}

/// A section whose blocks `at` tells, by x, y and z. Eight bits for each, and water in a layer of its own.
fn section(y: i8, at: impl Fn(usize, usize, usize) -> u16) -> Vec<u8> {
    let mut out = vec![9, 2, y as u8];
    for water in [false, true] {
        let mut kinds: Vec<u16> = Vec::new();
        out.push(8 << 1);
        for i in 0..4096 {
            let s = at(i >> 8, i & 15, i >> 4 & 15);
            let s = if water { if crate::world::encode::bedrock_water_layer(s) { WATER } else { 0 } } else { s };
            let n = kinds.iter().position(|k| *k == s).unwrap_or_else(|| {
                kinds.push(s);
                kinds.len() - 1
            });
            out.push(n as u8);
        }
        out.extend((kinds.len() as u32).to_le_bytes());
        kinds.iter().for_each(|k| out.extend(bytes(&bedrock_states::named(*k).unwrap())));
    }
    out
}

pub fn chunk_of(world: &Path, dim: Dim, x: i32, z: i32) -> (Compound, Chunk) {
    let raw = RegionStore::new(dim.folder(world).join("region")).read_raw(x, z).unwrap().unwrap().unpack().unwrap();
    let c = crate::nbt::read_root(&raw).unwrap();
    let chunk = Chunk::from_nbt_in(&c, dim).unwrap();
    (c, chunk)
}

pub fn lives_in(world: &Path, dim: Dim, x: i32, z: i32) -> Vec<Compound> {
    let Some(raw) = RegionStore::new(dim.folder(world).join("entities")).read_raw(x, z).unwrap() else { return Vec::new() };
    let c = crate::nbt::read_root(&raw.unpack().unwrap()).unwrap();
    c.list("Entities").unwrap().iter().map(|t| t.as_compound().unwrap().clone()).collect()
}

pub const FRIEND: &str = "8f0c2a52-6c0f-3b7e-9a54-1f2e3d4c5b6a";

/// Writes the world: a chunk at 2, -3 with a neighbour, one in the Nether, two players.
pub fn write(dir: &Path) {
    let level = nbt("{RandomSeed:-77L,LevelName:'Our place',Generator:1,SpawnX:40,SpawnY:70,SpawnZ:-40,Time:13000L,currentTick:99000L,Difficulty:3,GameType:0,\
        rainLevel:1.0f,rainTime:500,lightningLevel:0.0f,lightningTime:9000,keepinventory:1b,randomtickspeed:2,dofiretick:0b}");
    let raw = bytes(&level);
    std::fs::write(dir.join("level.dat"), [&10u32.to_le_bytes()[..], &(raw.len() as u32).to_le_bytes(), &raw].concat()).unwrap();
    let m = Maker::new(&dir.join("db")).unwrap();
    let here = Spot { dim: Dim::Overworld, x: 2, z: -3 };
    let put = |k: Vec<u8>, v: Vec<u8>| m.put(k, v).unwrap();
    let [stone, chest, fence, bed_foot, bed_head, wet] =
        ["stone", "chest[facing=north]", "oak_fence", "red_bed[part=foot,facing=south]", "red_bed[part=head,facing=south]", "oak_slab[type=bottom,waterlogged=true]"].map(state);
    let (log, leaves) = (state("oak_log"), state("oak_leaves"));
    // The section from 64 up: a floor, and things on it. The one from -64: a bottom of stone.
    let things = move |x: usize, y: usize, z: usize| match (x, y, z) {
        (_, 0, _) => stone,
        (1, 1, 2) => chest,
        (15, 1, 5) | (14, 1, 5) => fence,
        (4, 1, 4) => bed_foot,
        (4, 1, 5) => bed_head,
        (6, 1, 6) => wet,
        (9, 1, 9) => log,
        (10, 1, 9) | (11, 1, 9) => leaves,
        _ => 0,
    };
    put(here.section_key(4), section(4, things));
    put(here.section_key(-4), section(-4, |_, y, _| if y == 0 { stone } else { 0 }));
    put(here.key(tag::VERSION), vec![41]);
    put(here.key(tag::FINALIZED), 2u32.to_le_bytes().to_vec());
    let deep = 64 - 3 * 16;
    assert_eq!(deep, 16);
    let actors = [
        "{id:'Chest',x:33,y:65,z:-46,Items:[{Slot:4b,Name:'minecraft:diamond',Count:3b,Damage:0s,WasPickedUp:0b},\
            {Slot:5b,Name:'minecraft:filled_map',Count:1b,Damage:0s,WasPickedUp:0b,tag:{map_uuid:-4294967295L}}]}",
        "{id:'Bed',x:36,y:65,z:-44,color:11b}",
        "{id:'Bed',x:36,y:65,z:-43,color:11b}",
    ];
    put(here.key(tag::BLOCK_ACTORS), actors.iter().flat_map(|a| bytes(&nbt(a))).collect());
    // The biome of all: a desert (2). Each section says so by one entry of its own.
    let mut biomes = vec![0; 512];
    biomes.extend([1, 2, 0, 0, 0]);
    biomes.extend([0xff; 24]);
    put(here.key(tag::DATA_3D), biomes);
    let beside = Spot { x: 3, ..here };
    put(beside.section_key(4), section(4, move |x, y, z| if (x, y, z) == (0, 1, 5) { fence } else { 0 }));
    // Only begun.
    let begun = Spot { x: 4, ..here };
    put(begun.section_key(4), section(4, move |_, _, _| stone));
    put(begun.key(tag::FINALIZED), 1u32.to_le_bytes().to_vec());
    let nether = Spot { dim: Dim::Nether, x: 0, z: 0 };
    let bricks = state("nether_bricks");
    put(nether.section_key(3), section(3, move |_, y, _| if y == 2 { bricks } else { 0 }));
    let mut fortress = 1u32.to_le_bytes().to_vec();
    [0i32, 48, 0, 15, 60, 15].iter().for_each(|v| fortress.extend(v.to_le_bytes()));
    fortress.push(1);
    put(nether.key(tag::SPAWNERS), fortress);
    // A pig with a rider, a dog of the friend's, a cow on a lead.
    let mobs = [
        "{identifier:'minecraft:pig',UniqueID:-10L,Pos:[40.5f,65.0f,-40.5f],Rotation:[90.0f,0.0f],Saddled:1b,LinksTag:[{entityID:-11L,linkID:0}],Attributes:[{Name:'minecraft:health',Current:7.0f,Max:10.0f}]}",
        "{identifier:'minecraft:zombie',UniqueID:-11L,Pos:[40.5f,66.0f,-40.5f],Rotation:[90.0f,0.0f],IsBaby:1b}",
        "{identifier:'minecraft:wolf',UniqueID:-12L,Pos:[42.5f,65.0f,-40.5f],Rotation:[0.0f,0.0f],IsTamed:1b,OwnerNew:-500L,Sitting:1b}",
        "{identifier:'minecraft:cow',UniqueID:-13L,Pos:[47.5f,65.0f,-42.5f],Rotation:[0.0f,0.0f],LeasherID:-14L}",
        "{identifier:'minecraft:leash_knot',UniqueID:-14L,Pos:[47.5f,65.25f,-42.5f]}",
        "{identifier:'minecraft:npc',UniqueID:-15L,Pos:[47.5f,65.25f,-42.5f]}",
    ];
    let mut ids = Vec::new();
    for (i, e) in mobs.iter().enumerate() {
        let id = (i as u64 + 1).to_be_bytes();
        put([&b"actorprefix"[..], &id].concat(), bytes(&nbt(e)));
        ids.extend(id);
    }
    put(here.digest(), ids);
    let body = |id: i64, thing: &str| {
        format!(
            "{{UniqueID:{id}L,Pos:[1.5f,66.62f,-3.5f],Rotation:[10.0f,20.0f],DimensionId:0,PlayerGameMode:5,PlayerLevel:12,PlayerLevelProgress:0.5f,SelectedInventorySlot:3,\
            Attributes:[{{Name:'minecraft:health',Current:11.0f}},{{Name:'minecraft:player.hunger',Current:15.0f}}],\
            Inventory:[{{Slot:9b,Name:'minecraft:{thing}',Count:2b,Damage:0s}}],Armor:[{{Name:'minecraft:iron_helmet',Count:1b,Damage:5s,tag:{{Damage:5}}}}],\
            EnderChestInventory:[],SpawnX:36,SpawnY:65,SpawnZ:-44,SpawnDimension:0}}"
        )
    };
    put(b"player_server_aaaa".to_vec(), bytes(&nbt(&body(-500, "apple"))));
    put(format!("player_{FRIEND}").into_bytes(), bytes(&nbt(&format!("{{MsaId:'{FRIEND}',ServerId:'player_server_aaaa'}}"))));
    put(people::ALONE.to_vec(), bytes(&nbt(&body(-501, "bread"))));
    let mut map = nbt("{mapId:-4294967295L,dimension:0b,xCenter:64,zCenter:-64,scale:1b,mapLocked:1b}");
    map.insert("colors", Tag::ByteArray([127, 178, 56, 255].repeat(128 * 128)));
    put(b"map_-4294967295".to_vec(), bytes(&map));
    m.finish().unwrap();
}

#[test]
fn a_bedrock_world_becomes_a_world_here() {
    crate::vanilla::ensure().unwrap();
    let dir = folder("world");
    let (from, to) = (dir.join("theirs"), dir.join("ours"));
    std::fs::create_dir(&from).unwrap();
    write(&from);
    let was = state_of(&from);
    let news = take(&from, &to, None).unwrap();
    assert_eq!(was, state_of(&from), "the world itself stays as it is");
    assert_eq!((news.chunks, news.players, news.maps, news.unfinished, news.broken, news.too_old), (3, 2, 1, 1, 0, 0), "{news:?}");
    assert!(news.unknown.is_empty(), "{news:?}");
    assert_eq!(news.left.keys().collect::<Vec<_>>(), ["minecraft:npc"]);

    // The land.
    let (saved, c) = chunk_of(&to, Dim::Overworld, 2, -3);
    let at = |x: i32, y: i32, z: i32| crate::game::sim::state_string(c.at(x, y, z));
    assert_eq!(at(0, 64, 0), "minecraft:stone");
    assert_eq!(at(0, -64, 0), "minecraft:stone");
    assert_eq!(at(0, -63, 0), "minecraft:air");
    assert!(at(4, 65, 4).starts_with("minecraft:blue_bed[") && at(4, 65, 5).contains("part=head"), "{}", at(4, 65, 4));
    assert!(at(15, 65, 5).contains("east=true") && at(15, 65, 5).contains("west=true"), "joined over the chunk's edge: {}", at(15, 65, 5));
    assert!(at(6, 65, 6).contains("waterlogged=true"));
    assert!(at(10, 65, 9).contains("distance=1") && at(11, 65, 9).contains("distance=2"), "{} {}", at(10, 65, 9), at(11, 65, 9));
    assert_eq!(registry().biomes[c.biome(3, 64, 3) as usize].0, "desert");
    assert_eq!(registry().biomes[c.biome(3, 200, 3) as usize].0, "desert");
    assert!(saved.compound("blending_data").is_some());
    let chest = saved.list("block_entities").unwrap().iter().map(|t| t.as_compound().unwrap()).find(|c| c.str("id") == Some("minecraft:chest")).unwrap();
    assert_eq!([chest.int("x"), chest.int("y"), chest.int("z")], [Some(33), Some(65), Some(-46)]);
    let items: Vec<_> = chest.list("Items").unwrap().iter().map(|t| t.as_compound().unwrap()).collect();
    assert_eq!((items[0].int("Slot"), items[0].str("id"), items[0].int("count")), (Some(4), Some("minecraft:diamond"), Some(3)));
    assert_eq!(items[1].compound("components").unwrap().int("minecraft:map_id"), Some(0));

    // The Nether, and where a fortress is.
    let (saved, c) = chunk_of(&to, Dim::Nether, 0, 0);
    assert_eq!(crate::game::sim::state_string(c.at(3, 50, 3)), "minecraft:nether_bricks");
    assert_eq!(sites_of(&saved), [[0, 48, 0, 15, 60, 15]]);

    // Who lives there.
    let all = lives_in(&to, Dim::Overworld, 2, -3);
    let one = |id: &str| all.iter().find(|e| e.str("id") == Some(id)).unwrap_or_else(|| panic!("no {id}: {all:?}"));
    let pig = one("minecraft:pig");
    assert_eq!(pig.float("Health"), Some(7.0));
    let rider = pig.list("Passengers").unwrap()[0].as_compound().unwrap();
    assert!(rider.str("id") == Some("minecraft:zombie") && rider.flag("IsBaby"), "{rider:?}");
    let wolf = one("minecraft:wolf");
    let friend = Uuid::parse_str(FRIEND).unwrap();
    assert_eq!(wolf.get("Owner"), Some(&chunks::ints(friend)));
    assert!(wolf.flag("Sitting"));
    assert_eq!(one("minecraft:cow").get("leash"), Some(&Tag::IntArray(vec![47, 65, -43])));
    assert_eq!(all.len(), 3);

    // The friend, and who was alone.
    let p = player::read_file(&player::data_path(&to, &friend)).unwrap();
    let have = |p: &Compound| p.list("Inventory").unwrap()[0].as_compound().unwrap().clone();
    assert_eq!((have(&p).str("id"), have(&p).int("Slot")), (Some("minecraft:apple"), Some(9)));
    assert_eq!((p.int("XpLevel"), p.int("foodLevel"), p.float("Health"), p.int("playerGameType")), (Some(12), Some(15), Some(11.0), Some(0)));
    assert_eq!(p.compound("equipment").unwrap().compound("head").unwrap().str("id"), Some("minecraft:iron_helmet"));
    assert_eq!(p.compound("respawn").unwrap().get("pos"), Some(&Tag::IntArray(vec![36, 65, -44])));
    assert!((p.list("Pos").unwrap()[1].as_f64().unwrap() - 65.0).abs() < 1e-3);
    assert!(claim(&to, "Steve", false).is_none(), "no operator");
    let alone = claim(&to, "Steve", true).unwrap();
    assert_eq!(have(&alone).str("id"), Some("minecraft:bread"));
    assert!(claim(&to, "Steve", true).is_none(), "only once");

    // The world itself.
    let level = crate::world::read_gzip_nbt(&to.join("level.dat")).unwrap();
    let d = level.compound("Data").unwrap();
    assert_eq!((d.str("LevelName"), d.long("Time")), (Some("Our place"), Some(99000)));
    assert_eq!(d.compound("spawn").unwrap().get("pos"), Some(&Tag::IntArray(vec![40, 70, -40])));
    assert_eq!(d.compound("difficulty_settings").unwrap().str("difficulty"), Some("hard"));
    let made = crate::world::read_gzip_nbt(&to.join("data/minecraft/world_gen_settings.dat")).unwrap();
    assert_eq!(made.compound("data").unwrap().long("seed"), Some(-77));
    let rules = crate::game::rules::Rules::load(&to);
    assert_eq!([rules.get("keep_inventory"), rules.get("random_tick_speed"), rules.get("fire_spread_radius_around_player")], [1, 6, 0]);
    let time = crate::game::time::Time::load(&to);
    assert!(time.day_time() == 13000 && time.weather.raining && time.weather.rain_time == 500);
    let map = player::read_file(&to.join("data/minecraft/maps/0.dat")).and_then(|c| crate::game::map::MapData::load(&c)).unwrap();
    assert!(map.locked && map.colors[0] >> 2 == 1, "grass: {}", map.colors[0]);

    // Nothing is written over.
    assert!(take(&from, &to, None).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

fn state_of(world: &Path) -> Vec<(std::ffi::OsString, u64, Option<SystemTime>)> {
    [super::state(world).unwrap(), super::state(&world.join("db")).unwrap()].concat()
}

fn sites_of(chunk: &Compound) -> Vec<[i32; 6]> {
    crate::world::sites::starts(chunk).unwrap().compound("minecraft:fortress").map(crate::world::sites::pieces_of).unwrap()
}

#[test]
fn a_bedrock_world_in_the_servers_place_is_kept() {
    crate::vanilla::ensure().unwrap();
    let dir = folder("start");
    let world = dir.join("world");
    std::fs::create_dir(&world).unwrap();
    write(&world);
    shell::at_start(&world).unwrap();
    assert!(world.join("dimensions/minecraft/overworld/region/r.0.-1.mca").exists());
    assert!(is_bedrock(&dir.join("world_bedrock")) && !is_bedrock(&world));
    // The next start has nothing to do.
    shell::at_start(&world).unwrap();
    // Whoever takes the new one away wants another, not this one once more.
    std::fs::remove_dir_all(&world).unwrap();
    shell::at_start(&world).unwrap();
    assert!(!world.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_superflat_world_keeps_its_layers() {
    let old = nbt(r#"{Generator:2,RandomSeed:5L,FlatWorldLayers:'{"biome_id":1,"block_layers":[{"block_name":"minecraft:bedrock","count":1},{"block_name":"minecraft:grass","count":3}],"encoding_version":6}'}"#);
    let mut news = Vec::new();
    let g = level::options(&old, &mut news).generator_settings.unwrap();
    let layers: Vec<_> = g["layers"].as_array().unwrap().iter().map(|l| (l["block"].as_str().unwrap().to_string(), l["height"].as_u64().unwrap())).collect();
    assert_eq!(layers, [("minecraft:air".into(), 64), ("minecraft:bedrock".into(), 1), ("minecraft:grass_block".into(), 3)]);
    assert!(news.is_empty());
}

#[test]
fn the_command_line() {
    let of = |l: &str| shell::take_args(&mut l.split(' ').map(String::from).collect());
    assert!(of("flint flint.toml").is_none());
    assert!(of("flint --import").unwrap().is_err());
    assert!(of("flint --import a.mcworld --owner").unwrap().is_err());
    let mut args: Vec<String> = "flint my.toml --import a.mcworld --to b --owner Steve".split(' ').map(String::from).collect();
    shell::take_args(&mut args).unwrap().unwrap();
    assert_eq!(args, ["flint", "my.toml"]);
}

/// `FLINT_BEDROCK_WORLD=folder cargo test … -- --ignored a_world_from_elsewhere`: takes that world over and says
/// what came of it. A file `folder.txt` says which blocks another program put there: `x y z name map[key:value …]`.
#[test]
#[ignore]
fn a_world_from_elsewhere() {
    crate::vanilla::ensure().unwrap();
    let from = PathBuf::from(std::env::var("FLINT_BEDROCK_WORLD").unwrap());
    let dir = folder("elsewhere");
    let to = dir.join("world");
    let started = Instant::now();
    let news = take(&from, &to, None).unwrap();
    println!("{:?}\n{}", started.elapsed(), news.lines().join("\n"));
    let Ok(list) = std::fs::read_to_string(from.with_extension("txt")) else { return };
    let mut chunks = HashMap::new();
    let (mut good, mut bad) = (0, BTreeMap::<String, u32>::new());
    for l in list.lines() {
        let mut parts = l.splitn(5, ' ');
        let mut int = || parts.next().unwrap().parse::<i32>().unwrap();
        let [x, y, z] = [int(), int(), int()];
        let (name, props) = (parts.next().unwrap(), parts.next().unwrap());
        let mut states = Compound::new();
        for p in props.trim_start_matches("map[").trim_end_matches(']').split(' ').filter(|p| !p.is_empty()) {
            let (k, v) = p.rsplit_once(':').unwrap();
            states.insert(k, v.parse().map_or_else(|_| Tag::String(v.replace("true", "1").replace("false", "0")), Tag::Int));
        }
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("states", Tag::Compound(states));
        let z = z + 5 * 16;
        let c2 = chunks.entry((x >> 4, z >> 4)).or_insert_with(|| chunk_of(&to, Dim::Overworld, x >> 4, z >> 4).1);
        let is = registry().block_of(c2.at(x & 15, y, z & 15)).name;
        match crate::world::building::bedrock::state(&c) {
            Ok(s) if registry().block_of(s).name == is => good += 1,
            Ok(s) => *bad.entry(format!("{name}: {is} and not {}", registry().block_of(s).name)).or_default() += 1,
            Err(_) => *bad.entry(format!("{name}: nothing here")).or_default() += 1,
        }
    }
    println!("{good} blocks are as they were; {} kinds are not: {bad:#?}", bad.len());
}
