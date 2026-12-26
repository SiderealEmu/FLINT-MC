//! Text components (vanilla `Component`), kept in their NBT form: that is what Java clients
//! get on the wire, and what `/tellraw` and friends parse from SNBT. Bedrock players and the
//! console get the same text rendered to a string with vanilla's English translations.

use crate::data::frozen::Texts;
use crate::nbt::{Compound, Tag};
use crate::plugin::fonts::{self, Fonts};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Vanilla's English text for the translation keys commands use (from Mojang's server jar on
/// first start, see `crate::vanilla`).
pub fn lang() -> &'static Texts {
    static T: OnceLock<Texts> = OnceLock::new();
    T.get_or_init(|| Texts::from_json(&crate::vanilla::lang_json()).unwrap_or_default())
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
        "attribute.name.nameplate_distance" => "Name Tag Distance",
        "effect.duration.infinite" => "∞",
        "effect.none" => "No Effects",
        // What data packs ask for besides: the names of keys (`{"keybind":"key.sneak"}`) above all.
        "key.advancements" => "Advancements",
        "key.attack" => "Attack/Destroy",
        "key.back" => "Walk Backward",
        "key.chat" => "Open Chat",
        "key.command" => "Open Command",
        "key.drop" => "Drop Selected Item",
        "key.forward" => "Walk Forward",
        "key.hotbar.1" => "Hotbar Slot 1",
        "key.hotbar.2" => "Hotbar Slot 2",
        "key.hotbar.3" => "Hotbar Slot 3",
        "key.hotbar.4" => "Hotbar Slot 4",
        "key.hotbar.5" => "Hotbar Slot 5",
        "key.hotbar.6" => "Hotbar Slot 6",
        "key.hotbar.7" => "Hotbar Slot 7",
        "key.hotbar.8" => "Hotbar Slot 8",
        "key.hotbar.9" => "Hotbar Slot 9",
        "key.inventory" => "Open/Close Inventory",
        "key.jump" => "Jump",
        "key.left" => "Strafe Left",
        "key.pickItem" => "Pick Block",
        "key.playerlist" => "List Players",
        "key.quickActions" => "Quick Actions",
        "key.right" => "Strafe Right",
        "key.sneak" => "Sneak",
        "key.sprint" => "Sprint",
        "key.swapOffhand" => "Swap Item With Off Hand",
        "key.togglePerspective" => "Toggle Perspective",
        "key.use" => "Use Item/Place Block",
        "chat_screen.title" => "Chat Screen",
        "book.byAuthor" => "by %1$s",
        "book.page_button.next" => "Next Page",
        "book.page_button.previous" => "Previous Page",
        "book.generation.0" => "Original",
        "book.generation.1" => "Copy of original",
        "book.generation.2" => "Copy of a copy",
        "book.generation.3" => "Tattered",
        "event.minecraft.raid" => "Raid",
        "filled_map.buried_treasure" => "Buried Treasure Map",
        "filled_map.mansion" => "Woodland Explorer Map",
        "filled_map.monument" => "Ocean Explorer Map",
        "filled_map.trial_chambers" => "Trial Explorer Map",
        "options.off" => "OFF",
        "options.on" => "ON",
        "selectWorld.dataPacks" => "Data Packs",
        "known_server_link.report_bug" => "Report Server Bug",
        "item.modifiers.any" | "item.modifiers.body" => "When equipped:",
        "item.modifiers.armor" => "When worn:",
        "item.modifiers.chest" => "When on Chest:",
        "item.modifiers.feet" => "When on Feet:",
        "item.modifiers.hand" => "When held:",
        "item.modifiers.head" => "When on Head:",
        "item.modifiers.legs" => "When on Legs:",
        "item.modifiers.mainhand" => "When in Main Hand:",
        "item.modifiers.offhand" => "When in Off Hand:",
        "item.modifiers.saddle" => "When saddled:",
        "sign.click_actions_disabled" => "Click actions are disabled for this sign",
        "demo.day.1" => "This demo will last five game days. Do your best!",
        "demo.day.2" => "Day Two",
        "demo.day.3" => "Day Three",
        "demo.day.4" => "Day Four",
        "demo.day.5" => "This is your last day!",
        "demo.day.warning" => "Your time is almost up!",
        "demo.reminder" => "The demo time has expired. Buy the game to continue or start a new world!",
        "demo.demoExpired" => "Demo time's up!",
        "demo.help.fullWrapped" => {
            "This demo will last 5 in-game days (about 1 hour and 40 minutes of real time). Check the advancements for hints! Have fun!"
        }
        _ => return None,
    })
}

