//! What a loot table, an item modifier, a predicate or a number provider asks of the place it is
//! used in (the killed entity, the mined block, the tool...), compared with what that place can
//! give: vanilla's `Validatable`. A typed command that asks for more is refused with "Argument
//! validation failed", and a data pack with such a loot table does not load.

use serde_json::Value;

use crate::game::loot;

/// What there is to ask for (the names are vanilla's `LootContextParams`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Param {
    This,
    LastDamagePlayer,
    DamageSource,
    Attacker,
    DirectAttacker,
    Origin,
    BlockState,
    BlockEntity,
    Tool,
    ExplosionRadius,
    AdditionalCost,
    Interacting,
    Target,
    EnchantmentActive,
    EnchantmentLevel,
    Container,
}
use Param::*;

impl Param {
    fn name(self) -> &'static str {
        match self {
            This => "this_entity",
            LastDamagePlayer => "last_damage_player",
            DamageSource => "damage_source",
            Attacker => "attacking_entity",
            DirectAttacker => "direct_attacking_entity",
            Origin => "origin",
            BlockState => "block_state",
            BlockEntity => "block_entity",
            Tool => "tool",
            ExplosionRadius => "explosion_radius",
            AdditionalCost => "additional_cost_component_allowed",
            Interacting => "interacting_entity",
            Target => "target_entity",
            EnchantmentActive => "enchantment_active",
            EnchantmentLevel => "enchantment_level",
            Container => "container",
        }
    }
}

const ALL: &[Param] = &[
    This, LastDamagePlayer, DamageSource, Attacker, DirectAttacker, Origin, BlockState, BlockEntity, Tool, ExplosionRadius, AdditionalCost, Interacting, Target, EnchantmentActive, EnchantmentLevel, Container,
];

/// What each place gives, in the order of vanilla's `context_key_set` registry
/// (`LootContextParamSets`; what is only there at times counts too).
const SETS: &[(&str, &[Param])] = &[
    ("empty", &[]),
    ("generic", ALL),
    ("chest", &[Origin, This]),
    ("command_predicate", &[Origin, This]),
    ("command_modifier", &[Origin, This]),
    ("command_slot_source", &[Origin, Container, This]),
    ("command_compute_default", &[This, Origin]),
    ("command_compute_position", &[This, Origin, BlockState, BlockEntity]),
    ("command_compute_entity", &[This, Origin, Target]),
    ("selector", &[Origin, This]),
    ("villager_trade", &[Origin, This, AdditionalCost]),
    ("fishing", &[Origin, Tool, This]),
    ("entity", &[This, Origin, DamageSource, Attacker, DirectAttacker, LastDamagePlayer]),
    ("equipment", &[Origin, This]),
    ("archaeology", &[Origin, This, Tool]),
    ("gift", &[Origin, This]),
    ("barter", &[This]),
    ("vault", &[Origin, This, Tool]),
    ("advancement_reward", &[This, Origin]),
    ("advancement_entity", &[This, Origin]),
    ("advancement_location", &[This, Origin, Tool, BlockState, BlockEntity]),
    ("block_use", &[This, Origin, BlockState]),
    ("block", &[BlockState, Origin, Tool, This, BlockEntity, ExplosionRadius]),
    ("shearing", &[Origin, This, Tool]),
    ("entity_interact", &[Target, Interacting, Tool]),
    ("block_interact", &[BlockState, Origin, BlockEntity, Interacting, Tool]),
    ("container_process", &[BlockEntity, BlockState, Container, Origin]),
    ("enchanted_damage", &[This, EnchantmentLevel, Origin, DamageSource, DirectAttacker, Attacker]),
    ("enchanted_item", &[Tool, EnchantmentLevel]),
    ("enchanted_location", &[This, EnchantmentLevel, Origin, EnchantmentActive]),
    ("enchanted_entity", &[This, EnchantmentLevel, Origin]),
    ("hit_block", &[This, EnchantmentLevel, Origin, BlockState]),
];

