//! What an advancement file has to look like: vanilla's codecs of `Advancement`, `DisplayInfo`,
//! `AdvancementRewards`, `Criterion` and the `TriggerInstance` of every trigger, as tables for
//! `codec::read`.

use super::codec::{C, C::*, D, F::*, Read, also, field_with, read};
use super::component_format::{BOUNDS, DOUBLE_BOUNDS, STATE, TEMPLATE, TEXT, item_like, test};
use super::loot_format::{A_CONDITION, A_TABLE};
use super::predicate::show;
use super::predicate_format as tests;
use crate::nbt::{Compound, Tag};
use std::collections::BTreeSet;

/// Trigger types of 26.4.1 (registry `minecraft:trigger_type`).
pub const TRIGGERS: [&str; 58] = [
    "allay_drop_item_on_block", "any_block_use", "avoid_vibration", "bee_nest_destroyed", "bred_animals", "brewed_potion", "changed_dimension", "channeled_lightning",
    "construct_beacon", "consume_item", "crafter_recipe_crafted", "cured_zombie_villager", "default_block_use", "effects_changed", "enchanted_item", "enter_block",
    "entity_hurt_player", "entity_killed_player", "fall_after_explosion", "fall_from_height", "filled_bucket", "fishing_rod_hooked", "hero_of_the_village", "impossible",
    "inventory_changed", "item_durability_changed", "item_used_on_block", "kill_mob_near_sculk_catalyst", "killed_by_arrow", "levitation", "lightning_strike", "location",
    "nether_travel", "placed_block", "player_generates_container_loot", "player_hurt_entity", "player_interacted_with_entity", "player_killed_entity", "player_sheared_equipment",
    "recipe_crafted", "recipe_unlocked", "ride_entity_in_lava", "shot_crossbow", "slept_in_bed", "slide_down_block", "spear_mobs", "started_riding", "summoned_entity",
    "tame_animal", "target_hit", "thrown_item_picked_up_by_entity", "thrown_item_picked_up_by_player", "tick", "used_ender_eye", "used_totem", "using_item", "villager_trade",
    "voluntary_exile",
];

/// How a condition of a trigger is written.
#[derive(Clone, Copy)]
pub enum K {
    /// `Holder<LootItemCondition>`: a predicate id or an inline condition.
    Cond,
    /// A list of those (`victims`).
    Conds,
    Item,
    Items,
    /// `MinMaxBounds.Ints` and `Doubles`.
    Bounds,
    Numbers,
    /// A plain integer (`spear_mobs` count).
    Count,
    Blocks,
    State,
    Dim,
    /// The sets that have to be there (`recipes`, `loot_tables`).
    Recipes,
    Tables,
    /// `PotionsPredicate`, as the test of the component of the same name.
    Potion,
    Effects,
    Damage,
    Source,
    Distance,
    Location,
    Slots,
}

