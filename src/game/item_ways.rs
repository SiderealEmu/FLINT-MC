//! What an item does by its components (`DataComponents`): eating and drinking, what is left
//! of it, how long it rests after a use, how it mines and strikes, what it burns for. Any
//! stack can carry them (`/give`, data packs) or have them taken away (`!food`); one that
//! says nothing about a component has what its item has from the start, read from the tables.

use super::effect::{self, Consume};
use super::item::ItemStack;
use super::predicate::{float_provider, int_provider};
use super::sim::{provided_float, provided_int};
use crate::data::blocks::registry;
use crate::data::items::{self, Food};
use crate::nbt::{Compound, Tag};
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::OnceLock;

/// What a stack says about a component.
enum Own<'a> {
    /// Nothing: it is as the item has it.
    Default,
    /// It does not have it (`!name`).
    Gone,
    Is(&'a Tag),
}

/// `name` without `minecraft:`.
fn strip(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn float(c: &Compound, name: &str, default: f32) -> f32 {
    c.float(name).map_or(default, |v| v as f32)
}

/// The sound an item names (`SoundEvent.CODEC`): one of the game's by its name, without
/// `minecraft:`, or one written out, which keeps its namespace and may say how far it carries
/// (`enchant_fx::sound_reach`).
pub fn heard(t: &Tag) -> Option<&'static str> {
    match t {
        Tag::String(s) => kept_sound(strip(s)),
        Tag::Compound(c) => {
            let id = c.str("sound_id")?;
            let java = kept_sound(&if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") })?;
            super::enchant_fx::note_range(java, c.float("range").map(|r| r as f32));
            Some(java)
        }
        _ => None,
    }
}

/// A sound named by an item, kept for the life of the server; silence once items have named
/// more of them than any world needs.
fn kept_sound(name: &str) -> Option<&'static str> {
    static SET: OnceLock<parking_lot::Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut set = SET.get_or_init(Default::default).lock();
    if let Some(&v) = set.get(name) {
        return Some(v);
    }
    if set.len() >= 4096 || name.len() > 256 {
        return None;
    }
    let v: &'static str = Box::leak(name.to_string().into_boxed_str());
    set.insert(v);
    Some(v)
}

/// How far a weapon reaches (`AttackRange`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackRange {
    pub min: f64,
    pub max: f64,
    pub min_creative: f64,
    pub max_creative: f64,
    pub margin: f64,
    pub mob_factor: f64,
}

impl AttackRange {
    fn read(c: &Compound) -> AttackRange {
        let f = |name, default| float(c, name, default) as f64;
        AttackRange {
            min: f("min_reach", 0.0),
            max: f("max_reach", 3.0),
            min_creative: f("min_creative_reach", 0.0),
            max_creative: f("max_creative_reach", 5.0),
            margin: f("hitbox_margin", 0.3),
            mob_factor: f("mob_factor", 1.0),
        }
    }

    /// `effectiveMinRange` and `effectiveMaxRange` of a player.
    pub fn of_player(&self, creative: bool) -> (f64, f64) {
        if creative { (self.min_creative, self.max_creative) } else { (self.min, self.max) }
    }

    /// The same of a mob.
    pub fn of_mob(&self) -> (f64, f64) {
        (self.min * self.mob_factor, self.max * self.mob_factor)
    }
}

/// How a stack mines (`Tool`).
#[derive(Clone, Copy)]
pub enum Tool<'a> {
    Item(&'static items::Tool),
    Own(&'a Compound),
}

impl Tool<'_> {
    /// The first rule for this block that says something about `name`.
    fn rule<T>(c: &Compound, block: u16, name: &str, get: impl Fn(&Tag) -> Option<T>) -> Option<T> {
        c.list("rules")?.iter().filter_map(Tag::as_compound).filter(|r| r.get(name).is_some()).find(|r| r.get("blocks").is_some_and(|b| names_block(b, block))).and_then(|r| get(r.get(name)?))
    }

    /// `Tool.getMiningSpeed`.
    pub fn speed(&self, block: u16) -> f32 {
        match self {
            Tool::Item(t) => t.speed(block),
            Tool::Own(c) => Self::rule(c, block, "speed", |t| t.as_f64().map(|v| v as f32)).unwrap_or_else(|| float(c, "default_mining_speed", 1.0)),
        }
    }

    /// `Tool.isCorrectForDrops`.
    pub fn correct_for_drops(&self, block: u16) -> bool {
        match self {
            Tool::Item(t) => t.correct_for_drops(block),
            Tool::Own(c) => Self::rule(c, block, "correct_for_drops", |t| t.as_i64().map(|v| v != 0)).unwrap_or(false),
        }
    }

    /// What breaking a block costs it.
    pub fn damage_per_block(&self) -> u16 {
        match self {
            Tool::Item(t) => t.damage_per_block as u16,
            Tool::Own(c) => c.int("damage_per_block").unwrap_or(1).clamp(0, u16::MAX as i64) as u16,
        }
    }

    /// The component's own `can_destroy_blocks_in_creative`.
    fn breaks_in_creative(&self) -> Option<bool> {
        match self {
            Tool::Item(_) => None,
            Tool::Own(c) => Some(c.bool("can_destroy_blocks_in_creative").unwrap_or(true)),
        }
    }
}

