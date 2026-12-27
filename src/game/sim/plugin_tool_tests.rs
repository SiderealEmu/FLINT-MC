//! Plugins' own tools, weapons and armour where vanilla goes by what an item is, and what the
//! enchanting table, the anvil, the grindstone and a crafting table make of them. (Which
//! numbers they have: `plugin::item_uses`.)

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::enchant;
use crate::game::menu::{Check, accepts, anvil, grindstone, smithing};
use crate::plugin::content::{self, tests::png};
use crate::plugin::{self as pl, ItemBehaviour, ToolKind, ToolTier};

fn item(name: &str, behaviour: ItemBehaviour) -> pl::CustomItem {
    pl::CustomItem {
        name: name.into(),
        display_name: name.into(),
        texture: png(16, [200, 30, 60, 255]),
        max_stack: 64,
        handheld: false,
        glint: false,
        behaviour,
        repaired_by: None,
        enchanting: None,
        in_hand: None,
        traits: None,
        song: None,
    }
}

fn tool(name: &str, kind: ToolKind, tier: ToolTier) -> pl::CustomItem {
    item(name, ItemBehaviour::Tool(pl::ToolSpec { kind, tier, durability: Some(400), attack_damage: None, attack_speed: None, swing: None }))
}

fn held(name: &str, durability: Option<u16>) -> pl::CustomItem {
    item(name, ItemBehaviour::Held(pl::HeldSpec { pose: pl::HeldPose::Bow, lasts: None, speed: 0.2, stages: Vec::new(), durability }))
}

fn armour(name: &str, piece: pl::ArmourPiece, look: pl::ArmourLook) -> pl::CustomItem {
    let spec = pl::ArmourSpec {
        piece,
        look,
        protection: None,
        toughness: None,
        knockback_resistance: None,
        durability: None,
        worn: None,
        view: None,
        shades: true,
        glides: false,
        wings: None,
    };
    item(name, ItemBehaviour::Armour(spec))
}

/// The items of a plugin `gems`, there until the guard goes.
fn gems() -> impl Drop {
    let by = |names: &[&str]| Some(names.iter().map(|s| s.to_string()).collect());
    let like = |id: &str, value| Some(pl::Enchanting { like: id.into(), value });
    let items = vec![
        item("ruby", ItemBehaviour::Plain),
        item("opal", ItemBehaviour::Plain),
        pl::CustomItem { repaired_by: by(&["gems:ruby", "#minecraft:planks"]), ..tool("pick", ToolKind::Pickaxe, ToolTier::Iron) },
        tool("axe", ToolKind::Axe, ToolTier::Iron),
        tool("shovel", ToolKind::Shovel, ToolTier::Gold),
        tool("hoe", ToolKind::Hoe, ToolTier::Stone),
        tool("sword", ToolKind::Sword, ToolTier::Diamond),
        pl::CustomItem { repaired_by: by(&[]), ..tool("knife", ToolKind::Sword, ToolTier::Iron) },
        pl::CustomItem { enchanting: like("minecraft:bow", 9), ..held("bow", Some(300)) },
        held("wand", Some(50)),
        held("horn", None),
        pl::CustomItem { enchanting: like("minecraft:trident", 0), ..item("charm", ItemBehaviour::Plain) },
        armour("cap", pl::ArmourPiece::Helmet, pl::ArmourLook::Leather),
        armour("crown", pl::ArmourPiece::Helmet, pl::ArmourLook::Gold),
    ];
    let items = items.into_iter().map(|i| ("gems".to_string(), i)).collect();
    content::tests::with_content(content::Registry::build(content::check(content::Declared { items, ..Default::default() }), 900).unwrap())
}

fn own(name: &str) -> ItemStack {
    let c = content::get().unwrap();
    c.stack(c.item(&format!("gems:{name}")).unwrap_or_else(|| panic!("{name} was refused")), 1)
}

fn vanilla(name: &str) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), 1)
}

fn worn(mut s: ItemStack, damage: u16) -> ItemStack {
    s.set_damage(damage);
    s
}

fn book(key: &str, level: i32) -> ItemStack {
    let mut s = vanilla("enchanted_book");
    enchant::write(&mut s, "stored_enchantments", &[(enchant::by_key(key).unwrap().id, level)]);
    s
}

/// The enchantments a stack can have put on it, by name.
fn fits(s: &ItemStack) -> Vec<&'static str> {
    enchant::all().iter().filter(|e| e.supports(s.enchants_as())).map(|e| e.key).collect()
}

/// A block with nothing above it, and a survival player who uses an item on its top.
fn used_on(s: &mut TestSim, block: &str, stack: ItemStack) -> (&'static str, u16) {
    let at = [4, -59, 4];
    s.set_block(4, -58, 4, 0, true);
    s.set_block(4, -59, 4, st(block, &[]), true);
    let (id, _rx) = join(s, [5.5, -60.0, 5.5]);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, stack);
    s.item_use_on(id, 0, slot, at, UP, false);
    let damage = s.players[&id].inv.slots[slot].damage();
    s.players.remove(&id);
    (registry().block_of(s.bs(at)).name, damage)
}

