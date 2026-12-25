//! The upgrade against vanilla's own.

use super::*;
use std::collections::BTreeMap;
use std::io::Read;

/// Where two tags differ, by the path to the place.
fn differ(ours: &Tag, theirs: &Tag, path: String, out: &mut Vec<(String, String)>) {
    let show = |t: Option<&Tag>| t.map_or("nothing".into(), |t| format!("{t:?}").chars().take(200).collect::<String>());
    match (ours, theirs) {
        (Tag::Compound(a), Tag::Compound(b)) => {
            let kind = b.str("id").filter(|_| !b.0.is_empty()).map(|i| format!("({})", walk::short(i))).unwrap_or_default();
            for (k, v) in &a.0 {
                match b.get(k) {
                    Some(w) => differ(v, w, format!("{path}{kind}.{k}"), out),
                    None => out.push((format!("{path}{kind}.{k}"), format!("{} for nothing", show(Some(v))))),
                }
            }
            for (k, v) in b.0.iter().filter(|(k, _)| a.get(k).is_none()) {
                out.push((format!("{path}{kind}.{k}"), format!("nothing for {}", show(Some(v)))));
            }
        }
        // (Vanilla gathers what a tooltip hides in a set.)
        (Tag::List(_, a), Tag::List(_, b)) if path.ends_with("hidden_components") => {
            let sorted = |l: &[Tag]| {
                let mut l: Vec<_> = l.iter().filter_map(|t| t.as_str()).map(str::to_string).collect();
                l.sort();
                l
            };
            if sorted(a) != sorted(b) {
                out.push((path, format!("{:?} for {:?}", sorted(a), sorted(b))));
            }
        }
        (Tag::List(_, a), Tag::List(_, b)) if a.len() == b.len() => {
            for (v, w) in a.iter().zip(b) {
                differ(v, w, format!("{path}[]"), out);
            }
        }
        (a, b) if a == b => {}
        (a, b) => out.push((path, format!("{} for {}", show(Some(a)), show(Some(b))))),
    }
}

/// Records from old worlds, structures and lines of text, each with what vanilla makes of it
/// (written by tools/parity/Upgrade.java): FLINT_UPGRADES names the files.
#[test]
#[ignore]
fn like_vanilla() {
    let mut found: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut count = 0;
    for file in std::env::var("FLINT_UPGRADES").expect("FLINT_UPGRADES").split(':') {
        let mut all = Vec::new();
        std::fs::File::open(file).unwrap().read_to_end(&mut all).unwrap();
        let mut rest = &all[..];
        let mut take = |n: usize| {
            let (a, b) = rest.split_at(n);
            rest = b;
            a
        };
        let total = all.len();
        let mut read = 0;
        while read < total {
            let mut text = || {
                let n = u16::from_be_bytes(take(2).try_into().unwrap()) as usize;
                read += 2 + n;
                String::from_utf8_lossy(take(n)).into_owned()
            };
            let (kind, name) = (text(), text());
            let version = i32::from_be_bytes(take(4).try_into().unwrap());
            read += 4;
            let [old, new] = [0, 1].map(|_| {
                let n = i32::from_be_bytes(take(4).try_into().unwrap()) as usize;
                read += 4 + n;
                crate::nbt::read_root(take(n)).unwrap()
            });
            let as_kind = match &*kind {
                "chunk" => Kind::Chunk,
                "entities" => Kind::EntityChunk,
                "poi" => Kind::PoiChunk,
                "player" => Kind::Player,
                "structure" => Kind::Structure,
                "level" => Kind::Level,
                "world_gen" => Kind::WorldGen,
                k => Kind::Saved(["scoreboard", "map", "raids", "random_sequences", "chunks", "world_border", "custom_boss_events", ""].into_iter().find(|n| *n == k || n.is_empty()).unwrap()),
            };
            let mut ours = old.clone();
            match as_kind {
                Kind::Structure => folder::structure(&mut ours, version),
                k => upgrade(k, &mut ours, version),
            }
            let mut out = Vec::new();
            differ(&Tag::Compound(ours), &Tag::Compound(new), kind, &mut out);
            // (Vanilla leaves some fields of entities that nobody reads any more.)
            let left = |path: &str| ["ArmorItems", "HandItems", "CatType", "saddle", "body_armor_item", "Type", "Particle", "Trident", "Potion", "shards"].iter().any(|f| path.ends_with(&format!(").{f}")));
            for (path, what) in out.into_iter().filter(|(p, w)| !(left(p) && w.starts_with("nothing for"))) {
                let e = found.entry(path).or_insert_with(|| (0, format!("{what}   <{name} of {version}>")));
                e.0 += 1;
            }
            count += 1;
        }
    }
    for (path, (n, first)) in &found {
        println!("{n:6} {path}: {first}");
    }
    println!("{count} records, {} kinds of differences", found.len());
    assert!(found.is_empty());
}