/// The registry id of a place, by its name (`minecraft:chest`).
pub fn id(name: &str) -> Option<u32> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    SETS.iter().position(|s| s.0 == name).map(|i| i as u32)
}

/// Whether the place (a registry id) has everything that a part of a registry asks for, told
/// by its first problem if not. (Parts behind a condition that can never hold there are left
/// alone, as in vanilla.)
pub fn check(kind: &'static str, v: &Value, place: u32) -> Result<(), String> {
    let mut c = Check { given: SETS.get(place as usize).map_or(ALL, |s| s.1), inside: Vec::new(), problem: None };
    let fine = match v {
        Value::String(id) => c.reference(kind, id),
        v => c.of_kind(kind, v),
    };
    if fine { Ok(()) } else { Err(c.problem.unwrap_or_default()) }
}

/// The same for a villager's trade (`VillagerTrade.validate`), with the field that has the problem.
pub fn check_trade(trade: &Value) -> Result<(), (&'static str, String)> {
    let place = id("villager_trade").unwrap_or_default();
    let look = |field: &'static str, kind: &'static str, v: &Value| if v.is_null() { Ok(()) } else { check(kind, v, place).map_err(|e| (field, e)) };
    look("wants.count", INT, &trade["wants"]["count"])?;
    look("additional_wants.count", INT, &trade["additional_wants"]["count"])?;
    look("max_uses", INT, &trade["max_uses"])?;
    look("reputation_discount", FLOAT, &trade["reputation_discount"])?;
    look("xp", INT, &trade["xp"])?;
    let when = &trade["merchant_predicate"];
    look("merchant_predicate", "predicate", when)?;
    // (Who never takes the trade does not mind what is given for it.)
    let given = Check { given: SETS[place as usize].1, inside: Vec::new(), problem: None };
    match !when.is_null() && given.constant(when, 0) == Some(false) {
        true => Ok(()),
        false => look("given_item_modifier", "item_modifier", &trade["given_item_modifier"]),
    }
}

/// The same for a file of a data pack: a loot table is used in the place that its type names,
/// the rest anywhere.
pub fn check_file(kind: &'static str, id: &str) -> Result<(), String> {
    let place = if kind == "loot_table" { loot::file(kind, id).and_then(|v| self::id(v["type"].as_str()?)) } else { None };
    check(kind, &Value::String(id.to_string()), place.unwrap_or(1))
}

struct Check<'a> {
    given: &'a [Param],
    /// The files being looked at, from the outermost in: one that names itself is refused.
    inside: Vec<(&'static str, String)>,
    problem: Option<String>,
}

