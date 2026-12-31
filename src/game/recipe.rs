//! Vanilla recipes: crafting (shaped, shapeless and the special kinds), cooking,
//! stonecutting, smithing and brewing.
//!
//! `src/assets/recipes.nbt.gz` is written by `tools/extractor/RecipeDump.java` from vanilla's own
//! `RecipeManager`: every recipe in vanilla's codec form (so results carry components exactly
//! as vanilla saves them), the recipe-book entries as vanilla encodes them for the network,
//! the `update_recipes` packet body, the stonecutter order and the crafting remainders.
//! Matching and assembling follow the vanilla recipe classes of the same names.

use super::item::ItemStack;
use crate::data::items::{self, tags};
use crate::nbt::{Compound, Tag};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};
#[cfg(not(test))]
use std::sync::atomic::{AtomicPtr, Ordering};

static RAW: &[u8] = include_bytes!("../assets/recipes.nbt.gz");

pub const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];
/// `CommonColors.TEXTURE_TINT_COLORS` (leather dyeing).
const TEXTURE_TINT: [u32; 16] = [
    16383998, 16351261, 13061821, 3847130, 16701501, 8439583, 15961002, 4673362, 10329495, 1481884, 8991416, 3949738, 8606770, 6192150, 11546150, 1908001,
];
/// `FireworkExplosion.DEFAULT_COLOR_TINTS`.
pub const FIREWORK_TINT: [u32; 16] = [
    15790320, 15435844, 12801229, 6719955, 14602026, 4312372, 14188952, 4408131, 11250603, 2651799, 8073150, 2437522, 5320730, 3887386, 11743532, 1973019,
];

/// A set of items (an `Ingredient`): vanilla's by their numbers, and plugins' by their ids
/// (`plugin::content`), since those share one item, their carrier.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ing {
    vanilla: Box<[u16]>,
    /// None for nearly all of them, and there are thousands.
    plugins: Option<Box<Own>>,
}

/// The plugins' items among those an `Ing` takes.
#[derive(Clone, Debug, PartialEq)]
struct Own {
    ids: Box<[Box<str>]>,
    /// Vanilla's and the carrier.
    carried: Box<[u16]>,
}

impl Ing {
    pub fn new(mut vanilla: Vec<u16>, own: Vec<Box<str>>) -> Ing {
        let sorted = |v: &mut Vec<u16>| {
            v.sort_unstable();
            v.dedup();
        };
        sorted(&mut vanilla);
        let mut carried = Vec::new();
        if let Some(carrier) = crate::plugin::content::carrier().filter(|_| !own.is_empty()) {
            carried.extend_from_slice(&vanilla);
            carried.push(carrier);
            sorted(&mut carried);
        }
        let plugins = (!own.is_empty()).then(|| Box::new(Own { ids: own.into(), carried: carried.into() }));
        Ing { vanilla: vanilla.into(), plugins }
    }
    #[inline]
    pub fn test(&self, s: &ItemStack) -> bool {
        !s.is_empty() && self.items().binary_search(&s.id).is_ok() && self.takes(s.id, crate::plugin::content::item_id_of(s))
    }
    /// The same for what is trimmed: a plugin's armour takes the trims of the vanilla one it
    /// works like.
    pub fn trims(&self, s: &ItemStack) -> bool {
        self.test(s) || !s.is_empty() && self.vanilla.binary_search(&s.acts_as()).is_ok()
    }
    /// Whether this item is one of them: a vanilla item, or the plugin item it stands for.
    pub fn takes(&self, id: u16, plugin: Option<&str>) -> bool {
        match plugin {
            Some(own) => self.own().iter().any(|o| **o == *own),
            None => self.vanilla.binary_search(&id).is_ok(),
        }
    }
    /// The items it takes as slots and clients know them: vanilla's, and the carrier for plugins'.
    pub fn items(&self) -> &[u16] {
        self.plugins.as_ref().map_or(&self.vanilla, |p| &p.carried)
    }
    /// Vanilla's items among those it takes.
    pub fn vanilla(&self) -> &[u16] {
        &self.vanilla
    }
    /// The ids of plugins' items among those it takes.
    pub fn own(&self) -> &[Box<str>] {
        self.plugins.as_ref().map_or(&[], |p| &p.ids)
    }
    /// Whether it takes nothing but plugins' items.
    pub fn only_own(&self) -> bool {
        self.vanilla.is_empty() && self.plugins.is_some()
    }
    /// The same without the plugins' items a tag brought along.
    fn vanilla_first(self) -> Ing {
        if self.vanilla.is_empty() { self } else { Ing { vanilla: self.vanilla, ..Ing::default() } }
    }
    /// One of each item it takes.
    pub fn shown(&self) -> Vec<ItemStack> {
        let content = crate::plugin::content::get();
        let own = self.own().iter().filter_map(|id| content.and_then(|c| Some(c.stack(c.item(id)?, 1))));
        self.vanilla.iter().map(|&id| ItemStack::new(id, 1)).chain(own).collect()
    }
}

/// What goes into a brewing stand (`PotionIngredient`): items, and what their potion has to be.
#[derive(Debug, PartialEq)]
pub struct Potioned {
    pub item: Ing,
    want: Option<Want>,
}

#[derive(Debug, PartialEq)]
enum Want {
    /// This potion alone, with its full id.
    Potion(Box<str>),
    /// Anything else a `PotionsPredicate` asks.
    Test(Tag),
}

impl Potioned {
    fn read(t: Option<&Tag>) -> Option<Potioned> {
        let c = t?.as_compound()?;
        let want = c.get("potion_contents").map(|w| match w {
            Tag::Compound(p) if p.0.len() == 1 && p.str("potions").is_some_and(|p| !p.starts_with('#')) => Want::Potion(p.str("potions").unwrap_or_default().into()),
            w => Want::Test(w.clone()),
        });
        Some(Potioned { item: ing(c.get("item"))?, want })
    }

    pub fn test(&self, s: &ItemStack) -> bool {
        self.item.test(s)
            && match &self.want {
                None => true,
                Some(Want::Potion(p)) => potion_of(s).is_some_and(|have| have == &**p || Some(have) == p.strip_prefix("minecraft:")),
                Some(Want::Test(t)) => super::component_tests::component("potion_contents", t, &|k| s.whole(k)),
            }
    }

    /// The stacks to show for it: each item, with each potion it may hold.
    pub fn shown(&self) -> Vec<ItemStack> {
        let plain = self.item.shown();
        if !self.asks() {
            return plain;
        }
        let holding = |s: ItemStack| {
            crate::data::items::POTION_TYPES.iter().filter(|p| self.passes(p)).map(move |p| {
                let mut c = Compound::new();
                c.insert("potion", Tag::String(format!("minecraft:{p}")));
                let mut s = s.clone();
                s.set_component("potion_contents", Tag::Compound(c));
                s
            })
        };
        plain.into_iter().flat_map(holding).collect()
    }

    /// Whether it asks for a potion, and whether this one alone may be it (without `minecraft:`).
    pub fn asks(&self) -> bool {
        self.want.is_some()
    }

    pub fn passes(&self, potion: &str) -> bool {
        match &self.want {
            None => true,
            Some(Want::Potion(p)) => p.strip_prefix("minecraft:") == Some(potion),
            Some(Want::Test(t)) => {
                let mut c = Compound::new();
                c.insert("potion", Tag::String(format!("minecraft:{potion}")));
                let have = Tag::Compound(c);
                super::component_tests::component("potion_contents", t, &|_| Some(std::borrow::Cow::Borrowed(&have)))
            }
        }
    }
}

/// What an `ItemStackTemplate` makes of an item with `own` changes to its components: the
/// template's changes go over these. Nothing at all where there cannot be such a stack, as one
/// that is larger than its item allows.
pub fn made(id: u16, count: u8, own: Option<&Compound>, template: Option<&Compound>) -> ItemStack {
    let mut out = ItemStack::with_patch(id, count, own.cloned());
    if let Some(t) = template {
        out.apply_patch(t.clone());
    }
    if out.wrong().is_some() { ItemStack::EMPTY } else { out }
}

/// `TransmuteRecipe.createWithOriginalComponents`: a recipe's result, `more` of them than it
/// says, with what was special about `from`.
pub fn keeping(result: &ItemStack, from: &ItemStack, more: u8) -> ItemStack {
    made(result.id, result.count + more, from.components.as_deref(), result.components.as_deref())
}

/// The potion of a potion item (`potion_contents`, either the bare id or `{potion: id}`).
fn potion_of(s: &ItemStack) -> Option<&str> {
    match s.component("potion_contents")? {
        Tag::String(p) => Some(p),
        Tag::Compound(c) => c.str("potion"),
        _ => None,
    }
}

/// A result that may keep the input's item (`TransmuteResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct TResult {
    pub item: Option<u16>,
    pub count: u8,
    pub components: Option<Box<Compound>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Station {
    Furnace,
    Blast,
    Smoker,
    Campfire,
}

