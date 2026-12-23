//! What items and recipes there are, for plugins that show or look them up
//! (`server.items`, `server.recipes-for`, `server.recipes-using`, `server.would-make`).

use super::content::{self, Tab};
use super::recipes::full_id;
use super::{CreativeTab, ItemInfo, ItemStack, Product, RecipeInfo, RecipePlace};
use crate::data::items::ITEMS;
use crate::game::item::ItemStack as Stack;
use crate::game::machine::brewing_recipe;
use crate::game::menu::smithing;
use crate::game::recipe::{Ing, Kind, Station, recipes};
use crate::game::{api_stack, game_stack};

/// Every item: vanilla's as the creative inventory lists them, those that are in no tab, and
/// the plugins' own.
pub fn items() -> Vec<ItemInfo> {
    let mut tabs: Vec<Option<CreativeTab>> = vec![None; ITEMS.len()];
    let mut order = Vec::with_capacity(ITEMS.len());
    let creative = crate::bedrock::creative_inventory();
    for (s, group) in &creative.items {
        let at = s.id as usize;
        if tabs[at].is_none() && content::item_id_of(s).is_none() {
            tabs[at] = Some(tab(creative.groups[*group as usize].0));
            order.push(at);
        }
    }
    // (The first is air.)
    let unlisted = (1..ITEMS.len()).filter(|&i| tabs[i].is_none());
    let vanilla = order.iter().copied().chain(unlisted).map(|i| {
        let it = &ITEMS[i];
        ItemInfo { id: format!("minecraft:{}", it.name), name: it.display.to_string(), max_stack: it.max_stack, tab: tabs[i] }
    });
    let own = content::get().into_iter().flat_map(|c| {
        // Plugin by plugin, as the categories of the creative inventory have them.
        let mut categories: Vec<&content::Category> = c.categories.iter().collect();
        categories.sort_by_key(|of| (of.display.to_lowercase(), &of.key));
        categories.into_iter().flat_map(move |of| of.items.iter().map(move |&i| (of.tab, &c.items[i])))
    });
    let own = own.map(|(of, it)| ItemInfo { id: it.id.clone(), name: it.display.clone(), max_stack: it.max_stack, tab: Some(tab(of as u8)) });
    vanilla.chain(own).collect()
}

/// A tab by Bedrock's number for it.
fn tab(number: u8) -> CreativeTab {
    match number {
        n if n == Tab::Construction as u8 => CreativeTab::Construction,
        n if n == Tab::Nature as u8 => CreativeTab::Nature,
        n if n == Tab::Items as u8 => CreativeTab::Items,
        _ => CreativeTab::Equipment,
    }
}

/// The id plugins know a stack by.
fn is(s: &Stack, id: &str) -> bool {
    match content::item_id_of(s) {
        Some(own) => own == id,
        None => !s.is_empty() && id.strip_prefix("minecraft:") == Some(s.info().name),
    }
}

pub fn recipes_for(item: &str) -> Vec<RecipeInfo> {
    let id = full_id(item);
    pick(|_, makes| is(makes, &id))
}

pub fn recipes_using(item: &str) -> Vec<RecipeInfo> {
    let id = full_id(item);
    pick(|takes, _| takes.iter().flatten().any(|s| is(s, &id)))
}

/// The recipes with these ingredients and this result.
fn pick(wanted: impl Fn(&[Vec<Stack>], &Stack) -> bool) -> Vec<RecipeInfo> {
    let all = recipes().list.iter().filter(|r| !r.kind.makes_nothing());
    all.filter_map(|r| {
        let (place, width, takes, makes, cook_ticks) = laid_out(&r.kind)?;
        if !wanted(&takes, &makes) {
            return None;
        }
        let ingredients = takes.iter().map(|any| any.iter().filter_map(api_stack).collect::<Vec<ItemStack>>()).collect();
        Some(RecipeInfo { id: full_id(&r.key), place, width, ingredients, makes: api_stack(&makes)?, cook_ticks })
    })
    .collect()
}

