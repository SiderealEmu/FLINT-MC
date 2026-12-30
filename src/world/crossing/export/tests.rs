//! Worlds that go there and come back.

use super::super::tests::{FRIEND, chunk_of, folder, lives_in, nbt, write};
use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::building::bedrock as told;
use crate::world::chunk::Chunk;

/// The blocks, the biomes and what is in blocks are alike.
fn alike(a: &(Compound, Chunk), b: &(Compound, Chunk), dim: Dim) {
    for y in dim.min_y()..dim.max_y() {
        for i in 0..256 {
            let (x, z) = (i & 15, i >> 4);
            assert_eq!(crate::game::sim::state_string(a.1.at(x, y, z)), crate::game::sim::state_string(b.1.at(x, y, z)), "{x} {y} {z}");
            assert_eq!(a.1.biome(x, y, z), b.1.biome(x, y, z), "{x} {y} {z}");
        }
    }
    assert_eq!(a.1.block_entities, b.1.block_entities);
    assert_eq!(a.0.get("structures"), b.0.get("structures"));
}

/// An entity without the names that change on the way.
fn nameless(e: &Compound) -> Compound {
    let mut e = e.clone();
    // (Nobody said how well some of them are.)
    e.remove("Health");
    for k in ["UUID", "Owner", "leash"] {
        if e.remove(k).is_some() && k != "UUID" {
            e.insert(k, Tag::Byte(1));
        }
    }
    let riders = e.list("Passengers").map(|l| l.iter().map(|r| Tag::Compound(nameless(r.as_compound().unwrap()))).collect());
    if let Some(riders) = riders {
        e.insert("Passengers", Tag::List(10, riders));
    }
    e.0.sort_by(|a, b| a.0.cmp(&b.0));
    e
}