#[derive(Debug, PartialEq)]
pub enum Kind {
    Shaped { w: u8, h: u8, cells: Box<[Option<Ing>]>, filled: u8, symmetrical: bool, result: ItemStack },
    Shapeless { ings: Box<[Ing]>, result: ItemStack },
    Transmute { input: Ing, material: Ing, min: u8, max: u8, add_count: bool, result: TResult },
    Dye { target: Ing, dye: Ing, result: ItemStack },
    Imbue { source: Ing, material: Ing, result: ItemStack },
    DecoratedPot { back: Ing, left: Ing, right: Ing, front: Ing, result: ItemStack },
    BookCloning { source: Ing, material: Ing, generations: (u8, u8), result: ItemStack },
    MapExtending { map: Ing, material: Ing, result: TResult },
    FireworkRocket { shell: Ing, fuel: Ing, star: Ing, result: ItemStack },
    FireworkStar { fuel: Ing, dye: Ing, trail: Ing, twinkle: Ing, shapes: Vec<(String, Ing)>, result: ItemStack },
    FireworkStarFade { target: Ing, dye: Ing, result: ItemStack },
    BannerDuplicate { banner: Ing, result: ItemStack },
    ShieldDecoration { target: Ing, banner: Ing, result: ItemStack },
    RepairItem,
    Cooking { station: Station, ing: Ing, result: ItemStack, xp: f32, time: i32 },
    Stonecutting { ing: Ing, result: ItemStack },
    SmithingTransform { template: Option<Ing>, base: Ing, addition: Option<Ing>, result: ItemStack },
    /// The pattern: its id, or one written out in the recipe.
    SmithingTrim { template: Ing, base: Ing, addition: Ing, pattern: Tag },
    Brewing { input: Potioned, reagent: Potioned, output: ItemStack },
}

impl Kind {
    /// Vanilla `Recipe.isSpecial`: custom crafting recipes and brewing, which players never
    /// learn.
    pub fn is_special(&self) -> bool {
        matches!(
            self,
            Kind::BannerDuplicate { .. }
                | Kind::BookCloning { .. }
                | Kind::DecoratedPot { .. }
                | Kind::FireworkRocket { .. }
                | Kind::FireworkStar { .. }
                | Kind::FireworkStarFade { .. }
                | Kind::MapExtending { .. }
                | Kind::RepairItem
                | Kind::ShieldDecoration { .. }
                | Kind::Brewing { .. }
        )
    }