/// `{a: 1b, ...}` as a command would have it.
fn nbt(text: &str) -> Compound {
    match crate::command::snbt::parse_str(text) {
        Ok(Tag::Compound(c)) => c,
        other => panic!("{other:?} of {text}"),
    }
}

fn put_chunk(at: std::path::PathBuf, x: i32, z: i32, c: &Compound) {
    let mut buf = Vec::new();
    crate::nbt::write_root(c, &mut buf);
    crate::world::region::RegionStore::new(at).write(x, z, &buf).unwrap();
}

/// A small world as 1.18.2 left it, in a folder of its own.
fn old_world(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("flint-old-world-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("playerdata")).unwrap();
    std::fs::create_dir_all(dir.join("stats")).unwrap();
    let write = |path: &str, text: &str| crate::world::write_gzip_nbt(&dir.join(path), &nbt(text)).unwrap();
    write(
        "level.dat",
        "{Data:{DataVersion:2975,Version:{Id:2975,Name:'1.18.2',Series:main,Snapshot:0b},LevelName:Old,version:19133,Time:5000L,DayTime:13000L,GameType:0,\
         Difficulty:3b,hardcore:0b,allowCommands:1b,initialized:1b,SpawnX:8,SpawnY:70,SpawnZ:9,SpawnAngle:0f,raining:1b,rainTime:777,thundering:0b,thunderTime:888,\
         clearWeatherTime:0,GameRules:{keepInventory:'true',randomTickSpeed:'5'},DataPacks:{Enabled:[vanilla],Disabled:[]},ServerBrands:[vanilla],WasModded:0b,\
         BorderCenterX:16d,BorderCenterZ:0d,BorderSize:1000d,BorderDamagePerBlock:0.2d,BorderSafeZone:5d,BorderSizeLerpTarget:1000d,BorderSizeLerpTime:0L,\
         BorderWarningBlocks:5d,BorderWarningTime:15d,WorldGenSettings:{seed:42L,generate_features:1b,bonus_chest:0b,dimensions:{\
         'minecraft:overworld':{type:'minecraft:overworld',generator:{type:'minecraft:noise',settings:'minecraft:overworld',biome_source:{type:'minecraft:multi_noise',preset:'minecraft:overworld'}}},\
         'minecraft:the_nether':{type:'minecraft:the_nether',generator:{type:'minecraft:noise',settings:'minecraft:nether',biome_source:{type:'minecraft:multi_noise',preset:'minecraft:nether'}}},\
         'minecraft:the_end':{type:'minecraft:the_end',generator:{type:'minecraft:noise',settings:'minecraft:end',biome_source:{type:'minecraft:the_end'}}}}}}}",
    );
    write("data/idcounts.dat", "{DataVersion:2975,data:{map:4}}");
    write("data/command_storage_mine.dat", "{DataVersion:2975,data:{contents:{a:{b:1}}}}");
    write(
        "playerdata/00000000-0000-0001-0000-000000000002.dat",
        "{DataVersion:2975,UUID:[I;0,1,0,2],Pos:[8.5d,70d,9.5d],Dimension:'minecraft:overworld',Health:12f,\
         Inventory:[{Slot:3b,id:'minecraft:grass',Count:7b},{Slot:100b,id:'minecraft:iron_boots',Count:1b,tag:{Damage:9}}]}",
    );
    std::fs::write(dir.join("stats/00000000-0000-0001-0000-000000000002.json"), r#"{"stats":{"minecraft:mined":{"minecraft:grass":4}},"DataVersion":2975}"#).unwrap();
    let mut chunk = nbt(
        "{DataVersion:2975,xPos:0,zPos:0,yPos:-4,Status:full,LastUpdate:5000L,InhabitedTime:9L,Heightmaps:{},PostProcessing:[],block_ticks:[],fluid_ticks:[],\
         structures:{starts:{},References:{}},sections:[{Y:4b,block_states:{palette:[{Name:'minecraft:chain',Properties:{axis:x,waterlogged:'false'}}]},\
         biomes:{palette:['minecraft:snowy_taiga']}}],block_entities:[\
         {id:'minecraft:chest',x:1,y:64,z:2,keepPacked:0b,Items:[{Slot:5b,id:'minecraft:diamond_sword',Count:1b,\
         tag:{Damage:11,Enchantments:[{id:'minecraft:sweeping',lvl:3s}],display:{Name:'{\"text\":\"Old one\"}'}}}]}]}",
    );
    put_chunk(dir.join("region"), 0, 0, &chunk);
    chunk.insert("xPos", Tag::Int(1));
    put_chunk(dir.join("DIM-1/region"), 1, 0, &chunk);
    put_chunk(
        dir.join("entities"),
        0,
        0,
        &nbt(
            "{DataVersion:2975,Position:[I;0,0],Entities:[{id:'minecraft:boat',UUID:[I;1,2,3,4],Pos:[3d,81d,3d],Motion:[0d,0d,0d],Rotation:[0f,0f],Type:spruce}]}",
        ),
    );
    dir
}

/// A world of an older version is opened, and everything is where it was.
#[test]
fn opens_an_old_world() {
    use crate::world::{ChunkPos, World};
    let dir = old_world("opens");
    let old_level = std::fs::read(dir.join("level.dat")).unwrap();
    folder::upgrade_world(&dir).unwrap();
    let level = crate::world::read_gzip_nbt(&dir.join("level.dat")).unwrap();
    assert_eq!(version(level.compound("Data").unwrap()), DATA_VERSION);
    let read = |path: &str| {
        let c = crate::world::read_gzip_nbt(&dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(version(&c), DATA_VERSION, "{path}");
        c
    };
    let rules = read("data/minecraft/game_rules.dat");
    let rules = rules.compound("data").unwrap();
    assert_eq!((rules.int("minecraft:keep_inventory"), rules.int("minecraft:random_tick_speed")), (Some(1), Some(5)));
    assert!(read("data/minecraft/weather.dat").compound("data").unwrap().flag_or("raining", false));
    let centre = |dim: &str| read(&format!("dimensions/minecraft/{dim}/data/minecraft/world_border.dat")).compound("data").unwrap().float("center_x");
    assert_eq!((centre("overworld"), centre("the_nether")), (Some(16.0), Some(2.0)));
    read("data/minecraft/maps/last_id.dat");
    assert!(dir.join("data/mine/command_storage.dat").exists());
    let stats = std::fs::read_to_string(dir.join("players/stats/00000000-0000-0001-0000-000000000002.json")).unwrap();
    assert!(stats.contains(r#""minecraft:short_grass":4"#), "{stats}");
    let player = read("players/data/00000000-0000-0001-0000-000000000002.dat");
    let grass = player.list("Inventory").unwrap()[0].as_compound().unwrap();
    assert_eq!((grass.str("id"), grass.int("count")), (Some("minecraft:short_grass"), Some(7)));
    assert_eq!(player.compound("equipment").and_then(|e| e.compound("feet")).and_then(|b| b.str("id")), Some("minecraft:iron_boots"));
    for gone in ["region", "entities", "DIM-1", "playerdata", "stats", "data/idcounts.dat"] {
        assert!(!dir.join(gone).exists(), "{gone}");
    }

    // Stopped before the last step, it is done again and comes to the same.
    std::fs::write(dir.join("level.dat"), old_level).unwrap();
    folder::upgrade_world(&dir).unwrap();
    assert_eq!(crate::world::read_gzip_nbt(&dir.join("level.dat")).unwrap(), level);
    assert_eq!(read("data/minecraft/game_rules.dat").compound("data"), Some(rules));

    {
        let w = World::open(&dir, 1, 256).unwrap();
        w.live(ChunkPos { x: 0, z: 0 });
        let r = crate::data::blocks::registry();
        assert_eq!(r.block_of(w.get_block(5, 70, 5)).name, "iron_chain");
        let chest = w.block_entity(1, 64, 2).expect("the chest");
        let sword = chest.list("Items").unwrap()[0].as_compound().unwrap();
        let with = sword.compound("components").unwrap();
        assert_eq!(with.compound("minecraft:enchantments").and_then(|e| e.int("minecraft:sweeping_edge")), Some(3), "{sword:?}");
        assert_eq!((with.int("minecraft:damage"), with.str("minecraft:custom_name")), (Some(11), Some("Old one")));
    }
    let mut boat = crate::world::region::RegionStore::new(dir.join("dimensions/minecraft/overworld/entities")).read(0, 0).unwrap().map(|b| crate::nbt::read_root(&b).unwrap()).unwrap();
    folder::record(Kind::EntityChunk, &mut boat);
    assert_eq!(boat.list("Entities").unwrap()[0].as_compound().unwrap().str("id"), Some("minecraft:spruce_boat"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What can't be read is left as it is, and one is told.
#[test]
fn leaves_worlds_it_cannot_read() {
    let dir = old_world("too-old");
    // One chunk nobody went to since 1.17.
    put_chunk(dir.join("DIM1/region"), 3, 3, &nbt("{DataVersion:2730,Level:{xPos:3,zPos:3,Status:full}}"));
    let e = folder::upgrade_world(&dir).unwrap_err().to_string();
    assert!(e.contains("1 of its chunks") && e.contains("--forceUpgrade"), "{e}");
    assert!(dir.join("region/r.0.0.mca").exists() && !dir.join("dimensions").exists(), "nothing was moved");
    let set = |v: i32| {
        let mut level = crate::world::read_gzip_nbt(&dir.join("level.dat")).unwrap();
        level.inner("Data", |d| d.insert("DataVersion", Tag::Int(v)));
        crate::world::write_gzip_nbt(&dir.join("level.dat"), &level).unwrap();
    };
    set(2730);
    let e = folder::upgrade_world(&dir).unwrap_err().to_string();
    assert!(e.contains("older than 1.18"), "{e}");
    // One from the future is opened as it is.
    set(DATA_VERSION + 1);
    folder::upgrade_world(&dir).unwrap();
    assert!(dir.join("region").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Paper since 26.1 keeps the seed, the rules and the like with the overworld.
#[test]
fn opens_a_world_of_paper() {
    let dir = old_world("paper");
    folder::upgrade_world(&dir).unwrap();
    let (ours, theirs) = (dir.join("data/minecraft"), dir.join("dimensions/minecraft/overworld/data/minecraft"));
    let files = ["game_rules", "weather", "world_clocks", "world_gen_settings"].map(|f| format!("{f}.dat"));
    let before = files.each_ref().map(|f| crate::world::read_gzip_nbt(&ours.join(f)).unwrap());
    let to_paper = || {
        for f in &files {
            std::fs::rename(ours.join(f), theirs.join(f)).unwrap();
        }
    };
    to_paper();
    // Its clocks are in both places, and those of the whole world stand still.
    std::fs::write(ours.join("world_clocks.dat"), "old").unwrap();
    folder::upgrade_world(&dir).unwrap();
    for (f, before) in files.iter().zip(&before) {
        assert_eq!(&crate::world::read_gzip_nbt(&ours.join(f)).unwrap(), before, "{f}");
        assert!(!theirs.join(f).exists(), "{f}");
    }
    // Stopped halfway, the rest follows. What the world has counts, once it has a seed.
    to_paper();
    std::fs::rename(theirs.join("game_rules.dat"), ours.join("game_rules.dat")).unwrap();
    folder::upgrade_world(&dir).unwrap();
    assert!(files.iter().all(|f| ours.join(f).exists() && !theirs.join(f).exists()));
    std::fs::copy(ours.join("world_gen_settings.dat"), theirs.join("world_gen_settings.dat")).unwrap();
    std::fs::write(theirs.join("weather.dat"), "theirs").unwrap();
    folder::upgrade_world(&dir).unwrap();
    assert_eq!(crate::world::read_gzip_nbt(&ours.join("weather.dat")).unwrap(), before[1]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Older ones and Spigot make worlds of their own of the Nether and the End.
#[test]
fn opens_the_three_worlds_of_spigot() {
    let dir = old_world("spigot");
    let beside = |end: &str| dir.with_file_name(format!("{}{end}", dir.file_name().unwrap().to_str().unwrap()));
    let (nether, end) = (beside("_nether"), beside("_the_end"));
    for d in [&nether, &end] {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::rename(dir.join("DIM-1"), nether.join("DIM-1")).unwrap();
    // (Each has a `level.dat`, with a border of its own; the End's has the fight.)
    let mut level = crate::world::read_gzip_nbt(&dir.join("level.dat")).unwrap();
    level.inner("Data", |d| {
        d.insert("BorderCenterX", Tag::Double(7.0));
        d.insert("DragonFight", Tag::Compound(nbt("{DragonKilled:1b,PreviouslyKilled:1b,NeedsStateScanning:0b,Gateways:[I;4,2]}")));
    });
    for d in [&nether, &end] {
        crate::world::write_gzip_nbt(&d.join("level.dat"), &level).unwrap();
    }
    let chunk = nbt("{DataVersion:2975,xPos:0,zPos:0,yPos:0,Status:full,sections:[]}");
    put_chunk(end.join("DIM1/region"), 0, 0, &chunk);
    std::fs::create_dir_all(end.join("DIM1/data")).unwrap();
    crate::world::write_gzip_nbt(&end.join("DIM1/data/raids_end.dat"), &nbt("{DataVersion:2975,data:{NextAvailableID:3,Tick:9,Raids:[]}}")).unwrap();
    // An empty folder is in nobody's way.
    std::fs::create_dir_all(dir.join("DIM1/region")).unwrap();
    // (The world's own says that nobody was in the End. It is done twice, as after a stop halfway.)
    level.inner("Data", |d| {
        d.insert("BorderCenterX", Tag::Double(16.0));
        d.insert("DragonFight", Tag::Compound(nbt("{DragonKilled:0b,PreviouslyKilled:0b,NeedsStateScanning:1b}")));
    });
    for _ in 0..2 {
        crate::world::write_gzip_nbt(&dir.join("level.dat"), &level).unwrap();
        folder::upgrade_world(&dir).unwrap();
    }
    let of = |what: &str| dir.join("dimensions/minecraft").join(what);
    assert!(of("the_nether/region/r.0.0.mca").exists() && of("the_end/region/r.0.0.mca").exists());
    let read = |what: &str| crate::world::read_gzip_nbt(&of(what)).unwrap_or_else(|e| panic!("{what}: {e}")).remove("data").unwrap();
    let centre = |dim: &str| read(&format!("{dim}/data/minecraft/world_border.dat")).as_compound().unwrap().float("center_x");
    assert_eq!((centre("overworld"), centre("the_nether"), centre("the_end")), (Some(16.0), Some(7.0), Some(7.0)));
    let fight = read("the_end/data/minecraft/ender_dragon_fight.dat");
    assert!(fight.as_compound().unwrap().flag_or("dragon_killed", false), "{fight:?}");
    assert!(!of("the_nether/data/minecraft/ender_dragon_fight.dat").exists());
    assert_eq!(read("the_end/data/minecraft/raids.dat").as_compound().unwrap().int("next_id"), Some(3));
    assert!(!nether.join("DIM-1").exists() && !end.join("DIM1").exists() && nether.join("level.dat").exists());

    // A Nether of the world's own is not touched.
    put_chunk(nether.join("DIM-1/region"), 40, 40, &chunk);
    folder::upgrade_world(&dir).unwrap();
    assert!(nether.join("DIM-1/region/r.1.1.mca").exists() && !of("the_nether/region/r.1.1.mca").exists());
    for d in [&dir, &nether, &end] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Structure templates of data packs go back further than worlds do.
#[test]
fn old_structures() {
    let up = |text: &str| {
        let mut c = nbt(text);
        folder::record(Kind::Structure, &mut c);
        c
    };
    let c = up(
        "{DataVersion:2230,palette:[{Name:'minecraft:grass_path'},{Name:'minecraft:cobblestone_wall',Properties:{east:'true',north:'false'}},\
         {Name:'minecraft:jigsaw',Properties:{facing:up}},{Name:'minecraft:redstone_wire',Properties:{east:'none',west:'none',north:'none',south:'none'}},\
         {Name:'minecraft:cauldron',Properties:{level:'2'}}],entities:[{nbt:{id:'minecraft:zombie_pigman',UUIDMost:1L,UUIDLeast:2L}}],\
         blocks:[{nbt:{id:'minecraft:mob_spawner',SpawnData:{id:'minecraft:armor_stand',Silent:1b},SpawnPotentials:[{Weight:3,Entity:{id:'minecraft:pig'}}]}},\
         {nbt:{id:'minecraft:sign',Text1:'{\"text\":\"Build by\"}',Text2:'\"\"',Text3:'',Text4:'\"x\"',Color:red}},\
         {nbt:{id:'minecraft:jigsaw',attachement_type:'a:b',target_pool:'c:d',final_state:'minecraft:grass_path'}}]}",
    );
    let palette = format!("{:?}", c.list("palette").unwrap());
    for there in ["dirt_path", "\"low\"", "up_north", "\"side\"", "water_cauldron"] {
        assert!(palette.contains(there), "{there} in {palette}");
    }
    let data = |i: usize| c.list("blocks").unwrap()[i].as_compound().unwrap().compound("nbt").unwrap();
    assert_eq!(data(0).compound("SpawnData"), Some(&nbt("{entity:{id:'minecraft:armor_stand',Silent:1b}}")));
    assert_eq!(data(0).list("SpawnPotentials").unwrap()[0], Tag::Compound(nbt("{data:{entity:{id:'minecraft:pig'}},weight:3}")));
    let front = data(1).compound("front_text").unwrap();
    assert_eq!((front.str("color"), front.list("messages").unwrap().len()), (Some("red"), 4));
    assert_eq!((data(2).str("name"), data(2).str("pool"), data(2).str("final_state")), (Some("a:b"), Some("c:d"), Some("minecraft:dirt_path")));
    let mob = c.list("entities").unwrap()[0].as_compound().unwrap().compound("nbt").unwrap();
    assert_eq!((mob.str("id"), mob.get("UUID")), (Some("minecraft:zombified_piglin"), Some(&Tag::IntArray(vec![0, 1, 0, 2]))));

    // No version: as old as can be, so kelp is a plant of its top; ids of today were none then.
    let c = up("{palette:[{Name:'minecraft:kelp'}],blocks:[{nbt:{id:'minecraft:jigsaw',name:'a:b'}}]}");
    assert_eq!(c, nbt("{palette:[{id:'minecraft:kelp_plant'}],blocks:[{nbt:{id:'minecraft:jigsaw',name:'a:b'}}]}"));
}
