//! The tree of commands for older versions (`Tree::java_packet`): arguments by the version's
//! numbers, and one that it lacks as a name that the server completes.

use super::turn::{NOTHING, Turn};
use super::*;
use crate::net::buf::{DResult, Put};

/// The arguments by today's number (`Parser::java_id`).
const ARGUMENTS: [&str; 63] = [
    "angle", "block_pos", "block_predicate", "block_state", "bool", "column_pos", "component", "context_float_provider", "context_int_provider",
    "dialog", "dimension", "double", "entity", "entity_anchor", "feature", "float", "float_range", "function", "game_profile", "gamemode",
    "greedy_string", "heightmap", "hex_color", "int_range", "integer", "item_predicate", "item_slot", "item_slots", "item_stack", "long",
    "loot_modifier", "loot_predicate", "loot_table", "message", "nbt_compound_tag", "nbt_path", "nbt_tag", "objective", "objective_criteria",
    "operation", "particle", "pattern", "quoted_string", "resource", "resource_location", "resource_or_tag", "resource_selector", "rotation",
    "score_holder", "scoreboard_slot", "slot_source", "style", "swing_animation", "swizzle", "team", "team_color", "template_mirror",
    "template_rotation", "time", "uuid", "vec2", "vec3", "word",
];

pub(super) fn tree(p: &mut Turn) -> DResult<()> {
    p.list(|p| {
        let at = p.w.len();
        let flags = p.u8()?;
        p.list(|p| p.var().map(drop))?;
        if flags & 8 != 0 {
            p.var()?;
        }
        if flags & 3 == 0 {
            return Ok(());
        }
        p.str()?;
        if flags & 3 == 1 {
            return Ok(());
        }
        let known = argument(p)?;
        let mut suggest = None;
        if flags & 16 != 0 {
            let n = p.r.var()?;
            if p.v >= V26_4 {
                p.w.var(n);
            }
            if n == 4 {
                let from = p.r.peek_rest();
                for _ in 0..p.r.var()? {
                    p.r.str(32767)?;
                }
                if p.v >= V26_4 {
                    let n = from.len() - p.r.remaining();
                    p.w.bytes(&from[..n]);
                }
            }
            suggest = Some(["ask_server", "available_sounds", "summonable_entities"].get(n as usize).copied().unwrap_or("ask_server"));
        } else if !known {
            p.w[at] |= 16;
            if p.v >= V26_4 {
                p.w.var(0);
            }
            suggest = Some("ask_server");
        }
        if let (Some(s), true) = (suggest, p.v < V26_4) {
            p.w.str(&format!("minecraft:{s}"));
        }
        Ok(())
    })?;
    p.var()?;
    Ok(())
}

/// An argument with its properties. False: the version has only a name for it.
fn argument(p: &mut Turn) -> DResult<bool> {
    let n = p.r.var()?;
    let name = ARGUMENTS.get(n as usize).copied().ok_or(NOTHING)?;
    let t = p.t;
    if p.v >= V26_4 {
        p.w.var(t.number("command_argument_type", n).ok_or(NOTHING)?);
        properties(p, name)?;
        return Ok(true);
    }
    let only = |n: &str| t.only_there("command_argument_type", n);
    let own = |n: &str| ARGUMENTS.iter().position(|&o| o == n).and_then(|n| t.number("command_argument_type", n as i32));
    let there = match name {
        "bool" | "float" | "double" | "integer" | "long" => only(&format!("brigadier:{name}")),
        "word" | "quoted_string" | "greedy_string" | "pattern" => only("brigadier:string"),
        "team_color" => own(name).or_else(|| only("color")),
        "resource" | "resource_or_tag" | "resource_selector" => {
            // The client looks the registry up at once.
            let registry = p.r.clone().str(32767)?;
            let short = registry.strip_prefix("minecraft:").unwrap_or(registry);
            if t.numbers(short).is_some() {
                own(name)
            } else {
                None
            }
        }
        _ => own(name),
    };
    let Some(there) = there else {
        // Read what it had, and take a name instead.
        let before = std::mem::take(&mut p.w);
        properties(p, name)?;
        p.w = before;
        p.w.var(match name {
            "style" => own("nbt_compound_tag"),
            "item_slots" => own("item_slot"),
            _ => own("resource_location"),
        }.ok_or(NOTHING)?);
        return Ok(false);
    };
    p.w.var(there);
    properties(p, name)?;
    Ok(true)
}

/// The least and the most a number may be, where they are said.
fn bounds(p: &mut Turn, size: usize) -> DResult<()> {
    let f = p.u8()?;
    p.bytes((f & 1) as usize * size + (f >> 1 & 1) as usize * size).map(drop)
}

/// (`Parser::write_props`.)
fn properties(p: &mut Turn, name: &str) -> DResult<()> {
    match name {
        "integer" | "float" => bounds(p, 4),
        "long" | "double" => bounds(p, 8),
        "time" => {
            if p.v >= V26_4 {
                return bounds(p, 4);
            }
            let f = p.r.u8()?;
            let min = if f & 1 != 0 { p.r.i32_be()? } else { 0 };
            if f & 2 != 0 {
                p.r.i32_be()?;
            }
            p.w.i32_be(min);
            Ok(())
        }
        "word" | "quoted_string" | "greedy_string" | "pattern" => {
            if name == "pattern" && p.v >= V26_4 {
                p.str()?;
                p.opt(Turn::text)?;
            } else if name == "pattern" {
                p.r.str(32767)?;
                if p.r.bool()? {
                    crate::game::item::read_nbt(&mut p.r)?;
                }
            }
            if p.v < V26_4 {
                p.w.var(match name {
                    "word" => 0,
                    "greedy_string" => 2,
                    _ => 1,
                });
            }
            Ok(())
        }
        "entity" | "score_holder" => p.u8().map(drop),
        "vec2" | "vec3" => {
            let center = p.r.u8()?;
            if p.v >= V26_4 {
                p.w.u8(center);
            }
            Ok(())
        }
        "resource" | "resource_or_tag" | "resource_selector" => p.str().map(drop),
        "context_float_provider" | "context_int_provider" | "loot_modifier" | "loot_predicate" | "loot_table" | "slot_source" => {
            let c = p.r.var()?;
            if p.v >= V26_4 {
                p.w.var(c);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