/// A text component.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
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
    /// The same with what stands in for it where nobody knows the key.
    pub fn key_or(key: &str, fallback: &str) -> Text {
        Text::key(key).or(fallback)
    }
    /// What stands in for a translated message where nobody knows its key.
    pub fn or(self, fallback: &str) -> Text {
        self.with("fallback", Tag::String(fallback.to_string()))
    }
    pub fn is_empty(&self) -> bool {
        matches!(&self.0, Tag::String(s) if s.is_empty())
    }
    /// As vanilla stores it: a text with nothing to it but its words is just those.
    pub fn stored(self) -> Text {
        Text(natural(self.0))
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
    pub fn font(self, font: &str) -> Text {
        self.with("font", Tag::String(font.to_string()))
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
        self.command_on_click("suggest_command", cmd)
    }
    /// Run `cmd` (as the player) when clicked.
    pub fn run_on_click(self, cmd: &str) -> Text {
        self.command_on_click("run_command", cmd)
    }
    /// The same text, not to be clicked, where `cmd` holds what nobody can type in Java's chat:
    /// a Java client that reads such a click leaves the server.
    fn command_on_click(self, action: &str, cmd: &str) -> Text {
        if cmd.chars().any(|c| c == '§' || c < ' ' || c == '\u{7f}') {
            return self;
        }
        let mut h = Compound::new();
        h.insert("action", Tag::String(action.to_string()));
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
        self.append_all([t.into()])
    }
    /// `append` for several.
    pub fn append_all(self, more: impl IntoIterator<Item = Text>) -> Text {
        let mut more = more.into_iter().peekable();
        if more.peek().is_none() {
            return self;
        }
        let mut c = self.into_compound();
        let mut extra: Vec<Tag> = match c.remove("extra") {
            Some(Tag::List(_, v)) => v.into_iter().map(natural).collect(),
            _ => Vec::new(),
        };
        extra.extend(more.map(|t| natural(t.0)));
        c.insert("extra", parts(extra));
        Text(Tag::Compound(c))
    }
    /// Texts joined by `sep` (vanilla `ComponentUtils.formatList`): no texts are an empty
    /// text and one text is itself.
    pub fn join_with(items: Vec<Text>, sep: Text) -> Text {
        if items.len() == 1 {
            return items.into_iter().next().unwrap_or_else(Text::empty);
        }
        Text::empty().append_all(between(items, sep))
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
        render(&self.0, &mut s, Codes::None.into(), &mut Vec::new());
        s
    }
    /// The text with Java's legacy `§` formatting codes (what plugins read and write).
    pub fn to_legacy(&self) -> String {
        let mut s = String::new();
        render(&self.0, &mut s, Codes::Java.into(), &mut Vec::new());
        s
    }
    /// `to_legacy` in a language (`de_de`), as far as its words are there
    /// (`vanilla::languages`).
    pub fn to_legacy_in(&self, language: &str) -> String {
        let words = crate::vanilla::languages::words(language);
        let mut s = String::new();
        render(&self.0, &mut s, Way { codes: Codes::Java, language, words: words.as_deref(), signs: None }, &mut Vec::new());
        s
    }
    /// The text with the `§` codes of Bedrock clients, in the language of who reads it
    /// (`read_by`).
    pub fn to_bedrock(&self) -> String {
        let mut s = String::new();
        self.for_reader(Codes::Bedrock, &mut s, &mut Vec::new());
        s
    }
    /// The same without codes.
    pub fn to_bedrock_plain(&self) -> String {
        let mut s = String::new();
        self.for_reader(Codes::None, &mut s, &mut Vec::new());
        s
    }
    /// What a test of plugins shows (`game::sim::playtest`): the words of plugins and packs in the reader's language, the
    /// game's own in English, since nobody can say when its others are there.
    pub fn to_tested(&self) -> String {
        let reader = READER.with_borrow(|r| r.clone());
        let mut s = String::new();
        render(&self.0, &mut s, Way { codes: Codes::None, language: reader.as_deref().unwrap_or("en_us"), words: None, signs: None }, &mut Vec::new());
        s
    }
    /// The same for text that stands alone where the client draws in a style of its own
    /// (`Style::ITEM_NAME`).
    pub fn to_bedrock_on(&self, base: Style) -> String {
        let mut s = String::new();
        let end = base.codes(Codes::Bedrock);
        self.for_reader(Codes::Bedrock, &mut s, &mut vec![base]);
        // What goes back to the style at the very end colours nothing.
        while s.ends_with(&end) {
            s.truncate(s.len() - end.len());
        }
        s
    }
    fn for_reader(&self, codes: Codes, out: &mut String, stack: &mut Vec<Style>) {
        // (Most texts are a name or a number: the same in every language.)
        let reader = READER.with_borrow(|r| r.clone()).filter(|_| !matches!(self.0, Tag::String(_)));
        let signs = crate::plugin::content::get().and_then(|c| c.fonts.as_ref());
        match reader {
            None => render(&self.0, out, Way { signs, ..codes.into() }, stack),
            Some(language) => {
                let words = crate::vanilla::languages::words(&language);
                render(&self.0, out, Way { codes, language: &language, words: words.as_deref(), signs }, stack);
            }
        }
        if signs.is_some() {
            fonts::settle(out);
        }
    }
}

