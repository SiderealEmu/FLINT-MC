//! What a loot table or an item modifier asks of the place it is used in (the killed entity, the
//! mined block, the tool...), compared with what a command can give it: vanilla's
//! `ValidationWrapper`, which refuses the rest with "Argument validation failed".

use serde_json::Value;

use super::CResult;
use crate::game::loot;
use crate::game::sim::commands::CmdError;

/// What there is to ask for (the names are vanilla's `LootContextParams`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Param {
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
}

/// `/loot ... loot <table>`.
pub(super) const CHEST: &[Param] = &[Param::Origin, Param::This];
/// `/loot ... fish <table>`.
pub(super) const FISHING: &[Param] = &[Param::Origin, Param::Tool, Param::This];
/// `/item modify` and `/item replace ... from ... <modifier>`.
pub(super) const MODIFIER: &[Param] = &[Param::Origin, Param::This];

/// Refuses a loot table or a modifier that asks for something `given` does not have. (Parts
/// behind a condition that can never hold there are left alone, as in vanilla.)
pub(super) fn check(kind: &'static str, v: &Value, given: &[Param]) -> CResult<()> {
    let mut c = Check { given, inside: Vec::new() };
    let fine = match v {
        Value::String(id) => c.reference(kind, id),
        v => c.part(v, false),
    };
    if fine { Ok(()) } else { Err(CmdError::key("argument.resource.validation_failed")) }
}

struct Check<'a> {
    given: &'a [Param],
    /// The files being looked at, from the outermost in: one that names itself is refused.
    inside: Vec<(&'static str, String)>,
}

impl Check<'_> {
    fn has(&self, p: Option<Param>) -> bool {
        p.is_none_or(|p| self.given.contains(&p))
    }

    fn reference(&mut self, kind: &'static str, id: &str) -> bool {
        let key = (kind, if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") });
        if self.inside.contains(&key) {
            return false;
        }
        let Some(v) = loot::file(kind, id) else { return true };
        self.inside.push(key);
        let fine = if kind == "predicate" { self.condition(&v) } else { self.part(&v, false) };
        self.inside.pop();
        fine
    }

    /// A table, pool, entry, function or number: what it asks for itself, then its parts. (An
    /// `entry` of a pool is looked at even when its condition can never hold.)
    fn part(&mut self, v: &Value, entry: bool) -> bool {
        let o = match v {
            Value::Array(list) => return list.iter().all(|v| self.part(v, entry)),
            Value::Object(o) => o,
            _ => return true,
        };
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
        let ty = kind_of(v);
        let own = match ty {
            "copy_name" | "copy_components" => self.has(target(&v["source"])),
            "copy_custom_data" => self.has(target(&v["source"])),
            "fill_player_head" | "set_lore" | "set_name" => self.has(target(&v["entity"])),
            "copy_state" => self.has(Some(Param::BlockState)),
            "apply_bonus" => self.has(Some(Param::Tool)),
            "enchanted_count_increase" => self.has(Some(Param::Attacker)),
            "exploration_map" => self.has(Some(Param::Origin)),
            "enchant_randomly" | "enchant_with_levels" => v["include_additional_cost_component"] != Value::Bool(true) || self.has(Some(Param::AdditionalCost)),
            _ => self.number(v),
        };
        own && o.iter().all(|(key, v)| match (key.as_str(), v) {
            ("condition" | "conditions" | "components" | "predicate" | "item_filter" | "name" | "lore" | "pages" | "tag", _) => true,
            ("modifier" | "functions" | "on_pass" | "on_fail", Value::String(id)) => self.reference("item_modifier", id),
            ("modifier" | "functions", Value::Array(list)) => list.iter().all(|f| match f {
                Value::String(id) => self.reference("item_modifier", id),
                f => self.part(f, false),
            }),
            ("value", Value::String(id)) if ty == "loot_table" => self.reference("loot_table", id),
            ("value", Value::Array(list)) if ty == "loot_table" => list.iter().all(|t| match t {
                Value::String(id) => self.reference("loot_table", id),
                t => self.part(t, false),
            }),
            ("entries" | "children", v) => self.part(v, true),
            _ => self.part(v, false),
        })
    }

    /// Numbers that come from the context: an enchantment's level, a context entity's score or
    /// data.
    fn number(&self, v: &Value) -> bool {
        match kind_of(v) {
            "enchantment_level" => self.has(Some(Param::EnchantmentLevel)),
            "context" => self.has(target(&v["target"])),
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
                self.number(c)
                    && o.iter().all(|(key, v)| match key.as_str() {
                        "predicate" | "type" | "entity" | "enchantment" => true,
                        "term" | "terms" => self.condition(v),
                        _ => self.part(v, false),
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
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(modifier: Value, given: &[Param]) -> bool {
        check("item_modifier", &modifier, given).is_err()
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
}
