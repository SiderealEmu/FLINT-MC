//! What somebody may have meant who named a block, an item, a mob or anything else that there is not.

use crate::command::args::{self, ParseCtx};
use crate::command::reader::Reader;
use crate::command::suggest::registry;
use crate::command::tree::Parser;

/// How many letters have to change, come or go (two that changed places are one) to make `b` of `a`.
fn apart(a: &[u8], b: &[u8]) -> usize {
    let (mut before, mut last) = (Vec::new(), (0..=b.len()).collect::<Vec<_>>());
    for i in 1..=a.len() {
        let mut now = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            now[j] = (last[j] + 1).min(now[j - 1] + 1).min(last[j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                now[j] = now[j].min(before[j - 2] + 1);
            }
        }
        (before, last) = (last, now);
    }
    last[b.len()]
}

/// What counts of an id: `keepInventory` is `keep_inventory`.
fn letters(id: &str, whose: bool) -> Vec<u8> {
    let bare = if whose { id.strip_prefix("minecraft:") } else { id.split_once(':').map(|(_, name)| name) };
    bare.unwrap_or(id).bytes().filter(u8::is_ascii_alphanumeric).map(|b| b.to_ascii_lowercase()).collect()
}

/// Up to three of `all` that are but a few letters off, the nearest first.
fn close(name: &str, all: impl IntoIterator<Item = String>) -> Vec<String> {
    // (`ruby` may be `gems:ruby`.)
    let whose = name.contains(':') && !name.starts_with("minecraft:");
    let wanted = letters(name, whose);
    // (Nobody means a text of a thousand letters.)
    if wanted.is_empty() || wanted.len() > 100 {
        return Vec::new();
    }
    let most = (wanted.len() / 4).max(1);
    // (`quests:wand` is `story:wand`, where the plugin is called `story`.)
    let bare = letters(name, false);
    let near = |id: String| {
        let own = letters(&id, whose);
        let far = if own.len().abs_diff(wanted.len()) > most { usize::MAX } else { apart(&wanted, &own) };
        match far <= most {
            true => Some((far, id)),
            false => (whose && letters(&id, false) == bare).then_some((most + 1, id)),
        }
    };
    let mut found: Vec<(usize, String)> = all.into_iter().filter_map(near).collect();
    found.sort();
    found.dedup();
    found.into_iter().take(3).map(|(_, id)| id).collect()
}

/// `text`, and what may have been meant.
fn meant(text: String, name: &str, all: impl IntoIterator<Item = String>) -> String {
    let close = close(name, all);
    if close.is_empty() { text } else { format!("{text}: did you mean {}?", close.join(", ")) }
}

fn full(name: &&str) -> String {
    format!("minecraft:{name}")
}

/// There is no such item.
pub fn item(id: &str) -> String {
    not_item(format!("unknown item {id}"), id)
}

/// `text`, which says that there is no item `id`, and what may have been meant.
pub fn not_item(text: String, id: &str) -> String {
    let own = super::content::get().into_iter().flat_map(|c| &c.items).map(|i| i.id.clone());
    meant(text, id, crate::data::generated::ITEM_NAMES.iter().skip(1).map(full).chain(own))
}

/// The same where the items of plugins are only being gathered: `own` are their ids.
pub fn not_among<'a>(text: String, id: &str, own: impl IntoIterator<Item = &'a String>) -> String {
    meant(text, id, crate::data::generated::ITEM_NAMES.iter().skip(1).map(full).chain(own.into_iter().cloned()))
}

/// The same of a block.
pub fn not_block(text: String, id: &str) -> String {
    meant(text, id, crate::data::blocks::registry().blocks.iter().map(|b| b.id().into_owned()))
}

/// The same of a mob.
pub fn not_mob(text: String, id: &str) -> String {
    meant(text, id, registry("entity_type"))
}

/// There is no such block, or not in this state.
pub fn block(state: &str) -> String {
    let text = format!("unknown block {state}");
    let name = state.split(['[', '{']).next().unwrap_or(state);
    if name.len() < state.len() && crate::data::blocks::registry().block(name).is_some() {
        // What is wrong with the rest, as commands say it.
        return match args::parse(&Parser::BlockState, &mut Reader::new(state), &ParseCtx::new(4)) {
            Err(why) => format!("{text}: {}", why.msg().to_plain()),
            Ok(_) => text,
        };
    }
    not_block(text, name)
}

/// There is no such kind of entity.
pub fn entity(kind: &str) -> String {
    not_mob(format!("unknown entity {kind}"), kind)
}