thread_local! {
    /// Who reads what this thread writes for Bedrock clients (`read_by`). None: English.
    static READER: std::cell::RefCell<Option<Arc<str>>> = const { std::cell::RefCell::new(None) };
}

/// While this is held, what the thread writes for a Bedrock client (`Text::to_bedrock`) is in
/// one language. Java clients put a text into words themselves; for Bedrock's, which know
/// other words by other keys, the server does it, and texts stand in so much of what a client
/// is told (names of items and mobs, block entities, screens) that the reader is not handed
/// from one function to the next.
///
/// It stays with its thread, so the compiler refuses to hold it over an `await`.
pub struct Read {
    before: Option<Arc<str>>,
    _here: std::marker::PhantomData<*const ()>,
}

/// What follows is read by a player with this language (`de_de`; None: English), or by all
/// of them (None): whatever is kept to be sent to others too is written so.
pub fn read_by(language: Option<&Arc<str>>) -> Read {
    Read { before: READER.replace(language.cloned()), _here: std::marker::PhantomData }
}

impl Drop for Read {
    fn drop(&mut self) {
        READER.set(self.before.take());
    }
}

/// A component the way vanilla's codec writes it: a literal with no style and no siblings
/// is a plain string; a list is its first part with the rest as siblings.
/// The texts with `sep` between each two.
pub fn between(items: Vec<Text>, sep: Text) -> impl Iterator<Item = Text> {
    items.into_iter().enumerate().flat_map(move |(i, t)| [(i > 0).then(|| sep.clone()), Some(t)]).flatten()
}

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
pub fn parts(items: Vec<Tag>) -> Tag {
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

/// Which `§` codes a text is written with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Codes {
    None,
    Java,
    /// Bedrock has colours of its own and neither underlined nor struck text: `§m` and `§n`
    /// are two of the colours there.
    Bedrock,
}

/// How a text is written: with which codes and in which language.
#[derive(Clone, Copy)]
struct Way<'a> {
    codes: Codes,
    language: &'a str,
    /// The game's words in that language. English takes the place of those that are missing.
    words: Option<&'a crate::vanilla::languages::Words>,
    /// For Bedrock's players: what they see of packs' fonts.
    signs: Option<&'a Fonts>,
}

impl From<Codes> for Way<'static> {
    fn from(codes: Codes) -> Self {
        Way { codes, language: "en_us", words: None, signs: None }
    }
}