/// Where a recipe is made, how wide its shape is, what goes in, what comes out and how long
/// it cooks. None for those whose result depends on more than which items go in.
fn laid_out(kind: &Kind) -> Option<(RecipePlace, Option<u8>, Vec<Vec<Stack>>, Stack, u32)> {
    let any = |i: &Option<Ing>| i.as_ref().map(Ing::shown).unwrap_or_default();
    let (place, takes, makes) = match kind {
        Kind::Shaped { w, cells, result, .. } => {
            return Some((RecipePlace::Crafting, Some(*w), cells.iter().map(any).collect(), result.clone(), 0));
        }
        Kind::Cooking { station, ing, result, time, .. } => {
            let place = match station {
                Station::Furnace => RecipePlace::Furnace,
                Station::Blast => RecipePlace::BlastFurnace,
                Station::Smoker => RecipePlace::Smoker,
                Station::Campfire => RecipePlace::Campfire,
            };
            return Some((place, None, vec![ing.shown()], result.clone(), cooked_in(*station, *time)));
        }
        Kind::Shapeless { ings, result } => (RecipePlace::Crafting, ings.iter().map(Ing::shown).collect(), result.clone()),
        Kind::Transmute { input, material, min, result, .. } => {
            let materials = std::iter::repeat_n(material, (*min).max(1) as usize);
            (RecipePlace::Crafting, std::iter::once(input).chain(materials).map(Ing::shown).collect(), Stack::new(result.item?, result.count))
        }
        Kind::Stonecutting { ing, result } => (RecipePlace::Stonecutter, vec![ing.shown()], result.clone()),
        Kind::SmithingTransform { template, base, addition, result } => {
            (RecipePlace::SmithingTable, vec![any(template), base.shown(), any(addition)], result.clone())
        }
        Kind::Brewing { input, reagent, output } => (RecipePlace::BrewingStand, vec![input.shown(), reagent.shown()], output.clone()),
        _ => return None,
    };
    Some((place, None, takes, makes, 0))
}

/// What these make in that place: the recipes and their results.
pub fn would_make(place: RecipePlace, items: &[Option<ItemStack>], width: u8) -> Result<Vec<Product>, String> {
    let most = match place {
        RecipePlace::Crafting => 9,
        RecipePlace::SmithingTable => 3,
        RecipePlace::BrewingStand => 2,
        _ => 1,
    };
    if items.len() > most {
        return Err(format!("{} items are more than the {most} that go in there", items.len()));
    }
    let given: Vec<Stack> = items.iter().map(|s| s.as_ref().map_or(Ok(Stack::EMPTY), game_stack)).collect::<Result<_, _>>()?;
    let all = recipes();
    let one = |i: usize| given.get(i).unwrap_or(&Stack::EMPTY);
    // What a single recipe makes of one of each.
    let simple = |i: u16, makes: Stack| {
        let (cook_ticks, experience) = match &all.get(i).kind {
            Kind::Cooking { station, time, xp, .. } => (cooked_in(*station, *time), *xp),
            _ => (0, 0.0),
        };
        let left = given.iter().map(|s| all.left_of(s).as_ref().and_then(api_stack)).collect();
        Some(Product { recipe: full_id(&all.get(i).key), makes: api_stack(&makes)?, left, cook_ticks, experience })
    };
    let cooked = |station| {
        let i = all.cooking(station, one(0))?;
        let Kind::Cooking { result, .. } = &all.get(i).kind else { return None };
        simple(i, result.clone())
    };
    Ok(match place {
        RecipePlace::Crafting => {
            let w = width as usize;
            if !(1..=3).contains(&w) || given.len() % w != 0 || given.len() / w > 3 {
                return Err(format!("{} cells are no grid that is {w} wide", given.len()));
            }
            let made = all.craft(&given, w).and_then(|(i, makes)| {
                let left = all.remaining(i, &given).iter().map(api_stack).collect();
                Some(Product { left, ..simple(i, makes)? })
            });
            made.into_iter().collect()
        }
        RecipePlace::Furnace => cooked(Station::Furnace).into_iter().collect(),
        RecipePlace::BlastFurnace => cooked(Station::Blast).into_iter().collect(),
        RecipePlace::Smoker => cooked(Station::Smoker).into_iter().collect(),
        RecipePlace::Campfire => cooked(Station::Campfire).into_iter().collect(),
        RecipePlace::Stonecutter => {
            let cut = |i: u16| match &all.get(i).kind {
                Kind::Stonecutting { result, .. } => simple(i, result.clone()),
                _ => None,
            };
            if one(0).is_empty() { Vec::new() } else { all.stonecutting(one(0)).into_iter().filter_map(cut).collect() }
        }
        RecipePlace::SmithingTable => smithing(one(0), one(1), one(2)).and_then(|(i, makes)| simple(i, makes)).into_iter().collect(),
        RecipePlace::BrewingStand => {
            let brewed = brewing_recipe(one(0), one(1)).and_then(|i| match &all.get(i).kind {
                Kind::Brewing { output, .. } => simple(i, output.clone()),
                _ => None,
            });
            brewed.into_iter().collect()
        }
    })
}