/// Each trigger's conditions besides `player`.
pub fn conditions(trigger: &str) -> &'static [(&'static str, K)] {
    use K::*;
    match trigger {
        "player_killed_entity" | "entity_killed_player" | "kill_mob_near_sculk_catalyst" => &[("entity", Cond), ("killing_blow", Source)],
        "enter_block" | "slide_down_block" => &[("blocks", Blocks), ("state", State)],
        "inventory_changed" => &[("slots", Slots), ("items", Items)],
        "recipe_unlocked" => &[("recipes", Recipes)],
        "recipe_crafted" | "crafter_recipe_crafted" => &[("recipes", Recipes), ("ingredients", Items)],
        "player_hurt_entity" => &[("damage", Damage), ("entity", Cond)],
        "entity_hurt_player" => &[("damage", Damage)],
        "enchanted_item" => &[("item", Item), ("levels", Bounds)],
        "filled_bucket" | "consume_item" | "used_totem" | "using_item" | "shot_crossbow" => &[("item", Item)],
        "brewed_potion" => &[("potion", Potion)],
        "construct_beacon" => &[("level", Bounds)],
        "used_ender_eye" => &[("distance", Numbers)],
        "summoned_entity" | "tame_animal" => &[("entity", Cond)],
        "bred_animals" => &[("parent", Cond), ("partner", Cond), ("child", Cond)],
        "cured_zombie_villager" => &[("zombie", Cond), ("villager", Cond)],
        "villager_trade" => &[("villager", Cond), ("item", Item)],
        "item_durability_changed" => &[("item", Item), ("durability", Bounds), ("delta", Bounds)],
        "levitation" => &[("distance", Distance), ("duration", Bounds)],
        "changed_dimension" => &[("from", Dim), ("to", Dim)],
        "placed_block" | "item_used_on_block" | "allay_drop_item_on_block" | "default_block_use" | "any_block_use" => &[("location", Cond)],
        "effects_changed" => &[("effects", Effects), ("source", Cond)],
        "nether_travel" | "fall_from_height" | "ride_entity_in_lava" => &[("start_position", Location), ("distance", Distance)],
        "fall_after_explosion" => &[("start_position", Location), ("distance", Distance), ("cause", Cond)],
        "fishing_rod_hooked" => &[("rod", Item), ("entity", Cond), ("item", Item)],
        "channeled_lightning" => &[("victims", Conds)],
        "spear_mobs" => &[("count", Count)],
        "killed_by_arrow" => &[("victims", Conds), ("unique_entity_types", Bounds), ("fired_from_weapon", Item)],
        "bee_nest_destroyed" => &[("blocks", Blocks), ("state", State), ("item", Item), ("num_bees_inside", Bounds)],
        "target_hit" => &[("signal_strength", Bounds), ("projectile", Cond)],
        "player_generates_container_loot" => &[("loot_tables", Tables)],
        "thrown_item_picked_up_by_entity" | "thrown_item_picked_up_by_player" | "player_interacted_with_entity" | "player_sheared_equipment" => &[("item", Item), ("entity", Cond)],
        "lightning_strike" => &[("lightning", Cond), ("bystander", Cond)],
        _ => &[],
    }
}

impl K {
    /// Whether a trigger does without it.
    pub fn needed(self) -> bool {
        matches!(self, K::Recipes | K::Tables)
    }

    fn format(self) -> &'static C {
        const ITEM: C = C::Own(item_like);
        match self {
            K::Cond => &A_CONDITION,
            K::Conds => &List(&A_CONDITION),
            K::Item => &ITEM,
            K::Items => &List(&ITEM),
            K::Bounds => &BOUNDS,
            K::Numbers => &DOUBLE_BOUNDS,
            K::Count => &Positive,
            K::Blocks => &Set("block"),
            K::State => &STATE,
            K::Dim => &Id,
            K::Recipes => &RECIPES,
            K::Tables => &TABLES,
            K::Potion => &C::Own(|t| test("potion_contents", t)),
            K::Effects => &C::Own(tests::effects),
            K::Damage => &C::Own(tests::damage),
            K::Source => &C::Own(tests::damage_source),
            K::Distance => &C::Own(tests::distance),
            K::Location => &C::Own(tests::location),
            K::Slots => &Rec(&[Or("occupied", BOUNDS, D::Empty), Or("full", BOUNDS, D::Empty), Or("empty", BOUNDS, D::Empty)]),
        }
    }
}

const TABLES: C = SetOf("loot_table", &A_TABLE);
const RECIPES: C = SetOf(
    "recipe",
    &Holder(
        "recipe",
        &C::Own(|t| match t {
            Tag::Compound(c) => super::recipe::check(c).map_or_else(|| Read::ok(t.clone()), Read::fail),
            _ => super::codec::not("a map", t),
        }),
    ),
);

const DISPLAY: C = Rec(&[
    Must("icon", TEMPLATE),
    Must("title", TEXT),
    Must("description", TEXT),
    May("background", Id),
    Or("frame", Enum(&["task", "challenge", "goal"]), D::Str("task")),
    Or("show_toast", Bool, D::Bool(true)),
    Or("announce_to_chat", Bool, D::Bool(true)),
    Or("hidden", Bool, D::Bool(false)),
]);