impl Way<'_> {
    fn put(&self, text: &str, stack: &[Style], out: &mut String) {
        match self.signs {
            Some(signs) => signs.write(text, stack.last().and_then(|s| s.font.as_deref()), out),
            None => out.push_str(text),
        }
    }

    /// The text behind a key. (Names of what plugins add are under keys too, `item.gems.ruby`,
    /// when a plugin has them in several languages. A pack's words go before the game's, as on Java.)
    fn word(&self, key: &str) -> Option<&str> {
        let names = crate::plugin::content::get().map(|c| &c.names);
        let own = || names.and_then(|n| n.get(key, self.language));
        let pack = |language: &str| names.and_then(|n| n.of_packs(key, language));
        let theirs = pack(self.language).or_else(|| self.words.and_then(|w| w.get(key)));
        theirs.or_else(|| pack("en_us")).or_else(|| lang().get(key)).or_else(|| client_only(key)).or_else(own)
    }
}

/// The colours behind the codes both editions have.
const LEGACY_RGB: [(char, u32); 16] = [
    ('0', 0x000000),
    ('1', 0x0000aa),
    ('2', 0x00aa00),
    ('3', 0x00aaaa),
    ('4', 0xaa0000),
    ('5', 0xaa00aa),
    ('6', 0xffaa00),
    ('7', 0xaaaaaa),
    ('8', 0x555555),
    ('9', 0x5555ff),
    ('a', 0x55ff55),
    ('b', 0x55ffff),
    ('c', 0xff5555),
    ('d', 0xff55ff),
    ('e', 0xffff55),
    ('f', 0xffffff),
];

/// Bedrock's further colours, named after coins and armour trim materials.
const BEDROCK_RGB: [(char, u32); 12] = [
    ('g', 0xddd605),
    ('h', 0xe3d4d1),
    ('i', 0xcecaca),
    ('j', 0x443a3b),
    ('m', 0x971607),
    ('n', 0xb4684d),
    ('p', 0xdeb12d),
    ('q', 0x47a036),
    ('s', 0x2cbaa8),
    ('t', 0x21497b),
    ('u', 0x9a5cc6),
    ('v', 0xeb7114),
];

/// Of the codes that both editions know, the one nearest to a `#rrggbb` colour.
pub fn nearest_code(hex: &str) -> Option<char> {
    nearest(hex, Codes::Java)
}

/// The code that comes nearest to a `#rrggbb` colour.
fn nearest(hex: &str, codes: Codes) -> Option<char> {
    let want = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    let more = if codes == Codes::Bedrock { &BEDROCK_RGB[..] } else { &[] };
    let far = |c: u32| {
        // Weighted by how much the eye makes of each (the "redmean" distance).
        let part = |v: u32, s: u32| (v >> s & 255) as i64;
        let (r, g, b) = (part(c, 16) - part(want, 16), part(c, 8) - part(want, 8), part(c, 0) - part(want, 0));
        let red = (part(c, 16) + part(want, 16)) / 2;
        ((512 + red) * r * r >> 8) + 4 * g * g + ((767 - red) * b * b >> 8)
    };
    LEGACY_RGB.iter().chain(more).min_by_key(|(_, rgb)| far(*rgb)).map(|c| c.0)
}

/// Style codes in effect: colour code and formatting codes.
#[derive(Clone, Default, PartialEq)]
pub struct Style {
    color: Option<char>,
    bold: bool,
    italic: bool,
    underlined: bool,
    strike: bool,
    obfuscated: bool,
    /// Only where that says anything (`Way::signs`).
    font: Option<Arc<str>>,
}

impl Style {
    const PLAIN: Style = Style { color: None, bold: false, italic: false, underlined: false, strike: false, obfuscated: false, font: None };
    /// How both editions draw the name given to an item, and the lines under it.
    pub const ITEM_NAME: Style = Style { italic: true, ..Style::PLAIN };
    pub const ITEM_LORE: Style = Style { color: Some('5'), italic: true, ..Style::PLAIN };