/// Whether a set of blocks as data names it (a name, a `#tag`, or a list of names) holds this
/// one.
fn names_block(set: &Tag, block: u16) -> bool {
    match set {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => items::tags().block(strip(tag)).is_some_and(|t| t.contains(block)),
            None => registry().block(strip(s)).is_some_and(|b| registry().block_index(b.default) == block),
        },
        Tag::List(_, l) => l.iter().any(|t| names_block(t, block)),
        _ => false,
    }
}

/// The same for items.
fn names_item(set: &Tag, item: &ItemStack) -> bool {
    match set {
        Tag::String(s) => item.is_named(s),
        Tag::List(_, l) => l.iter().any(|t| names_item(t, item)),
        _ => false,
    }
}

/// The items whose own `component` says the same under `field`: they stand for a provider of
/// vanilla's, of which the tables hold what it comes to.
fn item_with(component: &str, field: &str, value: &Tag) -> Option<u16> {
    let Tag::String(want) = value else { return None };
    (1..items::ITEMS.len() as u16).find(|&i| super::item_defaults::get(i, component).is_some_and(|t| t.as_compound().and_then(|c| c.str(field)) == Some(want)))
}

impl ItemStack {
    /// Whether an item id (`minecraft:diamond`, a plugin's `gems:ruby`) or a tag
    /// (`#minecraft:planks`) names it.
    pub fn is_named(&self, name: &str) -> bool {
        if let Some(tag) = name.strip_prefix('#') {
            return self.in_tag(tag);
        }
        match crate::plugin::content::item_id_of(self) {
            Some(own) => own == name,
            None => items::item_id(strip(name)) == Some(self.id),
        }
    }

    /// Whether a component its item has is taken away (`!name`).
    pub fn is_without(&self, name: &str) -> bool {
        matches!(self.own(name), Own::Gone)
    }