impl Check<'_> {
    fn has(&self, p: Option<Param>) -> bool {
        p.is_none_or(|p| self.given.contains(&p))
    }

    /// What has to be there.
    fn needs(&mut self, p: Option<Param>) -> bool {
        let there = self.has(p);
        if let (false, Some(p)) = (there, p) {
            self.problem.get_or_insert_with(|| format!("Parameters [<parameter minecraft:{}>] are not provided in this context", p.name()));
        }
        there
    }

    fn of_kind(&mut self, kind: &'static str, v: &Value) -> bool {
        match kind {
            "predicate" => self.condition(v),
            "slot_source" => self.slots(v),
            "context_int_provider" => self.part(v, false, Some(INT)),
            "context_float_provider" => self.part(v, false, Some(FLOAT)),
            _ => self.part(v, false, None),
        }
    }

    fn reference(&mut self, kind: &'static str, id: &str) -> bool {
        if let Some(tag) = id.strip_prefix('#') {
            let tag = format!("#{}", full(tag));
            return self.enter(kind, tag.clone(), |c| loot::registry_ids(kind, &tag).iter().all(|id| c.reference(kind, id)));
        }
        let id = full(id);
        let v = match kind {
            INT | FLOAT => crate::game::predicate::registry_entry(kind, &id).map(|t| std::sync::Arc::new(crate::game::predicate::tag_json(&t))),
            _ => loot::file(kind, &id),
        };
        let Some(v) = v else { return true };
        self.enter(kind, id, |c| c.of_kind(kind, &v))
    }

    fn enter(&mut self, kind: &'static str, id: String, inside: impl FnOnce(&mut Self) -> bool) -> bool {
        let key = (kind, id);
        if self.inside.contains(&key) {
            self.problem.get_or_insert_with(|| format!("{} of type minecraft:{kind} is recursively called", key.1));
            return false;
        }
        self.inside.push(key);
        let fine = inside(self);
        self.inside.pop();
        fine
    }

    /// A number of this kind, or several. (Files of both kinds may have the same name.)
    fn numbers(&mut self, v: &Value, kind: &'static str) -> bool {
        match v {
            Value::String(id) => self.reference(kind, id),
            Value::Array(list) => list.iter().all(|v| self.numbers(v, kind)),
            v => self.part(v, false, Some(kind)),
        }
    }

    /// A table, pool, entry, function or number: what it asks for itself, then its parts. (An
    /// `entry` of a pool is looked at even when its condition can never hold.) `number`: it is a
    /// number of this kind, or a part of one.
    fn part(&mut self, v: &Value, entry: bool, number: Option<&'static str>) -> bool {
        let o = match v {
            Value::Array(list) => return list.iter().all(|v| self.part(v, entry, number)),
            Value::Object(o) => o,
            _ => return true,
        };
        let ty = kind_of(v);
        let number_in = |key: &str| match (ty, key) {
            ("from_float", "input") | ("binomial", "p") => FLOAT,
            ("from_int", "input") => INT,
            ("set_damage", "damage") | ("enchanted_count_increase", "count") | (_, "bonus_rolls" | "amount") => FLOAT,
            _ => number.unwrap_or(INT),
        };
        if ty == "conditional" {
            let c = &o.get("condition").unwrap_or(&Value::Null);
            let sure = self.constant(c, 0);
            return self.condition(c) && (sure == Some(false) || self.numbers(&v["on_true"], number_in(""))) && (sure == Some(true) || self.numbers(&v["on_false"], number_in("")));
        }
        for key in ["condition", "conditions"] {
            if let Some(c) = o.get(key) {
                if !self.condition(c) {
                    return false;
                }
                if !entry && self.constant(c, 0) == Some(false) {
                    return true;
                }
            }
        }
        let own = match ty {
            "copy_name" | "copy_components" => self.needs(target(&v["source"])),
            "copy_custom_data" => self.needs(target(&v["source"])),
            "fill_player_head" | "set_lore" | "set_name" => self.needs(target(&v["entity"])),
            "copy_state" => self.needs(Some(Param::BlockState)),
            "apply_bonus" => self.needs(Some(Param::Tool)),
            "enchanted_count_increase" => self.needs(Some(Param::Attacker)),
            "exploration_map" => self.needs(Some(Param::Origin)),
            "slot_range" => self.needs(Some(target(&v["source"]).unwrap_or(Param::Container))),
            "enchant_randomly" | "enchant_with_levels" => v["include_additional_cost_component"] != Value::Bool(true) || self.needs(Some(Param::AdditionalCost)),
            _ => self.number(v),
        };
        own && o.iter().all(|(key, v)| match (key.as_str(), v) {
            ("condition" | "conditions" | "components" | "predicate" | "item_filter" | "name" | "lore" | "pages" | "tag", _) => true,
            ("modifier" | "functions" | "on_pass" | "on_fail", Value::String(id)) => self.reference("item_modifier", id),
            ("slot_source" | "terms", v) => self.slots(v),
            ("modifier" | "functions", Value::Array(list)) => list.iter().all(|f| match f {
                Value::String(id) => self.reference("item_modifier", id),
                f => self.part(f, false, None),
            }),
            ("value", Value::String(id)) if ty == "loot_table" => self.reference("loot_table", id),
            ("value", Value::Array(list)) if ty == "loot_table" => list.iter().all(|t| match t {
                Value::String(id) => self.reference("loot_table", id),
                t => self.part(t, false, None),
            }),
            ("entries" | "children", v) => self.part(v, true, None),
            // (The rest of the texts name items, scores and the like.)
            (key, v) if NUMBERS.contains(&key) => self.numbers(v, number_in(key)),
            ("enchantments", Value::Object(levels)) if ty == "set_enchantments" => levels.values().all(|v| self.numbers(v, INT)),
            ("floats", v) if ty == "set_custom_model_data" => self.numbers(&v["values"], FLOAT),
            ("colors", v) if ty == "set_custom_model_data" => self.numbers(&v["values"], INT),
            _ => self.part(v, false, number),
        })
    }

    fn slots(&mut self, v: &Value) -> bool {
        match v {
            Value::String(id) => self.reference("slot_source", id),
            Value::Array(list) => list.iter().all(|v| self.slots(v)),
            v => self.part(v, false, None),
        }
    }

    /// Numbers that come from the context: an enchantment's level, a context entity's score or
    /// data.
    fn number(&mut self, v: &Value) -> bool {
        match kind_of(v) {
            "enchantment_level" => self.needs(Some(Param::EnchantmentLevel)),
            // (An entity's score by the entity's short name.)
            "context" | "score" => self.needs(target(&v["target"])),
            _ => true,
        }
    }

    /// A condition: what it asks for itself only makes it never hold ([`Self::constant`]), but
    /// the numbers in it must be there.
    fn condition(&mut self, c: &Value) -> bool {
        match c {
            Value::String(id) => self.reference("predicate", id),
            Value::Array(list) => list.iter().all(|c| self.condition(c)),
            Value::Object(o) => {
                let number = if kind_of(c) == "float_value_check" { FLOAT } else { INT };
                self.number(c)
                    && o.iter().all(|(key, v)| match key.as_str() {
                        // (Vanilla looks into no chances.)
                        "predicate" | "type" | "entity" | "enchantment" | "chance" | "unenchanted_chance" | "enchanted_chance" => true,
                        "term" | "terms" => self.condition(v),
                        key if NUMBERS.contains(&key) => self.numbers(v, number),
                        _ => self.part(v, false, Some(number)),
                    })
            }
            _ => true,
        }
    }

    /// Whether a condition holds always or never with what is given (vanilla's
    /// `constantValue`).
    fn constant(&self, c: &Value, depth: u8) -> Option<bool> {
        if depth > 32 {
            return None;
        }
        let needs = |list: &[Option<Param>]| if list.iter().all(|p| self.has(*p)) { None } else { Some(false) };
        let all = |list: &[Value]| {
            list.iter().fold(Some(true), |sum, c| match (sum, self.constant(c, depth + 1)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            })
        };
        match c {
            Value::String(id) => self.constant(&*loot::file("predicate", id)?, depth + 1),
            Value::Array(list) => all(list),
            c => match kind_of(c) {
                "all_of" => all(c["terms"].as_array().map_or(std::slice::from_ref(&c["terms"]), |l| l)),
                "any_of" => {
                    let list = c["terms"].as_array().map_or(std::slice::from_ref(&c["terms"]), |l| l);
                    list.iter().fold(Some(false), |sum, c| match (sum, self.constant(c, depth + 1)) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    })
                }
                "inverted" => self.constant(&c["term"], depth + 1).map(|b| !b),
                "survives_explosion" => if self.has(Some(Param::ExplosionRadius)) { None } else { Some(true) },
                "killed_by_player" => needs(&[Some(Param::LastDamagePlayer)]),
                "entity_properties" | "entity_scores" => needs(&[target(&c["entity"])]),
                "match_tool" => needs(&[Some(Param::Tool)]),
                "match_block" => {
                    let entity = c.get("nbt").is_some() || c.get("components").is_some() || c.get("predicates").is_some();
                    needs(&[Some(Param::BlockState), entity.then_some(Param::BlockEntity)])
                }
                "damage_source_properties" => needs(&[Some(Param::Origin), Some(Param::DamageSource)]),
                "location_check" => needs(&[Some(Param::Origin)]),
                "enchantment_active_check" => needs(&[Some(Param::EnchantmentActive)]),
                _ => None,
            },
        }
    }
}

