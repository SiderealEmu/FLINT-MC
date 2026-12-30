use super::super::content::{Declared, Registry, check, get, tests::with_content};
use super::super::zip;
use super::super::{ArmourLook, PackEdition, PackFile};
use super::*;
use crate::command::args::item_stack;
use crate::game::sim::commands::start_packs::own_process;
use crate::skin::image::Image;

fn picture(colour: [u8; 4]) -> Vec<u8> {
    let mut i = Image::new(16, 16);
    // (Not all of it: a thing has edges.)
    (4..12).for_each(|x| (2..14).for_each(|y| i.set(x, y, colour)));
    i.encode_png()
}

/// A pack with these files besides two looks: `wands:item/fire` is flat, `wands:item/ice` a box.
fn built(more: &[(&str, Vec<u8>)]) -> Registry {
    let text = |s: &str| s.as_bytes().to_vec();
    let ice = r##"{"textures":{"all":"wands:item/ice"},"display":{"gui":{"rotation":[30,225,0],"scale":[0.625,0.625,0.625]}},"elements":[
        {"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"#all"},"north":{"texture":"#all","rotation":90},"east":{"texture":"#all"}}}]}"##;
    let mut files = vec![
        ("wands/models/item/fire.json", text(r#"{"parent":"item/handheld","textures":{"layer0":"wands:item/fire"}}"#)),
        ("wands/models/item/ice.json", text(ice)),
        ("wands/textures/item/fire.png", picture([240, 90, 20, 255])),
        ("wands/textures/item/ice.png", crate::plugin::content::tests::png(16, [100, 160, 240, 255])),
    ];
    files.extend(more.iter().cloned());
    let file = |(path, contents): (&str, Vec<u8>)| ("wands".to_string(), PackFile { edition: PackEdition::Java, path: path.into(), contents });
    let declared = Declared { pack_files: files.into_iter().map(file).collect(), ..Default::default() };
    Registry::build(check(declared), 900).expect("it has files")
}

fn seen_as(stack: &str) -> Option<&'static str> {
    of(&item_stack(stack).unwrap()).map(|it| it.id.as_str())
}

#[test]
fn a_stack_is_sent_as_what_its_pack_shows() {
    let stick = r#"{"model":{"type":"minecraft:range_dispatch","property":"minecraft:custom_model_data","entries":[
        {"threshold":2,"model":{"type":"minecraft:model","model":"wands:item/ice"}},
        {"threshold":1,"model":{"type":"model","model":"wands:item/fire"}}],
        "fallback":{"type":"minecraft:model","model":"minecraft:item/stick"}}}"#;
    let wand = r#"{"model":{"type":"model","model":"wands:item/fire"}}"#;
    let _content = with_content(built(&[("minecraft/items/stick.json", stick.into()), ("wands/items/wand.json", wand.into())]));
    let looks = get().unwrap().item_looks.as_ref().expect("there are looks");
    assert_eq!(looks.items.len(), 2);

    for own in ["stick", "stick[custom_model_data={floats:[0.5]}]", "stick[custom_model_data={strings:[\"1\"]}]", "stick[item_model=\"wands:none\"]", "paper"] {
        assert_eq!(seen_as(own), None, "{own}");
    }
    let (fire, ice) = (seen_as("stick[custom_model_data={floats:[1.0]}]").unwrap(), seen_as("stick[custom_model_data={floats:[7.0]}]").unwrap());
    assert_ne!(fire, ice);
    assert_eq!(seen_as("stick[item_model=\"wands:wand\"]"), Some(fire));
    assert_eq!(seen_as("stick[item_model=\"minecraft:stick\",custom_model_data={floats:[2f]}]"), Some(ice));
    // Something that nobody knew would have the look: the same picture, under its own name.
    let paper = item_stack("paper[item_model=\"wands:wand\"]").unwrap();
    assert_eq!(of(&paper).map(|it| it.id.as_str()), Some(fire));
    let saved = crate::bedrock::item_disk_nbt(&paper).unwrap();
    assert_eq!((saved.str("Name"), saved.compound("tag").and_then(|t| t.compound("display")).and_then(|d| d.str("Name"))), (Some(fire), Some("§rPaper")));
    // What only the game itself can do keeps its own look.
    assert_eq!(seen_as("shield[item_model=\"wands:wand\"]"), None);

    let own = BTreeMap::from_iter(zip::read(&get().unwrap().bedrock_pack().expect("a pack for Bedrock").zip));
    let there = |start: &str| own.keys().filter(|f| f.starts_with(start)).count();
    // (Only the box has to be told how it is held, and is there once more for displays, with the same pictures.)
    assert_eq!((there("textures/items/flint_look_icon_"), there("textures/items/flint_look_sheet_"), there("attachables/")), (2, 1, 1));
    // (One of the animations is how players stand aboard ships.)
    assert_eq!((there("models/entity/"), there("animations/"), there("entity/"), there("render_controllers/")), (2, 3, 1, 1));
}

