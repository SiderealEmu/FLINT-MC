//! What the companion mod is told of plugins: their blocks and shapes, how they want the world to
//! look, and how players' bodies may move. It hears of it while a player joins, and again after a live
//! update, of what is another one now: every chunk is sent again then as well, so a block that has
//! come, gone or changed is at once what the new version says it is. (A plain client drops all of it
//! unread.)

use super::*;
use crate::plugin::{own_body, player_moves};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// What a client was told, by channel (a number for each: `tags_told`).
pub(super) type Told = BTreeMap<String, u64>;

/// What there is to say now: a channel, what is said on it, and what takes back what was said on
/// it before when there is nothing to say any more.
type Word = (&'static str, Option<Vec<u8>>, Option<Vec<u8>>);

/// In the order in which the mod wants to hear it.
fn words() -> [Word; 5] {
    let content = content::get();
    let own_body = content.is_some_and(|c| c.own_body);
    [
        (plugin_blocks::COMPANION_TABLE, plugin_blocks::companion_table(), Some(plugin_blocks::no_blocks())),
        // (The mod forgets the shapes with the blocks: `again`.)
        (plugin_blocks::COMPANION_SHAPES, plugin_blocks::companion_shapes(), None),
        // (The mod puts the player's own look back when they leave, and not before.)
        (crate::plugin::pack_files::LOOK_CHANNEL, content.and_then(|c| c.look_payload()), None),
        (player_moves::CHANNEL, content.and_then(|c| player_moves::payload(c.moves())), Some(player_moves::no_moves())),
        (own_body::CHANNEL, own_body.then(|| own_body::payload(true)), Some(own_body::payload(false))),
    ]
}

/// The custom payloads with all of it, for who joins.
pub fn told_mods() -> Vec<Vec<u8>> {
    words().into_iter().filter_map(|(_, said, _)| said).collect()
}

fn told(words: &[Word]) -> Told {
    words.iter().filter_map(|(channel, said, _)| Some((channel.to_string(), tags_told(said.as_ref()?)))).collect()
}

/// What this process tells, for the next one (`Record`).
pub(super) fn here() -> &'static Told {
    static TOLD: OnceLock<Told> = OnceLock::new();
    TOLD.get_or_init(|| told(&words()))
}

/// What to say to a client that was told `before`.
fn again(before: &Told, words: [Word; 5]) -> Vec<(&'static str, Vec<u8>)> {
    let now = told(&words);
    let differs = |channel: &str| before.get(channel) != now.get(channel);
    let blocks = [plugin_blocks::COMPANION_TABLE, plugin_blocks::COMPANION_SHAPES];
    let other_blocks = blocks.iter().any(|c| differs(c));
    words
        .into_iter()
        .filter(|(channel, ..)| if blocks.contains(channel) { other_blocks } else { differs(channel) })
        .filter_map(|(channel, said, nothing)| Some((channel, said.or(nothing)?)))
        .collect()
}

/// What takes back what a client was told `before` and nothing is said of now. (All else is told
/// whoever joins.)
pub(super) fn taken_back(before: &Told) -> Vec<Vec<u8>> {
    words().into_iter().filter(|(channel, said, _)| said.is_none() && before.contains_key(*channel)).filter_map(|w| w.2).collect()
}

impl Play {
    /// The game hears which channels the mods of a client listen to that was in a game before
    /// this one: it starts anew, and a client says this only once.
    pub(super) fn mods_listen(&self) {
        if !self.mod_channels.is_empty() {
            self.game.send(ToGame::FromMod { id: self.id, channel: mods::REGISTER.into(), data: mods::list(&self.mod_channels) });
        }
    }

    /// Tell a client that a live update brought here what is not as the older process told it.
    pub(super) fn tell_mod_again(&mut self, before: &Told) {
        for (channel, said) in again(before, words()) {
            // The mod says again what it can read of it; until then it is taken for a plain client.
            match channel {
                plugin_blocks::COMPANION_TABLE => self.companion = 0,
                player_moves::CHANNEL => self.animates = false,
                _ => {}
            }
            self.c.send(cb::CUSTOM_PAYLOAD, |b| b.bytes(&said));
        }
    }

    /// Whether what a client says is the mod's answer, which is taken in then.
    pub(super) fn mod_answers(&mut self, data: &[u8]) -> bool {
        let table = plugin_blocks::companion_hello(data);
        let animates = player_moves::answers(data);
        self.companion = table.unwrap_or(self.companion);
        self.animates |= animates;
        if table.is_some() || animates {
            self.reg.has_mod(true);
        }
        table.is_some() || animates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words a mod got for some plugins, as `again` takes them.
    fn with(blocks: Option<&[u8]>, shapes: Option<&[u8]>, look: Option<&[u8]>, moves: Option<&[u8]>) -> [Word; 5] {
        let none = words();
        let mut said = [blocks, shapes, look, moves, None].into_iter();
        none.map(|(channel, _, nothing)| (channel, said.next().unwrap().map(|b| b.to_vec()), nothing))
    }

    #[test]
    fn a_mod_hears_again_only_of_what_changed() {
        let before = with(Some(b"blocks"), Some(b"shapes"), Some(b"look"), None);
        let was = told(&before);
        let channels = |new: [Word; 5]| again(&was, new).into_iter().map(|w| w.0).collect::<Vec<_>>();
        assert!(channels(before).is_empty());
        // The mod forgets the shapes with the blocks, so they come together.
        let (table, shapes) = (plugin_blocks::COMPANION_TABLE, plugin_blocks::COMPANION_SHAPES);
        assert_eq!(channels(with(Some(b"others"), Some(b"shapes"), Some(b"look"), None)), [table, shapes]);
        assert_eq!(channels(with(Some(b"blocks"), Some(b"others"), Some(b"look"), None)), [table, shapes]);
        assert_eq!(channels(with(Some(b"blocks"), None, Some(b"look"), None)), [table]);
        assert_eq!(
            channels(with(Some(b"blocks"), Some(b"shapes"), Some(b"other"), Some(b"moves"))),
            [crate::plugin::pack_files::LOOK_CHANNEL, player_moves::CHANNEL]
        );
        // What is gone is taken back.
        let gone = again(&was, with(None, None, None, None));
        assert_eq!(gone, [(table, plugin_blocks::no_blocks())]);
        let mut r = Reader::new(&gone[0].1);
        assert_eq!((r.str(64).unwrap(), r.var().unwrap(), r.var().unwrap(), r.rest().len()), (table, 1, 0, 0));
        // Nothing said, nothing to take back.
        assert!(again(&Told::default(), with(None, None, None, None)).is_empty());
    }

    #[test]
    fn what_takes_back_moves_is_one_the_mod_answers() {
        let none = player_moves::no_moves();
        let mut r = Reader::new(&none);
        assert_eq!((r.str(64).unwrap(), r.var().unwrap(), r.var().unwrap(), r.rest().len()), (player_moves::CHANNEL, 1, 0, 0));
    }
}
