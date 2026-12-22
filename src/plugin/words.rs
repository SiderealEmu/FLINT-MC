//! Words in the chat that can be clicked on, name tags and the server list entry (plugin API
//! 0.45): what may be in them, and how the two editions are told.
//!
//! Everything is checked here, because a client does not forgive: Java leaves the server over
//! one letter in a link that no web address may hold.

use super::{Click, MessagePart, NameTag, ServerList, TextColour};
use crate::game::Listing;
use crate::text::{COLORS, Text};

const MAX_PARTS: usize = 64;
const MAX_TEXT: usize = 8192;
const MAX_HOVER: usize = 2048;
const MAX_COMMAND: usize = 256;
const MAX_URL: usize = 2048;
const MAX_COPY: usize = 4096;
const MAX_TAG: usize = 128;
/// The status answer as a whole has to fit into 32,767 characters.
const MAX_ICON: usize = 18_000;
const MAX_LINES: usize = 32;
const MAX_LISTING: usize = 4096;

fn length(what: &str, text: &str, most: usize) -> Result<(), String> {
    let n = text.chars().count();
    if n > most { Err(format!("{what} is at most {most} characters long, not {n}")) } else { Ok(()) }
}

/// What is wrong with the pieces of a message.
pub fn check(parts: &[MessagePart]) -> Result<(), String> {
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Err(format!("a message has 1 to {MAX_PARTS} pieces, not {}", parts.len()));
    }
    let n: usize = parts.iter().map(|p| p.text.chars().count()).sum();
    if n > MAX_TEXT {
        return Err(format!("a message is at most {MAX_TEXT} characters long, not {n}"));
    }
    for p in parts {
        if let Some(h) = &p.hover {
            length("what shows at the mouse", h, MAX_HOVER)?;
        }
        match &p.click {
            None => {}
            Some(Click::RunCommand(c)) if command(c).is_empty() => return Err("the command to run is empty".into()),
            Some(Click::RunCommand(c) | Click::SuggestCommand(c)) => {
                length("a command", c, MAX_COMMAND)?;
                if let Some(c) = c.chars().find(|&c| c == '§' || c.is_control()) {
                    return Err(format!("a command to click on cannot hold {c:?}"));
                }
            }
            Some(Click::OpenUrl(u)) => check_url(u)?,
            Some(Click::Copy(c)) => length("what is copied", c, MAX_COPY)?,
        }
    }
    Ok(())
}

/// A command without the slash in front.
fn command(c: &str) -> &str {
    let c = c.trim();
    c.strip_prefix('/').unwrap_or(c)
}

/// An address Java's `URI` takes (it is stricter than any browser), with a host.
fn check_url(url: &str) -> Result<(), String> {
    let bad = |why: &str| Err(format!("{url:?} is not a web address to click on: {why}"));
    if url.len() > MAX_URL {
        return Err(format!("a web address is at most {MAX_URL} characters long, not {}", url.len()));
    }
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return bad("it does not start with https:// or http://");
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(end);
    let (name, port) = host.split_once(':').map_or((host, None), |(n, p)| (n, Some(p)));
    let label = |l: &str| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !name.split('.').all(label) {
        return bad("the name of its server is not one");
    }
    if port.is_some_and(|p| p.is_empty() || p.parse::<u16>().is_err()) {
        return bad("its port is not a number");
    }
    let bytes = tail.as_bytes();
    let mut fragment = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'%' if bytes.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) => {}
            b'%' => return bad("a % is written %25 there"),
            b'#' if !fragment => fragment = true,
            _ if b.is_ascii_alphanumeric() || b"-._~:/?@!$&'()*+,;=".contains(&b) => {}
            _ => {
                let c = tail[..].char_indices().find(|(j, _)| *j == i).map_or('?', |(_, c)| c);
                return bad(&format!("{c:?} has to be written with % and numbers there"));
            }
        }
    }
    Ok(())
}

