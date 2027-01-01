//! Work blocks (vanilla `StonecutterMenu`, `SmithingMenu`, `GrindstoneMenu`, `AnvilMenu`,
//! `EnchantmentMenu`, `LoomMenu` and `CartographyTableMenu`): what their input slots take, the result they show, what taking it uses
//! up, their buttons, and the Bedrock requests that do the same.

use super::*;
use crate::game::{banner, enchant};
use crate::nbt::Tag;

/// What a work block's input slot accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Template,
    Base,
    Addition,
    /// Grindstone: damageable or enchanted items.
    Grind,
    /// Enchanting table: one item of anything.
    EnchantItem,
    Lapis,
    /// Loom: a banner, a dye, a banner pattern item.
    Banner,
    Dye,
    Pattern,
    /// Beacon: an item of the `beacon_payment_items` tag.
    Payment,
    /// Cartography table: a filled map, then paper, an empty map or a glass pane.
    Map,
    MapExtra,
}

/// Something a screen action does outside the screen, carried out by the game loop.
#[derive(Clone, Debug, PartialEq)]
pub enum Fx {
    /// What had no room in the inventory (a bucket left over from a cake, a result taken at
    /// once): it falls out, and nobody threw it (`Player.drop` without `thrownFromHand`).
    /// (Whether the player's own client could not foresee it.)
    Spill(ItemStack, bool),
    /// A recipe from the book laid out in a furnace, or one that can't be: what goes in was
    /// taken out first, so it cooks from the beginning.
    Emptied,
    /// A furnace's output was taken (its stored experience pops out).
    FurnaceOutput,
    /// Take this many experience levels from the player.
    Levels(i32),
    /// Experience orbs at the block.
    Orbs(i32),
    /// The inventory counts as changed now, before the rest of what the click does.
    Changed,
    /// A sound at the block (Java and Bedrock names).
    Sound(&'static str, &'static str),
    /// A level event at the block (Java and Bedrock ids, 0 for none).
    LevelEvent(i32, i32),
    /// An anvil was used: it may get damaged (vanilla: 12% of the time, never in creative).
    AnvilUsed,
    /// The player enchanted something: draw a new enchantment seed.
    Enchanted,
    /// The beacon's effects were chosen (and paid for).
    Beacon(Option<u8>, Option<u8>),
    /// A statistic for the player (a crafted item taken out of a result slot).
    Stat(crate::game::stats::Stat, i32),
    /// A bundle took an item, refused one or gave one up (`bundle::INSERT`...).
    Bundle(u8),
    /// A trade was made with this offer of the merchant's (`MerchantResultSlot.onTake`:
    /// `notifyTrade` and the statistic).
    Trade(usize),
    /// The trade the payment makes changed (`notifyTradeUpdated`): the villager says yes
    /// when there is one, no when there is none.
    TradeUpdated(bool),
    /// A potion (this potion id, if any) was taken out of a brewing stand.
    Brewed(crate::nbt::Tag),
    /// The result of this recipe was taken, made from these stacks
    /// (`RecipeCraftingHolder.awardUsedRecipes`: the recipe_crafted trigger), so many times.
    Crafted(u16, Vec<ItemStack>, ItemStack, u8),
}

/// A trading screen's side of the merchant (`MerchantContainer` and `MerchantMenu`): a copy
/// of the offers, which the game loop keeps in step with the villager's, and the trade the
/// player picked.
#[derive(Clone, Debug, Default)]
pub struct Trade {
    pub merchant: i32,
    pub offers: Vec<crate::game::trade::Offer>,
    /// `selectionHint`: the trade picked in the list (0 also when none is).
    pub hint: i32,
    /// `activeOffer`: the offer the payment slots matched.
    pub active: Option<usize>,
    /// The merchant's level and experience, for the screen's bar.
    pub level: i32,
    pub xp: i32,
}

/// A work block screen's state beyond its slots.
#[derive(Clone, Debug)]
pub struct Work {
    /// Stonecutter: the recipes for the current input, the selected one (-1: none) and the
    /// input's item (the list is only rebuilt when the item changes).
    pub recipes: Vec<u16>,
    pub selected: i32,
    pub input_item: u16,
    /// Whether anything was ever put in a loom or stonecutter: until then the data slot for
    /// the selection says 0 (`DataSlot.standalone`), not -1.
    pub used: bool,
    /// Anvil: the name typed, the cost in levels, how many repair materials the result uses,
    /// and whether only the name changes.
    pub name: Option<String>,
    pub cost: i32,
    pub repair_count: u8,
    pub only_renaming: bool,
    /// Enchanting table: the player's enchantment seed, the bookshelves around the table, and
    /// the offers (costs[3], seed, clue ids[3], clue levels[3], vanilla's data slots).
    pub seed: i32,
    pub bookcases: i32,
    pub offers: [i32; 10],
    /// The same where plugins have a say in it, which `table_asks` tells.
    pub table: Option<Box<super::judge::Table>>,
    pub table_asks: bool,
    /// Smithing table: all three inputs are there but nothing can be made.
    pub error: bool,
    /// The player's experience level (anvil and enchanting costs).
    pub xp_level: i32,
    /// Loom: the patterns on offer for the pattern slot (selected is the index chosen).
    pub patterns: Vec<u16>,
    /// Beacon: its data slots (levels, primary and secondary effect + 1), kept in step with
    /// the block by the game loop.
    pub beacon: [i32; 3],
    /// Crafter: its data slots (1 for each switched-off slot, then powered), from the block.
    pub crafter: [i32; 10],
    /// Merchant: the offers and the picked trade.
    pub trade: Option<Box<Trade>>,
}

impl Default for Work {
    fn default() -> Self {
        Work {
            recipes: Vec::new(),
            selected: -1,
            input_item: 0,
            used: false,
            name: None,
            cost: 0,
            repair_count: 0,
            only_renaming: false,
            seed: 0,
            bookcases: 0,
            offers: super::judge::no_offers(0),
            table: None,
            table_asks: false,
            error: false,
            xp_level: 0,
            patterns: Vec::new(),
            beacon: [0; 3],
            crafter: [0; 10],
            trade: None,
        }
    }
}

/// The own slot holding a work screen's result, if it has one.
pub fn result_slot(kind: MenuKind) -> Option<usize> {
    match kind {
        MenuKind::Stonecutter => Some(1),
        MenuKind::Smithing => Some(3),
        MenuKind::Grindstone | MenuKind::Anvil => Some(2),
        MenuKind::Loom => Some(3),
        MenuKind::Cartography | MenuKind::Merchant => Some(2),
        _ => None,
    }
}