    fn codes(&self, codes: Codes) -> String {
        let mut s = String::from("§r");
        if let Some(c) = self.color {
            s.push('§');
            s.push(c);
        }
        let lines = codes == Codes::Java;
        for (on, c) in [(self.obfuscated, 'k'), (self.bold, 'l'), (self.strike && lines, 'm'), (self.underlined && lines, 'n'), (self.italic, 'o')] {
            if on {
                s.push('§');
                s.push(c);
            }
        }
        s
    }
}

fn render(t: &Tag, out: &mut String, way: Way, stack: &mut Vec<Style>) {
    match t {
        Tag::Compound(c) => {
            let codes = way.codes;
            let parent = stack.last().cloned().unwrap_or_default();
            let mut st = parent.clone();
            if let Some(col) = c.str("color") {
                st.color = COLORS.iter().find(|(n, _)| *n == col).map(|&(_, code)| code).or_else(|| nearest(col, codes)).or(st.color);
            }
            let flag = |k: &str, cur: bool| c.get(k).and_then(|v| v.as_i64()).map_or(cur, |v| v != 0);
            st.bold = flag("bold", st.bold);
            st.italic = flag("italic", st.italic);
            st.underlined = flag("underlined", st.underlined);
            st.strike = flag("strikethrough", st.strike);
            st.obfuscated = flag("obfuscated", st.obfuscated);
            if way.signs.is_some()
                && let Some(font) = c.str("font")
            {
                st.font = Some(font.into());
            }
            let changed = codes != Codes::None && st.codes(codes) != parent.codes(codes);
            if changed {
                out.push_str(&st.codes(codes));
            }
            stack.push(st);
            if let Some(s) = c.str("text") {
                way.put(s, stack, out);
            } else if let Some(key) = c.str("translate") {
                let args: Vec<&Tag> = c.list("with").map(|l| l.iter().collect()).unwrap_or_default();
                let fmt = way.word(key).or(c.str("fallback")).unwrap_or(key);
                format_into(fmt, &args, out, way, stack);
            } else if let Some(k) = c.str("keybind") {
                // (Which key that is only the player's own game knows. Here it is what the key does.)
                out.push_str(way.word(k).unwrap_or(k));
            } else if let Some(sc) = c.compound("score") {
                // Resolved before sending when possible; otherwise show the holder.
                out.push_str(sc.str("value").unwrap_or(""));
            } else if let Some(sel) = c.str("selector") {
                out.push_str(sel);
            } else if let Some(sign) = c.str("sprite").and_then(|name| way.signs?.picture(c.str("atlas"), name)) {
                out.push(sign);
            } else if let Some(sprite) = c.str("sprite") {
                // A picture from an atlas: its fallback, or its name in brackets.
                match c.get("fallback") {
                    Some(f) => render(f, out, way, stack),
                    None => {
                        let short = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_string();
                        let atlas = c.str("atlas").map(short).filter(|a| a != "blocks").map_or(String::new(), |a| format!("@{a}"));
                        out.push_str(&format!("[{}{atlas}]", short(sprite)));
                    }
                }
            } else if c.get("player").is_some() || c.str("object") == Some("player") {
                // An object component (a player head): its fallback, or vanilla's default.
                match c.get("fallback") {
                    Some(f) => render(f, out, way, stack),
                    None => match c.compound("player").and_then(|p| p.str("name")).or(c.str("player")) {
                        Some(name) => out.push_str(&format!("[{name} head]")),
                        None => out.push_str("[unknown player head]"),
                    },
                }
            }
            if let Some(extra) = c.list("extra") {
                for e in extra {
                    render(e, out, way, stack);
                }
            }
            stack.pop();
            if changed {
                out.push_str(&parent.codes(codes));
            }
        }
        Tag::List(_, items) => {
            for i in items {
                render(i, out, way, stack);
            }
        }
        Tag::String(s) => way.put(s, stack, out),
        other => out.push_str(&tag_plain(other)),
    }
}