#[test]
fn plugin_tools_do_to_blocks_what_vanillas_do() {
    let mut s = sim("plugin_tools_on_blocks");
    let _content = gems();
    assert_eq!(used_on(&mut s, "oak_log", own("axe")), ("stripped_oak_log", 1));
    assert_eq!(used_on(&mut s, "waxed_copper_block", own("axe")), ("copper_block", 1));
    assert_eq!(used_on(&mut s, "grass_block", own("shovel")), ("dirt_path", 1));
    assert_eq!(used_on(&mut s, "dirt", own("hoe")), ("farmland", 1));
    // Each only its own trade, and what is no tool does nothing.
    assert_eq!(used_on(&mut s, "oak_log", own("shovel")), ("oak_log", 0));
    assert_eq!(used_on(&mut s, "grass_block", own("pick")), ("grass_block", 0));
    assert_eq!(used_on(&mut s, "oak_log", own("ruby")), ("oak_log", 0));
}

#[test]
fn plugin_tools_count_as_what_they_work_like() {
    let _content = gems();
    let is = |name: &str, tag: &str| own(name).in_tag(tag);
    assert!(is("sword", "swords") && is("sword", "#minecraft:swords") && !is("axe", "swords") && is("axe", "axes") && is("pick", "pickaxes"));
    assert!(!is("ruby", "compasses") && vanilla("recovery_compass").in_tag("compasses"), "a plugin's item is not the one it is made of");
    assert!(is("cap", "freeze_immune_wearables") && !is("crown", "freeze_immune_wearables") && is("crown", "piglin_safe_armor"));
    assert_eq!([shield::disable_seconds(&own("axe")), shield::disable_seconds(&own("sword")), shield::disable_seconds(&vanilla("iron_axe"))], [5.0, 0.0, 5.0]);
    assert!(own("sword").is_named("gems:sword") && !own("sword").is_named("minecraft:diamond_sword") && !own("sword").is_named("minecraft:recovery_compass"));
    // An amethyst cluster gives four shards to a pickaxe and two to anything else.
    let cluster = st("amethyst_cluster", &[]);
    let shards = |tool: &ItemStack| crate::game::loot::block_drops(cluster, Some(tool)).iter().map(|s| s.count).sum::<u8>();
    assert_eq!([shards(&own("pick")), shards(&vanilla("iron_pickaxe")), shards(&own("ruby"))], [4, 4, 2]);
}

#[test]
fn plugin_items_take_enchantments() {
    let _content = gems();
    let table = enchant::tag("in_enchanting_table");
    for (name, like) in
        [("pick", "iron_pickaxe"), ("axe", "iron_axe"), ("shovel", "golden_shovel"), ("sword", "diamond_sword"), ("cap", "leather_helmet"), ("bow", "bow")]
    {
        let (mine, theirs) = (own(name), vanilla(like));
        assert_eq!(fits(&mine), fits(&theirs), "{name}");
        for value in [5, 15, 30] {
            let offers = enchant::available(value, &mine, table);
            assert!(!offers.is_empty() && offers == enchant::available(value, &theirs, table), "{name} at {value}");
        }
        assert_eq!(mine.enchantability(), if name == "bow" { 9 } else { theirs.enchantability() }, "{name}");
    }
    // What only wears down is like a brush: books, no table.
    assert_eq!((fits(&own("wand")), own("wand").enchantability()), (fits(&vanilla("brush")), 0));
    assert!(fits(&own("wand")).contains(&"mending") && fits(&own("wand")).contains(&"unbreaking"));
    assert_eq!((fits(&own("charm")), own("charm").enchantability()), (fits(&vanilla("trident")), 0));
    assert!(fits(&own("ruby")).is_empty() && fits(&own("horn")).is_empty());
}