/// Data slot values a Java client is told about, and how many there are.
pub fn data(menu: &Menu) -> Option<([i32; 10], usize)> {
    let w = &menu.work;
    let mut d = [0; 10];
    let n = match menu.kind {
        MenuKind::Stonecutter | MenuKind::Loom => {
            d[0] = if w.used { w.selected } else { 0 };
            1
        }
        MenuKind::Smithing => {
            d[0] = w.error as i32;
            1
        }
        MenuKind::Anvil => {
            d[0] = w.cost;
            1
        }
        MenuKind::Enchanting => {
            d = w.offers;
            10
        }
        MenuKind::Beacon => {
            d[..3].copy_from_slice(&w.beacon);
            3
        }
        _ => return None,
    };
    Some((d, n))
}

pub fn accepts(c: Check, s: &ItemStack) -> bool {
    match c {
        Check::Template => recipes().smithing[0].binary_search(&s.id).is_ok(),
        Check::Base => recipes().smithing[1].binary_search(&s.id).is_ok() || recipes().trimmed.binary_search(&s.acts_as()).is_ok(),
        Check::Addition => recipes().smithing[2].binary_search(&s.id).is_ok(),
        Check::Grind => s.is_damageable() || enchant::has_any(s),
        Check::EnchantItem => true,
        Check::Lapis => s.info().name == "lapis_lazuli",
        Check::Banner => s.info().class == "BannerItem",
        Check::Dye => crate::data::items::tags().item("loom_dyes").is_some_and(|t| t.contains(s.id)) && banner::dye_of(s).is_some(),
        Check::Pattern => crate::data::items::tags().item("loom_patterns").is_some_and(|t| t.contains(s.id)) && s.banner_patterns().is_some(),
        Check::Payment => crate::data::items::tags().item("beacon_payment_items").is_some_and(|t| t.contains(s.id)),
        Check::Map => s.component("map_id").is_some(),
        Check::MapExtra => matches!(s.info().name, "paper" | "map" | "glass_pane"),
    }
}

pub fn max_in(c: Check) -> u8 {
    match c {
        Check::EnchantItem | Check::Payment => 1,
        _ => 99,
    }
}

/// `Ingredient.testOptionalIngredient`.
fn optional(ing: Option<&recipe::Ing>, s: &ItemStack) -> bool {
    match ing {
        Some(i) => i.test(s),
        None => s.is_empty(),
    }
}

/// Whether a smithing recipe takes these inputs (`SmithingRecipe.matches`).
fn smithing_matches(r: u16, t: &ItemStack, b: &ItemStack, a: &ItemStack) -> bool {
    match &recipes().get(r).kind {
        recipe::Kind::SmithingTransform { template, base, addition, .. } => optional(template.as_ref(), t) && base.test(b) && optional(addition.as_ref(), a),
        recipe::Kind::SmithingTrim { template, base, addition, .. } => template.test(t) && base.trims(b) && addition.test(a),
        _ => false,
    }
}

/// `SmithingRecipe.assemble`.
fn smithing_assemble(r: u16, b: &ItemStack, a: &ItemStack) -> ItemStack {
    match &recipes().get(r).kind {
        recipe::Kind::SmithingTransform { result, .. } => recipe::keeping(result, b, 0),
        recipe::Kind::SmithingTrim { pattern, .. } => {
            let Some(mat) = a.whole("provides_trim_material") else { return ItemStack::EMPTY };
            let mut trim = crate::nbt::Compound::new();
            trim.insert("material", mat.into_owned());
            trim.insert("pattern", pattern.clone());
            let trim = Tag::Compound(trim);
            if b.whole("trim").is_some_and(|t| *t == trim) {
                return ItemStack::EMPTY;
            }
            let mut out = b.with_count(1);
            out.put("trim", trim);
            out
        }
        _ => ItemStack::EMPTY,
    }
}

/// What a stonecutter's recipe gives.
fn stonecut(r: u16) -> ItemStack {
    match &recipes().get(r).kind {
        recipe::Kind::Stonecutting { result, .. } => result.clone(),
        _ => ItemStack::EMPTY,
    }
}

/// The smithing recipe these inputs make, and its result (`getRecipeFor` + `assemble`).
pub fn smithing(t: &ItemStack, b: &ItemStack, a: &ItemStack) -> Option<(u16, ItemStack)> {
    let r = recipes();
    (0..r.list.len() as u16).filter(|&i| matches!(r.get(i).kind, recipe::Kind::SmithingTransform { .. } | recipe::Kind::SmithingTrim { .. })).find(|&i| smithing_matches(i, t, b, a)).map(|i| (i, smithing_assemble(i, b, a)))
}

fn repair_cost(s: &ItemStack) -> i32 {
    s.component("repair_cost").and_then(|t| t.as_i64()).unwrap_or(0).clamp(0, i32::MAX as i64) as i32
}

fn set_repair_cost(s: &mut ItemStack, v: i32) {
    if v == 0 {
        s.remove_component("repair_cost");
    } else {
        s.set_component("repair_cost", Tag::Int(v));
    }
}

/// `AnvilMenu.calculateIncreasedRepairCost`.
fn increased_cost(c: i32) -> i32 {
    (c as i64 * 2 + 1).min(i32::MAX as i64) as i32
}

/// The name an item shows (`getHoverName().getString()`), in English as on vanilla's server.
pub fn hover_name(s: &ItemStack) -> String {
    crate::game::sim::item_name(s).to_plain()
}

/// `GrindstoneMenu.removeNonCursesFrom`.
fn remove_non_curses(mut item: ItemStack) -> ItemStack {
    let comp = enchant::component_of(&item);
    let kept: Vec<(u16, i32)> = enchant::read(&item, comp).into_iter().filter(|&(e, _)| enchant::is_curse(e)).collect();
    enchant::write(&mut item, comp, &kept);
    if item.info().name == "enchanted_book" && kept.is_empty() {
        item.id = crate::data::items::item_id("book").unwrap_or(item.id);
    }
    let mut cost = 0;
    for _ in 0..kept.len() {
        cost = increased_cost(cost);
    }
    set_repair_cost(&mut item, cost);
    item
}

