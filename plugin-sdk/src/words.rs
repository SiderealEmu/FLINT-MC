//! Words in braces that stand for something: `Hello {player}, you have {bank.balance}!`.
//!
//! An owner who writes a text in your plugin's settings can name what is to stand there: the
//! game's own words (`{player.health}`, `{server.online}`) and those of every plugin that is
//! there. `/plugins words` lists them. Whoever shows the text fills it in with [`fill_in`]:
//!
//! ```ignore
//! let line = words::fill_in(self, &settings::text("greeting"), Some(&player));
//! ```
//!
//! And a plugin that knows something others may want to show has words of its own:
//!
//! <!-- code: impl Shown { fn coins(&self, who: &Player) -> i64 { any() } } -->
//! ```ignore
//! fn enable() -> Result<Self, String> {
//!     words::register("bank.balance", "how many coins they have")?;
//!     Ok(Self::default())
//! }
//!
//! fn on_word(&mut self, word: String, detail: String, about: Option<Player>) -> Option<String> {
//!     match word.as_str() {
//!         "bank.balance" => Some(self.coins(&about?).to_string()),
//!         _ => None,
//!     }
//! }
//! ```
//!
//! `{bank.richest:3}` tells the word more (`detail` is `3`), and `{bank.balance|no}` says what to
//! put there if there is nothing to say, or no such word. Fill in only what an owner or a plugin
//! wrote, never what a player typed: a player could ask about others that way.

use crate::{Player, Plugin, WordSpec, server};
use std::cell::RefCell;
use std::collections::BTreeSet;

thread_local! {
    /// The words this plugin has something to say for.
    static OWN: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

/// Have [`Plugin::on_word`] asked for a word: its name (the plugin's id, a dot, then a name) and
/// what stands there then, for owners who look for words.
pub fn register(name: &str, description: &str) -> Result<(), String> {
    server::register_word(&WordSpec { name: name.into(), description: description.into() })?;
    OWN.with_borrow_mut(|own| own.insert(name.into()));
    Ok(())
}

/// Fill in the words of a text: the game's, other plugins' and this one's own. `about`: the player
/// it is about, if any. Words nobody knows stay as they are.
pub fn fill_in(plugin: &mut (impl Plugin + ?Sized), text: &str, about: Option<&Player>) -> String {
    let own = OWN.with_borrow(Clone::clone);
    let mine = |name: &str, detail: &str| own.contains(name).then(|| plugin.on_word(name.into(), detail.into(), about.cloned()));
    fill(text, mine, |rest| server::fill_in(rest, about.map(|p| p.id)))
}

/// Put `mine` in where it knows the word, and have `others` fill in what is between those.
fn fill(text: &str, mut mine: impl FnMut(&str, &str) -> Option<Option<String>>, others: impl Fn(&str) -> String) -> String {
    let others = |rest: &str| if rest.contains('{') { others(rest) } else { rest.into() };
    let mut out = String::with_capacity(text.len());
    let (mut done, mut at) = (0, 0);
    while let Some(from) = text[at..].find('{').map(|i| at + i) {
        at = from + 1;
        // (The last brace before the end is where a word may begin.)
        let Some(end) = text[at..].find(['{', '}']).map(|i| at + i).filter(|&i| text[i..].starts_with('}')) else { continue };
        let (inside, otherwise) = text[at..end].split_once('|').unwrap_or((&text[at..end], ""));
        let (name, detail) = inside.split_once(':').unwrap_or((inside, ""));
        if let Some(said) = mine(name, detail) {
            out += &others(&text[done..from]);
            out += said.as_deref().unwrap_or(otherwise);
            done = end + 1;
        }
        at = end + 1;
    }
    out + &others(&text[done..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_words_and_those_of_others() {
        let mine = |name: &str, detail: &str| match name {
            "bank.balance" => Some(Some("30".into())),
            "bank.richest" => Some((detail == "1").then(|| "{player}".into())),
            _ => None,
        };
        let say = |text: &str| fill(text, mine, |rest| rest.replace("{player}", "Steve"));
        assert_eq!(say("{player}: {bank.balance} coins"), "Steve: 30 coins");
        // What a word stands for has no words in it.
        assert_eq!(say("{bank.richest:1}, {bank.richest:2|nobody}, {bank.richest}."), "{player}, nobody, .");
        assert_eq!(say("{{bank.balance}} {bank.other} { {bank.balance"), "{30} {bank.other} { {bank.balance");
        assert_eq!(say("ä{bank.balance}ö{}"), "ä30ö{}");
    }
}
