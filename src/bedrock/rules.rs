//! Game rules between the editions: what Bedrock's settings screen shows of the world's rules and
//! what an operator changes there. Mojang's server sends every rule on joining and each one that
//! changes; the names and defaults are those of 1.26.71 (tools/bedrock_diff, scripts `join` and
//! `settings`).

use crate::game::rules::{Values, find};
use crate::net::buf::Put;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    Bool(bool),
    Int(u32),
}

/// How a rule of Bedrock's follows one of Java's.
#[derive(Clone, Copy)]
enum As {
    /// The same.
    Same(&'static str),
    /// On while Java's is off.
    Not(&'static str),
    /// On while Java's number is not 0; the number that switches it on.
    Some(&'static str, i32),
    /// Java has none like it.
    Alone,
}
use As::{Alone, Not, Same, Some as More};

/// The game rules sent in StartGame: the list and defaults of Mojang's server.
const RULES: &[(&str, Rule, As)] = &[
    ("commandBlockOutput", Rule::Bool(true), Same("command_block_output")),
    ("commandBlocksEnabled", Rule::Bool(true), Same("command_blocks_work")),
    ("doDayLightCycle", Rule::Bool(true), Same("advance_time")),
    ("doEntityDrops", Rule::Bool(true), Same("entity_drops")),
    ("doFireTick", Rule::Bool(true), More("fire_spread_radius_around_player", 128)),
    ("doImmediateRespawn", Rule::Bool(false), Same("immediate_respawn")),
    ("doInsomnia", Rule::Bool(true), Same("spawn_phantoms")),
    ("doLimitedCrafting", Rule::Bool(false), Same("limited_crafting")),
    ("doMobLoot", Rule::Bool(true), Same("mob_drops")),
    ("doMobSpawning", Rule::Bool(true), Same("spawn_mobs")),
    ("doTileDrops", Rule::Bool(true), Same("block_drops")),
    ("doWeatherCycle", Rule::Bool(true), Same("advance_weather")),
    ("drowningDamage", Rule::Bool(true), Same("drowning_damage")),
    ("fallDamage", Rule::Bool(true), Same("fall_damage")),
    ("fireDamage", Rule::Bool(true), Same("fire_damage")),
    ("freezeDamage", Rule::Bool(true), Same("freeze_damage")),
    ("functionCommandLimit", Rule::Int(10000), Alone),
    ("invisibleArmor", Rule::Bool(false), Alone),
    ("keepInventory", Rule::Bool(false), Same("keep_inventory")),
    ("locatorbar", Rule::Bool(true), Same("locator_bar")),
    ("maxCommandChainLength", Rule::Int(65535), Same("max_command_sequence_length")),
    ("mobGriefing", Rule::Bool(true), Same("mob_griefing")),
    ("naturalRegeneration", Rule::Bool(true), Same("natural_health_regeneration")),
    ("playerWaypoints", Rule::Int(1), Alone),
    ("playersSleepingPercentage", Rule::Int(100), Same("players_sleeping_percentage")),
    ("projectilesCanBreakBlocks", Rule::Bool(true), Same("projectiles_can_break_blocks")),
    ("pvp", Rule::Bool(true), Same("pvp")),
    ("randomTickSpeed", Rule::Int(1), Same("random_tick_speed")),
    ("recipesUnlock", Rule::Bool(true), Alone),
    ("respawnBlocksExplode", Rule::Bool(true), Alone),
    ("sendCommandFeedback", Rule::Bool(true), Same("send_command_feedback")),
    ("showBorderEffect", Rule::Bool(true), Alone),
    ("showCoordinates", Rule::Bool(true), Not("reduced_debug_info")),
    ("showDaysPlayed", Rule::Bool(false), Alone),
    ("showDeathMessages", Rule::Bool(true), Same("show_death_messages")),
    ("showRecipeMessages", Rule::Bool(true), Alone),
    ("showTags", Rule::Bool(true), Alone),
    ("spawnRadius", Rule::Int(10), Same("respawn_radius")),
    ("tntExplodes", Rule::Bool(true), Same("tnt_explodes")),
    ("tntExplosionDropDecay", Rule::Bool(false), Same("tnt_explosion_drop_decay")),
];

/// The one the client runs its clock by (`Conn::day_cycle`).
pub const DAY: &str = "doDayLightCycle";

/// Bedrock's value for Java's.
fn value(like: Rule, follows: As, java: impl Fn(&str) -> i32) -> Rule {
    match (follows, like) {
        (Same(j), Rule::Bool(_)) | (More(j, _), _) => Rule::Bool(java(j) != 0),
        (Same(j), Rule::Int(_)) => Rule::Int(java(j).max(0) as u32),
        (Not(j), _) => Rule::Bool(java(j) == 0),
        (Alone, _) => like,
    }
}

/// Every rule as it is in this world.
pub fn all(now: &Values) -> Vec<(&'static str, Rule)> {
    RULES.iter().map(|&(name, like, follows)| (name, value(like, follows, |j| now.get(j)))).collect()
}

/// A rule by its name, however it is written, that Java has none like: it stays as it is.
pub fn fixed(name: &str) -> Option<(&'static str, Rule)> {
    RULES.iter().find(|r| matches!(r.2, Alone) && r.0.eq_ignore_ascii_case(name)).map(|r| (r.0, r.1))
}

/// What a change of one of Java's rules is on Bedrock.
pub fn changed(java: &str, now: i32) -> Option<(&'static str, Rule)> {
    let of = |f: As| matches!(f, Same(j) | Not(j) | More(j, _) if j == java);
    RULES.iter().find(|r| of(r.2)).map(|&(name, like, follows)| (name, value(like, follows, |_| now)))
}

/// What the settings screen asked for (`gamerule <name> <value>`), as Java's rule by its place in
/// the registry and the value as Java's own screen writes it. None: Java has no such rule.
pub fn asked(name: &str, wish: &str) -> Option<(u16, String)> {
    let follows = RULES.iter().find(|r| r.0.eq_ignore_ascii_case(name))?.2;
    let on = wish.eq_ignore_ascii_case("true");
    let (java, wish) = match follows {
        Same(j) => (j, wish.to_ascii_lowercase()),
        Not(j) => (j, (!on).to_string()),
        More(j, much) => (j, if on { much } else { 0 }.to_string()),
        Alone => return None,
    };
    Some((find(java)? as u16, wish))
}

/// The list as StartGame and GameRulesChanged carry it. (An operator may change each on the pause
/// screen, as on Mojang's server.)
pub fn put(b: &mut Vec<u8>, rules: &[(&str, Rule)]) {
    b.uvar(rules.len() as u32);
    for (name, value) in rules {
        b.str(name);
        b.bool(true);
        match value {
            Rule::Bool(v) => {
                b.uvar(1);
                b.bool(*v);
            }
            Rule::Int(v) => {
                b.uvar(2);
                b.u32_le(*v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every rule of Java's that the table names is there, and what the screen asks for comes back
    /// as what it shows.
    #[test]
    fn asked_and_shown_agree() {
        for &(name, like, follows) in RULES {
            let wishes = if matches!(like, Rule::Bool(_)) { ["true", "false"] } else { ["7", "3"] };
            for wish in wishes {
                let Some((rule, java)) = asked(&name.to_lowercase(), wish) else {
                    assert!(matches!(follows, Alone), "{name}");
                    continue;
                };
                let (java_name, _, _) = crate::game::rules::RULES[rule as usize];
                let java = java.parse::<bool>().map_or_else(|_| java.parse().unwrap(), |b| b as i32);
                let shown = match changed(java_name, java).unwrap() {
                    (n, Rule::Bool(b)) if n == name => b.to_string(),
                    (n, Rule::Int(v)) if n == name => v.to_string(),
                    other => panic!("{name}: {other:?}"),
                };
                assert_eq!(shown, wish, "{name}");
            }
        }
        assert_eq!(asked("dofiretick", "true").unwrap().1, "128");
        assert_eq!(changed("reduced_debug_info", 1), Some(("showCoordinates", Rule::Bool(false))));
        assert_eq!(changed("spawn_wardens", 1), None);
    }
}