    /// What a recipe of a kind plugins can add takes (not brewing, which no book lists).
    fn ingredients(&self) -> Vec<&Ing> {
        match self {
            Kind::Shaped { cells, .. } => cells.iter().flatten().collect(),
            Kind::Shapeless { ings, .. } => ings.iter().collect(),
            Kind::Cooking { ing, .. } | Kind::Stonecutting { ing, .. } => vec![ing],
            Kind::SmithingTransform { template, base, addition, .. } => template.iter().chain([base]).chain(addition).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether what it says it makes cannot be, so that it never makes anything (`made`).
    pub fn makes_nothing(&self) -> bool {
        match self {
            Kind::Shaped { result, .. } | Kind::Shapeless { result, .. } | Kind::Cooking { result, .. } | Kind::Stonecutting { result, .. } | Kind::Brewing { output: result, .. } => result.is_empty(),
            _ => false,
        }
    }

    pub fn is_crafting(&self) -> bool {
        !matches!(self, Kind::Cooking { .. } | Kind::Stonecutting { .. } | Kind::SmithingTransform { .. } | Kind::SmithingTrim { .. } | Kind::Brewing { .. })
    }
}

#[derive(Debug, PartialEq)]
pub struct Recipe {
    pub key: String,
    pub kind: Kind,
    pub show_notification: bool,
}

fn ids_of((ids, begins): &(Vec<u32>, Vec<u32>), recipe: u16) -> &[u32] {
    let i = recipe as usize;
    match begins.get(i..i + 2) {
        Some(b) => &ids[b[0] as usize..b[1] as usize],
        None => &[],
    }
}

/// A recipe that is looked up by its key.
pub struct Named(Arc<Recipe>);

impl std::borrow::Borrow<str> for Named {
    fn borrow(&self) -> &str {
        &self.0.key
    }
}

impl std::borrow::Borrow<String> for Named {
    fn borrow(&self) -> &String {
        &self.0.key
    }
}

impl std::hash::Hash for Named {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0.key.hash(h)
    }
}

impl PartialEq for Named {
    fn eq(&self, other: &Named) -> bool {
        self.0.key == other.0.key
    }
}

impl Eq for Named {}

/// One recipe-book entry, as vanilla encodes it for the network.
pub struct Display {
    pub recipe: u16,
    /// `RecipeDisplayEntry` (recipe_book_add).
    pub entry: Arc<[u8]>,
    /// `RecipeDisplay` alone (place_ghost_recipe).
    pub display: Arc<[u8]>,
}

/// A set of recipes. Sets are never freed, so what a new one has in common with the one before
/// (nearly everything, when somebody works on a data pack) is there once (`build`).
pub struct Recipes {
    pub list: Vec<Arc<Recipe>>,
    pub by_key: HashMap<Named, u16>,
    /// Crafting recipes in vanilla's lookup order.
    pub crafting: Vec<u16>,
    /// Recipe-book entries in display-id order.
    pub displays: Vec<Display>,
    /// The display ids of all recipes, one recipe after the other, and where each one's begin.
    display_ids: (Vec<u32>, Vec<u32>),
    pub update_recipes: Arc<[u8]>,
    /// Stonecutter recipes in the order the screen lists them.
    pub stonecutter: Vec<u16>,
    pub remainders: HashMap<u16, ItemStack>,
    /// Brewing recipes in lookup order.
    pub brewing: Vec<u16>,
    /// Vanilla's items that a brewing stand takes as a reagent (`RecipePropertySet.BREWING_REAGENTS`), sorted.
    pub brewing_reagents: Vec<u16>,
    /// Vanilla's items that brewing recipes take as their bottle (`RecipePropertySet.BREWING_INPUTS`), sorted.
    pub brewing_inputs: Vec<u16>,
    /// Items a smithing table takes as template, base and addition, sorted.
    pub smithing: [Vec<u16>; 3],
    /// What can be trimmed (the bases of trim recipes), sorted.
    pub trimmed: Vec<u16>,
    /// The first cooking recipe of each input item, per station.
    cook: [HashMap<u16, u16>; 4],
    /// Every recipe in vanilla's order (by path, then namespace).
    pub order: Vec<u16>,
    /// Plugins' recipes by the items that teach them to who holds one.
    teaches: Teaches,
    /// What `install_known` was told of the files, and what is in the tags the recipes name.
    made_of: (u64, Vec<(String, u64)>),
}

/// Which items teach which of plugins' recipes: any the recipe takes, or, when some of
/// those are plugin items, any of these.
#[derive(Default)]
struct Teaches {
    vanilla: HashMap<u16, Vec<u16>>,
    plugin: HashMap<Box<str>, Vec<u16>>,
}

impl Teaches {
    /// Of the recipes from `first` on, which are the plugins'.
    fn new(list: &[Recipe], first: usize) -> Teaches {
        let mut t = Teaches::default();
        for (i, r) in list.iter().enumerate().skip(first) {
            let i = i as u16;
            let ings = r.kind.ingredients();
            let own = ings.iter().any(|g| g.only_own());
            for g in ings.into_iter().filter(|g| !own || g.only_own()) {
                g.own().iter().for_each(|id| t.plugin.entry(id.clone()).or_default().push(i));
                g.vanilla().iter().for_each(|&it| t.vanilla.entry(it).or_default().push(i));
            }
        }
        t.vanilla.values_mut().chain(t.plugin.values_mut()).for_each(|v| v.dedup());
        t
    }
}

/// The items a name stands for, vanilla's and plugins'. None: there is no such item or tag.
fn item_set(name: &str) -> Option<(Vec<u16>, Vec<Box<str>>)> {
    if let Some(t) = name.strip_prefix('#') {
        let bits = tags().item(t)?;
        let own = tags().own_items(t).iter().map(|id| id.as_str().into()).collect();
        Some(((0..items::ITEMS.len() as u16).filter(|&i| bits.contains(i)).collect(), own))
    } else if crate::plugin::content::get().is_some_and(|r| r.item(name).is_some()) {
        Some((Vec::new(), vec![name.into()]))
    } else {
        items::item_id(name).map(|i| (vec![i], Vec::new()))
    }
}

fn ing(t: Option<&Tag>) -> Option<Ing> {
    let (vanilla, own) = match t? {
        Tag::String(s) => item_set(s)?,
        Tag::List(_, l) => {
            let mut all = (Vec::new(), Vec::new());
            for (vanilla, own) in l.iter().filter_map(|t| t.as_str()).filter_map(item_set) {
                all.0.extend(vanilla);
                all.1.extend(own.into_iter().filter(|o| !all.1.contains(o)).collect::<Vec<_>>());
            }
            all
        }
        _ => return None,
    };
    Some(Ing::new(vanilla, own))
}

/// An `ItemStackTemplate`: an item, how many, and changes to its components, which are kept as
/// they are written (`made` makes a stack of it).
fn template(t: Option<&Tag>) -> ItemStack {
    match t {
        Some(Tag::Compound(c)) => {
            let mut s = ItemStack::from_nbt(c);
            // (Not a plugin's item, which has components of its own.)
            if let Some(p) = c.str("id").and_then(items::item_id).and(changes(c)) {
                s.components = Some(p);
            }
            s
        }
        Some(Tag::String(s)) => items::item_id(s).map_or(ItemStack::EMPTY, |id| ItemStack::new(id, 1)),
        _ => ItemStack::EMPTY,
    }
}

/// The changes to components that a result asks for.
fn changes(c: &Compound) -> Option<Box<Compound>> {
    match super::component_format::patch(c.get("components")?).val {
        Some(Tag::Compound(p)) if !p.0.is_empty() => Some(Box::new(p)),
        _ => None,
    }
}

/// A result that is always the same.
fn stack(t: Option<&Tag>) -> ItemStack {
    let s = template(t);
    made(s.id, s.count, None, s.components.as_deref())
}

fn tresult(t: Option<&Tag>) -> TResult {
    match t {
        Some(Tag::Compound(c)) => TResult {
            item: c.str("id").and_then(items::item_id),
            count: c.int("count").unwrap_or(1).clamp(1, 99) as u8,
            components: changes(c),
        },
        Some(Tag::String(s)) => TResult { item: items::item_id(s), count: 1, components: None },
        _ => TResult { item: None, count: 1, components: None },
    }
}

/// A range of numbers; `default` where it is left out, `open` for an end that is.
fn bounds(t: Option<&Tag>, default: (u8, u8), open: (u8, u8)) -> (u8, u8) {
    match t {
        Some(Tag::Compound(c)) => (c.int("min").map_or(open.0, |n| n as u8), c.int("max").map_or(open.1, |n| n as u8)),
        Some(t) => t.as_i64().map_or(default, |n| (n as u8, n as u8)),
        None => default,
    }
}

/// Shaped pattern: trim empty rows/columns (vanilla `ShapedRecipePattern.shrink`).
fn shaped(r: &Compound) -> Option<Kind> {
    let pattern: Vec<&str> = r.list("pattern")?.iter().filter_map(|t| t.as_str()).collect();
    let key = r.compound("key")?;
    let width = pattern.iter().map(|l| l.len()).max()?;
    let (mut left, mut right) = (width, 0usize);
    let (mut top, mut bottom) = (pattern.len(), 0usize);
    for (y, line) in pattern.iter().enumerate() {
        for (x, ch) in line.chars().enumerate() {
            if ch != ' ' {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    if top > bottom {
        return None;
    }
    let (w, h) = (right - left + 1, bottom - top + 1);
    let mut cells = Vec::with_capacity(w * h);
    for line in &pattern[top..=bottom] {
        let chars: Vec<char> = line.chars().collect();
        for x in left..=right {
            let ch = chars.get(x).copied().unwrap_or(' ');
            cells.push(if ch == ' ' { None } else { Some(ing(key.get(&ch.to_string()))?) });
        }
    }
    let filled = cells.iter().filter(|c| c.is_some()).count() as u8;
    let symmetrical = (0..h).all(|y| (0..w / 2).all(|x| same(&cells[y * w + x], &cells[y * w + w - 1 - x])));
    Some(Kind::Shaped { w: w as u8, h: h as u8, cells: cells.into(), filled, symmetrical, result: stack(r.get("result")) })
}

fn same(a: &Option<Ing>, b: &Option<Ing>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// A recipe in vanilla's recipe codec form (plugin recipes' tests use it).
#[cfg(test)]
pub fn parse_recipe(r: &Compound) -> Option<Kind> {
    parse(r)
}

/// A recipe set of these recipes alone, in this order, with this update_recipes body
/// (plugin recipes' tests use it).
#[cfg(test)]
pub fn set_of(list: Vec<Recipe>, update_recipes: Box<[u8]>) -> Recipes {
    let order: Vec<u16> = (0..list.len() as u16).collect();
    let stonecutter = order.iter().copied().filter(|&i| matches!(list[i as usize].kind, Kind::Stonecutting { .. })).collect();
    Recipes::build(list, &order, Vec::new(), update_recipes, stonecutter, HashMap::new(), Teaches::default(), None)
}

fn parse(r: &Compound) -> Option<Kind> {
    let ty = r.str("type")?.strip_prefix("minecraft:")?;
    // Results that are made of what goes in are made then.
    let res = || stack(r.get("result"));
    let made_of = || template(r.get("result"));
    // (The kinds that work out what they make from what went in know vanilla's items only.)
    let special = ty.starts_with("crafting_") && !matches!(ty, "crafting_shaped" | "crafting_shapeless");
    let ing = |t: Option<&Tag>| ing(t).map(|i| if special { i.vanilla_first() } else { i });
    Some(match ty {
        "crafting_shaped" => shaped(r)?,
        "crafting_shapeless" => {
            let ings: Option<Vec<Ing>> = r.list("ingredients")?.iter().map(|t| ing(Some(t))).collect();
            Kind::Shapeless { ings: ings?.into(), result: res() }
        }
        "crafting_transmute" => {
            let (min, max) = bounds(r.get("material_count"), (1, 1), (1, 8));
            Kind::Transmute {
                input: ing(r.get("input"))?,
                material: ing(r.get("material"))?,
                min,
                max,
                add_count: r.flag("add_material_count_to_result"),
                result: tresult(r.get("result")),
            }
        }
        "crafting_dye" => Kind::Dye { target: ing(r.get("target"))?, dye: ing(r.get("dye"))?, result: made_of() },
        "crafting_imbue" => Kind::Imbue { source: ing(r.get("source"))?, material: ing(r.get("material"))?, result: res() },
        "crafting_decorated_pot" => Kind::DecoratedPot { back: ing(r.get("back"))?, left: ing(r.get("left"))?, right: ing(r.get("right"))?, front: ing(r.get("front"))?, result: made_of() },
        "crafting_special_bookcloning" => Kind::BookCloning { source: ing(r.get("source"))?, material: ing(r.get("material"))?, generations: bounds(r.get("allowed_generations"), (0, 1), (0, u8::MAX)), result: made_of() },
        "crafting_special_mapextending" => Kind::MapExtending { map: ing(r.get("map"))?, material: ing(r.get("material"))?, result: tresult(r.get("result")) },
        "crafting_special_firework_rocket" => Kind::FireworkRocket { shell: ing(r.get("shell"))?, fuel: ing(r.get("fuel"))?, star: ing(r.get("star"))?, result: made_of() },
        "crafting_special_firework_star" => {
            let shapes = r.compound("shapes")?.0.iter().filter_map(|(k, v)| Some((k.clone(), ing(Some(v))?))).collect();
            Kind::FireworkStar { fuel: ing(r.get("fuel"))?, dye: ing(r.get("dye"))?, trail: ing(r.get("trail"))?, twinkle: ing(r.get("twinkle"))?, shapes, result: res() }
        }
        "crafting_special_firework_star_fade" => Kind::FireworkStarFade { target: ing(r.get("target"))?, dye: ing(r.get("dye"))?, result: made_of() },
        "crafting_special_bannerduplicate" => Kind::BannerDuplicate { banner: ing(r.get("banner"))?, result: made_of() },
        "crafting_special_shielddecoration" => Kind::ShieldDecoration { target: ing(r.get("target"))?, banner: ing(r.get("banner"))?, result: made_of() },
        "crafting_special_repairitem" => Kind::RepairItem,
        "smelting" | "blasting" | "smoking" | "campfire_cooking" => Kind::Cooking {
            station: match ty {
                "smelting" => Station::Furnace,
                "blasting" => Station::Blast,
                "smoking" => Station::Smoker,
                _ => Station::Campfire,
            },
            ing: ing(r.get("ingredient"))?,
            result: res(),
            xp: r.float("experience").unwrap_or(0.0) as f32,
            time: r.int("cookingtime").unwrap_or(200) as i32,
        },
        "stonecutting" => Kind::Stonecutting { ing: ing(r.get("ingredient"))?, result: res() },
        "smithing_transform" => Kind::SmithingTransform { template: ing(r.get("template")), base: ing(r.get("base"))?, addition: ing(r.get("addition")), result: made_of() },
        "smithing_trim" => Kind::SmithingTrim {
            template: ing(r.get("template"))?,
            base: ing(r.get("base"))?,
            addition: ing(r.get("addition"))?,
            pattern: r.get("pattern")?.clone(),
        },
        "brewing" => Kind::Brewing { input: Potioned::read(r.get("input"))?, reagent: Potioned::read(r.get("reagent"))?, output: stack(r.get("output")) },
        _ => return None,
    })
}

/// The vanilla recipe dump, decoded.
pub(crate) fn vanilla_root() -> Compound {
    use std::io::Read;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(RAW).read_to_end(&mut raw).expect("recipes.nbt.gz");
    crate::nbt::read_root(&raw).expect("recipes.nbt.gz")
}

/// Every recipe of the dump in its codec form, in vanilla's order (by id).
pub(crate) fn codec_entries(root: &Compound) -> Vec<(String, Compound)> {
    root.list("recipes")
        .unwrap_or(&[])
        .iter()
        .filter_map(|e| {
            let e = e.as_compound()?;
            Some((e.str("id")?.to_string(), e.compound("recipe")?.clone()))
        })
        .collect()
}

/// The recipes in use: vanilla's, or vanilla's with data pack recipes (`install`). Unit tests
/// run many worlds at once, so there each test thread has its own.
#[cfg(not(test))]
static CURRENT: AtomicPtr<Recipes> = AtomicPtr::new(std::ptr::null_mut());
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::Cell<*mut Recipes> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

fn current() -> *mut Recipes {
    #[cfg(not(test))]
    return CURRENT.load(Ordering::Acquire);
    #[cfg(test)]
    return CURRENT.with(|c| c.get());
}

/// The recipes in use, to go back to them (`put_back`).
pub struct Used(*mut Recipes);

pub fn used() -> Used {
    Used(current())
}

pub fn put_back(before: Used) {
    set_current(before.0);
}

fn set_current(p: *mut Recipes) {
    #[cfg(not(test))]
    CURRENT.store(p, Ordering::Release);
    #[cfg(test)]
    CURRENT.with(|c| c.set(p));
}

pub fn recipes() -> &'static Recipes {
    let p = current();
    if p.is_null() {
        return vanilla_recipes();
    }
    // SAFETY: installed sets are leaked and never freed.
    unsafe { &*p }
}

fn vanilla_recipes() -> &'static Recipes {
    static R: OnceLock<Recipes> = OnceLock::new();
    R.get_or_init(|| {
        let root = vanilla_root();
        let mut list = Vec::new();
        let mut skipped = 0;
        for (key, r) in codec_entries(&root) {
            match parse(&r) {
                Some(kind) => list.push(Recipe { key, kind, show_notification: r.bool("show_notification").unwrap_or(true) }),
                None => {
                    if skipped < 5 {
                        log::debug!("recipe {key} could not be read");
                    }
                    skipped += 1;
                }
            }
        }
        if skipped > 0 {
            log::warn!("{skipped} recipes could not be read");
        }
        let by_key: HashMap<&str, u16> = list.iter().enumerate().map(|(i, r)| (&*r.key, i as u16)).collect();
        let mut displays = Vec::new();
        for d in root.list("displays").unwrap_or(&[]) {
            let Some(d) = d.as_compound() else { continue };
            let Some(&r) = d.str("recipe").and_then(|k| by_key.get(k)) else { continue };
            displays.push(Display { recipe: r, entry: d.byte_array("entry").unwrap_or(&[]).into(), display: d.byte_array("display").unwrap_or(&[]).into() });
        }
        let mut stonecutter: Vec<u16> = root.list("stonecutter").unwrap_or(&[]).iter().filter_map(|t| t.as_str().and_then(|k| by_key.get(k).copied())).collect();
        let mut order: Vec<u16> = (0..list.len() as u16).collect();
        let mut update_recipes: Box<[u8]> = root.byte_array("update_recipes").unwrap_or(&[]).into();
        let teaches = add_plugin_recipes(&mut list, &mut order, &mut displays, &mut stonecutter, &mut update_recipes);
        Recipes::build(list, &order, displays, update_recipes, stonecutter, remainders(&root), teaches, None)
    })
}

/// Plugins' recipes (`plugin::recipes`), written as vanilla writes its own, after the
/// others in every list: a recipe the game already has for the same items keeps the game's
/// result. Java's stonecutter list gets their cuts and Java's recipe book their entries.
/// Returns what teaches them.
fn add_plugin_recipes(list: &mut Vec<Recipe>, order: &mut Vec<u16>, displays: &mut Vec<Display>, stonecutter: &mut Vec<u16>, update_recipes: &mut Box<[u8]>) -> Teaches {
    let first = list.len();
    let mut added = Vec::new();
    for (key, r) in crate::plugin::recipes::vanilla_form() {
        if list.iter().any(|x| x.key == key) {
            log::error!("recipe {key} is left out: the game has a recipe of that name");
            continue;
        }
        match parse(&r) {
            Some(kind) => {
                let i = list.len() as u16;
                order.push(i);
                if matches!(kind, Kind::Stonecutting { .. }) {
                    stonecutter.push(i);
                }
                list.push(Recipe { key, kind, show_notification: true });
                added.push((i, r));
            }
            None => log::error!("recipe {key} is left out: an ingredient is not an item or item tag"),
        }
    }
    *update_recipes = crate::plugin::recipes::java_update_recipes(update_recipes, &list[first..]).into();
    if list.len() > first {
        let entries = super::recipe_net::plugin_entries(&added, displays.len());
        displays.extend(entries.into_iter().map(|d| Display { recipe: d.recipe, entry: d.entry.into(), display: d.display.into() }));
    }
    Teaches::new(list, first)
}

fn remainders(root: &Compound) -> HashMap<u16, ItemStack> {
    let mut out = HashMap::new();
    if let Some(rem) = root.compound("remainders") {
        for (k, v) in &rem.0 {
            if let (Some(id), Tag::Compound(c)) = (items::item_id(k), v) {
                out.insert(id, ItemStack::from_nbt(c));
            }
        }
    }
    out
}

/// Use vanilla's recipes with these data pack recipes over them (ids with their namespace,
/// codec forms that passed `check`). Item tags may have changed too, so ingredients are
/// read again. Vanilla recipes keep their numbers; new ones come after them. Lookups and
/// the book follow vanilla's order (by path, then namespace).
/// `None` goes back to vanilla's own set.
#[cfg(test)]
pub fn install(pack: Option<BTreeMap<String, Compound>>) {
    set_current(pack.map_or(std::ptr::null_mut(), |pack| Box::into_raw(Box::new(made_of(pack)))));
}

/// `install`; `files` is another number when anything in the packs' recipe files is, or which of
/// vanilla's are gone. The set in use stays if it was made of the same.
pub fn install_known(pack: Option<BTreeMap<String, Compound>>, files: u64) {
    let now = current();
    // SAFETY: as in `recipes`.
    if pack.is_some() && !now.is_null() && unsafe { &(*now).made_of }.0 == files && unsafe { &(*now).made_of }.1.iter().all(|(t, mark)| tags().item_tag_mark(t) == *mark) {
        return;
    }
    let made = pack.map(|pack| {
        let mut set = made_of(pack);
        set.made_of.0 = files;
        Box::into_raw(Box::new(set))
    });
    set_current(made.unwrap_or(std::ptr::null_mut()));
}

/// The item tags a recipe names.
fn tags_in(t: &Tag, out: &mut std::collections::BTreeSet<String>) {
    match t {
        Tag::String(s) if s.starts_with('#') && !out.contains(s) => drop(out.insert(s.clone())),
        Tag::List(_, l) => l.iter().for_each(|t| tags_in(t, out)),
        Tag::Compound(c) => c.0.iter().for_each(|(_, t)| tags_in(t, out)),
        _ => {}
    }
}

fn made_of(pack: BTreeMap<String, Compound>) -> Recipes {
    let root = vanilla_root();
    let mut raws: Vec<(String, Compound)> = codec_entries(&root);
    raws.retain(|(k, _)| !crate::data::items::hidden(&format!("recipe/{}", k.strip_prefix("minecraft:").unwrap_or(k))));
    let mut extra: Vec<(String, Compound)> = Vec::new();
    let index: HashMap<String, usize> = raws.iter().enumerate().map(|(i, (k, _))| (k.clone(), i)).collect();
    for (k, c) in pack {
        match index.get(&k) {
            Some(&i) => raws[i].1 = c,
            None => extra.push((k, c)),
        }
    }
    raws.extend(extra);
    let mut named = Default::default();
    raws.iter().flat_map(|(_, r)| r.0.iter()).for_each(|(_, t)| tags_in(t, &mut named));
    let mut list = Vec::with_capacity(raws.len());
    let mut kept = Vec::with_capacity(raws.len());
    for (key, r) in raws {
        if let Some(kind) = parse(&r) {
            list.push(Recipe { key: key.clone(), kind, show_notification: r.bool("show_notification").unwrap_or(true) });
            kept.push(r);
        }
    }
    // `Identifier.compareTo`: the path first, then the namespace.
    let id_key = |k: &str| {
        let (ns, path) = k.split_once(':').unwrap_or(("minecraft", k));
        (path.to_string(), ns.to_string())
    };
    let mut order: Vec<u16> = (0..list.len() as u16).collect();
    order.sort_by_cached_key(|&i| id_key(&list[i as usize].key));
    let sorted: Vec<(u16, &Compound)> = order.iter().map(|&i| (i, &kept[i as usize])).collect();
    let net = super::recipe_net::encode(&sorted);
    let mut displays: Vec<Display> = net.displays.into_iter().map(|d| Display { recipe: d.recipe, entry: d.entry.into(), display: d.display.into() }).collect();
    let (mut stonecutter, mut update_recipes) = (net.stonecutter, net.update_recipes.into());
    let teaches = add_plugin_recipes(&mut list, &mut order, &mut displays, &mut stonecutter, &mut update_recipes);
    let before = current();
    // SAFETY: as in `recipes`.
    let before = if before.is_null() { None } else { Some(unsafe { &*before }) };
    let mut set = Recipes::build(list, &order, displays, update_recipes, stonecutter, remainders(&root), teaches, before);
    set.made_of.1 = named.into_iter().map(|t| (tags().item_tag_mark(&t), t)).map(|(mark, t)| (t, mark)).collect();
    set
}

impl Recipes {
    /// A recipe's number by its id, which needs no `minecraft:`.
    pub fn by_name(&self, id: &str) -> Option<u16> {
        self.by_key.get(id).or_else(|| self.by_key.get(&format!("minecraft:{id}"))).copied()
    }

    /// The plugins' recipes that holding this stack teaches.
    pub fn taught_by(&self, s: &ItemStack) -> &[u16] {
        let found = match crate::plugin::content::item_id_of(s) {
            Some(id) => self.teaches.plugin.get(id),
            None => self.teaches.vanilla.get(&s.id),
        };
        found.map_or(&[], Vec::as_slice)
    }

    /// The lookup tables of a recipe list; `order` is vanilla's order (by id). What is the same in
    /// the set `before` is taken from there.
    #[allow(clippy::too_many_arguments)]
    fn build(list: Vec<Recipe>, order: &[u16], mut displays: Vec<Display>, update_recipes: Box<[u8]>, stonecutter: Vec<u16>, remainders: HashMap<u16, ItemStack>, teaches: Teaches, before: Option<&Recipes>) -> Recipes {
        let known = |r: &Recipe| before.and_then(|b| Some((b, *b.by_key.get(&r.key)?)));
        // (Not `collect`, which would keep the larger memory of the list it comes from.)
        let mut shared = Vec::with_capacity(list.len());
        shared.extend(list.into_iter().map(|r| match known(&r) {
            Some((b, i)) if *b.list[i as usize] == r => b.list[i as usize].clone(),
            _ => Arc::new(r),
        }));
        let list: Vec<Arc<Recipe>> = shared;
        let by_key = list.iter().enumerate().map(|(i, r)| (Named(r.clone()), i as u16)).collect();
        let crafting = order.iter().copied().filter(|&i| list[i as usize].kind.is_crafting()).collect();
        displays.shrink_to_fit();
        let mut ids: Vec<u32> = (0..displays.len() as u32).collect();
        ids.sort_by_key(|&d| displays[d as usize].recipe);
        let begins = (0..=list.len()).map(|r| ids.partition_point(|&d| (displays[d as usize].recipe as usize) < r) as u32).collect();
        let display_ids = (ids, begins);
        for (r, recipe) in list.iter().enumerate() {
            let Some((b, was)) = known(recipe) else { continue };
            for (&new, &old) in ids_of(&display_ids, r as u16).iter().zip(b.displays_of(was)) {
                let (new, old) = (&mut displays[new as usize], &b.displays[old as usize]);
                for (new, old) in [(&mut new.entry, &old.entry), (&mut new.display, &old.display)] {
                    if *new == *old {
                        *new = old.clone();
                    }
                }
            }
        }
        let update_recipes = match before {
            Some(b) if *b.update_recipes == *update_recipes => b.update_recipes.clone(),
            _ => update_recipes.into(),
        };
        let brewing: Vec<u16> = order.iter().copied().filter(|&i| matches!(list[i as usize].kind, Kind::Brewing { .. })).collect();
        let mut brewing_reagents = Vec::new();
        let mut brewing_inputs = Vec::new();
        for &i in &brewing {
            if let Kind::Brewing { input, reagent, .. } = &list[i as usize].kind {
                brewing_inputs.extend_from_slice(input.item.vanilla());
                brewing_reagents.extend_from_slice(reagent.item.vanilla());
            }
        }
        let mut smithing: [Vec<u16>; 3] = Default::default();
        let mut trimmed = Vec::new();
        for r in &list {
            if let Kind::SmithingTrim { base, .. } = &r.kind {
                trimmed.extend_from_slice(base.items());
            }
            let (t, b, a) = match &r.kind {
                Kind::SmithingTransform { template, base, addition, .. } => (template.as_ref(), base, addition.as_ref()),
                Kind::SmithingTrim { template, base, addition, .. } => (Some(template), base, Some(addition)),
                _ => continue,
            };
            // (One that cannot be made of anything counts for nothing.)
            if !b.items().is_empty() && t.iter().chain(&a).all(|i| !i.items().is_empty()) {
                for (set, i) in smithing.iter_mut().zip([t, Some(b), a]) {
                    set.extend(i.map_or(&[][..], |i| i.items()));
                }
            }
        }
        for v in [&mut brewing_reagents, &mut brewing_inputs, &mut trimmed].into_iter().chain(&mut smithing) {
            v.sort_unstable();
            v.dedup();
        }
        let mut cook: [HashMap<u16, u16>; 4] = Default::default();
        for &i in order {
            if let Kind::Cooking { station, ing, .. } = &list[i as usize].kind {
                // (Plugin items share one carrier item: `cooking` looks their recipes up.)
                for &it in ing.vanilla() {
                    cook[*station as usize].entry(it).or_insert(i);
                }
            }
        }
        Recipes { list, by_key, crafting, displays, display_ids, update_recipes, stonecutter, remainders, brewing, brewing_reagents, brewing_inputs, smithing, trimmed, cook, order: order.to_vec(), teaches, made_of: Default::default() }
    }

    /// The ids of a recipe's displays.
    pub fn displays_of(&self, i: u16) -> &[u32] {
        ids_of(&self.display_ids, i)
    }

    pub fn get(&self, i: u16) -> &Recipe {
        &self.list[i as usize]
    }

    /// The first crafting recipe that matches a grid (`w` wide, row-major) and what it makes.
    pub fn craft(&self, grid: &[ItemStack], w: usize) -> Option<(u16, ItemStack)> {
        let input = Input::new(grid, w);
        if input.count == 0 {
            return None;
        }
        for &i in &self.crafting {
            // (One that matches but makes nothing leaves no other its turn.)
            if let Some(out) = self.assemble(i, &input) {
                return (!out.is_empty()).then_some((i, out));
            }
        }
        None
    }

    /// Result of one crafting recipe for a grid, if it matches.
    pub fn craft_with(&self, i: u16, grid: &[ItemStack], w: usize) -> Option<ItemStack> {
        let input = Input::new(grid, w);
        self.assemble(i, &input).filter(|s| !s.is_empty())
    }

    /// What stays of one of a stack where it is used up to make something: a bucket of a milk
    /// bucket (`getCraftingRemainder`), or what a plugin says of its item.
    pub fn left_of(&self, s: &ItemStack) -> Option<ItemStack> {
        if s.is_empty() { None } else { self.remainders.get(&s.id).cloned().or_else(|| crate::plugin::traits::leaves(s)) }
    }

    /// What stays in each grid slot after crafting (vanilla `getRemainingItems`).
    pub fn remaining(&self, i: u16, grid: &[ItemStack]) -> Vec<ItemStack> {
        let rem = |s: &ItemStack| self.left_of(s);
        let mut out: Vec<ItemStack> = vec![ItemStack::EMPTY; grid.len()];
        match &self.get(i).kind {
            // Two worn plugin tools that become one leave no other behind.
            Kind::RepairItem if grid.iter().any(|s| crate::plugin::content::item_id_of(s).is_some()) => {}
            Kind::BookCloning { .. } => {
                for (slot, s) in grid.iter().enumerate() {
                    if let Some(r) = rem(s) {
                        out[slot] = r;
                    } else if s.whole("written_book_content").is_some() {
                        out[slot] = s.with_count(1);
                        break;
                    }
                }
            }
            Kind::BannerDuplicate { .. } => {
                for (slot, s) in grid.iter().enumerate() {
                    if let Some(r) = rem(s) {
                        out[slot] = r;
                    } else if !s.is_empty() && pattern_count(s) > 0 {
                        out[slot] = s.with_count(1);
                    }
                }
            }
            _ => {
                for (slot, s) in grid.iter().enumerate() {
                    if let Some(r) = rem(s) {
                        out[slot] = r;
                    }
                }
            }
        }
        out
    }

    /// What a recipe makes of these; None when it is not for them.
    fn assemble(&self, i: u16, input: &Input) -> Option<ItemStack> {
        let items = &input.items;
        let nonempty = || items.iter().filter(|s| !s.is_empty());
        match &self.get(i).kind {
            Kind::Shaped { w, h, cells, filled, symmetrical, result } => {
                if input.count != *filled as usize || input.w != *w as usize || input.h != *h as usize {
                    return None;
                }
                let (w, h) = (*w as usize, *h as usize);
                let fits = |flip: bool| {
                    (0..h).all(|y| {
                        (0..w).all(|x| {
                            let cell = &cells[y * w + if flip { w - 1 - x } else { x }];
                            let s = &items[y * w + x];
                            match cell {
                                Some(ing) => ing.test(s),
                                None => s.is_empty(),
                            }
                        })
                    })
                };
                ((!symmetrical && fits(true)) || fits(false)).then(|| result.clone())
            }
            Kind::Shapeless { ings, result } => {
                if input.count != ings.len() {
                    return None;
                }
                let stacks: Vec<&ItemStack> = nonempty().collect();
                matching(ings, &stacks).then(|| result.clone())
            }
            Kind::Transmute { input: inp, material, min, max, add_count, result } => {
                if input.count < *min as usize + 1 || input.count > *max as usize + 1 {
                    return None;
                }
                let mut found: Option<&ItemStack> = None;
                let mut materials = 0u8;
                for s in nonempty() {
                    if inp.test(s) {
                        if found.is_some() {
                            return None;
                        }
                        found = Some(s);
                    } else if material.test(s) {
                        materials += 1;
                    } else {
                        return None;
                    }
                }
                let found = found?;
                if materials < *min || materials > *max {
                    return None;
                }
                let extra = if *add_count { materials } else { 0 };
                let out = transmute(result, found, extra);
                if result.count + extra == 1 && (out.is_empty() || out.stacks_with(found)) {
                    return None;
                }
                Some(out)
            }
            Kind::Dye { target, dye, result } => {
                if input.count < 2 {
                    return None;
                }
                let mut tgt: Option<&ItemStack> = None;
                let mut dyes = Vec::new();
                for s in nonempty() {
                    if target.test(s) {
                        if tgt.is_some() {
                            return None;
                        }
                        tgt = Some(s);
                    } else if dye.test(s) {
                        dyes.push(dye_color(s)?);
                    } else {
                        return None;
                    }
                }
                let tgt = tgt?;
                if dyes.is_empty() {
                    return None;
                }
                let current = tgt.whole("dyed_color").and_then(|t| match &*t {
                    Tag::Compound(c) => c.int("rgb"),
                    t => t.as_i64(),
                });
                let mut out = keeping(result, tgt, 0);
                out.put("dyed_color", Tag::Int(apply_dyes(current.map(|c| c as u32), &dyes) as i32));
                Some(out)
            }
            Kind::Imbue { source, material, result } => {
                if input.w != 3 || input.h != 3 || input.count != 9 {
                    return None;
                }
                for (slot, s) in items.iter().enumerate() {
                    let ok = if slot == 4 { source.test(s) } else { material.test(s) };
                    if !ok {
                        return None;
                    }
                }
                let mut out = result.clone();
                match items[4].whole("potion_contents") {
                    Some(p) => out.put("potion_contents", p.into_owned()),
                    None => out.take_away("potion_contents"),
                }
                Some(out)
            }
            Kind::DecoratedPot { back, left, right, front, result } => {
                if input.w != 3 || input.h != 3 || input.count != 4 {
                    return None;
                }
                let (b, l, r, f) = (&items[1], &items[3], &items[5], &items[7]);
                if !(back.test(b) && left.test(l) && right.test(r) && front.test(f)) {
                    return None;
                }
                // `PotDecorations`: one item template per side (`fromNonEmptyStack(s, 1)`).
                let mut sides = crate::nbt::Compound::new();
                for (k, s) in [("back", b), ("left", l), ("right", r), ("front", f)] {
                    let mut t = crate::nbt::Compound::new();
                    t.insert("id", Tag::String(format!("minecraft:{}", s.info().name)));
                    if let Some(c) = &s.components {
                        t.insert("components", Tag::Compound((**c).clone()));
                    }
                    sides.insert(k, Tag::Compound(t));
                }
                Some(with_own(result, "pot_decorations", Tag::Compound(sides)))
            }
            Kind::BookCloning { source, material, generations, result } => {
                if input.count < 2 {
                    return None;
                }
                let mut src: Option<&ItemStack> = None;
                let mut copies = 0u8;
                for s in nonempty() {
                    if source.test(s) {
                        let generation = book_generation(s)?;
                        if generation < generations.0 || generation > generations.1 || src.is_some() {
                            return None;
                        }
                        src = Some(s);
                    } else if material.test(s) {
                        copies += 1;
                    } else {
                        return None;
                    }
                }
                let src = src?;
                if copies == 0 {
                    return None;
                }
                let mut out = keeping(result, src, copies - 1);
                if let Some(Tag::Compound(mut book)) = src.whole("written_book_content").map(|b| b.into_owned()) {
                    let generation = book.int("generation").unwrap_or(0) as i32;
                    book.insert("generation", Tag::Int(generation + 1));
                    out.put("written_book_content", Tag::Compound(book));
                }
                Some(out)
            }
            Kind::MapExtending { map, material, result } => {
                // "###" / "#x#" / "###": paper around a filled map that can still zoom out.
                if input.w != 3 || input.h != 3 || input.count != 9 {
                    return None;
                }
                let centre = &input.items[4];
                if !map.test(centre) || input.items.iter().enumerate().any(|(i, s)| i != 4 && !material.test(s)) {
                    return None;
                }
                // The first of all the items that is a map.
                let (source, id) = input.items.iter().find_map(|s| Some((s, s.whole("map_id")?.as_i64()?)))?;
                if super::map::scale_of(id as i32)? >= 4 {
                    return None;
                }
                let mut out = transmute(result, source, 0);
                if !out.is_empty() {
                    out.set_component("map_post_processing", Tag::Int(1));
                }
                Some(out)
            }
            Kind::FireworkRocket { shell, fuel, star, result } => {
                if input.count < 2 {
                    return None;
                }
                let (mut has_shell, mut fuels) = (false, 0u8);
                let mut explosions = Vec::new();
                for s in nonempty() {
                    if shell.test(s) {
                        if has_shell {
                            return None;
                        }
                        has_shell = true;
                    } else if fuel.test(s) {
                        fuels += 1;
                        if fuels > 3 {
                            return None;
                        }
                    } else if star.test(s) {
                        if let Some(e) = s.whole("firework_explosion") {
                            explosions.push(e.into_owned());
                        }
                    } else {
                        return None;
                    }
                }
                if !has_shell || fuels == 0 {
                    return None;
                }
                let mut fw = Compound::new();
                fw.insert("flight_duration", Tag::Byte(fuels as i8));
                fw.insert("explosions", Tag::List(if explosions.is_empty() { 0 } else { 10 }, explosions));
                Some(with_own(result, "fireworks", Tag::Compound(fw)))
            }
            Kind::FireworkStar { fuel, dye, trail, twinkle, shapes, result } => {
                if input.count < 2 {
                    return None;
                }
                let (mut has_fuel, mut has_trail, mut has_twinkle) = (false, false, false);
                let mut shape: Option<&str> = None;
                let mut colors = Vec::new();
                for s in nonempty() {
                    if twinkle.test(s) {
                        if has_twinkle {
                            return None;
                        }
                        has_twinkle = true;
                    } else if trail.test(s) {
                        if has_trail {
                            return None;
                        }
                        has_trail = true;
                    } else if fuel.test(s) {
                        if has_fuel {
                            return None;
                        }
                        has_fuel = true;
                    } else if dye.test(s) && dye_color(s).is_some() {
                        colors.push(FIREWORK_TINT[dye_color(s)? as usize] as i32);
                    } else {
                        let sh = shapes.iter().find(|(_, i)| i.test(s))?;
                        if shape.is_some() {
                            return None;
                        }
                        shape = Some(&sh.0);
                    }
                }
                if !has_fuel || colors.is_empty() {
                    return None;
                }
                let mut e = Compound::new();
                e.insert("shape", Tag::String(shape.unwrap_or("small_ball").to_string()));
                e.insert("colors", Tag::IntArray(colors));
                e.insert("fade_colors", Tag::IntArray(Vec::new()));
                e.insert("has_trail", Tag::Byte(has_trail as i8));
                e.insert("has_twinkle", Tag::Byte(has_twinkle as i8));
                let mut out = result.clone();
                out.put("firework_explosion", Tag::Compound(e));
                Some(out)
            }
            Kind::FireworkStarFade { target, dye, result } => {
                if input.count < 2 {
                    return None;
                }
                let mut tgt: Option<&ItemStack> = None;
                let mut colors = Vec::new();
                for s in nonempty() {
                    if dye.test(s) && dye_color(s).is_some() {
                        colors.push(FIREWORK_TINT[dye_color(s)? as usize] as i32);
                    } else if target.test(s) {
                        if tgt.is_some() {
                            return None;
                        }
                        tgt = Some(s);
                    } else {
                        return None;
                    }
                }
                let tgt = tgt?;
                if colors.is_empty() {
                    return None;
                }
                let mut out = keeping(result, tgt, 0);
                let mut e = match out.whole("firework_explosion").map(|e| e.into_owned()) {
                    Some(Tag::Compound(c)) => c,
                    _ => {
                        let mut c = Compound::new();
                        c.insert("shape", Tag::String("small_ball".into()));
                        c
                    }
                };
                e.insert("fade_colors", Tag::IntArray(colors));
                out.put("firework_explosion", Tag::Compound(e));
                Some(out)
            }
            Kind::BannerDuplicate { banner, result } => {
                if input.count != 2 {
                    return None;
                }
                let mut color = None;
                let (mut src, mut has_target) = (None, false);
                for s in nonempty() {
                    let c = banner_color(s);
                    if !banner.test(s) || c.is_none() {
                        return None;
                    }
                    if color.is_some() && color != c {
                        return None;
                    }
                    color = c;
                    match pattern_count(s) {
                        n if n > 6 => return None,
                        0 => {
                            if has_target {
                                return None;
                            }
                            has_target = true;
                        }
                        _ => {
                            if src.is_some() {
                                return None;
                            }
                            src = Some(s);
                        }
                    }
                }
                Some(keeping(result, src.filter(|_| has_target)?, 0))
            }
            Kind::ShieldDecoration { target, banner, result } => {
                if input.count != 2 {
                    return None;
                }
                let (mut tgt, mut ban) = (None, None);
                for s in nonempty() {
                    if banner.test(s) && banner_color(s).is_some() {
                        if ban.is_some() {
                            return None;
                        }
                        ban = Some(s);
                    } else if target.test(s) {
                        if tgt.is_some() || pattern_count(s) > 0 {
                            return None;
                        }
                        tgt = Some(s);
                    } else {
                        return None;
                    }
                }
                let (tgt, ban) = (tgt?, ban?);
                let mut out = keeping(result, tgt, 0);
                match ban.whole("banner_patterns") {
                    Some(p) => out.put("banner_patterns", p.into_owned()),
                    None => out.take_away("banner_patterns"),
                }
                out.put("base_color", Tag::String(COLORS[banner_color(ban)? as usize].to_string()));
                Some(out)
            }
            Kind::RepairItem => {
                if input.count != 2 {
                    return None;
                }
                let v: Vec<&ItemStack> = nonempty().collect();
                let (a, b) = (v[0], v[1]);
                if !a.same_item(b) || a.count != 1 || b.count != 1 {
                    return None;
                }
                // A plugin's item wears down without a component that says so.
                let plugins = crate::plugin::content::item_id_of(a).is_some();
                // How long each may be used, and how long it still can.
                let use_of = |s: &ItemStack| {
                    if plugins {
                        let whole = s.max_damage() as i64;
                        return (whole > 0).then(|| (whole, whole - (s.damage() as i64).min(whole)));
                    }
                    let whole = s.whole("max_damage")?.as_i64()?;
                    Some((whole, whole - s.whole("damage")?.as_i64()?.clamp(0, whole)))
                };
                let ((max_a, left_a), (max_b, left_b)) = (use_of(a)?, use_of(b)?);
                let whole = max_a.max(max_b);
                let left = left_a + left_b + whole * 5 / 100;
                let mut out = a.plain();
                if !plugins || whole != out.max_damage() as i64 {
                    out.put("max_damage", Tag::Int(whole as i32));
                }
                match (whole - left).max(0) {
                    0 if plugins => {}
                    worn => out.put("damage", Tag::Int(worn as i32)),
                }
                let mut curses = Vec::new();
                for (id, level) in [a, b].into_iter().flat_map(super::enchant::for_crafting) {
                    if super::enchant::is_curse(id) {
                        super::enchant::upgrade(&mut curses, id, level);
                    }
                }
                if !curses.is_empty() {
                    super::enchant::write(&mut out, super::enchant::component_of(a), &curses);
                }
                Some(out)
            }
            _ => None,
        }
    }

    /// Cooking recipe for an input at a station.
    pub fn cooking(&self, station: Station, input: &ItemStack) -> Option<u16> {
        if input.is_empty() {
            return None;
        }
        // Plugin items share one carrier item: their (few) recipes are looked through.
        if crate::plugin::content::item_id_of(input).is_some() {
            return self.list.iter().position(|r| matches!(&r.kind, Kind::Cooking { station: s, ing, .. } if *s == station && ing.test(input))).map(|i| i as u16);
        }
        self.cook[station as usize].get(&input.id).copied()
    }

    /// Stonecutter recipes that take this input, in screen order.
    pub fn stonecutting(&self, input: &ItemStack) -> Vec<u16> {
        self.stonecutter.iter().copied().filter(|&i| matches!(&self.get(i).kind, Kind::Stonecutting { ing, .. } if ing.test(input))).collect()
    }
}

/// The non-empty part of a crafting grid (vanilla `CraftingInput.ofPositioned`).
struct Input {
    w: usize,
    h: usize,
    count: usize,
    items: Vec<ItemStack>,
}

impl Input {
    fn new(grid: &[ItemStack], w: usize) -> Input {
        let h = grid.len() / w.max(1);
        let (mut l, mut r, mut t, mut b) = (w, 0, h, 0);
        let mut count = 0;
        for y in 0..h {
            for x in 0..w {
                if !grid[y * w + x].is_empty() {
                    count += 1;
                    l = l.min(x);
                    r = r.max(x);
                    t = t.min(y);
                    b = b.max(y);
                }
            }
        }
        if count == 0 {
            return Input { w: 0, h: 0, count: 0, items: Vec::new() };
        }
        let (nw, nh) = (r - l + 1, b - t + 1);
        let mut items = Vec::with_capacity(nw * nh);
        for y in t..=b {
            for x in l..=r {
                items.push(grid[y * w + x].clone());
            }
        }
        Input { w: nw, h: nh, count, items }
    }
}

/// Whether every stack can be assigned to a distinct ingredient (bipartite matching, as
/// vanilla's `StackedItemContents.canCraft` does for shapeless recipes).
fn matching(ings: &[Ing], stacks: &[&ItemStack]) -> bool {
    let n = ings.len();
    if stacks.len() != n {
        return false;
    }
    let mut owner: Vec<Option<usize>> = vec![None; n]; // ingredient -> stack
    fn augment(s: usize, ings: &[Ing], stacks: &[&ItemStack], seen: &mut [bool], owner: &mut [Option<usize>]) -> bool {
        for (i, ing) in ings.iter().enumerate() {
            if !seen[i] && ing.test(stacks[s]) {
                seen[i] = true;
                if owner[i].is_none_or(|o| augment(o, ings, stacks, seen, owner)) {
                    owner[i] = Some(s);
                    return true;
                }
            }
        }
        false
    }
    (0..n).all(|s| augment(s, ings, stacks, &mut vec![false; n], &mut owner))
}

/// Whether stacks are just what it takes to make something `times` times, with nothing left over (for
/// Bedrock's recipe book, which takes them straight out of the bag). `matching`, but counted by
/// stacks: nine stacks of ingots at once are no work.
pub fn covers(ings: &[Ing], times: u32, stacks: &[&ItemStack]) -> bool {
    struct Share<'a> {
        ings: &'a [Ing],
        stacks: &'a [&'a ItemStack],
        /// How many each ingredient still lacks.
        lacks: Vec<u32>,
        /// Stack by ingredient: how many of the one stand for the other.
        given: Vec<[u32; 9]>,
    }
    impl Share<'_> {
        /// Find a use for some of a stack, moving others to other uses. How many got one?
        fn give(&mut self, k: usize, most: u32, seen: &mut [bool; 9]) -> u32 {
            for i in 0..self.ings.len() {
                if seen[i] || !self.ings[i].test(self.stacks[k]) {
                    continue;
                }
                seen[i] = true;
                let mut n = most.min(self.lacks[i]);
                self.lacks[i] -= n;
                for other in 0..self.stacks.len() {
                    if n > 0 {
                        break;
                    }
                    let theirs = self.given[other][i];
                    if other != k && theirs > 0 {
                        n = self.give(other, most.min(theirs), seen);
                        self.given[other][i] -= n;
                    }
                }
                if n > 0 {
                    self.given[k][i] += n;
                    return n;
                }
            }
            0
        }
    }
    let have: u32 = stacks.iter().map(|s| s.count as u32).sum();
    if ings.len() > 9 || have != ings.len() as u32 * times {
        return false;
    }
    let mut share = Share { ings, stacks, lacks: vec![times; ings.len()], given: vec![[0; 9]; stacks.len()] };
    (0..stacks.len()).all(|k| {
        let mut left = stacks[k].count as u32;
        while left > 0 {
            match share.give(k, left, &mut [false; 9]) {
                0 => return false,
                n => left -= n,
            }
        }
        true
    })
}