/// The registries of numbers: whole ones, and others.
const INT: &str = "context_int_provider";
const FLOAT: &str = "context_float_provider";

/// The fields that hold a number.
const NUMBERS: &[&str] = &[
    "count", "levels", "damage", "amount", "amplifier", "number_of_dyes", "duration", "rolls", "bonus_rolls", "min", "max", "n", "p", "value", "input", "left", "right", "base", "exponent", "inputs", "data", "default", "fallback", "chance", "test",
];

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// The type of a part, without its namespace.
fn kind_of(v: &Value) -> &str {
    let ty = v["type"].as_str().or(v["function"].as_str()).or(v["condition"].as_str()).unwrap_or("");
    ty.strip_prefix("minecraft:").unwrap_or(ty)
}

/// What a context argument such as "attacker" stands for.
fn target(v: &Value) -> Option<Param> {
    Some(match v.as_str()? {
        "this" => Param::This,
        "attacker" => Param::Attacker,
        "direct_attacker" => Param::DirectAttacker,
        "attacking_player" => Param::LastDamagePlayer,
        "target_entity" => Param::Target,
        "interacting_entity" => Param::Interacting,
        "block_entity" => Param::BlockEntity,
        "tool" => Param::Tool,
        "container" => Param::Container,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEST: u32 = 2;
    const FISHING: u32 = 11;

    fn refused(modifier: Value, place: u32) -> bool {
        check("item_modifier", &modifier, place).is_err()
    }

    /// The answers of a vanilla 26.4.1 server (tools/parity/loot_context.py).
    #[test]
    fn what_the_place_cannot_give_is_refused() {
        let name = |from: &str, when: Value| serde_json::json!({"type": "copy_name", "source": from, "condition": when});
        assert!(!refused(name("this", Value::Null), CHEST));
        assert!(refused(name("attacker", Value::Null), CHEST));
        let killed = serde_json::json!({"type": "minecraft:killed_by_player"});
        assert!(!refused(name("attacker", killed.clone()), CHEST), "it never gets that far");
        assert!(refused(name("attacker", serde_json::json!({"type": "inverted", "term": killed})), CHEST));
        let bonus = serde_json::json!({"type": "apply_bonus", "enchantment": "fortune", "formula": "ore_drops"});
        assert!(refused(bonus.clone(), CHEST));
        assert!(!refused(bonus.clone(), FISHING), "a rod is a tool");
        let table = |condition: Value| serde_json::json!({"pools": [{"rolls": 1, "entries": [{"type": "item", "name": "stone", "condition": condition, "modifier": bonus}]}]});
        let tool = serde_json::json!({"type": "match_tool"});
        assert!(check("loot_table", &table(tool.clone()), CHEST).is_err(), "an entry is looked at all the same");
        let mut pool = table(Value::Null);
        pool["pools"][0]["condition"] = tool;
        assert!(check("loot_table", &pool, CHEST).is_ok(), "a pool is not");
    }

    #[test]
    fn numbers_are_looked_into_but_for_chances() {
        let level = serde_json::json!({"type": "enchantment_level", "amount": 1});
        assert!(refused(serde_json::json!({"type": "set_count", "count": {"type": "from_float", "input": level}}), CHEST));
        assert!(!refused(serde_json::json!({"type": "set_count", "count": 1, "condition": {"type": "random_chance", "chance": level}}), CHEST));
        let two = |when: Value| serde_json::json!({"type": "set_count", "count": {"type": "conditional", "condition": when, "on_true": {"type": "score", "target": "attacker", "score": "x"}}});
        let killed = serde_json::json!({"type": "killed_by_player"});
        assert!(!refused(two(killed.clone()), CHEST), "never the first");
        assert!(refused(two(serde_json::json!({"type": "inverted", "term": killed})), CHEST), "always the first");
    }
}
