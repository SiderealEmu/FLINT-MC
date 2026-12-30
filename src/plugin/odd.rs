//! What is wrong with something a plugin said, though nothing comes of it but that it does not work: it stands in the
//! log once. Whoever finds it knows nothing of plugins, and the call it happens in knows whose it is.

use std::cell::RefCell;
use std::collections::HashSet;

/// A plugin is told of so many different ones.
const MOST: usize = 100;
/// So many in one call.
const AT_ONCE: usize = 20;

#[derive(Default)]
struct Now {
    /// Calls into plugins under way, one inside the other.
    calls: usize,
    said: Vec<String>,
    /// What was found outside of any call.
    nobodys: Told,
}

thread_local!(static NOW: RefCell<Now> = RefCell::default());

/// What one plugin was told already.
#[derive(Default)]
pub struct Told(HashSet<String>);

impl Told {
    fn tell(&mut self, whose: &str, all: Vec<String>) {
        for one in all {
            if self.0.len() < MOST && !self.0.contains(&one) {
                log::warn!("[{whose}] {one}");
                self.0.insert(one);
            }
        }
    }
}

pub fn say(what: String) {
    NOW.with_borrow_mut(|n| {
        if n.said.len() < AT_ONCE {
            n.said.push(what);
        }
    });
}

/// Looks at what a plugin has players read by the call `call`: colours as others write them (`&a`), and what JavaScript
/// makes of a player in a text.
pub fn in_texts<'a>(call: &str, texts: impl IntoIterator<Item = &'a str>) {
    for text in texts {
        if let Some(code) = foreign_colour(text) {
            say(format!("{call}: &{code} is no colour in a text, but §{code} is one"));
        }
        if text.contains("[object Object]") {
            say(format!("{call}: a text has \"[object Object]\" in it: something went into it that is no text (a player's name is `player.name`)"));
        }
    }
}

/// The `a` of `&aHello` or of `Coins: &a5`, if nothing says that it is anything else (`Q&A`, `&amp;`, `R &b`).
fn foreign_colour(text: &str) -> Option<String> {
    text.match_indices('&').find_map(|(at, _)| {
        let mut rest = text[at + 1..].chars();
        if let Some(rgb) = crate::text::take_exact(&mut rest) {
            return Some(format!("#{rgb:06x}"));
        }
        let code = rest.next().filter(|c| matches!(c, '0'..='9' | 'a'..='f' | 'k'..='o' | 'r'))?;
        let starts = text[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || "[(<>".contains(c));
        let word = rest.as_str().trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        (starts && !word.starts_with(';') && rest.next().is_some_and(|c| !c.is_whitespace())).then(|| code.to_string())
    })
}

/// A call into a plugin begins. What comes back is for [`ends`].
pub fn begins() -> Vec<String> {
    NOW.with_borrow_mut(|n| {
        let before = std::mem::take(&mut n.said);
        n.calls += 1;
        if n.calls > 1 || before.is_empty() {
            return before;
        }
        n.nobodys.tell("a plugin", before);
        Vec::new()
    })
}

pub fn ends(before: Vec<String>, told: &mut Told, plugin: &str) {
    let said = NOW.with_borrow_mut(|n| {
        n.calls -= 1;
        std::mem::replace(&mut n.said, before)
    });
    told.tell(plugin, said);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_as_others_write_them() {
        for (text, code) in [
            ("&aYou can fly", Some("a")),
            ("Coins: &65", Some("6")),
            ("[&cMod] Ann", Some("c")),
            ("&l&aHi", Some("l")),
            ("&é &", None),
            ("Q&a", None),
            ("R &b", None),
            ("&amp; &lt;b&gt;", None),
            ("https://a.example/?a=1&b=2", None),
            ("§aHi & bye", None),
            ("&#ff8800Gold", Some("#ff8800")),
            ("&#ff88 no", None),
        ] {
            assert_eq!(foreign_colour(text).as_deref(), code, "{text}");
        }
        let before = begins();
        in_texts("send-message", ["fine", "&aHi", "[object Object] left"]);
        assert_eq!(NOW.with_borrow_mut(|n| std::mem::take(&mut n.said)).len(), 2);
        ends(before, &mut Told::default(), "a");
    }

    #[test]
    fn each_plugin_hears_of_its_own_once() {
        let [mut a, mut b] = [Told::default(), Told::default()];
        let outer = begins();
        say("one".into());
        let inner = begins();
        say("two".into());
        ends(inner, &mut b, "b");
        say("three".into());
        say("one".into());
        ends(outer, &mut a, "a");
        let all = |t: &Told| {
            let mut all: Vec<_> = t.0.iter().cloned().collect();
            all.sort();
            all
        };
        assert_eq!((all(&a), all(&b)), (vec!["one".to_string(), "three".into()], vec!["two".into()]));
        say("late".into());
        let next = begins();
        ends(next, &mut a, "a");
        assert_eq!(a.0.len(), 2);
        NOW.with_borrow(|n| assert_eq!((n.calls, n.said.len(), all(&n.nobodys)), (0, 0, vec!["late".to_string()])));
    }
}