#[test]
fn what_data_packs_give_out_is_known_beforehand() {
    let mut out = Vec::new();
    let text = "# give @s apple[item_model=\"wands:no\"]\n\
        execute as @a run give @s minecraft:carrot_on_a_stick[item_model=\"wands:wand\",custom_name=\"Größe [1]\"] 1\n\
        summon item ~ ~ ~ {Item:{id:\"minecraft:bow\",count:1,components:{\"minecraft:item_model\":\"wands:bow\"}}}\n\
        $give @s $(what)[item_model=\"wands:wand\"]\n\
        give @s [item_model=\"wands:wand\"]\n\
        item replace entity @s armor.head with carved_pumpkin[custom_model_data={floats:[3f]}]";
    given::in_function(text, &mut out);
    let named =
        |out: &[ItemStack]| out.iter().map(|s| (s.info().name, s.component("item_model").and_then(Tag::as_str).map(str::to_string))).collect::<Vec<_>>();
    let model = |of: &str| Some(format!("wands:{of}"));
    assert_eq!(named(&out), [("carrot_on_a_stick", model("wand")), ("bow", model("bow")), ("carved_pumpkin", None)]);
    out.clear();
    let table = json!({ "pools": [{ "rolls": 1, "entries": [{ "type": "item", "name": "minecraft:apple", "functions": [
        { "type": "minecraft:set_components", "components": { "minecraft:item_model": "wands:cake", "!minecraft:rarity": {} } },
        { "type": "set_custom_model_data", "floats": { "values": [4], "mode": "replace_all" } } ] }] }],
        "result": { "id": "stick", "components": { "item_model": "wands:wand" } } });
    given::in_json(&table, &mut out, 0);
    assert_eq!(named(&out), [("apple", model("cake")), ("stick", model("wand"))]);
    // (As 26.x writes them: one, or a list, or some in a row.)
    let given_model = |of: &str| json!({ "type": "set_components", "components": { "item_model": format!("wands:{of}") } });
    let mut newer = Vec::new();
    for how in [given_model("cake"), json!([given_model("cake")]), json!({ "type": "minecraft:sequence", "functions": [given_model("cake")] })] {
        given::in_json(&json!({ "type": "item", "name": "minecraft:apple", "modifier": how }), &mut newer, 0);
    }
    assert_eq!(named(&newer), vec![("apple", model("cake")); 3]);
    assert_eq!(told(&out[0], "floats", 0).and_then(|t| t.as_f64()), Some(4.0));
}