/// The same for a result that may be the input's own item.
fn transmute(result: &TResult, input: &ItemStack, extra: u8) -> ItemStack {
    made(result.item.unwrap_or(input.id), result.count + extra, input.components.as_deref(), result.components.as_deref())
}

/// `ItemStackTemplate.apply` with one component of its own.
fn with_own(result: &ItemStack, name: &str, v: Tag) -> ItemStack {
    let mut own = ItemStack::new(result.id, 1);
    own.put(name, v);
    keeping(result, &own, 0)
}

/// The dye colour an item gives (the `dye` component of the 16 dyes).
pub fn dye_color(s: &ItemStack) -> Option<u8> {
    let c = s.whole("dye")?;
    COLORS.iter().position(|&n| Some(n) == c.as_str()).map(|i| i as u8)
}

/// Colour of a banner item (`BannerItem.getColor`).
pub fn banner_color(s: &ItemStack) -> Option<u8> {
    let name = s.info().name.strip_suffix("_banner").filter(|_| s.info().class == "BannerItem")?;
    COLORS.iter().position(|n| *n == name).map(|i| i as u8)
}

fn pattern_count(s: &ItemStack) -> usize {
    s.whole("banner_patterns").and_then(|t| Some(t.as_list()?.len())).unwrap_or(0)
}