/// The message as Java's chat has it.
pub fn java(parts: &[MessagePart]) -> Text {
    parts.iter().fold(Text::empty(), |all, p| {
        let mut t = Text::plain(p.text.as_str());
        if let Some(h) = &p.hover {
            t = t.hover(Text::plain(h.as_str()));
        }
        t = match &p.click {
            None => t,
            Some(Click::RunCommand(c)) => t.run_on_click(&format!("/{}", command(c))),
            Some(Click::SuggestCommand(c)) => t.suggest(c),
            Some(Click::OpenUrl(u)) => t.open_url(u),
            Some(Click::Copy(c)) => t.copy_on_click(c),
        };
        all.append(t)
    })
}

/// The same for a chat that only shows text (Bedrock's, the console's): what a click would do
/// stands behind the words, unless they say it themselves.
pub fn plain(parts: &[MessagePart]) -> String {
    let mut out = String::new();
    for p in parts {
        if out.contains('§') && !out.ends_with("§r") {
            out.push_str("§r");
        }
        out.push_str(&p.text);
        let said = |s: &str| p.text.contains(s);
        let more = match &p.click {
            Some(Click::RunCommand(c)) if !said(&format!("/{}", command(c))) => format!("/{}", command(c)),
            Some(Click::SuggestCommand(c)) if !said(c.trim()) => c.trim().to_string(),
            Some(Click::OpenUrl(u)) if !said(u) => u.clone(),
            Some(Click::Copy(c)) if !said(c) => c.clone(),
            _ => continue,
        };
        out.push_str(&format!("§r §7({more})§r"));
    }
    out
}

/// What is wrong with a name tag.
pub fn check_tag(t: &NameTag) -> Result<(), String> {
    for (what, text) in [("what stands before a name", &t.prefix), ("what stands behind a name", &t.suffix)] {
        length(what, text, MAX_TAG)?;
        if text.chars().any(char::is_control) {
            return Err(format!("{what} is one line of plain text"));
        }
    }
    Ok(())
}

/// Whether an objective or a team can have this name, and be shown as these texts.
pub fn check_board(what: &str, name: &str, texts: &[&str]) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-.+".contains(&c)) {
        return Err(format!("\"{name}\" is no name for {what}: up to 64 of a to z, A to Z, 0 to 9, _, -, . and +"));
    }
    for text in texts {
        length("what is shown of it", text, MAX_TAG)?;
        if text.chars().any(char::is_control) {
            return Err("what is shown of it is one line of plain text".into());
        }
    }
    Ok(())
}

/// Whether somebody of this name can have scores and be on a team.
pub fn check_holder(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("nobody with a score is called \"{name}\": it is one word"));
    }
    length("a name", name, MAX_TAG)
}

impl TextColour {
    const ALL: [TextColour; 16] = {
        use TextColour::*;
        [Black, DarkBlue, DarkGreen, DarkAqua, DarkRed, DarkPurple, Gold, Gray, DarkGray, Blue, Green, Aqua, Red, LightPurple, Yellow, White]
    };

    /// The colour's number, 0 to 15 (`text::COLORS`, a team's colour).
    pub fn number(self) -> u8 {
        Self::ALL.iter().position(|&c| c == self).expect("all of them") as u8
    }

    /// The colour with this number.
    pub fn of(number: u8) -> Option<TextColour> {
        Self::ALL.get(number as usize).copied()
    }
}

/// A name with what stands around it, in `§` codes, for clients that are told the whole.
pub fn dressed(name: &str, prefix: &str, suffix: &str, colour: Option<u8>) -> String {
    let c = colour.and_then(|c| COLORS.get(c as usize)).map_or(String::new(), |c| format!("§{}", c.1));
    let part = |s: &str| if s.is_empty() { String::new() } else { format!("{c}{s}§r") };
    format!("{}{}{}", part(prefix), if c.is_empty() { name.to_string() } else { format!("{c}{name}§r") }, part(suffix))
}