    /// A component, whether the stack says so or its item has it from the start.
    pub fn whole_component(&self, name: &str) -> Option<Cow<'_, Tag>> {
        match self.own(name) {
            Own::Is(t) => Some(Cow::Borrowed(t)),
            Own::Gone => None,
            Own::Default => super::item_defaults::get(self.id, name),
        }
    }

    fn own(&self, name: &str) -> Own<'_> {
        for (k, v) in self.components.iter().flat_map(|c| &c.0) {
            if strip(k) == name {
                return Own::Is(v);
            }
            if k.strip_prefix('!').map(strip) == Some(name) {
                return Own::Gone;
            }
        }
        Own::Default
    }

    /// Whether it has a component, which its item has from the start or not as `item` says.
    pub fn has(&self, name: &str, item: impl Fn(&items::ItemInfo) -> bool) -> bool {
        match self.own(name) {
            Own::Default => item(self.info()),
            Own::Gone => false,
            Own::Is(_) => true,
        }
    }

    /// The component as an object, if the stack says so itself; Err(false): it is gone,
    /// Err(true): it is as the item has it.
    fn own_object(&self, name: &str) -> Result<&Compound, bool> {
        match self.own(name) {
            Own::Is(Tag::Compound(c)) if !self.is_empty() => Ok(c),
            Own::Default if !self.is_empty() => Err(true),
            _ => Err(false),
        }
    }

    /// Where and how it is worn, if the stack says so itself (`equippable`); Err(true): as
    /// the item has it, Err(false): it is not worn.
    pub fn own_equippable(&self) -> Result<&Compound, bool> {
        self.own_object("equippable")
    }

    /// Whether sculk hears it being used (`use_effects.interact_vibrations`: all but spears).
    pub fn vibrates(&self) -> bool {
        match self.own_object("use_effects") {
            Ok(c) => c.bool("interact_vibrations").unwrap_or(true),
            Err(own) => own && !self.info().name.ends_with("_spear"),
        }
    }

    // ---------- eating and drinking ----------

    /// `food`.
    pub fn food(&self) -> Option<Food> {
        match self.own_object("food") {
            Ok(c) => Some(Food {
                nutrition: c.int("nutrition").unwrap_or(0).clamp(0, 255) as u8,
                saturation: float(c, "saturation", 0.0),
                always: c.flag("can_always_eat"),
            }),
            Err(true) => self.info().food.clone(),
            Err(false) => None,
        }
    }

    /// How many ticks it takes to consume it (`Consumable.consumeTicks`; 0: it is gone at
    /// once). None: it is no `consumable`.
    pub fn consume_ticks(&self) -> Option<u32> {
        match self.own_object("consumable") {
            Ok(c) => Some((float(c, "consume_seconds", 1.6) * 20.0).max(0.0) as u32),
            Err(true) => Some(self.info().consume_ticks as u32).filter(|&t| t > 0),
            Err(false) => None,
        }
    }

    /// Whether it is drunk and not eaten (`ItemUseAnimation.DRINK`).
    pub fn is_drunk(&self) -> bool {
        match self.own_object("consumable") {
            Ok(c) => c.str("animation") == Some("drink"),
            _ => self.info().use_anim == 2,
        }
    }

    /// What eating or drinking it sounds like.
    pub fn consume_sound(&self) -> Option<&'static str> {
        match self.own_object("consumable") {
            Ok(c) => heard(c.get("sound")?),
            _ => Some(match self.info() {
                i if i.name == "honey_bottle" => "item.honey_bottle.drink",
                i if i.use_anim == 2 => "entity.generic.drink",
                _ => "entity.generic.eat",
            }),
        }
    }

    /// What it does to who consumed it (`on_consume_effects`).
    pub fn on_consume(&self) -> Vec<Consume> {
        match self.own_object("consumable") {
            Ok(c) => c.list("on_consume_effects").map_or_else(Vec::new, effect::consume_from_nbt),
            _ => effect::consume_from_json(self.info().on_consume),
        }
    }

    // ---------- after a use ----------

    /// What is left of it after it was used (`use_remainder`).
    pub fn use_remainder(&self) -> Option<ItemStack> {
        match self.own_object("use_remainder") {
            Ok(c) => Some(ItemStack::from_nbt(c)).filter(|s| !s.is_empty()),
            Err(true) if crate::plugin::content::item_id_of(self).is_some() => crate::plugin::traits::leaves_eaten(self),
            Err(true) => match super::item_defaults::get(self.id, "use_remainder") {
                Some(t) if self.info().remainder.is_empty() => t.as_compound().map(ItemStack::from_nbt),
                _ => items::item_id(self.info().remainder).filter(|&i| i != 0).map(|i| ItemStack::new(i, 1)),
            },
            Err(false) => None,
        }
    }

    /// Whether the stack itself says what is left of it, and not its item.
    pub fn has_own_remainder(&self) -> bool {
        !matches!(self.own("use_remainder"), Own::Default)
    }

    /// For how many ticks it can't be used again (`use_cooldown`).
    pub fn use_cooldown(&self) -> Option<i32> {
        let c = self.whole("use_cooldown")?;
        Some((float(c.as_compound()?, "seconds", 0.0) * 20.0) as i32).filter(|&t| t > 0)
    }

    /// What rests together with it (`ItemCooldowns.getCooldownGroup`): the group it names,
    /// else its item. Without `minecraft:`.
    pub fn cooldown_group(&self) -> Cow<'static, str> {
        if let Ok(c) = self.own_object("use_cooldown")
            && let Some(group) = c.str("cooldown_group").map(strip)
        {
            return items::item_id(group).map_or_else(|| Cow::Owned(group.to_string()), |i| Cow::Borrowed(items::item(i).name));
        }
        crate::plugin::content::item_id_of(self).map_or(Cow::Borrowed(items::item(self.id).name), Cow::Borrowed)
    }

    // ---------- work ----------

    /// `tool`.
    pub fn tool(&self) -> Option<Tool<'_>> {
        match self.own_object("tool") {
            Ok(c) => Some(Tool::Own(c)),
            Err(true) => self.info().tool.map(Tool::Item),
            Err(false) => None,
        }
    }

    /// The tool it is if nobody gave it another.
    pub fn usual_tool(&self) -> Option<Tool<'_>> {
        self.info().tool.map(Tool::Item)
    }

    /// Whether a creative player holding it can break blocks (`Item.canDestroyBlock`): not
    /// with a sword, a trident, a mace or a spear.
    pub fn breaks_in_creative(&self) -> bool {
        match self.tool() {
            Some(t) => t.breaks_in_creative().unwrap_or_else(|| {
                let own = super::item_defaults::get(self.id, "tool");
                own.and_then(|t| t.as_compound()?.int("can_destroy_blocks_in_creative")).unwrap_or(1) != 0
            }),
            None => true,
        }
    }

    // ---------- weapons ----------

    /// What a hit costs it (`weapon`: `item_damage_per_attack`; 0: it is no weapon).
    pub fn wear_per_hit(&self) -> u16 {
        match self.own_object("weapon") {
            Ok(c) => c.int("item_damage_per_attack").unwrap_or(1).clamp(0, u16::MAX as i64) as u16,
            Err(true) => self.info().weapon_damage as u16,
            Err(false) => 0,
        }
    }

    /// `attack_range`; None: as far as the attribute says.
    pub fn attack_range(&self) -> Option<AttackRange> {
        self.whole("attack_range")?.as_compound().map(AttackRange::read)
    }

    /// How far it must have recharged before it strikes at all (`minimum_attack_charge`).
    pub fn minimum_attack_charge(&self) -> f32 {
        self.whole("minimum_attack_charge").and_then(|t| t.as_f64()).unwrap_or(0.0) as f32
    }

    // ---------- fuel ----------

    /// What it does in a furnace, or in a smoker or blast furnace (`fast`): for how many
    /// ticks it burns and how much faster things cook over it (`cooking_fuel`). None: it is
    /// no fuel.
    pub fn cooking_fuel(&self, fast: bool) -> Option<(i32, f32)> {
        let table = |id: u16| (items::item(id).fuel[fast as usize] as i32, items::item(id).fuel_speed[fast as usize]);
        match self.own_object("cooking_fuel") {
            Ok(c) => {
                let state = registry().block(if fast { "smoker" } else { "furnace" }).map(|b| b.default);
                let known = |field| c.get(field).and_then(|v| item_with("cooking_fuel", field, v)).map(table);
                let ticks = known("burn_time").map(|k| k.0).or_else(|| int_provider(c.get("burn_time")?).ok().map(|p| provided_int(&p, state)));
                let speed = known("speed_multiplier").map(|k| k.1).or_else(|| float_provider(c.get("speed_multiplier")?).ok().map(|p| provided_float(&p, state)));
                Some((ticks.unwrap_or(0), speed.unwrap_or(1.0)))
            }
            // (A plugin's item has numbers of its own.)
            Err(true) => Some((self.info().fuel[fast as usize] as i32, self.info().fuel_speed[fast as usize])).filter(|f| f.0 > 0),
            Err(false) => None,
        }
    }

    /// The same in a brewing stand: how often it brews, and how fast (`brewing_fuel`).
    pub fn brewing_fuel(&self) -> Option<(i32, f32)> {
        match self.own_object("brewing_fuel") {
            Ok(c) => {
                let state = registry().block("brewing_stand").map(|b| b.default);
                let uses = c.get("uses").and_then(|t| int_provider(t).ok()).map_or(0, |p| provided_int(&p, state));
                let speed = c.get("speed_multiplier").and_then(|t| float_provider(t).ok()).map_or(1.0, |p| provided_float(&p, state));
                Some((uses, speed))
            }
            Err(true) => Some((self.info().brew_uses as i32, self.info().brew_speed)).filter(|b| b.0 > 0),
            Err(false) => None,
        }
    }

    /// `compostable`: the chance in percent of a layer, or how many layers it says itself.
    /// None: a composter does not take it.
    pub fn compost(&self) -> Option<Compost<'_>> {
        match self.own_object("compostable") {
            Ok(c) => {
                let layers = c.get("layers")?;
                let known = item_with("compostable", "layers", layers).map(super::blockfx::tables::compost_chance);
                Some(known.map_or(Compost::Layers(layers), Compost::Chance))
            }
            Err(true) => {
                let chance = crate::plugin::traits::compost(self).unwrap_or_else(|| super::blockfx::tables::compost_chance(self.id));
                Some(chance).filter(|&c| c > 0).map(Compost::Chance)
            }
            Err(false) => None,
        }
    }

    // ---------- work blocks ----------

    /// How well it takes enchantments (`enchantable`; 0: not at all).
    pub fn enchantability(&self) -> i32 {
        match self.own_object("enchantable") {
            Ok(c) => c.int("value").unwrap_or(0).clamp(0, i32::MAX as i64) as i32,
            Err(true) => self.info().enchantable as i32,
            Err(false) => 0,
        }
    }

    /// `ItemStack.isValidRepairItem` (`repairable`).
    pub fn repaired_by(&self, with: &ItemStack) -> bool {
        match self.own_object("repairable") {
            Ok(c) => c.get("items").is_some_and(|set| names_item(set, with)),
            Err(true) => self.info().repairable.split(' ').filter(|x| !x.is_empty()).any(|x| with.is_named(x)),
            Err(false) => false,
        }
    }

    /// `provides_trim_material`: the material's name without `minecraft:`.
    pub fn trim_material(&self) -> Option<&str> {
        match self.own("provides_trim_material") {
            Own::Is(Tag::String(s)) => Some(strip(s)),
            Own::Default => Some(self.info().trim_material).filter(|m| !m.is_empty()),
            _ => None,
        }
    }

    /// `provides_banner_patterns`: the patterns a loom offers for it.
    pub fn banner_patterns(&self) -> Option<Vec<u16>> {
        use super::banner;
        fn read(t: &Tag) -> Vec<u16> {
            match t {
                Tag::String(s) => match s.strip_prefix('#') {
                    Some(tag) => banner::tag(strip(tag)),
                    None => banner::pattern_id(strip(s)).into_iter().collect(),
                },
                Tag::List(_, l) => l.iter().flat_map(read).collect(),
                _ => Vec::new(),
            }
        }
        match self.own("provides_banner_patterns") {
            Own::Is(t) => Some(read(t)),
            Own::Default => Some(self.info().banner_patterns).filter(|t| !t.is_empty()).map(banner::tag),
            Own::Gone => None,
        }
    }
}