pub fn particle(name: &str) -> String {
    let short = name.split(['{', ' ']).next().unwrap_or(name);
    meant(format!("unknown particle {name}"), short, crate::game::particle::NAMES.iter().map(full))
}

pub fn sound(name: &str) -> String {
    meant(format!("there is no sound {name}"), name, super::known::registry("sound_event").unwrap_or_default())
}

pub fn attribute(name: &str) -> String {
    meant(format!("there is no attribute {name}"), name, registry("attribute"))
}

/// There is nothing of this name that an item can have.
pub fn component(name: &str) -> String {
    let all = crate::data::items::COMPONENT_TYPES.iter().filter(|n| crate::game::component_format::is_stored(n));
    meant(format!("there is no item component {name}"), name, all.map(full))
}

/// What the game calls a rule today that a plugin asks for by the name of an older version
/// (`keepInventory`), if its value means the same.
pub fn rule_today(name: &str) -> &str {
    crate::world::datafix::rule_today(name).filter(|(_, same)| *same).map_or(name, |(now, _)| now)
}

pub fn game_rule(name: &str) -> String {
    if name == "doFireTick" {
        return "the game rule doFireTick is fire_spread_radius_around_player now: 0 for fire that does not spread, 128 as it was".into();
    }
    if let Some((now, false)) = crate::world::datafix::rule_today(name) {
        return format!("the game rule {name} is {now} now, and says the opposite: true is what false was");
    }
    meant(format!("unknown game rule {name}"), name, crate::game::rules::RULES.iter().map(|r| full(&r.0)))
}

/// There is no such `what`, which is one of a registry of this name.
pub fn of(what: &str, name: &str, all: &str) -> String {
    meant(format!("there is no {what} {name}"), name, registry(all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_letters_off() {
        assert_eq!(item("dimond"), "unknown item dimond: did you mean minecraft:diamond?");
        assert_eq!(item("minecraft:nothing"), "unknown item minecraft:nothing");
        assert_eq!(block("stoen"), "unknown block stoen: did you mean minecraft:stone?");
        assert_eq!(entity("zombi"), "unknown entity zombi: did you mean minecraft:zombie?");
        assert_eq!(particle("flam"), "unknown particle flam: did you mean minecraft:flame?");
        assert_eq!(game_rule("keepInventorry"), "unknown game rule keepInventorry: did you mean minecraft:keep_inventory?");
        assert_eq!(game_rule("disableRaids"), "the game rule disableRaids is raids now, and says the opposite: true is what false was");
        assert_eq!(["keepInventory", "doDaylightCycle", "disableRaids", "raids"].map(rule_today), ["keep_inventory", "advance_time", "disableRaids", "raids"]);
        assert_eq!(sound("block.bell.usee"), "there is no sound block.bell.usee: did you mean minecraft:block.bell.use?");
        assert_eq!(attribute("max_helth"), "there is no attribute max_helth: did you mean minecraft:max_health?");
        assert_eq!(of("biome", "plain", "worldgen/biome"), "there is no biome plain: did you mean minecraft:plains?");
        assert_eq!(component("minecraft:unbreakble"), "there is no item component minecraft:unbreakble: did you mean minecraft:unbreakable?");
        assert_eq!(component("customData"), "there is no item component customData: did you mean minecraft:custom_data?");
        assert_eq!(item(""), "unknown item ");
        assert_eq!(not_among("no".into(), "minecraft:rubby", &["gems:ruby".to_string()]), "no: did you mean gems:ruby?");
        assert_eq!(not_among("no".into(), "quests:wand", &["story:wand".to_string(), "story:sword".to_string()]), "no: did you mean story:wand?");
        assert_eq!(not_among("no".into(), "gems:rubby", &["gems:ruby".to_string(), "a:rubby".to_string()]), "no: did you mean gems:ruby, a:rubby?");
        assert_eq!(item(&"x".repeat(5000)).len(), 5013);
    }

    #[test]
    fn a_state_a_block_does_not_have() {
        let why = block("oak_stairs[faceing=north]");
        assert!(why.starts_with("unknown block oak_stairs[faceing=north]: ") && why.contains("does not have property 'faceing'"), "{why}");
        assert!(block("oak_stairs[facing=nort]").contains("does not accept 'nort' for facing"));
        assert_eq!(block("oak_stair[facing=north]"), "unknown block oak_stair[facing=north]: did you mean minecraft:oak_stairs?");
    }
}
