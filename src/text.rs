//! Text components (vanilla `Component`), kept in their NBT form: that is what Java clients
//! get on the wire, and what `/tellraw` and friends parse from SNBT. Bedrock players and the
//! console get the same text rendered to a string with vanilla's English translations.

use crate::nbt::{Compound, Tag};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Vanilla's English text for the translation keys commands use (from Mojang's server jar on
/// first start, see `crate::vanilla`).
pub fn lang() -> &'static HashMap<String, String> {
    static T: OnceLock<HashMap<String, String>> = OnceLock::new();
    T.get_or_init(|| serde_json::from_slice(&crate::vanilla::lang_json()).unwrap_or_default())
}

/// English text for keys Flint sends that `lang` does not hold: Java clients translate these
/// themselves, Bedrock and the console get this.
fn client_only(key: &str) -> Option<&'static str> {
    Some(match key {
        "build.spawn_protection" => "%s is under spawn protection",
        "build.tooHigh" => "The height limit for building is %s",
        "build.tooLow" => "The minimum height for building is %s",
        "advMode.notAllowed" => "Must be an opped player in creative mode",
        "advMode.setCommand.success" => "Command set: %s",
        "advMode.setCommand.disabled" => "Command set: %s, but command blocks are still disabled",
        "advMode.notEnabled.spawner" => "Spawner blocks are not enabled",
        "entity.not_summonable" => "Can't summon entity of type %s",
        "sign.click_actions_disabled" => "Click actions are disabled for this sign",
        _ => return None,
    })
}

/// A text component.
#[derive(Clone, Debug, PartialEq)]
pub struct Text(pub Tag);

impl Default for Text {
    fn default() -> Self {
        Text::empty()
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Text::plain(s)
    }
}
impl From<String> for Text {
    fn from(s: String) -> Self {
        Text(Tag::String(s))
    }
}

/// Chat colours by legacy code (vanilla `ChatFormatting`).
pub const COLORS: [(&str, char); 16] = [
    ("black", '0'),
    ("dark_blue", '1'),
    ("dark_green", '2'),
    ("dark_aqua", '3'),
    ("dark_red", '4'),
    ("dark_purple", '5'),
    ("gold", '6'),
    ("gray", '7'),
    ("dark_gray", '8'),
    ("blue", '9'),
    ("green", 'a'),
    ("aqua", 'b'),
    ("red", 'c'),
    ("light_purple", 'd'),
    ("yellow", 'e'),
    ("white", 'f'),
];