/// `GrindstoneMenu.computeResult`.
pub fn grindstone(input: &ItemStack, extra: &ItemStack) -> ItemStack {
    if input.is_empty() && extra.is_empty() || input.count > 1 || extra.count > 1 {
        return ItemStack::EMPTY;
    }
    if input.is_empty() || extra.is_empty() {
        let item = if input.is_empty() { extra } else { input };
        return if enchant::has_any(item) { remove_non_curses(item.clone()) } else { ItemStack::EMPTY };
    }
    // mergeItems
    if !input.same_item(extra) {
        return ItemStack::EMPTY;
    }
    let durability = input.max_damage().max(extra.max_damage()) as i32;
    let r1 = input.max_damage() as i32 - input.damage() as i32;
    let r2 = extra.max_damage() as i32 - extra.damage() as i32;
    let remaining = r1 + r2 + durability * 5 / 100;
    let mut count = 1;
    if !input.is_damageable() {
        if input.max_stack() < 2 || input != extra {
            return ItemStack::EMPTY;
        }
        count = 2;
    }
    let mut out = input.with_count(count);
    if out.is_damageable() {
        if durability as u16 == out.info().max_damage {
            out.remove_component("max_damage");
        } else {
            out.set_component("max_damage", Tag::Int(durability));
        }
        out.set_damage((durability - remaining).max(0) as u16);
    }
    // mergeEnchantsFrom: the second item's enchantments (curses only if not there yet).
    let comp = enchant::component_of(&out);
    let mut list = enchant::read(&out, comp);
    for (e, lvl) in enchant::for_crafting(extra) {
        if !enchant::is_curse(e) || !list.iter().any(|&(x, _)| x == e) {
            enchant::upgrade(&mut list, e, lvl);
        }
    }
    enchant::write(&mut out, comp, &list);
    remove_non_curses(out)
}

/// Experience the grindstone hands out for an input (half to all of the non-curse
/// enchantments' minimum costs, drawn by the caller).
fn grind_points(s: &ItemStack) -> i32 {
    let e = enchant::all();
    enchant::for_crafting(s).into_iter().filter(|&(id, _)| !enchant::is_curse(id)).map(|(id, l)| e[id as usize].min_cost(l)).sum()
}

fn grind_xp(a: &ItemStack, b: &ItemStack) -> i32 {
    let amount = grind_points(a) + grind_points(b);
    if amount <= 0 {
        return 0;
    }
    let half = (amount as f64 / 2.0).ceil() as i32;
    half + fastrand::i32(0..half.max(1))
}

/// What an anvil makes of its inputs (`AnvilMenu.createResult`).
pub struct AnvilOut {
    pub result: ItemStack,
    pub cost: i32,
    pub repair_count: u8,
    pub only_renaming: bool,
}

pub fn anvil(input: &ItemStack, addition: &ItemStack, name: Option<&str>, creative: bool) -> AnvilOut {
    let fail = AnvilOut { result: ItemStack::EMPTY, cost: 0, repair_count: 0, only_renaming: false };
    // `canStoreEnchantments`: every item has the component unless its patch removed it.
    let comp = enchant::component_of(input);
    if input.is_empty() || input.components.as_ref().is_some_and(|c| c.get(&format!("!minecraft:{comp}")).is_some()) {
        return fail;
    }
    let mut result = input.clone();
    let mut ench = enchant::read(&result, comp);
    let tax = repair_cost(input) as i64 + repair_cost(addition) as i64;
    let mut price: i64 = 0;
    let mut repair_count = 0u8;
    if !addition.is_empty() {
        let using_book = addition.info().name == "enchanted_book" || addition.component("stored_enchantments").is_some();
        let repairs = input.repaired_by(addition);
        if result.is_damageable() && repairs {
            let max = result.max_damage() as i32;
            let mut amount = (result.damage() as i32).min(max / 4);
            if amount <= 0 {
                return fail;
            }
            let mut count = 0u8;
            while amount > 0 && count < addition.count {
                let d = result.damage() as i32 - amount;
                result.set_damage(d.max(0) as u16);
                price += 1;
                amount = (result.damage() as i32).min(max / 4);
                count += 1;
            }
            repair_count = count;
        } else {
            if !using_book && (!result.same_item(addition) || !result.is_damageable()) {
                return fail;
            }
            if result.is_damageable() && !using_book {
                let r1 = input.max_damage() as i32 - input.damage() as i32;
                let r2 = addition.max_damage() as i32 - addition.damage() as i32;
                let remaining = r1 + r2 + result.max_damage() as i32 * 12 / 100;
                let d = (result.max_damage() as i32 - remaining).max(0);
                if d < result.damage() as i32 {
                    result.set_damage(d as u16);
                    price += 2;
                }
            }
            let all = enchant::all();
            let (mut any_ok, mut any_bad) = (false, false);
            for (id, lvl) in enchant::for_crafting(addition) {
                let current = ench.iter().find(|&&(e, _)| e == id).map_or(0, |&(_, l)| l);
                let mut level = if current == lvl { lvl + 1 } else { lvl.max(current) };
                let e = &all[id as usize];
                let mut ok = e.fits(input) || creative || input.info().name == "enchanted_book";
                for &(other, _) in &ench {
                    if other != id && !enchant::compatible(id, other) {
                        ok = false;
                        price += 1;
                    }
                }
                if !ok {
                    any_bad = true;
                    continue;
                }
                any_ok = true;
                level = level.min(e.max_level as i32);
                match ench.iter_mut().find(|(x, _)| *x == id) {
                    Some((_, l)) => *l = level,
                    None => ench.push((id, level)),
                }
                let fee = if using_book { (e.anvil_cost as i64 / 2).max(1) } else { e.anvil_cost as i64 };
                price += fee * level as i64;
                if input.count > 1 {
                    price = 40;
                }
            }
            if any_bad && !any_ok {
                return fail;
            }
        }
    }
    let mut naming = 0;
    match name.filter(|n| !n.trim().is_empty()) {
        Some(n) => {
            if n != hover_name(input) {
                naming = 1;
                price += 1;
                result.set_component("custom_name", Tag::String(n.to_string()));
            }
        }
        None => {
            if input.component("custom_name").is_some() {
                naming = 1;
                price += 1;
                result.remove_component("custom_name");
            }
        }
    }
    let mut cost = if price <= 0 { 0 } else { (tax + price).clamp(0, i32::MAX as i64) as i32 };
    if price <= 0 {
        result = ItemStack::EMPTY;
    }
    let mut only_renaming = false;
    if naming == price && naming > 0 {
        cost = cost.min(39);
        only_renaming = true;
    }
    if cost >= 40 && !creative {
        result = ItemStack::EMPTY;
    }
    if !result.is_empty() {
        let mut base = repair_cost(&result).max(repair_cost(addition));
        if naming != price || naming == 0 {
            base = increased_cost(base);
        }
        set_repair_cost(&mut result, base);
        enchant::write(&mut result, comp, &ench);
    }
    AnvilOut { result, cost, repair_count, only_renaming }
}

/// `AnvilMenu.validateName`: control characters out, at most 50 characters.
fn valid_name(name: &str) -> Option<String> {
    let n: String = name.chars().filter(|&c| c != '\u{a7}' && c >= ' ' && c != '\u{7f}').collect();
    (n.chars().count() <= 50).then_some(n)
}