#[test]
fn an_item_keeps_its_ways() {
    let plain = r#"{"model":{"type":"model","model":"wands:item/fire"}}"#;
    let armour = r#"{"layers":{"humanoid":[{"texture":"wands:ice"}],"humanoid_leggings":[{"texture":"wands:gone"}],"wings":[{"texture":"wands:ice"}]}}"#;
    let wings = r#"{"layers":{"wings":[{"texture":"wands:ice","use_player_texture":true}]}}"#;
    let pack = [
        ("wands/items/wand.json", plain.into()),
        ("wands/equipment/ice.json", armour.into()),
        ("wands/equipment/wings.json", wings.into()),
        ("wands/textures/entity/equipment/humanoid/ice.png", picture([1, 2, 3, 255])),
        ("wands/textures/entity/equipment/wings/ice.png", picture([4, 5, 6, 255])),
    ];
    let packs: BTreeMap<String, Vec<u8>> = pack
        .into_iter()
        .chain([
            ("wands/models/item/fire.json", br#"{"parent":"item/generated","textures":{"layer0":"wands:item/fire"}}"#.to_vec()),
            ("wands/textures/item/fire.png", picture([240, 90, 20, 255])),
        ])
        .map(|(path, bytes)| (format!("assets/{path}"), bytes))
        .collect();
    let stacks = [
        "bow[item_model=\"wands:wand\"]",
        "golden_apple[item_model=\"wands:wand\"]",
        "iron_axe[item_model=\"wands:wand\"]",
        "carved_pumpkin[item_model=\"wands:wand\"]",
        "potion[item_model=\"wands:wand\"]",
        "leather_boots[equippable={slot:\"feet\",asset_id:\"wands:ice\"}]",
        "elytra[item_model=\"wands:wand\"]",
        // With wings of the pack's, over armour and alone, and with those of the game's.
        "iron_chestplate[glider={},equippable={slot:\"chest\",asset_id:\"wands:ice\"}]",
        "elytra[equippable={slot:\"chest\",asset_id:\"wands:wings\"}]",
        "iron_chestplate[glider={},equippable={slot:\"chest\",asset_id:\"minecraft:elytra\"}]",
        "stick[equippable={slot:\"legs\",asset_id:\"minecraft:chainmail\"}]",
        // As it always is.
        "iron_chestplate[equippable={slot:\"chest\",asset_id:\"minecraft:iron\"}]",
    ];
    let stacks = stacks.map(|s| item_stack(s).unwrap());
    let mut files = BTreeMap::new();
    let looks = Found::read(&packs, &|_| None, &[]).items(&stacks, [&heads::Known::default(); 2], 900, &mut files);
    let kind = |i: usize| looks.of(&stacks[i]).map(|it| (it.display.as_str(), it.uses.as_ref().unwrap().kind));
    let held = item_uses::Held { pose: super::super::HeldPose::Bow, lasts: None, speed: 0.2 };
    assert_eq!(kind(0), Some(("Bow", Kind::Held(held))));
    assert_eq!(kind(1), Some(("Golden Apple", Kind::Food { drink: false })));
    assert!(matches!(kind(2), Some(("Iron Axe", Kind::Tool(..)))));
    assert_eq!(kind(3), Some(("Carved Pumpkin", Kind::Plain)));
    assert_eq!(kind(4), Some(("Potion", Kind::Food { drink: true })));
    assert_eq!(kind(5), Some(("Leather Boots", Kind::Armour(ArmourPiece::Boots, ArmourLook::Leather))));
    assert_eq!(kind(6), Some(("Elytra", Kind::Plain)));
    assert_eq!(kind(7), Some(("Iron Chestplate", Kind::Armour(ArmourPiece::Chestplate, ArmourLook::Iron))));
    assert_eq!((kind(8), kind(10), kind(11)), (Some(("Elytra", Kind::Plain)), Some(("Stick", Kind::Plain)), None));
    // A look on the head is drawn there, armour with its own picture, and everything has another id.
    let worn = |i: usize| String::from_utf8(files[&format!("attachables/{}.json", looks.of(&stacks[i]).unwrap().id.replace(':', "_"))].clone()).unwrap();
    assert!(worn(3).contains("geometry.flint_look_") && worn(5).contains("textures/models/armor/flint_0_1"), "{} {}", worn(3), worn(5));
    assert!(files.contains_key("textures/models/armor/flint_0_1.png"));
    let drawn = |i: usize| {
        let about = serde_json::from_str::<Json>(&worn(i)).unwrap()["minecraft:attachable"]["description"].clone();
        let all = |of: &str| {
            about[of].as_object().unwrap().iter().filter(|(k, _)| !k.contains("enchanted")).map(|(_, v)| v.as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        (all("geometry"), all("textures"), about["render_controllers"].as_array().unwrap().len())
    };
    let (plate, back) = ("geometry.humanoid.armor.chestplate".to_string(), "geometry.elytra".to_string());
    let own = |layer: &str| format!("textures/models/armor/flint_{layer}");
    assert_eq!(drawn(6), (vec![back.clone()], vec![wings::ELYTRA.to_string()], 1));
    assert_eq!(drawn(7), (vec![plate, back.clone()], vec![own("0_1"), own("0_3")], 2));
    assert_eq!(drawn(8), (vec![back.clone()], vec![own("1_3")], 1));
    assert_eq!(drawn(9), (vec![back], vec![wings::ELYTRA.to_string()], 1));
    assert_eq!(drawn(10).1, ["textures/models/armor/chain_2"]);
    assert!(files.contains_key(wings::LOOKS_CONTROLLER_FILE) && files.contains_key("textures/models/armor/flint_1_3.png"));
    let ids: BTreeSet<i16> = looks.items.iter().map(|it| it.bedrock_id).collect();
    assert_eq!((ids.len(), ids.first()), (looks.items.len(), Some(&900)));
}

#[test]
fn items_of_the_games_own_look_as_the_pack_has_them() {
    let sword = r#"{"parent":"wands:item/ice"}"#;
    let apple = r#"{"model":{"type":"range_dispatch","property":"custom_model_data","entries":[{"threshold":1,"model":{"type":"model","model":"wands:item/ice"}}],
        "fallback":{"type":"model","model":"wands:item/fire"}}}"#;
    let _content = with_content(built(&[("minecraft/models/item/diamond_sword.json", sword.into()), ("minecraft/items/apple.json", apple.into())]));
    let own = BTreeMap::from_iter(zip::read(&get().unwrap().bedrock_pack().unwrap().zip));
    let colour = |path: &str| Image::decode_png_within(&own[path], 1024).map(|i| i.get(i.w / 2, i.h * 3 / 8)).unwrap();
    // The sword is a block of ice in slots and hands, the apple another picture.
    assert!(colour("textures/items/diamond_sword.png")[2] > 100 && colour("textures/items/apple.png") == [240, 90, 20, 255]);
    let text = |path: &str| String::from_utf8(own[path].clone()).unwrap();
    assert!(text("attachables/flint_look_of_diamond_sword.json").contains("\"minecraft:diamond_sword\""));
    assert!(!own.contains_key("attachables/flint_look_of_apple.json"));
    // Only what looks otherwise than the item always does is an item of its own.
    assert_eq!(seen_as("diamond_sword[custom_model_data={floats:[1f]}]"), None);
    assert_eq!(seen_as("apple[custom_model_data={floats:[0f]}]"), None);
    assert_eq!(seen_as("apple[custom_model_data={floats:[1f]}]"), Some("flint:look_0"));
    assert_eq!(get().unwrap().item_looks.as_ref().unwrap().items.len(), 1);
}

#[test]
fn a_stack_may_look_like_another_item_of_the_games() {
    let other = |text: &str| instead(&item_stack(text).unwrap()).map(|i| items::item(i).name);
    assert_eq!(other("stick[item_model=\"minecraft:diamond\"]"), Some("diamond"));
    for own in [
        "stick",
        "stick[item_model=\"minecraft:stick\"]",
        "stick[item_model=\"minecraft:bread\"]",
        "stick[item_model=\"minecraft:stone\"]",
        "bread[item_model=\"minecraft:diamond\"]",
        "iron_axe[item_model=\"minecraft:diamond\"]",
        "carved_pumpkin[item_model=\"minecraft:diamond\"]",
        "stick[item_model=\"cool:diamond\"]",
    ] {
        assert_eq!(other(own), None, "{own}");
    }
}

#[test]
fn what_a_stack_says_picks_its_look() {
    let book = r#"{"model":{"type":"select","property":"component","component":"stored_enchantments","cases":[
        {"when":[{"minecraft:mending":1},{"minecraft:infinity":1}],"model":{"type":"model","model":"wands:item/fire"}}],
        "fallback":{"type":"condition","property":"component","predicate":"stored_enchantments","value":[{"enchantments":"minecraft:sharpness","levels":{"min":3}}],
            "on_true":{"type":"model","model":"wands:item/ice"},"on_false":{"type":"model","model":"item/enchanted_book"}}}}"#;
    let apple = r#"{"model":{"type":"select","property":"component","component":"custom_name","cases":[{"when":["Plate","Apple on Plate"],"model":{"type":"model","model":"wands:item/ice"}}],
        "fallback":{"type":"condition","property":"has_component","component":"enchantments","ignore_default":true,"on_true":{"type":"model","model":"wands:item/fire"},
            "on_false":{"type":"model","model":"item/apple"}}}}"#;
    let boots = r#"{"model":{"type":"select","property":"trim_material","cases":[{"when":"minecraft:gold","model":{"type":"model","model":"wands:item/fire"}}],
        "fallback":{"type":"model","model":"item/iron_boots"}}}"#;
    let files = [("minecraft/items/enchanted_book.json", book), ("minecraft/items/apple.json", apple), ("minecraft/items/iron_boots.json", boots)];
    let _content = with_content(built(&files.map(|(path, text)| (path, text.into()))));
    let look = |text: &str| get().unwrap().item_looks.as_ref().unwrap().look(&item_stack(text).unwrap());
    let (fire, ice) = (look("enchanted_book[stored_enchantments={mending:1}]"), look("enchanted_book[stored_enchantments={sharpness:4}]"));
    assert!(fire.is_some() && ice.is_some() && fire != ice);
    for (text, want) in [
        ("enchanted_book[stored_enchantments={infinity:1}]", fire),
        ("enchanted_book[stored_enchantments={sharpness:2}]", None),
        ("enchanted_book[stored_enchantments={mending:1,infinity:1}]", None),
        ("enchanted_book", None),
        ("apple[custom_name=\"Apple on Plate\"]", ice),
        ("apple[custom_name=\"Apple\"]", None),
        ("apple[enchantments={sharpness:1}]", fire),
        ("iron_boots[trim={material:gold,pattern:coast}]", fire),
        ("iron_boots[trim={material:iron,pattern:coast}]", None),
    ] {
        assert_eq!(look(text), want, "{text}");
        assert_eq!(seen_as(text).is_some(), want.is_some(), "{text}");
    }
    // Boots are boots to Bedrock's game as well.
    let boots = of(&item_stack("iron_boots[trim={material:gold,pattern:coast}]").unwrap()).unwrap();
    assert_eq!(boots.uses.as_ref().map(|u| u.info.equip_slot), Some(slot::FEET));
}