impl Text {
    pub fn empty() -> Text {
        Text(Tag::String(String::new()))
    }
    pub fn plain(s: impl Into<String>) -> Text {
        Text(Tag::String(s.into()))
    }
    /// A translated message (`translatable`), its arguments in order.
    pub fn tr(key: &str, args: Vec<Text>) -> Text {
        let mut c = Compound::new();
        c.insert("translate", Tag::String(key.to_string()));
        if !args.is_empty() {
            c.insert("with", parts(args.into_iter().map(|a| natural(a.0)).collect()));
        }
        Text(Tag::Compound(c))
    }
    /// `tr` with no arguments.
    /// A translated message with arguments as vanilla stores them: plain texts as strings,
    /// numbers as numbers (`with` may then mix types).
    pub fn tr_raw(key: &str, args: Vec<Tag>) -> Text {
        let mut c = Compound::new();
        c.insert("translate", Tag::String(key.to_string()));
        if !args.is_empty() {
            c.insert("with", Tag::List(10, args));
        }
        Text(Tag::Compound(c))
    }
    pub fn key(key: &str) -> Text {
        Text::tr(key, Vec::new())
    }
    pub fn is_empty(&self) -> bool {
        matches!(&self.0, Tag::String(s) if s.is_empty())
    }
    /// The component as a compound (a plain string becomes `{text: ...}`).
    pub fn into_compound(self) -> Compound {
        match self.0 {
            Tag::Compound(c) => c,
            Tag::String(s) => {
                let mut c = Compound::new();
                c.insert("text", Tag::String(s));
                c
            }
            Tag::List(_, items) => {
                // A list is its first element with the rest as siblings.
                let mut it = items.into_iter();
                let mut c = it.next().map(|t| Text(t).into_compound()).unwrap_or_else(|| Text::empty().into_compound());
                let rest: Vec<Tag> = it.map(natural).collect();
                if !rest.is_empty() {
                    let mut extra = match c.remove("extra") {
                        Some(Tag::List(_, v)) => v.into_iter().map(natural).collect(),
                        _ => Vec::new(),
                    };
                    extra.extend(rest);
                    c.insert("extra", parts(extra));
                }
                c
            }
            other => {
                let mut c = Compound::new();
                c.insert("text", Tag::String(tag_plain(&other)));
                c
            }
        }
    }
    fn with(self, k: &str, v: Tag) -> Text {
        let mut c = self.into_compound();
        c.insert(k, v);
        Text(Tag::Compound(c))
    }
    pub fn color(self, color: &str) -> Text {
        self.with("color", Tag::String(color.to_string()))
    }
    pub fn bold(self) -> Text {
        self.with("bold", Tag::Byte(1))
    }
    pub fn italic(self) -> Text {
        self.with("italic", Tag::Byte(1))
    }
    pub fn underlined(self) -> Text {
        self.with("underlined", Tag::Byte(1))
    }
    /// Show `hover` when the mouse is over the text.
    pub fn hover(self, hover: Text) -> Text {
        let mut h = Compound::new();
        h.insert("action", Tag::String("show_text".into()));
        h.insert("value", hover.0);
        self.with("hover_event", Tag::Compound(h))
    }
    /// Put `cmd` in the chat box when clicked.
    pub fn suggest(self, cmd: &str) -> Text {
        let mut h = Compound::new();
        h.insert("action", Tag::String("suggest_command".into()));
        h.insert("command", Tag::String(cmd.to_string()));
        self.with("click_event", Tag::Compound(h))
    }
    /// Run `cmd` (as the player) when clicked.
    pub fn run_on_click(self, cmd: &str) -> Text {
        let mut h = Compound::new();
        h.insert("action", Tag::String("run_command".into()));
        h.insert("command", Tag::String(cmd.to_string()));
        self.with("click_event", Tag::Compound(h))
    }
    /// Open a web page when clicked.
    pub fn open_url(self, url: &str) -> Text {
        let mut h = Compound::new();
        h.insert("action", Tag::String("open_url".into()));
        h.insert("url", Tag::String(url.to_string()));
        self.with("click_event", Tag::Compound(h))
    }
    pub fn copy_on_click(self, value: &str) -> Text {
        let mut h = Compound::new();
        h.insert("action", Tag::String("copy_to_clipboard".into()));
        h.insert("value", Tag::String(value.to_string()));
        self.with("click_event", Tag::Compound(h))
    }
    pub fn insertion(self, s: &str) -> Text {
        self.with("insertion", Tag::String(s.to_string()))
    }
    /// Add a sibling after this text.
    pub fn append(self, t: impl Into<Text>) -> Text {
        let t = t.into();
        let mut c = self.into_compound();
        let mut extra: Vec<Tag> = match c.remove("extra") {
            Some(Tag::List(_, v)) => v.into_iter().map(natural).collect(),
            _ => Vec::new(),
        };
        extra.push(natural(t.0));
        c.insert("extra", parts(extra));
        Text(Tag::Compound(c))
    }
    /// Texts joined by `sep` (vanilla `ComponentUtils.formatList`): no texts are an empty
    /// text and one text is itself.
    pub fn join_with(items: Vec<Text>, sep: Text) -> Text {
        if items.len() == 1 {
            return items.into_iter().next().unwrap_or_else(Text::empty);
        }
        let mut out = Text::empty();
        for (i, t) in items.into_iter().enumerate() {
            if i > 0 {
                out = out.append(sep.clone());
            }
            out = out.append(t);
        }
        out
    }
    /// `join_with` an unstyled separator.
    pub fn join(items: Vec<Text>, sep: &str) -> Text {
        Text::join_with(items, Text::plain(sep))
    }
    /// A list the way commands show one (`ComponentUtils.formatList` with its default
    /// separator, a gray ", ").
    pub fn list(items: Vec<Text>) -> Text {
        Text::join_with(items, Text::plain(", ").color("gray"))
    }
    /// Names listed sorted and green (`ComponentUtils.formatList(Collection<String>)`:
    /// tags, team members). Java sorts strings by UTF-16 code units.
    pub fn name_list(mut names: Vec<String>) -> Text {
        names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        Text::list(names.into_iter().map(|n| Text::plain(n).color("green")).collect())
    }