impl View<'_> {
    pub(super) fn own(&self, i: usize) -> ItemStack {
        self.menu.own.get(i).cloned().unwrap_or_default()
    }

    fn set_own(&mut self, i: usize, s: ItemStack) {
        self.put(At::Own(i), s);
    }

    /// The inputs changed (vanilla `slotsChanged` / `createResult`).
    pub(super) fn work_changed(&mut self) {
        match self.menu.kind {
            MenuKind::Stonecutter => {
                let input = self.own(0);
                if input.id != self.menu.work.input_item || input.is_empty() != (self.menu.work.input_item == 0) {
                    // setupRecipeList
                    self.menu.work.used = true;
                    self.menu.work.input_item = if input.is_empty() { 0 } else { input.id };
                    self.menu.work.selected = -1;
                    self.set_own(1, ItemStack::EMPTY);
                    self.menu.work.recipes = if input.is_empty() { Vec::new() } else { recipes().stonecutting(&input) };
                }
            }
            MenuKind::Smithing => {
                let (t, b, a) = (self.own(0), self.own(1), self.own(2));
                let out = smithing(&t, &b, &a).map(|(_, s)| s).unwrap_or_default();
                let (out, _) = self.judged(vec![t.clone(), b.clone(), a.clone()], out, 0);
                self.set_own(3, out.clone());
                self.menu.work.error = !t.is_empty() && !b.is_empty() && !a.is_empty() && out.is_empty();
            }
            MenuKind::Grindstone => {
                let (a, b) = (self.own(0), self.own(1));
                let out = grindstone(&a, &b);
                let (out, _) = self.judged(vec![a, b], out, 0);
                self.set_own(2, out);
            }
            MenuKind::Anvil => {
                let o = anvil(&self.own(0), &self.own(1), self.menu.work.name.as_deref(), self.creative);
                let (result, cost) = self.judged(vec![self.own(0), self.own(1)], o.result, o.cost);
                let w = &mut self.menu.work;
                (w.cost, w.repair_count, w.only_renaming) = (cost, o.repair_count, o.only_renaming);
                self.set_own(2, result);
            }
            MenuKind::Enchanting => {
                let item = self.own(0);
                self.menu.work.offers = self.menu.work.offers_for(&item);
            }
            MenuKind::Loom => self.loom_changed(),
            MenuKind::Cartography => self.cartography_changed(),
            MenuKind::Merchant => self.update_sell_item(),
            _ => {}
        }
    }

    /// `MerchantContainer.updateSellItem`: the result for the payment (either way round),
    /// the picked trade first.
    pub fn update_sell_item(&mut self) {
        let Some(t) = self.menu.work.trade.as_deref() else { return };
        let (p0, p1) = (self.own(0), self.own(1));
        let (a, b) = if p0.is_empty() { (p1, ItemStack::EMPTY) } else { (p0, p1) };
        if a.is_empty() {
            self.menu.work.trade.as_mut().unwrap().active = None;
            self.set_own(2, ItemStack::EMPTY);
            return;
        }
        let mut active = None;
        let mut result = None;
        if !t.offers.is_empty() {
            use crate::game::trade::recipe_for;
            let mut offer = recipe_for(&t.offers, &a, &b, t.hint);
            if offer.is_none_or(|i| t.offers[i].out_of_stock()) {
                active = offer;
                offer = recipe_for(&t.offers, &b, &a, t.hint);
            }
            result = Some(match offer.filter(|&i| !t.offers[i].out_of_stock()) {
                Some(i) => {
                    active = Some(i);
                    t.offers[i].sell.clone()
                }
                None => ItemStack::EMPTY,
            });
        }
        self.menu.work.trade.as_mut().unwrap().active = active;
        if let Some(r) = result {
            self.set_own(2, r);
        }
        let valid = !self.own(2).is_empty();
        self.fx.push(Fx::TradeUpdated(valid));
    }

    /// `ServerGamePacketListenerImpl.handleSelectTrade`: the player picked a trade in the
    /// list (`setSelectionHint`, then `tryMoveItems`).
    pub fn select_trade(&mut self, index: i32) {
        let Some(t) = self.menu.work.trade.as_mut() else { return };
        t.hint = index;
        self.update_sell_item();
        self.try_move_items(index);
    }

    /// `MerchantMenu.tryMoveItems`: what lies in the payment slots goes back to the
    /// inventory, then the trade's price comes out of it.
    fn try_move_items(&mut self, index: i32) {
        let Some(t) = self.menu.work.trade.as_deref() else { return };
        let Some(offer) = usize::try_from(index).ok().and_then(|i| t.offers.get(i)).cloned() else { return };
        for slot in 0..2 {
            let mut old = self.own(slot);
            if old.is_empty() {
                continue;
            }
            if !self.move_to(&mut old, 3, 39, true) {
                return;
            }
            self.set_own(slot, old);
            self.update_sell_item();
        }
        if self.own(0).is_empty() && self.own(1).is_empty() {
            self.move_to_payment(0, &offer.buy);
            if let Some(b) = &offer.buy_b {
                self.move_to_payment(1, b);
            }
        }
    }

    /// `moveFromInventoryToPaymentSlot`: stacks of what the cost asks for, from the
    /// inventory into a payment slot until it is full.
    fn move_to_payment(&mut self, slot: usize, cost: &crate::game::trade::Cost) {
        for i in 3..39 {
            let mut item = self.get(i);
            if item.is_empty() || !cost.test(&item) {
                continue;
            }
            let cur = self.own(slot);
            if !cur.is_empty() && !item.stacks_with(&cur) {
                continue;
            }
            let max = item.max_stack();
            let n = (max - cur.count.min(max)).min(item.count);
            let paid = item.with_count(cur.count + n);
            item.shrink(n);
            self.set(i, item);
            let full = paid.count >= max;
            self.set_own(slot, paid);
            self.update_sell_item();
            if full {
                break;
            }
        }
    }

    /// `CartographyTableMenu.slotsChanged` and `setupResultSlot`: zoom out with paper, lock
    /// with a glass pane, copy with an empty map. A map with no saved data leaves the result
    /// as it is.
    fn cartography_changed(&mut self) {
        let (map, extra) = (self.own(0), self.own(1));
        if map.is_empty() || extra.is_empty() {
            self.set_own(2, ItemStack::EMPTY);
            return;
        }
        let Some((scale, locked)) = map.component("map_id").and_then(Tag::as_i64).and_then(|id| crate::game::map::info_of(id as i32)) else { return };
        let extendable = crate::data::items::tags().item("extendable_maps").is_some_and(|t| t.contains(map.id));
        let out = match extra.info().name {
            "paper" if extendable && !locked && scale < 4 => {
                let mut r = map.with_count(1);
                r.set_component("map_post_processing", Tag::Int(1));
                r
            }
            "glass_pane" if !locked => {
                let mut r = map.with_count(1);
                r.set_component("map_post_processing", Tag::Int(0));
                r
            }
            "map" => map.with_count(2),
            _ => ItemStack::EMPTY,
        };
        let (out, _) = self.judged(vec![map, extra], out, 0);
        self.set_own(2, out);
    }

    /// The patterns a pattern slot holding `s` offers (`getSelectablePatterns`).
    fn loom_patterns(s: &ItemStack) -> Vec<u16> {
        if s.is_empty() {
            banner::tag("no_item_required")
        } else {
            s.banner_patterns().unwrap_or_default()
        }
    }

    /// `LoomMenu.slotsChanged`.
    fn loom_changed(&mut self) {
        self.menu.work.used = true;
        let (b, d, p) = (self.own(0), self.own(1), self.own(2));
        if b.is_empty() || d.is_empty() {
            self.set_own(3, ItemStack::EMPTY);
            self.menu.work.patterns = Vec::new();
            self.menu.work.selected = -1;
            return;
        }
        let w = &mut self.menu.work;
        let sel = w.selected;
        let previous = std::mem::replace(&mut w.patterns, Self::loom_patterns(&p));
        let valid = sel >= 0 && (sel as usize) < previous.len();
        let show = if w.patterns.len() == 1 {
            w.selected = 0;
            Some(w.patterns[0])
        } else if !valid {
            w.selected = -1;
            None
        } else {
            let keep = previous[sel as usize];
            match w.patterns.iter().position(|&x| x == keep) {
                Some(i) => {
                    w.selected = i as i32;
                    Some(keep)
                }
                None => {
                    w.selected = -1;
                    None
                }
            }
        };
        match show {
            Some(_) if banner::layers(b.component("banner_patterns")).len() >= banner::MAX_LAYERS => {
                self.menu.work.selected = -1;
                self.set_own(3, ItemStack::EMPTY);
            }
            Some(pat) => self.loom_result(pat),
            None => self.set_own(3, ItemStack::EMPTY),
        }
    }

    /// The banner with one more layer of `pattern` in the dye's colour (`setupResultSlot`).
    fn loom_make(banner_item: &ItemStack, dye: &ItemStack, pattern: u16) -> ItemStack {
        let Some(color) = banner::dye_of(dye) else { return ItemStack::EMPTY };
        if banner_item.is_empty() {
            return ItemStack::EMPTY;
        }
        let mut out = banner_item.with_count(1);
        let mut layers = banner::layers(out.component("banner_patterns"));
        layers.push((pattern, color));
        out.set_component("banner_patterns", banner::layers_tag(&layers));
        out
    }

    fn loom_result(&mut self, pattern: u16) {
        let out = Self::loom_make(&self.own(0), &self.own(1), pattern);
        let (out, _) = self.judged(vec![self.own(0), self.own(1), self.own(2)], out, 0);
        self.set_own(3, out);
    }

    /// The stonecutter's result for the selected recipe (`setupResultSlot`).
    pub(super) fn stonecutter_result(&mut self) {
        let w = &self.menu.work;
        let out = match usize::try_from(w.selected).ok().and_then(|i| w.recipes.get(i)) {
            Some(&r) if !self.own(0).is_empty() => stonecut(r),
            _ => ItemStack::EMPTY,
        };
        let (out, _) = self.judged(vec![self.own(0)], out, 0);
        self.set_own(1, out);
    }

    /// Whether the result may be taken (the anvil wants its levels).
    pub(super) fn work_may_take(&self) -> bool {
        match self.menu.kind {
            MenuKind::Anvil => (self.creative || self.menu.work.xp_level >= self.menu.work.cost) && self.menu.work.cost > 0,
            // `MerchantResultSlot.mayPickup`: the payment still pays for the offer.
            MenuKind::Merchant => {
                let Some(t) = self.menu.work.trade.as_deref() else { return false };
                let Some(o) = t.active.and_then(|i| t.offers.get(i)) else { return false };
                let (a, b) = (self.own(0), self.own(1));
                o.satisfied_by(&a, &b) || o.satisfied_by(&b, &a)
            }
            _ => true,
        }
    }

    /// The result was taken: use up the inputs (each screen's result slot `onTake`).
    pub(super) fn work_take(&mut self) {
        match self.menu.kind {
            MenuKind::Stonecutter => {
                let w = &self.menu.work;
                if let Some(&r) = usize::try_from(w.selected).ok().and_then(|i| w.recipes.get(i)) {
                    let (made, _) = self.judged(vec![self.own(0)], stonecut(r), 0);
                    self.fx.push(Fx::Crafted(r, vec![self.own(0)], made, 1));
                }
                let mut input = self.own(0);
                input.shrink(1);
                self.set_own(0, input.clone());
                self.work_changed();
                if !input.is_empty() {
                    self.stonecutter_result();
                }
                self.fx.push(Fx::Sound("ui.stonecutter.take_result", "block.stonecutter.use"));
            }
            MenuKind::Smithing => {
                let used = vec![self.own(0), self.own(1), self.own(2)];
                if let Some((r, made)) = smithing(&used[0], &used[1], &used[2]) {
                    let (made, _) = self.judged(used.clone(), made, 0);
                    self.fx.push(Fx::Crafted(r, used, made, 1));
                }
                for i in 0..3 {
                    let mut s = self.own(i);
                    s.shrink(1);
                    self.set_own(i, s);
                }
                self.work_changed();
                self.fx.push(Fx::LevelEvent(1044, 0));
                self.fx.push(Fx::Sound("", "smithing_table.use"));
            }
            MenuKind::Grindstone => {
                let xp = grind_xp(&self.own(0), &self.own(1));
                if xp > 0 {
                    self.fx.push(Fx::Orbs(xp));
                }
                self.set_own(0, ItemStack::EMPTY);
                self.set_own(1, ItemStack::EMPTY);
                self.work_changed();
                self.fx.push(Fx::LevelEvent(1042, 0));
                self.fx.push(Fx::Sound("", "block.grindstone.use"));
            }
            MenuKind::Anvil => {
                let w = self.menu.work.clone();
                if !self.creative {
                    self.fx.push(Fx::Levels(w.cost));
                }
                if w.repair_count > 0 {
                    let mut a = self.own(1);
                    if !a.is_empty() && a.count > w.repair_count {
                        a.shrink(w.repair_count);
                        self.set_own(1, a);
                    } else {
                        self.set_own(1, ItemStack::EMPTY);
                    }
                } else if !w.only_renaming {
                    self.set_own(1, ItemStack::EMPTY);
                }
                self.menu.work.cost = 0;
                self.set_own(0, ItemStack::EMPTY);
                self.work_changed();
                if !self.creative {
                    self.fx.push(Fx::AnvilUsed);
                } else {
                    self.fx.push(Fx::LevelEvent(1030, 1021));
                }
            }
            MenuKind::Loom => {
                for i in 0..2 {
                    let mut s = self.own(i);
                    s.shrink(1);
                    self.set_own(i, s);
                }
                if self.own(0).is_empty() || self.own(1).is_empty() {
                    self.menu.work.selected = -1;
                }
                self.work_changed();
                self.fx.push(Fx::Sound("ui.loom.take_result", "block.loom.use"));
            }
            // `MerchantResultSlot.onTake`: pay, count the trade, look for the next one.
            MenuKind::Merchant => {
                let (mut a, mut b) = (self.own(0), self.own(1));
                let Some(t) = self.menu.work.trade.as_mut() else { return };
                let Some(i) = t.active.filter(|&i| i < t.offers.len()) else { return };
                let o = &t.offers[i];
                if o.take(&mut a, &mut b) || o.take(&mut b, &mut a) {
                    t.offers[i].uses += 1;
                    self.fx.push(Fx::Trade(i));
                    self.set_own(0, a);
                    self.update_sell_item();
                    self.set_own(1, b);
                    self.update_sell_item();
                }
            }
            MenuKind::Cartography => {
                for i in 0..2 {
                    let mut s = self.own(i);
                    s.shrink(1);
                    self.set_own(i, s);
                }
                self.work_changed();
                // At most once a tick, however many a shift-click takes.
                let sound = Fx::Sound("ui.cartography_table.take_result", "block.cartography_table.use");
                if !self.fx.contains(&sound) {
                    self.fx.push(sound);
                }
            }
            _ => {}
        }
    }

    /// A screen button (Java `container_button_click`): pick a stonecutter recipe, or one of
    /// the enchanting table's offers. Returns whether the click was valid.
    pub fn button(&mut self, id: i32) -> bool {
        match self.menu.kind {
            MenuKind::Stonecutter => {
                if id >= 0 && (id as usize) < self.menu.work.recipes.len() {
                    self.menu.work.selected = id;
                    self.stonecutter_result();
                }
                true
            }
            MenuKind::Enchanting => self.enchant(id).is_some(),
            MenuKind::Loom => match usize::try_from(id).ok().and_then(|i| self.menu.work.patterns.get(i)) {
                Some(&p) => {
                    self.menu.work.selected = id;
                    self.loom_result(p);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Enchant the item with offer `slot` (`EnchantmentMenu.clickMenuButton`). Returns the
    /// enchanted item, left in the input slot.
    fn enchant(&mut self, slot: i32) -> Option<ItemStack> {
        if !(0..3).contains(&slot) {
            return None;
        }
        let i = slot as usize;
        let item = self.own(0);
        let mut lapis = self.own(1);
        let need = slot + 1;
        let w = self.menu.work.clone();
        if (lapis.is_empty() || (lapis.count as i32) < need) && !self.creative {
            return None;
        }
        if w.offers[i] <= 0 || item.is_empty() || (w.xp_level < need || w.xp_level < w.offers[i]) && !self.creative {
            return None;
        }
        let list = w.offered(i, &item);
        if list.is_empty() {
            return None;
        }
        self.fx.push(Fx::Levels(need));
        self.fx.push(Fx::Enchanted);
        let mut out = item;
        if out.info().name == "book" {
            out.id = crate::data::items::item_id("enchanted_book").unwrap_or(out.id);
        }
        let comp = enchant::component_of(&out);
        let mut cur = enchant::read(&out, comp);
        for (e, l) in list {
            enchant::upgrade(&mut cur, e, l);
        }
        enchant::write(&mut out, comp, &cur);
        self.set_own(0, out.clone());
        if !self.creative {
            lapis.shrink(need as u8);
            self.set_own(1, lapis);
        }
        self.fx.push(Fx::Sound("block.enchantment_table.use", "block.enchanting_table.use"));
        // The caller draws a new seed and calls `reseed`.
        Some(out)
    }

    /// A new enchantment seed: the offers change.
    pub fn reseed(&mut self, seed: i32) {
        if self.menu.kind == MenuKind::Enchanting {
            self.menu.work.seed = seed;
            self.work_changed();
        }
    }

    /// The anvil's name field (Java `rename_item`).
    pub fn rename(&mut self, name: &str) {
        if self.menu.kind != MenuKind::Anvil {
            return;
        }
        let Some(n) = valid_name(name) else { return };
        if self.menu.work.name.as_deref() == Some(n.as_str()) {
            return;
        }
        self.menu.work.name = Some(n);
        self.work_changed();
    }

    /// Choose the beacon's effects, paying with the item in its slot (`BeaconMenu.updateEffects`,
    /// Java `set_beacon`). Returns whether it was accepted.
    pub fn set_beacon(&mut self, primary: Option<u8>, secondary: Option<u8>) -> bool {
        if self.menu.kind != MenuKind::Beacon {
            return false;
        }
        let payment = self.own(0);
        if payment.is_empty() || !machine::Beacon::valid(primary, secondary, self.menu.work.beacon[0]) {
            return false;
        }
        self.menu.work.beacon[1] = primary.map_or(0, |e| e as i32 + 1);
        self.menu.work.beacon[2] = secondary.map_or(0, |e| e as i32 + 1);
        self.set_own(0, payment.with_count(payment.count - 1));
        self.fx.push(Fx::Beacon(primary, secondary));
        true
    }

    // ---------- Bedrock ----------

    /// A Bedrock work-block craft: do what taking the result would do on Java and return the
    /// result for the created output.
    pub(super) fn work_request(&mut self, req: &WorkReq) -> Result<ItemStack, &'static str> {
        match (self.menu.kind, req) {
            (MenuKind::Stonecutter, &WorkReq::Recipe(r, times)) => {
                let input = self.own(0);
                let result = match &recipes().get(r).kind {
                    recipe::Kind::Stonecutting { ing, result } if ing.test(&input) => result.clone(),
                    _ => return Err("not a stonecutter recipe for that input"),
                };
                if times == 0 || input.count < times {
                    return Err("not enough input for that many crafts");
                }
                let result = self.judged_now(vec![input.clone()], result)?;
                self.set_own(0, input.with_count(input.count - times));
                self.work_changed();
                self.fx.push(Fx::Sound("ui.stonecutter.take_result", ""));
                let total = result.count as u32 * times as u32;
                if total > 255 {
                    return Err("too many crafts");
                }
                Ok(result.with_count(total as u8))
            }
            (MenuKind::Smithing, &WorkReq::Recipe(r, _)) => {
                let (t, b, a) = (self.own(0), self.own(1), self.own(2));
                if !smithing_matches(r, &t, &b, &a) {
                    return Err("smithing inputs do not match the recipe");
                }
                let out = smithing_assemble(r, &b, &a);
                if out.is_empty() {
                    return Err("nothing to make");
                }
                let out = self.judged_now(vec![t, b, a], out)?;
                self.work_take();
                Ok(out)
            }
            (MenuKind::Grindstone, WorkReq::Grindstone) => {
                let out = self.own(2);
                if out.is_empty() {
                    return Err(if self.menu.question().is_some() { judge::ASK } else { "nothing to grind" });
                }
                self.surprised(&grindstone(&self.own(0), &self.own(1)), &out);
                self.work_take();
                Ok(out)
            }
            (MenuKind::Anvil, WorkReq::Anvil(name)) => {
                // Without a name the item keeps the one it has.
                let name = match name {
                    Some(n) => valid_name(n).ok_or("name too long")?,
                    None => hover_name(&self.own(0)),
                };
                self.menu.work.name = Some(name);
                self.work_changed();
                let out = self.own(2);
                if out.is_empty() || !self.work_may_take() {
                    return Err(if self.menu.question().is_some() { judge::ASK } else { "the anvil cannot make that" });
                }
                self.surprised(&anvil(&self.own(0), &self.own(1), self.menu.work.name.as_deref(), self.creative).result, &out);
                self.set_own(2, ItemStack::EMPTY);
                self.work_take();
                Ok(out)
            }
            (MenuKind::Enchanting, &WorkReq::Enchant(slot)) => {
                let out = self.enchant(slot as i32).ok_or("cannot enchant that")?;
                // Bedrock takes the enchanted item out through the created output.
                self.set_own(0, ItemStack::EMPTY);
                Ok(out)
            }
            (MenuKind::Loom, WorkReq::Loom(code, times)) => {
                // Dragonfly's `handleLoomCraft`: the pattern must be on offer for the pattern
                // slot, and the banner and dye are used once per craft.
                let times = (*times).max(1);
                let pattern = banner::by_bedrock_code(code).ok_or("unknown banner pattern")?;
                let (b, d, p) = (self.own(0), self.own(1), self.own(2));
                if !accepts(Check::Banner, &b) || !accepts(Check::Dye, &d) || b.count < times || d.count < times {
                    return Err("the loom needs a banner and a dye");
                }
                if !Self::loom_patterns(&p).contains(&pattern) && !banner::tag("no_item_required").contains(&pattern) {
                    return Err("that pattern needs its pattern item");
                }
                if banner::layers(b.component("banner_patterns")).len() >= banner::MAX_LAYERS {
                    return Err("the banner is full");
                }
                let out = self.judged_now(vec![b.clone(), d.clone(), p], Self::loom_make(&b, &d, pattern))?;
                let out = out.with_count(out.count.saturating_mul(times));
                self.set_own(0, b.with_count(b.count - times));
                self.set_own(1, d.with_count(d.count - times));
                self.work_changed();
                self.fx.push(Fx::Sound("ui.loom.take_result", "block.loom.use"));
                Ok(out)
            }
            (MenuKind::Beacon, &WorkReq::Beacon(primary, secondary)) => {
                if !self.set_beacon(primary, secondary) {
                    return Err("the beacon cannot give those effects");
                }
                Ok(ItemStack::EMPTY)
            }
            (MenuKind::Cartography, WorkReq::Cartography) => {
                let mut out = self.own(2);
                if out.is_empty() {
                    return Err(if self.menu.question().is_some() { judge::ASK } else { "the cartography table cannot make that" });
                }
                self.set_own(2, ItemStack::EMPTY);
                self.work_take();
                self.crafted(&mut out);
                Ok(out)
            }
            (MenuKind::Merchant, &WorkReq::Trade(index, times)) => {
                // The offer picked in the list comes first (`setSelectionHint`), then each
                // purchase is a take of the result slot.
                let t = self.menu.work.trade.as_mut().ok_or("no trades here")?;
                if index as usize >= t.offers.len() {
                    return Err("no such trade");
                }
                t.hint = index as i32;
                self.update_sell_item();
                let mut out = ItemStack::EMPTY;
                for _ in 0..times.max(1) {
                    let res = self.own(2);
                    let active = self.menu.work.trade.as_deref().and_then(|t| t.active);
                    if res.is_empty() || active != Some(index as usize) || !self.work_may_take() {
                        break;
                    }
                    if !out.is_empty() && (!out.stacks_with(&res) || out.count as u32 + res.count as u32 > 255) {
                        break;
                    }
                    self.set_own(2, ItemStack::EMPTY);
                    self.work_take();
                    out = if out.is_empty() { res } else { out.with_count(out.count + res.count) };
                }
                if out.is_empty() { Err("the payment does not pay for that trade") } else { Ok(out) }
            }
            _ => Err("not this screen's craft"),
        }
    }
}

/// A Bedrock work-block craft request.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum WorkReq {
    /// A stonecutter or smithing recipe, crafted this many times.
    Recipe(u16, u8),
    Grindstone,
    /// Anvil, with the name typed (if any).
    Anvil(Option<String>),
    /// One of the enchanting table's three offers.
    Enchant(u8),
    /// The loom: a pattern by its Bedrock name, made this many times.
    Loom(String, u8),
    /// The beacon's effects (Java ids), paid with the payment slot's item.
    Beacon(Option<u8>, Option<u8>),
    /// Taking the cartography table's result.
    Cartography,
    /// Buying offer `index` from a merchant this many times with what lies in the payment
    /// slots.
    Trade(u16, u8),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(item_id(name).unwrap(), n)
    }

    fn enchanted(name: &str, list: &[(&str, i32)]) -> ItemStack {
        let mut s = stack(name, 1);
        let l: Vec<(u16, i32)> = list.iter().map(|&(k, v)| (enchant::by_key(k).unwrap().id, v)).collect();
        let comp = enchant::component_of(&s);
        enchant::write(&mut s, comp, &l);
        s
    }

    #[test]
    fn anvil_costs_like_vanilla() {
        // Two Sharpness IV swords make Sharpness V: 1 per level * 5, prior work 0 -> 5 levels.
        let a = enchanted("diamond_sword", &[("sharpness", 4)]);
        let o = anvil(&a, &a, None, false);
        assert_eq!(o.cost, 5);
        assert_eq!(enchant::read(&o.result, "enchantments"), vec![(enchant::by_key("sharpness").unwrap().id, 5)]);
        assert_eq!(repair_cost(&o.result), 1);
        // A Mending book on a sword: mending anvil cost 4 / 2 = 2.
        let book = enchanted("enchanted_book", &[("mending", 1)]);
        let o = anvil(&stack("iron_sword", 1), &book, None, false);
        assert_eq!(o.cost, 2);
        // Renaming only costs 1 and does not raise the repair cost.
        let o = anvil(&stack("iron_sword", 1), &ItemStack::EMPTY, Some("Blade"), false);
        assert!(o.only_renaming && o.cost == 1 && repair_cost(&o.result) == 0);
        assert_eq!(hover_name(&o.result), "Blade");
        let mut brew = ItemStack::new(crate::data::items::item_id("potion").unwrap(), 1);
        brew.set_component("potion_contents", Tag::String("minecraft:strong_swiftness".into()));
        assert_eq!(hover_name(&brew), "Potion of Swiftness");
        // Typing the item's own name changes nothing.
        let o = anvil(&stack("iron_sword", 1), &ItemStack::EMPTY, Some("Iron Sword"), false);
        assert!(o.result.is_empty() && o.cost == 0);
        // Repair with iron: a quarter of the durability per ingot.
        let mut worn = stack("iron_sword", 1);
        worn.set_damage(200);
        let o = anvil(&worn, &stack("iron_ingot", 5), None, false);
        assert_eq!((o.repair_count, o.result.damage(), o.cost), (4, 0, 4));
        // Sharpness does not go on a pickaxe in survival; Smite does not mix with Sharpness.
        assert!(anvil(&stack("iron_pickaxe", 1), &enchanted("enchanted_book", &[("sharpness", 1)]), None, false).result.is_empty());
        assert!(anvil(&a, &enchanted("enchanted_book", &[("smite", 1)]), None, false).result.is_empty());
    }

    #[test]
    fn grindstone_and_smithing() {
        // Grinding keeps curses and resets the repair cost.
        let s = enchanted("diamond_sword", &[("sharpness", 3), ("vanishing_curse", 1)]);
        let out = grindstone(&s, &ItemStack::EMPTY);
        assert_eq!(enchant::read(&out, "enchantments"), vec![(enchant::by_key("vanishing_curse").unwrap().id, 1)]);
        assert_eq!(repair_cost(&out), 1);
        // A plain book from an enchanted book.
        let b = grindstone(&enchanted("enchanted_book", &[("mending", 1)]), &ItemStack::EMPTY);
        assert_eq!(b, stack("book", 1));
        // Two worn swords combine with a 5% bonus.
        let mut a = stack("iron_sword", 1);
        a.set_damage(200);
        let out = grindstone(&a, &a);
        assert_eq!(out.damage(), (250 - (50 + 50 + 12)) as u16);
        // Netherite upgrade keeps the enchantments.
        let base = enchanted("diamond_sword", &[("sharpness", 5)]);
        let (_, up) = smithing(&stack("netherite_upgrade_smithing_template", 1), &base, &stack("netherite_ingot", 1)).unwrap();
        assert_eq!(up.id, item_id("netherite_sword").unwrap());
        assert_eq!(up.enchantment("sharpness"), 5);
        // An armor trim.
        let (_, t) = smithing(&stack("coast_armor_trim_smithing_template", 1), &stack("iron_chestplate", 1), &stack("gold_ingot", 1)).unwrap();
        assert!(t.component("trim").is_some());
        assert!(accepts(Check::Template, &stack("coast_armor_trim_smithing_template", 1)) && !accepts(Check::Template, &stack("dirt", 1)));
    }

    /// A smithing table goes by the recipes there are, a data pack's too.
    #[test]
    fn smithing_with_a_packs_recipes() {
        let read = |text: &str| {
            let t = crate::game::predicate::json_tag(&serde_json::from_str(text).unwrap());
            crate::game::codec::of_json(|| crate::game::recipe_format::recipe(&t)).result().unwrap().as_compound().unwrap().clone()
        };
        let pack = [
            ("g:hilt", r##"{"type":"smithing_transform","base":"diamond_sword","addition":"dirt","result":{"id":"stick","components":{"rarity":"rare"}}}"##),
            ("g:heap", r##"{"type":"smithing_transform","base":"egg","addition":"dirt","result":{"id":"diamond_sword","count":2}}"##),
            ("g:own", r##"{"type":"smithing_trim","template":"dirt","base":"iron_helmet","addition":"gold_ingot","pattern":{"asset_id":"g:own","description":"Own"}}"##),
        ];
        assert!(!accepts(Check::Addition, &stack("dirt", 1)));
        recipe::install(Some(pack.iter().map(|(k, r)| (k.to_string(), read(r))).collect()));
        assert!(accepts(Check::Template, &stack("dirt", 1)) && accepts(Check::Base, &stack("egg", 1)) && accepts(Check::Addition, &stack("dirt", 1)));
        let (none, dirt) = (ItemStack::EMPTY, stack("dirt", 1));
        let mut old = stack("diamond_sword", 1);
        old.put("custom_name", Tag::String("Old".into()));
        let made = smithing(&none, &old, &dirt).unwrap().1;
        assert_eq!((made.info().name, made.component("custom_name"), made.component("rarity")), ("stick", old.component("custom_name"), Some(&Tag::String("rare".into()))));
        assert!(smithing(&dirt, &old, &dirt).is_none(), "no template is asked for");
        assert!(smithing(&none, &stack("egg", 1), &dirt).unwrap().1.is_empty(), "swords do not stack");
        // A pattern the recipe writes out: the item has it in full.
        let trimmed = smithing(&dirt, &stack("iron_helmet", 1), &stack("gold_ingot", 1)).unwrap().1;
        let trim = trimmed.component("trim").unwrap().as_compound().unwrap();
        assert_eq!((trim.str("material"), trim.compound("pattern").and_then(|p| p.str("asset_id"))), (Some("minecraft:gold"), Some("g:own")));
        assert!(smithing(&dirt, &trimmed, &stack("gold_ingot", 1)).unwrap().1.is_empty(), "it has that trim");
        // Clients are told of it in full too, and what they send back reads the same.
        let mut b = Vec::new();
        assert!(crate::game::wire::encode("trim", trimmed.component("trim").unwrap(), &mut b));
        let back = crate::game::wire::decode("trim", &mut crate::net::buf::Reader::new(&b)).unwrap();
        assert_eq!(crate::game::component_format::component("trim", &back).val.as_ref(), trimmed.component("trim"));
        recipe::install(None);
    }
}