/// A painting with forty dots, each in one of 16 colours: 16^40 looks. The first few dots change, the others stay as they are
/// on a new one.
#[test]
fn a_thing_of_too_many_looks_is_drawn_as_a_new_one() {
    let dot = |i: usize| {
        let cases: Vec<Json> = (0..15).map(|c| json!({ "when": format!("{c}"), "model": { "type": "model", "model": "wands:item/ice" } })).collect();
        let property = json!({ "type": "select", "property": "custom_model_data", "index": i, "cases": cases });
        let mut dot = property.as_object().unwrap().clone();
        dot.insert("fallback".into(), json!({ "type": "model", "model": "wands:item/fire" }));
        Json::Object(dot)
    };
    let all: Vec<Json> = (0..40).map(dot).collect();
    let Node::Cases(_, cases, _) = read(&json!({ "type": "composite", "models": all }), "gui", 0) else { panic!("no choice left") };
    let node = &cases[3].1;
    let [ways, models] = node.size();
    assert!(ways <= 16 && models == ways * 40, "{ways} {models}");
    let stack = item_stack("stick[custom_model_data={strings:['3','4','5','6']}]").unwrap();
    let names: Vec<&str> = node.of(&stack).iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!((names[..2].to_vec(), &names[3..], names.len()), (vec!["wands:item/ice"; 2], &["wands:item/fire"; 37][..], 40));
}

#[test]
fn a_picture_may_be_another_one_in_other_colours() {
    let pixels = |all: &[[u8; 4]]| Image { w: all.len() as u32, h: 1, rgba: all.concat() }.encode_png();
    let grays = [[10, 10, 10, 255], [90, 90, 90, 255]];
    let atlas = r#"{"sources":[{"type":"paletted_permutations","textures":["cool:item/base"],"palette_key":"cool:gray","separator":"/","permutations":{"gold":"cool:gold"}}]}"#;
    let packs = BTreeMap::from([
        ("assets/minecraft/atlases/items.json".to_string(), atlas.as_bytes().to_vec()),
        ("assets/cool/textures/item/base.png".to_string(), pixels(&[grays[1], [1, 2, 3, 255], [10, 10, 10, 128], [0; 4]])),
        ("assets/cool/textures/palettes/gray.png".to_string(), pixels(&grays)),
        ("assets/cool/textures/gold.png".to_string(), pixels(&[[100, 80, 0, 255], [255, 220, 0, 255]])),
    ]);
    let files = Files::of(&packs, &|_| None);
    assert_eq!(files.picture("cool:item/base/gold").unwrap().rgba, [[255, 220, 0, 255], [1, 2, 3, 255], [100, 80, 0, 128], [0; 4]].concat());
    assert!(files.picture("cool:item/base/iron").is_none());
    // The game's own list needs no pack.
    let game = BTreeMap::from([
        ("trims/items/boots_trim", pixels(&[grays[1], [0; 4]])),
        ("palettes/trim_base", pixels(&grays)),
        ("palettes/trim/gold", pixels(&[[100, 80, 0, 255], [255, 220, 0, 255]])),
    ]);
    let (none, games) = (BTreeMap::new(), |id: &str| game.get(id).cloned());
    let files = Files::of(&none, &games);
    assert_eq!(files.picture("minecraft:trims/items/boots_trim_gold").unwrap().rgba, [[255, 220, 0, 255], [0; 4]].concat());
    assert!(files.picture("minecraft:trims/items/boots_trim_gold_darker").is_none());
}