    /// Java network form (anonymous NBT).
    pub fn write_java(&self, out: &mut Vec<u8>) {
        crate::nbt::write_network(&self.0, out);
    }

    /// The text without formatting, translated to English.
    pub fn to_plain(&self) -> String {
        let mut s = String::new();
        render(&self.0, &mut s, false, &mut Vec::new());
        s
    }
    /// The text with legacy `§` formatting codes (Bedrock chat).
    pub fn to_legacy(&self) -> String {
        let mut s = String::new();
        render(&self.0, &mut s, true, &mut Vec::new());
        s
    }
}

/// A component the way vanilla's codec writes it: a literal with no style and no siblings
/// is a plain string; a list is its first part with the rest as siblings.
fn natural(t: Tag) -> Tag {
    match t {
        Tag::Compound(mut c) => {
            if c.0.len() == 1 && matches!(c.0.first(), Some((k, Tag::String(_))) if k == "text") {
                return c.0.pop().map_or(Tag::String(String::new()), |(_, v)| v);
            }
            Tag::Compound(c)
        }
        l @ Tag::List(..) => natural(Tag::Compound(Text(l).into_compound())),
        other => other,
    }
}

/// Components as one list (`extra`, `with`): strings and compounds may share it, the way
/// vanilla's codec lists them (the NBT writer wraps the strings of a mixed list).
fn parts(items: Vec<Tag>) -> Tag {
    let ty = if !items.is_empty() && items.iter().all(|t| matches!(t, Tag::String(_))) { 8 } else { 10 };
    Tag::List(ty, items)
}

fn tag_plain(t: &Tag) -> String {
    match t {
        Tag::String(s) => s.clone(),
        Tag::Byte(v) => v.to_string(),
        Tag::Short(v) => v.to_string(),
        Tag::Int(v) => v.to_string(),
        Tag::Long(v) => v.to_string(),
        Tag::Float(v) => crate::command::snbt::java_float(*v as f64, true),
        Tag::Double(v) => crate::command::snbt::java_float(*v, false),
        _ => String::new(),
    }
}

/// Style codes in effect: colour code and formatting codes.
#[derive(Clone, Default)]
struct Style {
    color: Option<char>,
    bold: bool,
    italic: bool,
    underlined: bool,
    strike: bool,
    obfuscated: bool,
}

impl Style {
    fn codes(&self) -> String {
        let mut s = String::from("§r");
        if let Some(c) = self.color {
            s.push('§');
            s.push(c);
        }
        for (on, c) in [(self.obfuscated, 'k'), (self.bold, 'l'), (self.strike, 'm'), (self.underlined, 'n'), (self.italic, 'o')] {
            if on {
                s.push('§');
                s.push(c);
            }
        }
        s
    }
}

