//! The languages players speak, and what things are called in them (plugin API 0.78).

use super::*;
use crate::game::player::PlayedOn;
use crate::plugin::{Named, content};
use crate::text::{Text, lang};

impl Sim {
    /// A player's game says which language it has: before they join, and when they choose
    /// another one.
    pub(super) fn speaks(&mut self, uuid: Uuid, language: String) {
        // Plugins may soon want the game's words in it.
        if self.plugins.running() {
            crate::vanilla::languages::soon(&language);
        }
        // (One who is here already may just as well be coming back on another connection:
        // `tongue` finds it with them.)
        match self.players.all_mut().find(|p| p.snap.uuid == uuid) {
            Some(p) => {
                p.language = language;
                let id = p.snap.id;
                self.tell_server_menu(id);
            }
            None => {
                self.tongues.insert(uuid, language);
            }
        }
    }

    /// The same for what they play with.
    pub(super) fn plays_on(&mut self, uuid: Uuid, game: Arc<PlayedOn>) {
        match self.players.all_mut().find(|p| p.snap.uuid == uuid) {
            Some(p) => p.played_on = game,
            None => drop(self.games.insert(uuid, game)),
        }
    }

    /// What somebody who joins now plays with.
    pub(super) fn game_of(&mut self, uuid: Uuid) -> Arc<PlayedOn> {
        let here = || self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.played_on.clone());
        self.games.remove(&uuid).or_else(here).unwrap_or_default()
    }

    /// The language of somebody who joins now.
    pub(super) fn tongue(&mut self, uuid: Uuid) -> String {
        let here = || self.players.all().find(|p| p.snap.uuid == uuid).map(|p| p.language.clone());
        here().or_else(|| self.tongues.remove(&uuid)).unwrap_or_else(|| "en_us".into())
    }
}

/// `deep_cave` as a name: `Deep Cave`.
fn spelled(name: &str) -> String {
    let words = name.split(['_', '/', '.', '-']).filter(|w| !w.is_empty());
    let one = |w: &str| {
        let mut letters = w.chars();
        letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
    };
    words.map(one).collect::<Vec<_>>().join(" ")
}

/// What something is called, for every language.
pub(super) fn name_of(what: Named, id: &str) -> Text {
    let id = id.split('[').next().unwrap_or(id).trim();
    let (space, name) = id.split_once(':').unwrap_or(("minecraft", id));
    let tidy = spelled(name);
    let vanilla = space == "minecraft";
    let known = |key: String| if lang().contains_key(&key) { Text::key_or(&key, &tidy) } else { Text::plain(tidy.as_str()) };
    let own = content::get().filter(|_| !vanilla);
    match what {
        Named::Item => match crate::data::items::item_id(name).filter(|_| vanilla) {
            Some(i) => known(super::commands::select::item_key(i)),
            None => own.and_then(|c| Some(super::commands::select::item_name(&c.stack(c.item(id)?, 1)))).unwrap_or_else(|| Text::plain(tidy)),
        },
        Named::Block if vanilla => {
            // What hangs on a wall is called as what stands.
            let key = |n: &str| format!("block.minecraft.{n}");
            let standing = name.replace("_wall_", "_").replace("wall_", "");
            let is = [standing.as_str(), name].into_iter().find(|n| lang().contains_key(&key(n)));
            known(key(is.unwrap_or(name)))
        }
        Named::Block => own.and_then(|c| Some((c, c.block(id)?))).map_or_else(|| Text::plain(tidy.as_str()), |(c, b)| c.names.shown("block", id, &b.display)),
        Named::Entity => match own.and_then(|c| Some((c, c.mob(id)?))) {
            Some((c, m)) => c.names.shown("entity", id, &m.display),
            None => known(format!("entity.{space}.{name}")),
        },
        // (A data pack's or a plugin's says itself what it is called.)
        Named::Enchantment => match crate::game::enchant::by_key(id) {
            Some(e) => e.name(),
            None => Text::plain(tidy),
        },
        Named::Effect => known(format!("effect.{space}.{name}")),
        Named::Biome => known(format!("biome.{space}.{name}")),
        Named::Attribute => known(format!("attribute.name.{name}")),
    }
}