/// The server list entry, checked.
pub fn listing(e: ServerList) -> Result<Listing, String> {
    use base64::Engine;
    let mut n = 0;
    for text in e.motd.iter().chain(&e.hover) {
        n += text.chars().count();
    }
    if n > MAX_LISTING || e.hover.len() > MAX_LINES {
        return Err(format!("the server list takes at most {MAX_LINES} lines at the mouse and {MAX_LISTING} characters in all"));
    }
    if e.motd.as_ref().is_some_and(|m| m.lines().count() > 2) {
        return Err("the text in the server list is at most two lines long".into());
    }
    if let Some(png) = &e.icon {
        if super::content::png_size(png) != Some((64, 64)) {
            return Err("the picture in the server list is a PNG of 64 by 64 pixels".into());
        }
        if png.len() > MAX_ICON {
            return Err(format!("the picture in the server list is at most {MAX_ICON} bytes, not {}", png.len()));
        }
    }
    let number = |n: Option<u32>| n.map(|n| n.min(i32::MAX as u32));
    Ok(Listing {
        motd: e.motd.map(Into::into),
        online: number(e.online),
        max_players: number(e.max_players),
        hover: e.hover.into_iter().map(Into::into).collect(),
        icon: e.icon.map(|png| base64::engine::general_purpose::STANDARD.encode(png)),
    })
}