fn render(t: &Tag, out: &mut String, legacy: bool, stack: &mut Vec<Style>) {
    match t {
        Tag::Compound(c) => {
            let parent = stack.last().cloned().unwrap_or_default();
            let mut st = parent.clone();
            if let Some(col) = c.str("color") {
                st.color = COLORS.iter().find(|(n, _)| *n == col).map(|&(_, code)| code).or(if col.starts_with('#') { Some('f') } else { st.color });
            }
            let flag = |k: &str, cur: bool| c.get(k).and_then(|v| v.as_i64()).map_or(cur, |v| v != 0);
            st.bold = flag("bold", st.bold);
            st.italic = flag("italic", st.italic);
            st.underlined = flag("underlined", st.underlined);
            st.strike = flag("strikethrough", st.strike);
            st.obfuscated = flag("obfuscated", st.obfuscated);
            let changed = legacy && (st.color != parent.color || st.bold != parent.bold || st.italic != parent.italic || st.underlined != parent.underlined || st.strike != parent.strike || st.obfuscated != parent.obfuscated);
            if changed {
                out.push_str(&st.codes());
            }
            stack.push(st);
            if let Some(s) = c.str("text") {
                out.push_str(s);
            } else if let Some(key) = c.str("translate") {
                let args: Vec<&Tag> = c.list("with").map(|l| l.iter().collect()).unwrap_or_default();
                let fmt = lang().get(key).map(String::as_str).or_else(|| client_only(key)).or(c.str("fallback")).unwrap_or(key);
                format_into(fmt, &args, out, legacy, stack);
            } else if let Some(k) = c.str("keybind") {
                out.push_str(k);
            } else if let Some(sc) = c.compound("score") {
                // Resolved before sending when possible; otherwise show the holder.
                out.push_str(sc.str("value").unwrap_or(""));
            } else if let Some(sel) = c.str("selector") {
                out.push_str(sel);
            } else if let Some(sprite) = c.str("sprite") {
                // A picture from an atlas: its fallback, or its name in brackets.
                match c.get("fallback") {
                    Some(f) => render(f, out, legacy, stack),
                    None => {
                        let short = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_string();
                        let atlas = c.str("atlas").map(short).filter(|a| a != "blocks").map_or(String::new(), |a| format!("@{a}"));
                        out.push_str(&format!("[{}{atlas}]", short(sprite)));
                    }
                }
            } else if c.get("player").is_some() || c.str("object") == Some("player") {
                // An object component (a player head): its fallback, or vanilla's default.
                match c.get("fallback") {
                    Some(f) => render(f, out, legacy, stack),
                    None => match c.compound("player").and_then(|p| p.str("name")).or(c.str("player")) {
                        Some(name) => out.push_str(&format!("[{name} head]")),
                        None => out.push_str("[unknown player head]"),
                    },
                }
            }
            if let Some(extra) = c.list("extra") {
                for e in extra {
                    render(e, out, legacy, stack);
                }
            }
            stack.pop();
            if changed {
                out.push_str(&parent.codes());
            }
        }
        Tag::List(_, items) => {
            for i in items {
                render(i, out, legacy, stack);
            }
        }
        other => out.push_str(&tag_plain(other)),
    }
}

/// Java `String.format`-style `%s` / `%1$s` / `%%` substitution, as vanilla's
/// `TranslatableContents` does it.
fn format_into(fmt: &str, args: &[&Tag], out: &mut String, legacy: bool, stack: &mut Vec<Style>) {
    let b = fmt.as_bytes();
    let mut i = 0;
    let mut next = 0usize;
    let mut lit = 0;
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        out.push_str(&fmt[lit..i]);
        if i + 1 < b.len() && b[i + 1] == b'%' {
            out.push('%');
            i += 2;
            lit = i;
            continue;
        }
        // %s or %N$s
        let mut j = i + 1;
        let mut num = 0usize;
        while j < b.len() && b[j].is_ascii_digit() {
            num = num * 10 + (b[j] - b'0') as usize;
            j += 1;
        }
        let idx = if j < b.len() && b[j] == b'$' && num > 0 {
            j += 1;
            num - 1
        } else {
            j = i + 1;
            let k = next;
            next += 1;
            k
        };
        if j < b.len() && (b[j] == b's' || b[j] == b'd') {
            j += 1;
        }
        if let Some(a) = args.get(idx) {
            render(a, out, legacy, stack);
        }
        i = j;
        lit = i;
    }
    out.push_str(&fmt[lit..]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders_translations() {
        let t = Text::tr("commands.gamemode.success.self", vec![Text::key("gameMode.creative")]);
        assert_eq!(t.to_plain(), "Set own game mode to Creative Mode");
        let t = Text::tr("commands.advancement.criterionNotFound", vec![Text::plain("a"), Text::plain("b")]);
        assert_eq!(t.to_plain(), "The advancement a does not contain the criterion 'b'");
        let t = Text::plain("x").color("red").append(Text::plain("y"));
        assert_eq!(t.to_plain(), "xy");
        assert_eq!(t.to_legacy(), "§r§cxy§r");
    }
}
