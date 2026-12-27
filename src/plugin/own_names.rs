//! What a plugin calls the things it brings when it asks for them: `ruby` is its own `gems:ruby`, if the game has
//! nothing of that name. (`short_names` does the same in what it brings.) Whoever looks something up by a name knows
//! nothing of plugins, and the call it happens in knows whose it is.

use super::content;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeSet;

thread_local!(static ASKS: Cell<&'static str> = const { Cell::new("") });

/// A plugin's id, to be named with each of its calls. (There are few, and one that starts anew has the same.)
pub fn whose(id: &str) -> &'static str {
    static ALL: parking_lot::Mutex<BTreeSet<&'static str>> = parking_lot::Mutex::new(BTreeSet::new());
    let mut all = ALL.lock();
    if let Some(known) = all.get(id) {
        return known;
    }
    let new: &'static str = Box::leak(id.into());
    all.insert(new);
    new
}

/// From now on it is this plugin that asks, or none (`""`). Gives back who did: one plugin's call can be inside of another's.
pub fn asks(who: &'static str) -> &'static str {
    ASKS.replace(who)
}

/// The whole name of what the plugin that asks calls `name`: `name` itself unless `there` finds only the plugin's own
/// thing. What is behind it (`ruby_ore[lit=true]`) stays there.
pub fn own<'a>(name: &'a str, there: impl Fn(&str) -> bool) -> Cow<'a, str> {
    let who = ASKS.get();
    let bare = name.split(['[', '{']).next().unwrap_or_default().trim_end();
    if who.is_empty() || bare.is_empty() || bare.contains([':', '#']) || there(bare) {
        return Cow::Borrowed(name);
    }
    let whole = format!("{who}:{name}");
    match there(&whole[..who.len() + 1 + bare.len()]) {
        true => Cow::Owned(whole),
        false => Cow::Borrowed(name),
    }
}

pub fn item(name: &str) -> Cow<'_, str> {
    own(name, |n| match n.contains(':') {
        true => content::get().is_some_and(|c| c.item(n).is_some()),
        false => crate::data::items::item_id(n).is_some(),
    })
}

/// A block, in this state or that.
pub fn block(name: &str) -> Cow<'_, str> {
    own(name, |n| crate::data::blocks::registry().block(n).is_some())
}

pub fn template(name: &str) -> Cow<'_, str> {
    own(name, |n| crate::world::worldgen::structure::template::find(n).is_some())
}

pub fn mob(kind: &str) -> Cow<'_, str> {
    own(kind, |n| crate::game::mob::own::named(n).is_some())
}

pub fn particle(name: &str) -> Cow<'_, str> {
    own(name, |n| match n.contains(':') {
        true => content::get().is_some_and(|c| c.particle(n).is_some()),
        false => crate::game::particle::by_name(&format!("minecraft:{n}")).is_some(),
    })
}

pub fn sound(name: &str) -> Cow<'_, str> {
    own(name, |n| match n.contains(':') {
        true => content::get().is_some_and(|c| c.sound(n).is_some()),
        false => crate::game::wire::sound_id(n).is_some(),
    })
}

pub fn loot_table(name: &str) -> Cow<'_, str> {
    own(name, |n| crate::game::loot::exists("loot_table", n))
}

pub fn enchantment(name: &str) -> Cow<'_, str> {
    own(name, |n| crate::game::enchant::by_key(n).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_name_is_the_plugins_own_thing_if_the_game_has_none_of_it() {
        let there = |n: &str| ["stone", "gems:ruby", "gems:stone", "other:lamp"].contains(&n);
        let before = asks(whose("gems"));
        assert_eq!(own("ruby", there), "gems:ruby");
        assert_eq!(own("ruby[lit=true]", there), "gems:ruby[lit=true]");
        assert_eq!(own("ruby{a:1}", there), "gems:ruby{a:1}");
        for same in ["stone", "stone[a=b]", "gems:ruby", "minecraft:ruby", "lamp", "", "#ruby", "[a]", ":", "ruby:", "é"] {
            assert_eq!(own(same, there), same);
        }
        // Nobody's names are anybody's.
        assert_eq!(asks(before), "gems");
        assert_eq!(own("ruby", there), "ruby");
        assert!(std::ptr::eq(whose("gems"), whose("gems")));
    }
}