/// Whether what a plugin calls so ("a world") can have this name: it is also the name of a file or
/// folder, on Windows too.
pub fn check_file_name(name: &str, what: &str) -> Result<(), String> {
    let device = |n: &str| {
        ["con", "prn", "aux", "nul"].contains(&n) || (n.len() == 4 && (n.starts_with("com") || n.starts_with("lpt")) && n.as_bytes()[3].is_ascii_digit())
    };
    if name.is_empty() || name.len() > 64 || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-') {
        return Err(format!("\"{name}\" is no name for {what}: up to 64 of a to z, 0 to 9, _ and -"));
    }
    if device(name) {
        return Err(format!("\"{name}\" is no name for {what}: Windows keeps it for itself"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str, click: Option<Click>) -> MessagePart {
        MessagePart { text: text.into(), hover: None, click }
    }

    #[test]
    fn links_are_ones_java_takes() {
        for good in [
            "https://example.org",
            "http://example.org:8080/",
            "https://example.org/a_b/c.html?x=1&y=%20#part",
            "https://xn--bcher-kva.example/~me/(x)",
            "http://127.0.0.1:8123/",
            "https://localhost",
        ] {
            assert_eq!(check_url(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "example.org",
            "ftp://example.org/",
            "https://",
            "https:///x",
            "https://exa mple.org",
            "https://example.org/a b",
            "https://example.org/50%",
            "https://example.org/%zz",
            "https://example.org/#a#b",
            "https://example.org/<x>",
            "https://example.org/[1]",
            "https://example.org/ü",
            "https://bücher.example/",
            "https://example.org:port/",
            "https://example.org:99999/",
            "https://me@example.org/",
            "https://example..org/",
            "javascript:alert(1)",
            "https://example.org/\n",
            "https://example.org/§c",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        assert!(check_url(&format!("https://example.org/{}", "a".repeat(3000))).is_err());
        assert_eq!(
            check_url("https://example.org/ü").unwrap_err(),
            "\"https://example.org/ü\" is not a web address to click on: 'ü' has to be written with % and numbers there"
        );
    }

    #[test]
    fn a_message_of_pieces_is_checked() {
        let run = |c: &str| check(&[part("x", Some(Click::RunCommand(c.into())))]);
        assert_eq!(run("/trade accept"), Ok(()));
        assert_eq!(run("/").unwrap_err(), "the command to run is empty");
        assert_eq!(run("say §cHi").unwrap_err(), "a command to click on cannot hold '§'");
        assert_eq!(run("say a\nb").unwrap_err(), "a command to click on cannot hold '\\n'");
        assert_eq!(run(&"a".repeat(257)).unwrap_err(), "a command is at most 256 characters long, not 257");
        assert_eq!(check(&[]).unwrap_err(), "a message has 1 to 64 pieces, not 0");
        assert!(check(&vec![part("x", None); 65]).is_err());
        assert!(check(&[part(&"x".repeat(8193), None)]).is_err());
        assert_eq!(check(&[part("", Some(Click::SuggestCommand(String::new())))]), Ok(()));
    }

    #[test]
    fn a_chat_that_cannot_be_clicked_says_what_a_click_would_do() {
        let parts = [
            part("§6Ada§f wants to trade: ", None),
            part("§a[Yes]", Some(Click::RunCommand("/trade accept".into()))),
            part(" ", None),
            part("/trade deny", Some(Click::RunCommand("trade deny".into()))),
            part(" ask", Some(Click::SuggestCommand("/msg Ada ".into()))),
            part(" §nhttps://example.org", Some(Click::OpenUrl("https://example.org".into()))),
            part(" id", Some(Click::Copy("42".into()))),
        ];
        assert_eq!(
            plain(&parts),
            "§6Ada§f wants to trade: §r§a[Yes]§r §7(/trade accept)§r §r/trade deny§r ask§r §7(/msg Ada)§r §nhttps://example.org§r id§r §7(42)§r"
        );
        assert_eq!(plain(&[part("a", None), part("b", None)]), "ab");
        // Java is told each click in its own words.
        let mut out = Vec::new();
        java(&parts).write_java(&mut out);
        let has = |s: &str| out.windows(s.len()).any(|w| w == s.as_bytes());
        for s in ["run_command", "/trade accept", "/trade deny", "suggest_command", "/msg Ada ", "open_url", "https://example.org", "copy_to_clipboard", "42"] {
            assert!(has(s), "{s}");
        }
    }

    #[test]
    fn names_are_dressed() {
        assert_eq!(dressed("Ada", "", "", None), "Ada");
        assert_eq!(dressed("Ada", "§c[Admin] ", "", None), "§c[Admin] §rAda");
        assert_eq!(dressed("Ada", "[VIP] ", " *", Some(TextColour::Gold.number())), "§6[VIP] §r§6Ada§r§6 *§r");
        let t = |prefix: &str| NameTag { prefix: prefix.into(), suffix: String::new(), colour: None, hidden: false };
        assert_eq!(check_tag(&t("[VIP] ")), Ok(()));
        assert_eq!(check_tag(&t("a\nb")).unwrap_err(), "what stands before a name is one line of plain text");
        assert!(check_tag(&t(&"x".repeat(129))).is_err());
    }

    #[test]
    fn the_server_list_entry_is_checked() {
        let e = || ServerList { motd: None, online: None, max_players: None, hover: vec![], icon: None };
        let l = listing(ServerList { motd: Some("§6One\nTwo".into()), online: Some(u32::MAX), ..e() }).unwrap();
        assert_eq!((l.motd.as_deref(), l.online), (Some("§6One\nTwo"), Some(i32::MAX as u32)));
        assert!(listing(ServerList { motd: Some("a\nb\nc".into()), ..e() }).is_err());
        assert!(listing(ServerList { hover: vec!["x".into(); 33], ..e() }).is_err());
        assert!(listing(ServerList { icon: Some(b"no png".to_vec()), ..e() }).is_err());
        let png = |side| crate::plugin::content::tests::png(side, [1, 2, 3, 255]);
        assert!(listing(ServerList { icon: Some(png(32)), ..e() }).is_err());
        assert!(listing(ServerList { icon: Some(png(64)), ..e() }).unwrap().icon.unwrap().starts_with("iVBOR"));
    }

    #[test]
    fn names_that_folders_can_have() {
        for good in ["arena", "arena_2", "a", "plots-of-land", "con2", "com10"] {
            assert_eq!(check_file_name(good, "a world"), Ok(()), "{good}");
        }
        for bad in ["", "Arena", "a b", "..", "a/b", "a.b", "con", "nul", "com1", "lpt9", "ä", &"x".repeat(65)] {
            assert!(check_file_name(bad, "a world").is_err(), "{bad}");
        }
    }
}