fn book_generation(s: &ItemStack) -> Option<u8> {
    match &*s.whole("written_book_content")? {
        Tag::Compound(c) => Some(c.int("generation").unwrap_or(0) as u8),
        _ => None,
    }
}

/// `DyedItemColor.applyDyes`.
pub fn apply_dyes(current: Option<u32>, dyes: &[u8]) -> u32 {
    let (mut r, mut g, mut b, mut intensity, mut n) = (0i32, 0i32, 0i32, 0i32, 0i32);
    let mut add = |c: u32| {
        let (cr, cg, cb) = ((c >> 16 & 255) as i32, (c >> 8 & 255) as i32, (c & 255) as i32);
        intensity += cr.max(cg).max(cb);
        r += cr;
        g += cg;
        b += cb;
        n += 1;
    };
    if let Some(c) = current {
        add(c);
    }
    for &d in dyes {
        add(TEXTURE_TINT[d as usize & 15]);
    }
    let (r, g, b) = (r / n, g / n, b / n);
    let avg = intensity as f32 / n as f32;
    let max = r.max(g).max(b) as f32;
    let f = |v: i32| if max == 0.0 { 0 } else { (v as f32 * avg / max) as i32 };
    ((f(r) as u32 & 255) << 16) | ((f(g) as u32 & 255) << 8) | (f(b) as u32 & 255)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;

    fn st(name: &str, n: u8) -> ItemStack {
        ItemStack::new(item_id(name).unwrap(), n)
    }

    #[test]
    fn crafting() {
        let r = recipes();
        for e in ["minecraft:brewing/potion_leaping_fermented_spider_eye", "minecraft:acacia_boat"] {
            assert!(r.by_key.contains_key(e), "{e} missing");
        }
        assert!(r.list.len() > 2000, "{} recipes", r.list.len());
        assert!(r.displays.len() > 1500 && !r.update_recipes.is_empty() && r.stonecutter.len() > 300);
        let e = ItemStack::EMPTY;
        // Planks from a log, anywhere in the grid.
        let (_, out) = r.craft(&[e.clone(), e.clone(), e.clone(), st("oak_log", 1)], 2).unwrap();
        assert_eq!((out.id, out.count), (item_id("oak_planks").unwrap(), 4));
        // Crafting table from mixed planks (tag ingredient).
        let p = [st("oak_planks", 1), st("birch_planks", 1), st("spruce_planks", 1), st("oak_planks", 1)];
        assert_eq!(r.craft(&p, 2).unwrap().1.id, item_id("crafting_table").unwrap());
        // Sticks in a 3×3 grid, mirrored shapes, and a near miss.
        let mut g = vec![e.clone(); 9];
        g[2] = st("oak_planks", 1);
        g[5] = st("oak_planks", 1);
        assert_eq!(r.craft(&g, 3).unwrap().1, st("stick", 4));
        g[8] = st("dirt", 1);
        assert!(r.craft(&g, 3).is_none());
        // Shapeless with several ingredients: a fire charge needs no shape.
        let fc = [st("coal", 1), st("gunpowder", 1), st("blaze_powder", 1), e.clone()];
        assert_eq!(r.craft(&fc, 2).unwrap().1.id, item_id("fire_charge").unwrap());
        // A cake leaves its milk buckets behind.
        let mut cake = vec![st("milk_bucket", 1), st("milk_bucket", 1), st("milk_bucket", 1), st("sugar", 1), st("egg", 1), st("sugar", 1), st("wheat", 1), st("wheat", 1), st("wheat", 1)];
        let (ci, out) = r.craft(&cake, 3).unwrap();
        assert_eq!(out.id, item_id("cake").unwrap());
        let rem = r.remaining(ci, &cake);
        assert_eq!(rem.iter().filter(|s| s.id == item_id("bucket").unwrap()).count(), 3);
        cake[4] = e.clone();
        assert!(r.craft(&cake, 3).is_none());
        // Dyeing leather and recolouring a shulker box (transmute keeps components).
        let (_, boots) = r.craft(&[st("leather_boots", 1), st("red_dye", 1), e.clone(), e.clone()], 2).unwrap();
        assert_eq!(boots.component("dyed_color"), Some(&Tag::Int(11546150)));
        let mut sb = st("shulker_box", 1);
        sb.set_component("custom_name", Tag::String("x".into()));
        let (_, out) = r.craft(&[sb, st("blue_dye", 1), e.clone(), e.clone()], 2).unwrap();
        assert_eq!(out.id, item_id("blue_shulker_box").unwrap());
        assert!(out.component("custom_name").is_some());
        // Repairing two damaged pickaxes.
        let mut a = st("iron_pickaxe", 1);
        a.set_damage(200);
        let mut b = st("iron_pickaxe", 1);
        b.set_damage(200);
        let (_, out) = r.craft(&[a, b, e.clone(), e.clone()], 2).unwrap();
        assert_eq!(out.damage(), 250 - (50 + 50 + 12));
        // Firework rocket with two gunpowder.
        let (_, out) = r.craft(&[st("paper", 1), st("gunpowder", 1), st("gunpowder", 1), e.clone()], 2).unwrap();
        assert_eq!((out.id, out.count), (item_id("firework_rocket").unwrap(), 3));
        // Smelting lookups.
        assert!(r.cooking(Station::Furnace, &st("iron_ore", 1)).is_some());
        assert!(r.cooking(Station::Smoker, &st("iron_ore", 1)).is_none());
        assert!(r.stonecutting(&st("stone", 1)).len() > 5);
    }

    /// Sets are never freed, so a `/reload` that changes no recipe makes no new one.
    #[test]
    fn the_same_recipes_stay_the_same_set() {
        let one = || Some(BTreeMap::from([("t:a".to_string(), vanilla_root().list("recipes").unwrap()[0].as_compound().unwrap().compound("recipe").unwrap().clone())]));
        install_known(one(), 5);
        let first = current();
        assert!(recipes().by_name("t:a").is_some() && recipes().made_of.1.iter().any(|(t, _)| t == "#minecraft:planks"));
        install_known(one(), 5);
        assert_eq!(current(), first);
        install_known(one(), 6);
        assert_ne!(current(), first);
        install_known(None, 6);
        assert!(current().is_null());
    }

    /// A new set has with the one before it in common what did not change.
    #[test]
    fn a_changed_recipe_leaves_the_others_where_they_are() {
        let of = |i: usize| Some(BTreeMap::from([("t:a".to_string(), vanilla_root().list("recipes").unwrap()[i].as_compound().unwrap().compound("recipe").unwrap().clone())]));
        install(of(0));
        let before = recipes();
        install(of(1));
        let after = recipes();
        let anew = |r: &&Arc<Recipe>| !Arc::ptr_eq(r, &before.list[before.by_key[&r.key] as usize]);
        assert_eq!(after.list.iter().filter(anew).map(|r| &*r.key).collect::<Vec<_>>(), ["t:a"]);
        let known: std::collections::HashSet<*const u8> = before.displays.iter().map(|d| d.display.as_ptr()).collect();
        let anew: Vec<&str> = after.displays.iter().filter(|d| !known.contains(&d.display.as_ptr())).map(|d| &*after.get(d.recipe).key).collect();
        assert!(anew.iter().all(|k| *k == "t:a"), "{anew:?}");
        assert!(Arc::ptr_eq(&before.update_recipes, &after.update_recipes));
        assert!(after.list.capacity() < after.list.len() + 100 && after.displays.capacity() < after.displays.len() + 100);
        install(None);
    }

    /// Vanilla's recipes with a pack's over them.
    fn with_pack(recipes: &[(&str, &str)]) -> &'static Recipes {
        let read = |(name, text): &(&str, &str)| {
            let t = crate::game::predicate::json_tag(&serde_json::from_str(text).unwrap());
            match crate::game::codec::of_json(|| crate::game::recipe_format::recipe(&t)).result() {
                Ok(Tag::Compound(c)) => (format!("g:{name}"), c),
                other => panic!("{name}: {other:?}"),
            }
        };
        install(Some(recipes.iter().map(read).collect()));
        super::recipes()
    }

    fn typed(id: &str, components: &str) -> ItemStack {
        let t = crate::command::snbt::parse_str(components).unwrap();
        let p = crate::game::component_format::patch(&t).result().unwrap();
        ItemStack::with_patch(item_id(id).unwrap(), 1, p.as_compound().cloned())
    }

    /// Results that change what goes in, that take components away, and that cannot be.
    #[test]
    fn what_pack_recipes_make() {
        let r = with_pack(&[
            ("a_lot", r#"{"type":"crafting_shapeless","ingredients":["bedrock"],"result":{"id":"bowl","count":99}}"#),
            ("b_lot", r#"{"type":"crafting_shapeless","ingredients":["bedrock"],"result":"stone"}"#),
            ("repaired", r#"{"type":"crafting_transmute","input":"diamond_sword","material":"flint","material_count":{"min":1,"max":3},"result":{"components":{"rarity":"epic","!damage":{}}}}"#),
            ("more", r#"{"type":"crafting_transmute","input":"egg","material":"snowball","material_count":{"min":2,"max":8},"add_material_count_to_result":true,"result":{"count":10}}"#),
            ("shell", r#"{"type":"crafting_special_firework_star","shapes":{"star":"dirt"},"trail":"stone","twinkle":"sand","fuel":"redstone","dye":["red_dye","bone"],"result":"firework_star"}"#),
            ("pot", r#"{"type":"crafting_decorated_pot","back":"brick","left":"brick","right":"brick","front":["brick","bone"],"result":"decorated_pot"}"#),
            ("soon", r#"{"type":"smelting","ingredient":"flint","result":"dirt","cookingtime":-5}"#),
            ("late", r#"{"type":"smelting","ingredient":"bone","result":"dirt","cookingtime":40000}"#),
        ]);
        let craft = |items: &[ItemStack]| {
            let mut g = items.to_vec();
            g.resize(9, ItemStack::EMPTY);
            r.craft(&g, 3).map(|(_, s)| s)
        };
        // A bowl stacks to 64: that recipe makes nothing, and the next one is not asked.
        assert_eq!(craft(&[st("bedrock", 1)]), None);
        // Taking a component away wins over what the sword had.
        let worn = typed("diamond_sword", "{damage:7,custom_name:'Old'}");
        assert!(craft(&[worn, st("flint", 1), st("flint", 1)]).unwrap().stacks_with(&typed("diamond_sword", "{custom_name:'Old',rarity:epic,'!damage':{}}")));
        // One more for each, but not beyond a stack.
        assert_eq!(craft(&[st("egg", 1), st("snowball", 1), st("snowball", 1)]).unwrap(), st("egg", 12));
        assert_eq!(craft(&[st("egg", 1), st("snowball", 1)]), None);
        assert_eq!(craft(&vec![st("snowball", 1); 7].into_iter().chain([st("egg", 1)]).collect::<Vec<_>>()), None);
        // Components as vanilla keeps them: nothing that goes without saying.
        let star = craft(&[st("redstone", 1), st("red_dye", 1), st("stone", 1)]).unwrap();
        assert_eq!(star, typed("firework_star", "{firework_explosion:{shape:small_ball,colors:[11743532],has_trail:true}}"));
        // A bone is taken as a dye by the recipe, but has no colour.
        assert_eq!(craft(&[st("redstone", 1), st("bone", 1)]), None);
        // A pot of four bricks is a plain one.
        let round = |front: &str| {
            let (e, b) = (ItemStack::EMPTY, st("brick", 1));
            craft(&[e.clone(), b.clone(), e.clone(), b.clone(), e.clone(), b, e.clone(), st(front, 1), e]).unwrap()
        };
        assert_eq!(round("brick"), st("decorated_pot", 1));
        assert!(round("bone").component("pot_decorations").is_some());
        for (input, takes) in [("flint", -5), ("bone", 40000)] {
            let cooks = r.cooking(Station::Furnace, &st(input, 1)).map(|i| &r.get(i).kind);
            assert!(matches!(cooks, Some(Kind::Cooking { time, .. }) if *time == takes), "{cooks:?}");
        }
        install(None);
    }

    /// Two worn things make one, whatever they are: what wears out, and curses stay on it.
    #[test]
    fn repairing_in_the_grid() {
        let r = recipes();
        let mend = |a: ItemStack, b: ItemStack| r.craft(&[a, b, ItemStack::EMPTY, ItemStack::EMPTY], 2).map(|(_, s)| s);
        let sword = |c: &str| typed("diamond_sword", c);
        assert_eq!(mend(sword("{damage:1500}"), sword("{damage:1000,custom_name:'x'}")).unwrap(), sword("{damage:861}"));
        assert_eq!(mend(sword("{damage:9999,unbreakable:{}}"), sword("{max_damage:2000}")).unwrap(), sword("{max_damage:2000}"));
        assert_eq!(
            mend(sword("{damage:1500,enchantments:{sharpness:2,vanishing_curse:1}}"), sword("{damage:1500,enchantments:{binding_curse:1}}")).unwrap(),
            sword("{damage:1361,enchantments:{vanishing_curse:1,binding_curse:1}}")
        );
        assert_eq!(mend(sword("{'!damage':{}}"), sword("{damage:3}")), None);
    }
}