/// Java `String.format`-style `%s` / `%1$s` / `%%` substitution, as vanilla's
/// `TranslatableContents` does it.
fn format_into(fmt: &str, args: &[&Tag], out: &mut String, way: Way, stack: &mut Vec<Style>) {
    let b = fmt.as_bytes();
    let mut i = 0;
    let mut next = 0usize;
    let mut lit = 0;
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        way.put(&fmt[lit..i], stack, out);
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
            render(a, out, way, stack);
        }
        i = j;
        lit = i;
    }
    way.put(&fmt[lit..], stack, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bedrock_has_codes_of_its_own() {
        let t = |s: &str| Text(crate::command::snbt::parse_str(s).ok().unwrap());
        // Its orange, and no underlining: that code is a colour there.
        assert_eq!(t(r##"{text:"x",color:"#eb7010",underlined:true}"##).to_bedrock(), "§r§vx§r");
        assert_eq!(t(r##"{text:"x",color:"#eb7010",underlined:true}"##).to_legacy(), "§r§c§nx§r");
        assert_eq!(t(r#"{text:"x",strikethrough:true}"#).to_bedrock(), "x");
        // An item's name leans, unless it is told not to.
        assert_eq!(t(r#""x""#).to_bedrock_on(Style::ITEM_NAME), "x");
        assert_eq!(t(r#"{text:"x",italic:false}"#).to_bedrock_on(Style::ITEM_NAME), "§rx");
        assert_eq!(t(r#"["a",{text:"x",color:"gold"},"b"]"#).to_bedrock_on(Style::ITEM_LORE), "a§r§6§ox§r§5§ob");
        assert_eq!(t(r#"{translate:"item.minecraft.stick"}"#).to_bedrock(), "Stick");
    }

    #[test]
    fn a_bedrock_player_reads_in_their_language() {
        crate::vanilla::languages::put("xx_rd", &[("death.attack.lava", "%1$s wollte in Lava schwimmen"), ("item.minecraft.stick", "Stock"), ("key.sneak", "Schleichen")]);
        let t = |s: &str| Text(crate::command::snbt::parse_str(s).ok().unwrap());
        let german: Arc<str> = "xx_rd".into();
        let died = Text::tr("death.attack.lava", vec![Text::plain("Ann").color("red")]);
        let stick = t(r#"{translate:"item.minecraft.stick"}"#);
        let english = "§r§cAnn§r tried to swim in lava";
        assert_eq!(died.to_bedrock(), english);
        {
            let _reader = read_by(Some(&german));
            assert_eq!(died.to_bedrock(), "§r§cAnn§r wollte in Lava schwimmen");
            assert_eq!(died.to_bedrock_plain(), "Ann wollte in Lava schwimmen");
            assert_eq!(stick.to_bedrock_on(Style::ITEM_NAME), "Stock");
            // A word this language lacks is in English, and so is the server's own log.
            assert_eq!(t(r#"[{translate:"item.minecraft.stick"},", ",{translate:"item.minecraft.bow"}]"#).to_bedrock(), "Stock, Bow");
            assert_eq!(died.to_plain(), "Ann tried to swim in lava");
            // A key of the player's own game is what it does.
            assert_eq!(t(r#"[{keybind:"key.sneak"},", ",{keybind:"key.jump"},", ",{keybind:"key.cool"}]"#).to_bedrock(), "Schleichen, Jump, key.cool");
            {
                // What is kept for everybody.
                let _all = read_by(None);
                assert_eq!(died.to_bedrock(), english);
            }
            assert_eq!(stick.to_bedrock(), "Stock");
            assert_eq!(std::thread::spawn(|| Text::key("item.minecraft.stick").to_bedrock()).join().unwrap(), "Stick", "another connection's thread");
        }
        assert_eq!(died.to_bedrock(), english);
        // A language that is not at hand yet.
        let _reader = read_by(Some(&"xx_none".into()));
        assert_eq!(stick.to_bedrock(), "Stick");
    }

    #[test]
    fn clicks_hold_only_what_can_be_typed() {
        let text = || Text::plain("x");
        assert_ne!(text().suggest("/say hi"), text());
        assert_ne!(text().run_on_click("/say ü"), text());
        for bad in ["/say §chi", "/say a\nb", "/say \u{7f}"] {
            assert_eq!([text().suggest(bad), text().run_on_click(bad)], [text(), text()], "{bad:?}");
        }
    }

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