const REWARDS: C = Rec(&[Or("experience", Int, D::Int(0)), Or("loot", TABLES, D::Nothing), Or("recipes", List(&Id), D::Nothing), May("function", Id)]);

const CRITERIA: C = Then(&Map(&Str, &C::Own(criterion)), |t| match &t {
    Tag::Compound(c) if c.0.is_empty() => Read::fail("Advancement criteria cannot be empty"),
    _ => Read::ok(t),
});

const ADVANCEMENT: C = Rec(&[
    May("parent", Id),
    May("display", DISPLAY),
    May("rewards", REWARDS),
    Must("criteria", CRITERIA),
    May("requirements", List(&List(&Str))),
    Or("sends_telemetry_event", Bool, D::Bool(false)),
]);

/// An advancement that is written out.
pub fn advancement(t: &Tag) -> Read {
    read(&ADVANCEMENT, t).then(|t| match t.as_compound().and_then(complaint) {
        Some(e) => Read::fail(e),
        None => Read::ok(t),
    })
}

/// `Criterion.CODEC`: a trigger, and what it asks for.
fn criterion(t: &Tag) -> Read {
    let Tag::Compound(c) = t else { return super::codec::not("a map", t) };
    let Some(trigger) = c.get("trigger") else { return Read::fail(format!("Missing \"trigger\" in: MapLike[{}]", show(t))) };
    let nothing = Tag::Compound(Compound::new());
    let asked = c.get("conditions").unwrap_or(&nothing);
    read(&Named("trigger_type"), trigger).then(|trigger| {
        let name = trigger.as_str().unwrap_or_default().trim_start_matches("minecraft:").to_string();
        instance(&name, asked).map(|asked| {
            let mut out = Compound::new();
            out.insert("trigger", trigger);
            if !asked.0.is_empty() {
                out.insert("conditions", Tag::Compound(asked));
            }
            Tag::Compound(out)
        })
    })
}

/// The `TriggerInstance` of a trigger.
fn instance(trigger: &str, t: &Tag) -> Read<Compound> {
    let Tag::Compound(c) = t else { return super::codec::not("a map", t) };
    let mut out = Compound::new();
    let (mut whole, mut err) = (true, None);
    // (Nothing is asked of the impossible.)
    let player = Some(&("player", K::Cond)).filter(|_| trigger != "impossible");
    for (name, k) in player.into_iter().chain(conditions(trigger)) {
        if c.get(name).is_none() && !k.needed() {
            continue;
        }
        let r = field_with(name, c, |t| read(k.format(), t));
        also(&mut err, r.err);
        match r.val {
            Some(v) => out.insert(*name, v),
            None => whole &= !k.needed(),
        }
    }
    Read { val: whole.then_some(out), err }
}

/// `Advancement.validate`.
fn complaint(c: &Compound) -> Option<String> {
    let root = c.get("parent").is_none();
    let display = c.compound("display");
    let background = display.is_some_and(|d| d.get("background").is_some());
    if root && display.is_some() && !background {
        return Some("Visible advancement roots must have background".into());
    }
    if !root && background {
        return Some("Only advancement roots can have background".into());
    }
    let criteria: BTreeSet<&str> = c.compound("criteria").map(|c| c.0.iter().map(|(k, _)| &**k).collect()).unwrap_or_default();
    let Some(Tag::List(_, all)) = c.get("requirements") else { return None };
    let named: BTreeSet<&str> = all.iter().filter_map(Tag::as_list).flatten().filter_map(Tag::as_str).collect();
    let list = |a: &BTreeSet<&str>, b: &BTreeSet<&str>| a.difference(b).copied().collect::<Vec<_>>().join(", ");
    (criteria != named).then(|| {
        let (missing, unknown) = (list(&criteria, &named), list(&named, &criteria));
        format!("Advancement completion requirements did not exactly match specified criteria. Missing: [{missing}]. Unknown: [{unknown}]")
    })
}
