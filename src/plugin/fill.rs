//! Words in braces that stand for something else: `Hello {player}, you have {bank.balance}`.
//!
//! Whoever writes a text (an owner in a plugin's settings, a plugin) names what is to stand there,
//! and does not need to know who finds it out: the game itself (`Sim::plug_word`) or the plugin
//! whose word it is (`Runtime::fill_in`).
//!
//! - `{name}`, or `{name:more}` for a word that wants to know something, such as which list;
//! - `{name|otherwise}` for what stands there if there is nothing to say, or nobody knows the word.
//!
//! What is no such word stays as it is, and so does one that nobody knows.

/// So many words of a text are filled in at the most.
const MOST: usize = 256;
/// And a text does not get longer than that by it.
const LONGEST: usize = 1 << 20;

/// What there is to say for a word.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// Nobody knows the word.
    Unknown,
    /// It is known, but there is nothing to say (who is not on a team has no team's name).
    Nothing,
    Is(String),
}

impl From<Option<String>> for Said {
    fn from(s: Option<String>) -> Said {
        s.map_or(Said::Nothing, Said::Is)
    }
}

/// Whether this is a name of a word: parts of lowercase letters, digits, `-` and `_`, with dots between.
pub fn valid(name: &str) -> bool {
    let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    name.len() <= 128 && name.split('.').all(part)
}

/// The text with its words filled in by `what`, which gets a word's name and what is behind the colon.
pub fn fill(text: &str, mut what: impl FnMut(&str, &str) -> Said) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut n = 0;
    while let Some(from) = rest.find('{') {
        out.push_str(&rest[..from]);
        rest = &rest[from..];
        let end = rest.find('}').filter(|_| n < MOST && out.len() < LONGEST);
        // (The last brace before the end is where a word may begin.)
        let word = end.and_then(|end| {
            let (inside, otherwise) = rest[1..end].split_once('|').map_or((&rest[1..end], None), |(a, b)| (a, Some(b)));
            let (name, more) = inside.split_once(':').unwrap_or((inside, ""));
            valid(name).then_some((end, name, more, otherwise))
        });
        let Some((end, name, more, otherwise)) = word else {
            out.push('{');
            rest = &rest[1..];
            continue;
        };
        n += 1;
        match (what(name, more), otherwise) {
            (Said::Is(s), _) => out.push_str(&s),
            (_, Some(o)) => out.push_str(o),
            (Said::Nothing, None) => {}
            (Said::Unknown, None) => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_filled_in() {
        let say = |text: &str| {
            fill(text, |name, more| match name {
                "player" => Said::Is("Steve".into()),
                "bank.balance" => Said::Is(format!("30{more}")),
                "team" => Said::Nothing,
                _ => Said::Unknown,
            })
        };
        assert_eq!(say("Hello {player}, you have {bank.balance: coins}!"), "Hello Steve, you have 30 coins!");
        assert_eq!(say("{team}|{team|no team}|{team|}|{player|nobody}"), "|no team||Steve");
        assert_eq!(say("{shop.sales} {shop.sales|0} {shop.sales:a:b|none}"), "{shop.sales} 0 none");
        // What is no word: JSON, code, a brace that nothing closes.
        for same in ["{\"text\":\"hi\"}", "{Item:{id:\"stone\"}", "{ player }", "{}", "{Player}", "{a..b}", "a { b", "}{", "{player", "ä{ö}ü"] {
            assert_eq!(say(same), same);
        }
        assert_eq!(say("{{player}}"), "{Steve}");
        // No words come out of words.
        assert_eq!(fill("{a}", |_, _| Said::Is("{a}".into())), "{a}");
        let many = "{player}".repeat(300);
        assert_eq!(say(&many), format!("{}{}", "Steve".repeat(256), "{player}".repeat(44)));
    }

    #[test]
    fn names_of_words() {
        assert!(["player", "bank.balance", "a-b.c_d.e9"].iter().all(|w| valid(w)));
        assert!(["", ".", "a.", ".a", "A", "a b", "a:b"].iter().all(|w| !valid(w)));
    }
}