#[test]
fn a_world_goes_there_and_comes_back() {
    crate::vanilla::ensure().unwrap();
    let dir = folder("back");
    let [first, ours, theirs, again] = ["first", "ours", "theirs.mcworld", "again"].map(|n| dir.join(n));
    std::fs::create_dir(&first).unwrap();
    write(&first);
    super::super::take(&first, &ours, None).unwrap();
    // (Who played it alone has not been here since.)
    let news = give(&ours, &theirs, None, &Links::default()).unwrap();
    assert_eq!((news.chunks, news.maps, news.players, news.strangers), (3, 1, 1, 0), "{news:?}");
    assert!(news.unknown.is_empty() && news.left.is_empty() && news.broken == 0, "{news:?}");
    let back = super::super::take(&theirs, &again, None).unwrap();
    assert_eq!((back.chunks, back.players, back.maps), (3, 1, 1), "{back:?}");
    for (dim, x, z) in [(Dim::Overworld, 2, -3), (Dim::Overworld, 3, -3), (Dim::Nether, 0, 0)] {
        alike(&chunk_of(&ours, dim, x, z), &chunk_of(&again, dim, x, z), dim);
        let all = |w: &Path| {
            let mut all: Vec<_> = lives_in(w, dim, x, z).iter().map(nameless).collect();
            all.sort_by(|a, b| a.str("id").cmp(&b.str("id")));
            all
        };
        assert_eq!(all(&ours), all(&again));
    }
    let friend = Uuid::parse_str(FRIEND).unwrap();
    let of = |w: &Path| player::read_file(&player::data_path(w, &friend)).unwrap();
    let (mut a, mut b) = (of(&ours), of(&again));
    for c in [&mut a, &mut b] {
        // (Nobody had said it: the usual values are written.)
        c.0.retain(|t| !t.0.starts_with("foodE") && !t.0.starts_with("foodS"));
        c.0.sort_by(|a, b| a.0.cmp(&b.0));
    }
    assert_eq!(a, b);
    // Their dog knows them.
    let wolf = |w: &Path| lives_in(w, Dim::Overworld, 2, -3).into_iter().find(|e| e.str("id") == Some("minecraft:wolf")).unwrap();
    assert_eq!(wolf(&again).get("Owner"), wolf(&ours).get("Owner"));
    let map = |w: &Path| player::read_file(&w.join("data/minecraft/maps/0.dat")).unwrap();
    assert_eq!(map(&ours), map(&again));
    let level = |w: &Path| level::data(w).unwrap();
    for k in ["GameType", "LevelName", "Time", "spawn", "difficulty_settings", "allowCommands"] {
        assert_eq!(level(&ours).get(k), level(&again).get(k), "{k}");
    }
    let rules = |w: &Path| crate::game::rules::Rules::load(w);
    for (_, k) in super::super::level::RULES.iter().filter(|r| !r.1.is_empty()) {
        assert_eq!(rules(&ours).get(k), rules(&again).get(k), "{k}");
    }
    assert_eq!(crate::world::gen_settings_of(&ours).unwrap().long("seed"), crate::world::gen_settings_of(&again).unwrap().long("seed"));
    // Nothing is written over, and an open world is left alone.
    assert_eq!(give(&ours, &theirs, None, &Links::default()).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    let lock = std::fs::File::options().write(true).open(ours.join("session.lock")).unwrap();
    lock.try_lock().unwrap();
    assert_eq!(give(&ours, &dir.join("other"), None, &Links::default()).unwrap_err().kind(), io::ErrorKind::WouldBlock);
    drop(lock);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn blocks_that_say_less_there_look_alike() {
    for (n, sides) in [(5, "up"), (1, "north up west"), (9, "east south up"), (0, "")] {
        let s = told::state(&nbt(&format!("{{name:'minecraft:red_mushroom_block',states:{{huge_mushroom_bits:{n}}}}}"))).unwrap();
        let on: Vec<&str> = ["down", "east", "north", "south", "up", "west"].into_iter().filter(|k| crate::data::blocks::registry().prop(s, k) == Some("true")).collect();
        assert_eq!(on.join(" "), sides, "{n}");
    }
    let vine = told::state(&nbt("{name:'minecraft:vine',states:{vine_direction_bits:0}}")).unwrap();
    assert_eq!(crate::data::blocks::registry().prop(vine, "up"), Some("true"));
}

#[test]
fn the_command_line() {
    use super::super::shell::take_export_args;
    let ask = |s: &str| {
        let mut args: Vec<String> = s.split_whitespace().map(String::from).collect();
        (take_export_args(&mut args).map(|r| r.map(|e| (e.to.display().to_string(), e.owner)).map_err(|_| ())), args.len())
    };
    assert_eq!(ask("--offline"), (None, 1));
    assert_eq!(ask("--export-bedrock out.mcworld --owner Steve"), (Some(Ok(("out.mcworld".into(), Some("Steve".into())))), 0));
    assert_eq!(ask("--export-bedrock out --offline"), (Some(Ok(("out".into(), None))), 1));
    assert_eq!(ask("--export-bedrock --owner Steve"), (Some(Err(())), 0));
    assert_eq!(ask("--export-bedrock out --owner"), (Some(Err(())), 0));
}

#[test]
fn creatures_are_the_same_there() {
    crate::vanilla::ensure().unwrap();
    for e in [
        "{id:'minecraft:cow',variant:'minecraft:warm',Age:0,Health:7.0f}",
        "{id:'minecraft:sheep',Color:4b,Sheared:1b,Health:8.0f}",
        "{id:'minecraft:cat',variant:'minecraft:calico',Tame:1b,CollarColor:3b,Health:10.0f}",
        "{id:'minecraft:horse',Variant:515,Tame:1b,Health:22.0f,equipment:{saddle:{id:'minecraft:saddle',count:1},body:{id:'minecraft:iron_horse_armor',count:1}}}",
        "{id:'minecraft:donkey',ChestedHorse:1b,Tame:1b,Items:[{Slot:0b,id:'minecraft:stone',count:3}]}",
        "{id:'minecraft:slime',Size:3}",
        "{id:'minecraft:shulker',Color:16b}",
        "{id:'minecraft:shulker',Color:5b}",
        "{id:'minecraft:tropical_fish',Variant:67371265}",
        "{id:'minecraft:axolotl',Variant:3}",
        "{id:'minecraft:creeper',powered:1b}",
        "{id:'minecraft:iron_golem',PlayerCreated:1b}",
        "{id:'minecraft:fox',Type:'snow'}",
        "{id:'minecraft:goat',HasLeftHorn:1b,HasRightHorn:0b,IsScreamingGoat:1b}",
        "{id:'minecraft:cherry_chest_boat',Items:[{Slot:2b,id:'minecraft:stone',count:3}]}",
        "{id:'minecraft:chest_minecart',Items:[{Slot:26b,id:'minecraft:stone',count:3}]}",
        "{id:'minecraft:item',Item:{id:'minecraft:diamond_sword',count:1,components:{'minecraft:custom_name':'Edge'}},Age:40s}",
        "{id:'minecraft:zombie',CustomName:'Bob',CustomNameVisible:1b,equipment:{mainhand:{id:'minecraft:iron_sword',count:1},head:{id:'minecraft:golden_helmet',count:1}},\
          active_effects:[{id:'minecraft:speed',amplifier:1b,duration:300}]}",
        "{id:'minecraft:villager',VillagerData:{profession:'minecraft:librarian',type:'minecraft:snow',level:2},Xp:12,Offers:{Recipes:[\
          {buy:{id:'minecraft:paper',count:24},sell:{id:'minecraft:emerald',count:1},uses:3,maxUses:16,xp:2,demand:0,rewardExp:1b,priceMultiplier:0.05f},\
          {buy:{id:'minecraft:emerald',count:9},buyB:{id:'minecraft:book',count:1},sell:{id:'minecraft:bookshelf',count:1},uses:0,maxUses:12,xp:1,demand:0,rewardExp:1b,priceMultiplier:0.05f}]}}",
        "{id:'minecraft:painting',variant:'minecraft:wither',facing:2b}",
        "{id:'minecraft:falling_block',BlockState:'minecraft:sand',Time:5}",
    ] {
        let was = nbt(e);
        let there = crate::bedrock::saved_being(&was, [0.0; 3], 5).unwrap_or_else(|| panic!("{e}"));
        let back = told::living(&there).unwrap_or_else(|| panic!("{there:?}"));
        for (k, v) in &was.0 {
            let is = back.get(k);
            let same = match (v, is) {
                (Tag::Compound(a), Some(Tag::Compound(b))) => b.holds(a),
                (v, None) => v.as_i64() == Some(0),
                (v, Some(is)) => is == v || crate::nbt::has_all(v, is),
            };
            assert!(same, "{e}\n{k}: {is:?}\n{there:?}");
        }
    }
}

/// What Mojang's server wants to be told, or the creatures run about like mad and cannot be tamed.
#[test]
fn creatures_say_what_they_are_made_of() {
    crate::vanilla::ensure().unwrap();
    let there = |e: &str| crate::bedrock::saved_being(&nbt(e), [0.0; 3], 5).unwrap();
    let made = |c: &Compound| c.list("definitions").unwrap().iter().filter_map(Tag::as_str).map(String::from).collect::<Vec<_>>();
    let is = |c: &Compound, name: &str| crate::world::building::being::attribute(c, name).map(|a| a.0);
    let cow = there("{id:'minecraft:cow'}");
    assert_eq!((made(&cow), is(&cow, "movement"), is(&cow, "health")), (["+minecraft:cow", "+minecraft:cow_adult"].map(String::from).to_vec(), Some(0.25), Some(10.0)));
    let zombie = there("{id:'minecraft:zombie',IsBaby:1b}");
    assert!(made(&zombie).contains(&"+minecraft:zombie_baby".into()));
    assert_eq!(is(&zombie, "movement"), Some(0.35));
    let cat = there("{id:'minecraft:cat',variant:'minecraft:calico',Tame:1b}");
    assert!(["+minecraft:cat_adult", "+minecraft:cat_tame", "+minecraft:cat_calico"].iter().all(|d| made(&cat).contains(&d.to_string())), "{cat:?}");
    // Every horse has a speed of its own, there and here.
    let horse = there("{id:'minecraft:horse',attributes:[{id:'minecraft:movement_speed',base:0.3},{id:'minecraft:jump_strength',base:0.9},{id:'minecraft:max_health',base:27.0}]}");
    assert_eq!((is(&horse, "movement"), is(&horse, "horse.jump_strength"), is(&horse, "health")), (Some(0.3), Some(0.9), Some(27.0)));
    assert_eq!(told::living(&horse).and_then(|h| h.list("attributes").map(<[Tag]>::len)), Some(3));
    let llama = there("{id:'minecraft:trader_llama',Strength:3}");
    assert!(made(&llama).contains(&"+minecraft:strength_3".into()));
    assert_eq!((is(&llama, "movement"), llama.int("MarkVariant")), (Some(0.25), Some(1)));
    // A server leaves out what is as it was at the start.
    let pig = nbt("{identifier:'minecraft:pig',Attributes:[{Name:'minecraft:health',Base:10.0f}]}");
    assert_eq!(told::living(&pig).and_then(|p| p.float("Health")), Some(10.0));
}

/// Treasure that nobody has found is called otherwise there.
#[test]
fn unopened_chests() {
    crate::vanilla::ensure().unwrap();
    let of = |name: &str| crate::data::blocks::registry().state(name, |_| None).unwrap();
    for (ours, theirs) in [
        ("chests/buried_treasure", "chests/buriedtreasure"),
        ("chests/shipwreck_map", "chests/shipwreck"),
        ("chests/simple_dungeon", "chests/simple_dungeon"),
        ("chests/village/village_weaponsmith", "chests/village/village_weaponsmith"),
        ("chests/village/village_plains_house", "chests/village/village_plains_house"),
        ("archaeology/trail_ruins_rare", "entities/trail_ruins_brushable_block_rare"),
    ] {
        let mut there = Compound::new();
        told::treasure_there(&nbt(&format!("{{LootTable:'minecraft:{ours}',LootTableSeed:7L}}")), &mut there);
        assert_eq!((there.str("LootTable"), there.int("LootTableSeed")), (Some(format!("loot_tables/{theirs}.json").as_str()), Some(7)));
        let mut back = Compound::new();
        told::treasure(&there, &mut back);
        assert_eq!(back.str("LootTable"), Some(format!("minecraft:{ours}").as_str()));
    }
    let there = crate::bedrock::saved_block_actor(of("chest"), Some(&nbt("{LootTable:'minecraft:chests/shipwreck_supply'}")), [1, 2, 3]).unwrap();
    assert_eq!(there.str("LootTable"), Some("loot_tables/chests/shipwrecksupply.json"));
    let there = crate::bedrock::saved_block_actor(of("vault"), None, [1, 2, 3]).unwrap();
    let config = there.compound("config").unwrap();
    assert_eq!((there.str("id"), there.int("y"), config.str("loot_table")), (Some("Vault"), Some(2), Some("loot_tables/chests/trial_chambers/reward.json")));
    assert_eq!(config.compound("key_item").and_then(|k| k.str("Name")), Some("minecraft:trial_key"));
}

/// Mojang's server falls over biomes that are "as below" once there were several, and over a flag that is not set.
#[test]
fn biomes_are_told_in_full() {
    let mut c = Chunk::empty_in(1, Dim::Overworld);
    let mut mixed = vec![0; 4096];
    mixed[5] = 1;
    c.sections[4].biomes = crate::world::chunk::Blocks::from_compact(vec![1, 2], Some(mixed.into()), 1);
    let raw = &land::biomes(&c, 0, 24, &[70; 256])[512..];
    let mut at = 0;
    let mut kinds = Vec::new();
    while at < raw.len() {
        assert_eq!(raw[at] & 1, 1);
        assert_ne!(raw[at], 0xff);
        let bits = (raw[at] >> 1) as usize;
        let n = if bits == 0 { 1 } else {
            at += 4096usize.div_ceil(32 / bits) * 4;
            let n = i32::from_le_bytes(raw[at + 1..at + 5].try_into().unwrap());
            at += 4;
            n as usize
        };
        at += 1 + n * 4;
        kinds.push(n);
    }
    assert_eq!((at, kinds.len(), kinds.iter().sum::<usize>()), (raw.len(), 24, 25));
}

/// A world of this server's in FLINT_WORLD_TO_EXPORT goes to Bedrock and back, and what differs is told.
#[test]
#[ignore]
fn a_world_of_ours_there_and_back() {
    crate::vanilla::ensure().unwrap();
    let from = PathBuf::from(std::env::var("FLINT_WORLD_TO_EXPORT").expect("FLINT_WORLD_TO_EXPORT"));
    let dir = folder("ours");
    let (theirs, again) = (dir.join("theirs"), dir.join("again"));
    give(&from, &theirs, None, &Links::default()).unwrap().lines().iter().for_each(|l| println!("{l}"));
    super::super::take(&theirs, &again, None).unwrap().lines().iter().for_each(|l| println!("{l}"));
    let mut differ: BTreeMap<String, u64> = BTreeMap::new();
    let (mut same, mut entries) = (0u64, [0; 2]);
    for dim in [Dim::Overworld, Dim::Nether, Dim::End] {
        let mut store = RegionStore::new(dim.folder(&again).join("region"));
        for (rx, rz) in store.regions() {
            for (x, z) in store.chunks(rx, rz) {
                let (a, b) = (chunk_of(&from, dim, x, z).1, chunk_of(&again, dim, x, z).1);
                for y in dim.min_y()..dim.max_y() {
                    for i in 0..256 {
                        let (s, t) = (a.at(i & 15, y, i >> 4), b.at(i & 15, y, i >> 4));
                        if s == t {
                            same += 1;
                        } else {
                            *differ.entry(format!("{} -> {}", crate::game::sim::state_string(s), crate::game::sim::state_string(t))).or_default() += 1;
                        }
                    }
                }
                for (k, v) in &a.block_entities {
                    entries[0] += 1;
                    if b.block_entities.get(k) != Some(v) {
                        entries[1] += 1;
                        if entries[1] < 30 {
                            println!("{v:?}\n  {:?}", b.block_entities.get(k));
                        }
                    }
                }
            }
        }
    }
    println!("{same} blocks are the same; {} of {} entries differ; {differ:#?}", entries[1], entries[0]);
    if std::env::var_os("KEEP").is_some() {
        println!("{}", dir.display());
    } else {
        std::fs::remove_dir_all(dir).unwrap();
    }
}