#[test]
fn anvils_repair_plugin_items() {
    let _content = gems();
    let with = |a: ItemStack, b: ItemStack| anvil(&a, &b, None, false);
    // A quarter of the durability for each ruby, and only for what it names.
    let mut rubies = own("ruby");
    rubies.count = 5;
    let out = with(worn(own("pick"), 250), rubies);
    assert_eq!((out.result.damage(), out.repair_count, out.cost), (0, 3, 3), "100, 100 and what is left");
    assert!(out.result.same_item(&own("pick")));
    assert_eq!(with(worn(own("pick"), 250), vanilla("oak_planks")).result.damage(), 150);
    for no in [own("opal"), vanilla("iron_ingot"), vanilla("recovery_compass"), own("axe"), vanilla("iron_pickaxe")] {
        assert!(with(worn(own("pick"), 250), no.clone()).result.is_empty(), "{no:?}");
    }
    // What says nothing is repaired as vanilla's is, and an empty list means nothing.
    assert_eq!(with(worn(own("axe"), 100), vanilla("iron_ingot")).result.damage(), 0);
    assert_eq!(with(worn(own("cap"), 10), vanilla("leather")).result.damage(), 0);
    assert!(with(worn(own("knife"), 100), vanilla("iron_ingot")).result.is_empty() && with(worn(own("bow"), 100), vanilla("string")).result.is_empty());
    // Nothing of vanilla's is repaired with a plugin's item.
    assert!(with(worn(vanilla("iron_pickaxe"), 100), own("ruby")).result.is_empty());
    // Two of one: what is left of both and 12 percent.
    let out = with(worn(own("pick"), 300), worn(own("pick"), 350)).result;
    assert_eq!((out.damage(), out.same_item(&own("pick"))), (400 - (100 + 50 + 48), true));
    // Books.
    let out = with(own("pick"), book("efficiency", 4)).result;
    assert_eq!((out.enchantment("efficiency"), out.same_item(&own("pick"))), (4, true));
    assert!(with(own("pick"), book("sharpness", 1)).result.is_empty() && with(own("ruby"), book("vanishing_curse", 1)).result.is_empty());
    assert_eq!(with(own("bow"), book("power", 3)).result.enchantment("power"), 3);
    assert_eq!(with(own("wand"), book("mending", 1)).result.enchantment("mending"), 1);
}

#[test]
fn two_plugin_tools_make_one() {
    let _content = gems();
    let (a, b) = (worn(own("sword"), 300), worn(own("sword"), 350));
    // What is left of both and 5 percent: 100 + 50 + 20.
    let ground = grindstone(&a, &b);
    assert_eq!((ground.damage(), ground.same_item(&own("sword"))), (230, true));
    assert!(grindstone(&a, &own("axe")).is_empty() && grindstone(&a, &worn(vanilla("recovery_compass"), 0)).is_empty());
    let mut sharp = own("sword");
    enchant::write(&mut sharp, "enchantments", &[(enchant::by_key("sharpness").unwrap().id, 3)]);
    assert_eq!(grindstone(&sharp, &ItemStack::EMPTY).enchantment("sharpness"), 0);

    let craft =
        |a: &ItemStack, b: &ItemStack| crate::game::recipe::recipes().craft(&[a.clone(), b.clone(), ItemStack::EMPTY, ItemStack::EMPTY], 2).map(|(_, s)| s);
    assert_eq!(craft(&a, &b), Some(worn(own("sword"), 230)));
    assert_eq!(craft(&a, &own("axe")), None);
}

/// Vanilla's armour takes trims, and so does a plugin's that works like it.
#[test]
fn plugin_armour_is_trimmed() {
    let _content = gems();
    let (coast, gold) = (vanilla("coast_armor_trim_smithing_template"), vanilla("gold_ingot"));
    let cap = worn(own("cap"), 7);
    assert!(accepts(Check::Base, &cap) && accepts(Check::Base, &own("crown")));
    assert!(!accepts(Check::Base, &own("ruby")) && !accepts(Check::Base, &own("wand")) && !accepts(Check::Base, &vanilla("recovery_compass")));
    let (_, trimmed) = smithing(&coast, &cap, &gold).unwrap();
    assert!(trimmed.same_item(&cap) && trimmed.damage() == 7, "the same cap: {trimmed:?}");
    let name = |k: &str| trimmed.component("trim").unwrap().as_compound().unwrap().str(k).map(str::to_string);
    assert_eq!((name("material").as_deref(), name("pattern").as_deref()), (Some("minecraft:gold"), Some("minecraft:coast")));
    assert!(smithing(&coast, &trimmed, &gold).is_none_or(|(_, s)| s.is_empty()), "it has that trim");
    // An upgrade is something else: that is for vanilla's items, or a plugin's recipe.
    assert!(smithing(&vanilla("netherite_upgrade_smithing_template"), &own("sword"), &vanilla("netherite_ingot")).is_none());
    // A Java client puts it into the table's slot: the item they are all made of is one of those.
    let sets = |b: &[u8]| {
        let mut r = crate::net::buf::Reader::new(b);
        let n = r.var().unwrap();
        (0..n)
            .map(|_| (r.str(256).unwrap().to_string(), (0..r.var().unwrap()).map(|_| r.var().unwrap() as u16).collect::<Vec<u16>>()))
            .collect::<HashMap<_, _>>()
    };
    let body = crate::plugin::recipes::java_update_recipes(&crate::game::recipe::recipes().update_recipes, &[]);
    assert!(sets(&body)["minecraft:smithing_base"].contains(&content::carrier().unwrap()));
}