/// How much worse some types of mobs see who wears an item (`MobVisibility`).
#[derive(Clone, Debug, PartialEq)]
pub struct MobVisibility {
    /// The types of mobs, by number.
    pub by: Vec<u16>,
    pub visibility: f32,
}

/// What of the main hand, off hand, feet, legs, chest and head hides who has it there. (Only
/// where an item is worn counts: `Equippable.slot`.)
pub fn hides(items: [&ItemStack; 6]) -> Option<std::sync::Arc<[MobVisibility]>> {
    use super::mob::types;
    fn read(set: &Tag, out: &mut Vec<u16>) {
        match set {
            Tag::String(s) => match s.strip_prefix('#') {
                Some(tag) => out.extend(types::tag(strip(tag))),
                None => out.extend(types::by_name(strip(s))),
            },
            Tag::List(_, l) => l.iter().for_each(|t| read(t, out)),
            _ => {}
        }
    }
    let head = |i: &items::ItemInfo| matches!(i.name, "creeper_head" | "skeleton_skull" | "zombie_head" | "piglin_head");
    let mut all = Vec::new();
    for (s, slot) in items.into_iter().zip(["mainhand", "offhand", "feet", "legs", "chest", "head"]) {
        if s.is_empty() || !s.has("mob_visibility", head) || s.whole("equippable").and_then(|t| Some(t.as_compound()?.str("slot")? == slot)) != Some(true) {
            continue;
        }
        let Some(t) = s.whole("mob_visibility") else { continue };
        let Some(c) = t.as_compound() else { continue };
        let mut by = Vec::new();
        if let Some(set) = c.get("targeting_entity_types") {
            read(set, &mut by);
        }
        all.push(MobVisibility { by, visibility: float(c, "visibility", 1.0) });
    }
    (!all.is_empty()).then(|| all.into())
}

/// How a composter takes an item (`Compostable`).
#[derive(Clone, Copy, Debug)]
pub enum Compost<'a> {
    /// The chance in percent of one layer; the first is certain.
    Chance(u8),
    /// A number of layers, or a provider of one.
    Layers(&'a Tag),
}

#[cfg(test)]
#[path = "item_ways_tests.rs"]
mod tests;