/// How long something cooks there, from the time its recipe has. (The recipes have a furnace's
/// time; fuel burns twice as fast in the quick two.)
fn cooked_in(station: Station, time: i32) -> u32 {
    let faster = if matches!(station, Station::Blast | Station::Smoker) { 2 } else { 1 };
    time.max(0) as u32 / faster
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(any: &[ItemStack]) -> Vec<&str> {
        any.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn every_item_is_listed_once_with_its_tab() {
        let _content = content::tests::with_test_blocks();
        let all = items();
        let mut seen: Vec<&str> = all.iter().map(|i| i.id.as_str()).collect();
        let own = content::get().unwrap().items.len();
        assert_eq!(seen.len(), ITEMS.len() - 1 + own);
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), all.len());
        let of = |id: &str| all.iter().find(|i| i.id == id).map(|i| (i.name.as_str(), i.max_stack, i.tab));
        assert_eq!(of("minecraft:oak_planks"), Some(("Oak Planks", 64, Some(CreativeTab::Construction))));
        assert_eq!(of("minecraft:diamond_sword"), Some(("Diamond Sword", 1, Some(CreativeTab::Equipment))));
        assert_eq!(of("minecraft:poppy").unwrap().2, Some(CreativeTab::Nature));
        assert_eq!(of("minecraft:command_block").unwrap().2, None);
        assert_eq!(of("minecraft:air"), None);
        assert_eq!(of("flint_test:shard"), Some(("Shard", 16, Some(CreativeTab::Items))));
        assert_eq!(of("flint_test:planks").unwrap().2, Some(CreativeTab::Construction));
        // The plugins' own come last.
        assert!(all[all.len() - own..].iter().all(|i| i.id.starts_with("flint_test:")));
    }

    #[test]
    fn recipes_are_found_by_what_they_make_and_take() {
        // A shape: the cells of the rows, with every item that will do.
        let sticks = recipes_for("minecraft:stick");
        let stick = sticks.iter().find(|r| r.id == "minecraft:stick").expect("sticks are made of planks");
        assert_eq!((stick.place, stick.width, stick.ingredients.len(), stick.makes.count), (RecipePlace::Crafting, Some(1), 2, 4));
        assert!(stick.ingredients.iter().all(|any| ids(any).contains(&"minecraft:oak_planks") && any.len() > 10));
        let pick = &recipes_for("diamond_pickaxe")[0];
        assert_eq!((pick.width, pick.ingredients.len()), (Some(3), 9));
        assert!(pick.ingredients[3].is_empty() && ids(&pick.ingredients[4]) == ["minecraft:stick"]);
        // Cooking.
        let iron = recipes_for("minecraft:iron_ingot");
        let cooked = iron.iter().find(|r| r.place == RecipePlace::BlastFurnace && ids(&r.ingredients[0]) == ["minecraft:raw_iron"]).unwrap();
        assert_eq!((cooked.cook_ticks, cooked.width), (100, None));
        // Smithing: template, base, addition.
        let smithed = recipes_for("minecraft:netherite_sword");
        assert_eq!(smithed[0].place, RecipePlace::SmithingTable);
        assert_eq!(ids(&smithed[0].ingredients[1]), ["minecraft:diamond_sword"]);
        // Brewing: the bottles say which potion they hold.
        let brewed = recipes_using("minecraft:sugar");
        let swift =
            brewed.iter().find(|r| r.place == RecipePlace::BrewingStand && r.makes.components.as_ref().is_some_and(|c| c.contains("swiftness"))).unwrap();
        assert!(swift.ingredients[0].iter().any(|s| s.components.as_ref().is_some_and(|c| c.contains("awkward"))));
        assert_eq!(ids(&swift.ingredients[1]), ["minecraft:sugar"]);
        // What goes in, and what nobody makes or knows.
        assert!(recipes_using("minecraft:stick").iter().any(|r| r.makes.id == "minecraft:ladder"));
        assert!(recipes_for("minecraft:bedrock").is_empty() && recipes_using("gems:nothing").is_empty());
    }

    #[test]
    fn things_put_together_make_what_the_game_has_them_make() {
        let one = |id: &str| Some(ItemStack { id: id.into(), count: 5, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None });
        let with = |id: &str, components: &str| Some(ItemStack { components: Some(components.into()), ..one(id).unwrap() });
        let short = |made: Vec<Product>| made.into_iter().map(|p| (p.recipe, p.makes.id, p.makes.count)).collect::<Vec<_>>();
        let is = |recipe: &str, id: &str, count: u8| (recipe.to_string(), id.to_string(), count);

        // A cake, with the buckets that stay, and the same things in another order.
        let row = |ids: [&str; 3]| ids.map(one).to_vec();
        let cake = [row(["milk_bucket"; 3]), row(["sugar", "egg", "sugar"]), row(["wheat"; 3])].concat();
        let made = would_make(RecipePlace::Crafting, &cake, 3).unwrap();
        assert_eq!(
            made[0].left.iter().map(|l| l.as_ref().map(|s| s.id.as_str())).collect::<Vec<_>>(),
            [vec![Some("minecraft:bucket"); 3], vec![None; 6]].concat()
        );
        assert_eq!(short(made), [is("minecraft:cake", "minecraft:cake", 1)]);
        assert!(would_make(RecipePlace::Crafting, &[&cake[3..], &cake[..3]].concat(), 3).unwrap().is_empty());
        // Those whose result is another each time: rockets, two worn tools.
        let rocket = would_make(RecipePlace::Crafting, &[one("paper"), one("gunpowder"), one("gunpowder"), None], 2).unwrap();
        assert!(
            rocket[0].makes.id == "minecraft:firework_rocket" && rocket[0].makes.components.as_ref().is_some_and(|c| c.contains("flight_duration")),
            "{rocket:?}"
        );
        let worn = Some(ItemStack { damage: 200, count: 1, ..one("minecraft:iron_sword").unwrap() });
        let mended = would_make(RecipePlace::Crafting, &[worn.clone(), worn], 2).unwrap();
        assert!(mended[0].makes.id == "minecraft:iron_sword" && (100..200).contains(&mended[0].makes.damage), "{mended:?}");

        // Fires, with their time.
        let ore = would_make(RecipePlace::BlastFurnace, &[one("raw_iron")], 0).unwrap();
        assert_eq!((ore[0].makes.id.as_str(), ore[0].cook_ticks), ("minecraft:iron_ingot", 100));
        assert!(ore[0].experience > 0.5 && would_make(RecipePlace::Smoker, &[one("raw_iron")], 0).unwrap().is_empty());
        // All that a stonecutter has to choose from.
        let cut = short(would_make(RecipePlace::Stonecutter, &[one("stone")], 0).unwrap());
        assert!(cut.len() > 3 && cut.iter().any(|c| c.1 == "minecraft:stone_slab" && c.2 == 2), "{cut:?}");
        // The smithing table keeps what is on the tool, the stand makes one potion of another.
        let smithed = would_make(
            RecipePlace::SmithingTable,
            &[one("netherite_upgrade_smithing_template"), with("diamond_sword", "{damage:7}"), one("netherite_ingot")],
            0,
        )
        .unwrap();
        assert_eq!((smithed[0].makes.id.as_str(), smithed[0].makes.damage), ("minecraft:netherite_sword", 7));
        let brewed = would_make(RecipePlace::BrewingStand, &[with("potion", "{potion_contents:{potion:\"minecraft:awkward\"}}"), one("sugar")], 0).unwrap();
        assert!(brewed[0].makes.components.as_ref().is_some_and(|c| c.contains("swiftness")), "{brewed:?}");

        // Nothing makes nothing, and what cannot be asked.
        for place in [RecipePlace::Crafting, RecipePlace::Furnace, RecipePlace::Stonecutter, RecipePlace::SmithingTable, RecipePlace::BrewingStand] {
            assert!(would_make(place, &[], 1).unwrap().is_empty(), "{place:?}");
            assert!(would_make(place, &[None], 1).unwrap().is_empty(), "{place:?}");
        }
        assert!(would_make(RecipePlace::Crafting, &cake, 2).is_err() && would_make(RecipePlace::Crafting, &cake, 0).is_err());
        assert!(would_make(RecipePlace::Furnace, &cake, 3).is_err() && would_make(RecipePlace::Furnace, &[one("gems:nothing")], 1).is_err());
    }
}