#[test]
fn a_picture_may_go_by_another_name_than_its_file() {
    let atlas = r#"{"sources":[{"type":"directory","source":"cool_entity","prefix":"entity/"},{"type":"minecraft:directory","source":"item","prefix":"item/"},
        {"type":"single","resource":"cool:a/b","sprite":"cool:c"}]}"#;
    let one = |v: u8| Image { w: 1, h: 1, rgba: vec![v, v, v, 255] }.encode_png();
    let packs = BTreeMap::from([
        ("assets/minecraft/atlases/blocks.json".to_string(), atlas.as_bytes().to_vec()),
        ("assets/cool/textures/cool_entity/ghost/eye.png".to_string(), one(1)),
        ("assets/cool/textures/a/b.png".to_string(), one(2)),
        ("assets/cool/textures/item/c.png".to_string(), one(3)),
    ]);
    let files = Files::of(&packs, &|_| None);
    let first = |id: &str| files.picture(id).map(|p| p.rgba[0]);
    assert_eq!(["cool:entity/ghost/eye", "cool:c", "cool:item/c", "cool:entity/ghost", "other:c"].map(first), [Some(1), Some(2), Some(3), None, None]);
}

#[test]
fn a_pack_may_have_more_looks_than_bedrock_is_told_of() {
    let definition = |model: usize| format!(r#"{{"model":{{"type":"model","model":"cool:m{model}"}}}}"#).into_bytes();
    // (The last ones look the same.)
    let mut packs: BTreeMap<String, Vec<u8>> =
        (0..MOST_LOOKS + 3).map(|n| (format!("assets/cool/items/{n:05}.json"), definition(n.min(MOST_LOOKS + 1)))).collect();
    packs.insert("assets/cool/models/m0.json".into(), br#"{"parent":"block/block"}"#.to_vec());
    let found = Found::read(&packs, &|_| None, &[]);
    assert_eq!((found.shapes.len(), found.looks.definitions.len()), (1, MOST_LOOKS + 3));
}

#[test]
fn a_pack_may_make_its_models_from_any_of_the_games() {
    let one = |v: u8| Image { w: 1, h: 1, rgba: vec![v, v, v, 255] }.encode_png();
    let boxes = r##"[{"from":[2,0,2],"to":[14,16,14],"faces":{"up":{"texture":"#top"},"north":{"texture":"#side"}}}]"##;
    let games = BTreeMap::from([
        ("block/stand.json", format!(r#"{{"parent":"block/block","elements":{boxes},"textures":{{"side":"block/stand"}}}}"#).into_bytes()),
        ("block/stand", one(9)),
        ("block/coral", one(8)),
    ]);
    let games = |id: &str| games.get(id).cloned();
    let path = |name: &str| format!("assets/cool/models/item/{name}.json");
    let packs = BTreeMap::from([
        ("assets/cool/textures/top.png".to_string(), one(1)),
        (path("tall"), br#"{"parent":"minecraft:block/stand","textures":{"top":"cool:top"}}"#.to_vec()),
        // Without the game's files a block is a cube of its picture.
        (path("cube"), br#"{"parent":"block/coral"}"#.to_vec()),
        // What a model has itself is drawn even if there is not what it is made from.
        (path("lost"), format!(r#"{{"parent":"gone","elements":{boxes},"textures":{{"side":"cool:top","top":"cool:top"}}}}"#).into_bytes()),
        (path("bare"), br#"{"parent":"gone"}"#.to_vec()),
        (path("hidden"), br#"{"parent":"block/block","elements":[]}"#.to_vec()),
    ]);
    let files = Files::of(&packs, &games);
    let shades = |name: &str| {
        let shape = Shape::read(&format!("cool:item/{name}"), &Vec::new(), &files)?;
        let icon = Image::decode_png_within(&shape.icon(), 1024).unwrap();
        Ok::<_, String>(icon.rgba.chunks_exact(4).filter(|p| p[3] > 0).count() * 100 / (icon.w * icon.h) as usize)
    };
    let covers = ["tall", "cube", "lost"].map(|name| shades(name).unwrap());
    assert!(covers[1] > covers[0] && covers[0] > 10, "{covers:?}");
    assert_eq!(shades("hidden"), Ok(0));
    assert_eq!(shades("bare"), Err("there is no model \"minecraft:gone\"".into()));
}

/// The wand of the example pack, with boxes that lie askew.
#[test]
fn the_examples_wand_is_an_item_on_bedrock() {
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/packs/frostfall.zip/assets/frostfall");
    let names = ["items/frost_wand.json", "models/item/frost_wand.json", "textures/item/frost_wand.png"];
    let files = names.map(|name| {
        let contents = std::fs::read(from.join(name)).unwrap();
        ("frostfall".to_string(), PackFile { edition: PackEdition::Java, path: format!("frostfall/{name}"), contents })
    });
    let _content = with_content(Registry::build(check(Declared { pack_files: files.into(), ..Default::default() }), 900).unwrap());
    let wand = item_stack("stick[item_model=\"frostfall:frost_wand\"]").unwrap();
    let item = of(&wand).expect("it has a look of its own");
    assert_eq!(item.id, "flint:look_0");
    let own = BTreeMap::from_iter(zip::read(&get().unwrap().bedrock_pack().unwrap().zip));
    let geometry: Json = own.iter().filter(|(path, _)| path.starts_with("models/entity/")).map(|(_, b)| serde_json::from_slice(b).unwrap()).next().unwrap();
    let bones = geometry["minecraft:geometry"][0]["bones"].as_array().unwrap();
    assert_eq!(bones.iter().filter_map(|b| b["cubes"].as_array()).map(Vec::len).sum::<usize>(), 5, "{geometry}");
    let icon = Image::decode_png_within(&own["textures/items/flint_look_icon_0.png"], 1024).unwrap();
    let drawn = (0..icon.w * icon.h).filter(|i| icon.get(i % icon.w, i / icon.w)[3] > 0).count();
    assert!(drawn as u32 > icon.w * icon.h / 20 && (drawn as u32) < icon.w * icon.h / 2, "{drawn} of {} x {}", icon.w, icon.h);
}

#[test]
fn what_is_built_wrong_is_as_the_game_has_it() {
    let texts = [
        r#"{"model":{"type":"model","model":"wands:item/gone"}}"#,
        r#"{"model":{"type":"model","model":"wands:item/round"}}"#,
        r#"{"model":{"type":"special","base":"item/chest"}}"#,
        r#"{"model":{"type":"model","model":"wands:item/bare"}}"#,
        "[]",
        "{",
    ];
    let names: Vec<String> = (0..texts.len()).map(|i| format!("wands/items/i{i}.json")).collect();
    let mut more: Vec<(&str, Vec<u8>)> = names.iter().map(String::as_str).zip(texts.map(Vec::from)).collect();
    more.push(("wands/models/item/round.json", br#"{"parent":"wands:item/round"}"#.to_vec()));
    more.push(("wands/models/item/bare.json", br#"{"parent":"item/generated","textures":{"layer0":"wands:item/nothing"}}"#.to_vec()));
    let reg = built(&more);
    assert!(reg.item_looks.is_none());
}

#[test]
fn a_box_is_drawn_as_it_lies_in_a_slot() {
    let _content = with_content(built(&[("wands/items/ice.json", br#"{"model":{"type":"model","model":"wands:item/ice"}}"#.to_vec())]));
    let pack = BTreeMap::from_iter(zip::read(&get().unwrap().bedrock_pack().unwrap().zip));
    let icon = Image::decode_png_within(&pack["textures/items/flint_look_icon_0.png"], 1024).unwrap();
    // As bright as Java's game has its sides (measured in its picture of a white block), and the corners are empty.
    let at = |x: f32, y: f32| icon.get((x * icon.w as f32) as u32, (y * icon.h as f32) as u32);
    let (top, left, right) = (at(0.5, 0.25), at(0.25, 0.6), at(0.75, 0.6));
    let part = |side: [u8; 4]| (side[2] as f32 / top[2] as f32 * 100.0).round();
    assert_eq!((part(left), part(right)), (65.0, 40.0), "{top:?} {left:?} {right:?}");
    assert_eq!((at(0.02, 0.02)[3], at(0.98, 0.98)[3]), (0, 0));
}

#[test]
fn bottles_have_the_colour_of_what_is_in_them() {
    let stacks = [
        "potion[potion_contents={custom_color:7561558}]",
        "lingering_potion[potion_contents={custom_effects:[{id:\"minecraft:blindness\",duration:200}]}]",
        "potion[potion_contents={potion:\"minecraft:swiftness\"}]",
        "potion[potion_contents={custom_effects:[{id:\"minecraft:blindness\",duration:200,show_particles:false}]}]",
        "arrow",
    ];
    let stacks = stacks.map(|s| item_stack(s).unwrap());
    assert_eq!(bottles::colour(&stacks[0]), Some([0x73, 0x61, 0x56]));
    assert_eq!(bottles::colour(&stacks[1]), Some([0x1f, 0x1f, 0x23]));
    assert!(stacks[2..].iter().all(|s| bottles::colour(s).is_none()));

    // The game's own files, as far as they are asked for.
    let game = |id: &str| match id {
        "item/potion_overlay" => Some(picture([255; 4])),
        "item/potion" | "item/lingering_potion" => Some(Image::new(16, 16).encode_png()),
        _ => None,
    };
    let (packs, mut files) = (BTreeMap::new(), BTreeMap::new());
    let looks = Found::read(&packs, &game, &[]).items(&stacks, [&heads::Known::default(); 2], 900, &mut files);
    assert_eq!(looks.items.len(), 2);
    let own = |s: &str| looks.of(&item_stack(s).unwrap()).map(|it| (it.display.as_str(), it.uses.as_ref().unwrap().kind));
    assert_eq!(own("potion[potion_contents={custom_color:7561558}]"), Some(("Potion", Kind::Food { drink: true })));
    // Another brown is near enough, a red is not, and water's blue is what the game has.
    assert_eq!(own("potion[potion_contents={custom_color:7560000}]"), Some(("Potion", Kind::Food { drink: true })));
    for none in ["{custom_color:16711680}", "{custom_color:3694022}", "{potion:\"minecraft:healing\"}", "{}"] {
        assert_eq!(own(&format!("potion[potion_contents={none}]")), None, "{none}");
    }
    let icon = Image::decode_png_within(&files["textures/items/flint_look_icon_0.png"], 1024).unwrap();
    assert_eq!(icon.get(icon.w / 2, icon.h / 2), [0x73, 0x61, 0x56, 255]);
    assert!(matches!(own("lingering_potion[potion_contents={custom_color:2039587}]"), Some(("Lingering Potion", _))));
    assert_eq!(own("splash_potion[potion_contents={custom_color:7561558}]"), None);
}

/// Heads whose skins the server knows as it starts look like themselves in slots, hands and on displays.
#[test]
fn a_head_looks_like_its_owner() {
    use crate::skin::heads::{Known, tests::IN_TEST};
    let skin = |face: [u8; 4], side: [u8; 4]| {
        let mut i = Image::new(64, 64);
        i.blit(&Image { w: 1, h: 1, rgba: face.into() }, [0, 0, 1, 1], [8, 8, 8, 8], false);
        i.blit(&Image { w: 1, h: 1, rgba: side.into() }, [0, 0, 1, 1], [0, 8, 8, 8], false);
        i
    };
    let whose = [("@friend".to_string(), 0), ("@other".to_string(), 1), ("minecraft:entity/player/wide/kai".to_string(), 1)];
    let known = Known { pictures: vec![skin([200, 0, 0, 255], [0, 200, 0, 255]), skin([0, 0, 200, 255], [0, 0, 100, 255])], whose: whose.into() };
    IN_TEST.set(Some(Box::leak(Box::new(known))));
    let wand = r#"{"model":{"type":"model","model":"wands:item/fire"}}"#;
    let _content = with_content(built(&[("wands/items/wand.json", wand.into())]));
    IN_TEST.set(None);

    let (friend, other) = (seen_as("player_head[profile=Friend]").unwrap(), seen_as("player_head[profile=Other]").unwrap());
    assert_ne!(friend, other);
    assert_eq!(seen_as("player_head[profile={texture:\"entity/player/wide/kai\"}]"), Some(other));
    for plain in ["player_head", "player_head[profile=Nobody]", "zombie_head"] {
        assert_eq!(seen_as(plain), None, "{plain}");
    }
    let stack = item_stack("player_head[profile=Friend]").unwrap();
    assert_eq!(of(&stack).unwrap().max_stack, 64);
    let saved = crate::bedrock::item_disk_nbt(&stack).unwrap();
    assert_eq!(saved.compound("tag").and_then(|t| t.compound("display")).and_then(|d| d.str("Name")), Some("§rFriend's Head"));

    // In a slot the face looks to the right, and its right side to the left. (The client shows that: Java 26.4.1.)
    let pack: BTreeMap<String, Vec<u8>> = zip::read(&get().unwrap().bedrock_pack().unwrap().zip).into_iter().collect();
    let icons: Vec<Image> =
        pack.iter().filter(|(path, _)| path.starts_with("textures/items/flint_look_icon_")).map(|(_, png)| Image::decode_png(png).unwrap()).collect();
    let red = icons.iter().find(|i| i.rgba.chunks_exact(4).any(|p| p[0] > 50 && p[1] == 0)).expect("the friend's icon");
    let (w, h) = (red.w, red.h);
    let (left, right) = (red.get(w * 5 / 16, h * 9 / 16), red.get(w * 11 / 16, h * 9 / 16));
    assert!(left[1] > 90 && left[0] == 0 && right[0] > 60 && right[1] == 0, "{left:?} {right:?}");
    // They share what they are made of.
    let named = |part: &str, end: &str| pack.keys().filter(|p| p.starts_with(part) && p.ends_with(end)).cloned().collect::<Vec<_>>();
    assert_eq!(named("models/entity/flint_head", ""), ["models/entity/flint_head.geo.json"]);
    assert_eq!((named("attachables/flint_look", ".json").len(), named("models/entity/flint_stand", ".geo.json").len()), (2, 1));
    let shown = on_display(&stack).expect("a display shows it");
    assert_eq!((shown.thing, on_display(&item_stack("player_head[profile=Other]").unwrap()).unwrap().thing), (Some(0), Some(1)));
}

/// So do those with the skin of a plugin (`content.skins`).
#[test]
fn a_head_with_the_skin_of_a_plugin() {
    let file = |path: &str, contents: Vec<u8>| ("wands".to_string(), PackFile { edition: PackEdition::Java, path: path.into(), contents });
    let wand = r#"{"model":{"type":"model","model":"minecraft:item/apple"}}"#;
    let mut skin = Image::new(64, 64);
    skin.rgba.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[10, 120, 200, 255]));
    let keeper = crate::plugin::CustomSkin { name: "keeper".into(), picture: skin.encode_png(), slim: false };
    let declared = Declared { pack_files: vec![file("wands/items/wand.json", wand.into())], skins: vec![("market".into(), keeper)], ..Default::default() };
    let _content = with_content(Registry::build(check(declared), 900).unwrap());
    let head = seen_as("player_head[profile={texture:\"market:skin/keeper\"}]").expect("it is known");
    assert_ne!(seen_as("stick[item_model=\"wands:wand\"]"), Some(head));
    assert_eq!(seen_as("player_head[profile={texture:\"market:skin/nobody\"}]"), None);
}

/// What data packs make of the game's own items without a resource pack: a thing that looks like another one, a wand, a hat.
#[test]
fn things_of_data_packs_look_and_work_as_they_say() {
    // The game's own files, as far as they are asked for.
    let game = |id: &str| -> Option<Vec<u8>> {
        let is = |model: &str| Some(format!(r#"{{"model":{{"type":"minecraft:model","model":"minecraft:{model}"}}}}"#).into_bytes());
        match id {
            "items/diamond_block.json" => is("block/diamond_block"),
            "items/air.json" => is("item/air"),
            "items/ominous_trial_key.json" => is("item/trial_key"),
            "items/shield.json" => Some(br#"{"model":{"type":"minecraft:special","model":{"type":"minecraft:shield"}}}"#.to_vec()),
            "block/diamond_block.json" => Some(
                br##"{"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{"up":{"texture":"#all"},"north":{"texture":"#all"},"east":{"texture":"#all"}}}],
                    "display":{"gui":{"rotation":[30,225,0],"scale":[0.625,0.625,0.625]}},"textures":{"all":"minecraft:block/diamond_block"}}"##
                    .to_vec(),
            ),
            "item/trial_key.json" => Some(br#"{"parent":"minecraft:item/generated","textures":{"layer0":"minecraft:item/trial_key"}}"#.to_vec()),
            "block/diamond_block" => Some(crate::plugin::content::tests::png(16, [90, 230, 220, 255])),
            "item/trial_key" => Some(picture([90, 90, 200, 255])),
            _ => None,
        }
    };
    let block = "poisonous_potato[item_model=\"minecraft:diamond_block\"]";
    let gone = "stick[item_model=\"air\"]";
    let wand = "blaze_rod[consumable={consume_seconds:99999f,animation:\"bow\"}]";
    let snack = "trial_key[food={nutrition:4,saturation:2f},consumable={consume_seconds:1f}]";
    let hat = "ominous_trial_key[equippable={slot:\"head\"}]";
    let head = "poisonous_potato[item_model=\"minecraft:player_head\",profile=Friend]";
    let worn_out = "clock[max_damage=1024,max_stack_size=1]";
    let given = [worn_out, block, gone, wand, snack, hat, head, "stick[item_model=\"shield\"]", "potato[item_model=\"minecraft:diamond\"]"];
    let stacks = given.map(|s| item_stack(s).unwrap());
    let friend = heads::Known { pictures: vec![Image::new(64, 64)], whose: [("@friend".to_string(), 0)].into() };
    let (packs, mut files) = (BTreeMap::new(), BTreeMap::new());
    let looks = Found::read(&packs, &game, &stacks).items(&stacks, [&friend, &heads::Known::default()], 900, &mut files);
    let own = |s: &str| looks.of(&item_stack(s).unwrap()).map(|it| (it.id.as_str(), it.icon.as_str(), it.uses.as_ref().unwrap().kind));

    let icon = |s: &str| Image::decode_png_within(&files[&format!("textures/items/{}.png", own(s).expect(s).1)], 1024).unwrap();
    let seen = |i: &Image| i.rgba.chunks_exact(4).filter(|p| p[3] > 0).count();
    assert!(seen(&icon(block)) > 100 && icon(block).rgba.chunks_exact(4).all(|p| p[3] == 0 || p[1] > p[0]));
    assert_eq!(seen(&icon(gone)), 0);
    // It is held like a bow for as long as one likes, and what looks as it always does has the picture that Bedrock has of it.
    let held = item_uses::Held { pose: super::super::HeldPose::Bow, lasts: Some(65535), speed: 0.2 };
    assert_eq!(own(wand).map(|(_, icon, kind)| (icon, kind)), Some(("flint_own_icon_blaze_rod", Kind::Held(held))));
    assert_eq!(own(snack).map(|(_, icon, kind)| (icon, kind)), Some(("flint_own_icon_trial_key", Kind::Food { drink: false })));
    let clock = looks.of(&stacks[0]).unwrap();
    assert_eq!((clock.icon.as_str(), clock.max_stack, clock.uses.as_ref().unwrap().info.max_damage), ("flint_own_icon_clock", 1, 1024));
    // On a head it has to be told how it lies there.
    let attachable = String::from_utf8(files[&format!("attachables/{}.json", own(hat).unwrap().0.replace(':', "_"))].clone()).unwrap();
    assert!(attachable.contains("geometry.flint_look_"), "{attachable}");
    assert_eq!(looks.of(&stacks[5]).unwrap().uses.as_ref().unwrap().info.equip_slot, slot::HEAD);
    let icon_of_one = own("player_head[profile=Friend]").map(|(_, icon, _)| icon);
    assert!(icon_of_one.is_some() && own(head).map(|(_, icon, _)| icon) == icon_of_one);

    // Everything else is what it is to them.
    let others = [
        "blaze_rod",
        "clock[max_stack_size=1]",
        "blaze_rod[custom_name=\"Rod\"]",
        "blaze_rod[consumable={consume_seconds:0f}]",
        "diamond_block[item_model=\"diamond_block\"]",
        "apple[consumable={consume_seconds:3f}]",
        "stick[item_model=\"shield\"]",
        "stick[item_model=\"minecraft:nothing\"]",
        "poisonous_potato[item_model=\"minecraft:player_head\"]",
        "shield[item_model=\"minecraft:diamond_block\"]",
    ];
    for s in others {
        assert_eq!(own(s), None, "{s}");
    }
}

/// Without any plugin or resource pack there is a pack for them too, but only if data packs give out such a thing.
#[test]
fn data_packs_alone_are_worth_a_pack() {
    // (What was seen of the packs counts for the whole process.)
    let Some(_) = own_process(module_path!(), "data_packs_alone_are_worth_a_pack") else { return };
    let nothing = || check(Declared::default());
    given::want();
    given::seen("function/plain.mcfunction", b"give @s apple[custom_model_data={floats:[1f]}]\ngive @s paper[item_model=\"diamond\"]");
    assert!(Registry::build(nothing(), 900).is_none());
    given::seen("function/wand.mcfunction", b"give @s stick[consumable={consume_seconds:9999f,animation:\"none\"}]");
    let _content = with_content(Registry::build(nothing(), 900).expect("a wand"));
    assert_eq!(seen_as("stick[consumable={consume_seconds:9999f,animation:\"none\"},custom_name=\"Wand\"]"), Some("flint:look_0"));
    assert_eq!(seen_as("stick[custom_name=\"Wand\"]"), None);
    let content = get().unwrap();
    assert!(content.bedrock_pack().is_some() && content.java_pack().is_none());
}
