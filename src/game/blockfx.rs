//! Events and requests of the block-interaction features (signs, books, lecterns,
//! jukeboxes, pots, shelves...). They are kept out of the shared `Event` and `ToGame` enums:
//! each of those has one variant that carries these.

/// What the game tells connections.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Fx {
    /// Open the sign editor on the sign at `pos` (`front`: which side). Java is sent the
    /// sign's block (`state`) again first, as vanilla's `openTextEdit` does.
    #[serde(skip)]
    OpenSign { pos: [i32; 3], front: bool, state: u16 },
    /// A block entity sent again after its block was re-sent to one player (the answer to a
    /// click). Bedrock takes a block update as a fresh block and would show a blank sign;
    /// Java keeps the block entity it has, and vanilla sends it nothing here.
    #[serde(skip)]
    BlockActor { pos: [i32; 3], state: u16, data: std::sync::Arc<crate::nbt::Compound> },
    /// A sound Bedrock only has by its resource pack name (PlaySound). Java players get
    /// `Event::Sound`.
    BedrockSound { #[serde(deserialize_with = "crate::replay::pack::known")] name: crate::replay::pack::Known, pos: [f64; 3], volume: f32, pitch: f32 },
    /// The jukebox at `pos` started a song (its `jukebox_song` registry id): Bedrock players who
    /// have it in view are played it. Java clients work it out from the level event they get.
    Record { pos: [i32; 3], song: u16 },
    /// The jukebox at `pos` fell silent; `song` is what it played, where that is known.
    RecordEnds { pos: [i32; 3], song: Option<u16> },
    /// A goat horn sounds for Bedrock players, whose game does not have its call: the sound by
    /// its Java name, and how far it carries.
    Call { #[serde(deserialize_with = "crate::replay::pack::known")] sound: crate::replay::pack::Known, pos: [f64; 3], range: f32 },
    /// Open the written book a Java player holds (`open_book`); the client reads the pages
    /// from the stack in that hand. Bedrock clients open their books themselves.
    #[serde(skip)]
    OpenBook { offhand: bool },
    /// The screen of the lectern at `pos`. Java's is a window with the book as its only slot
    /// and the page as its only data value; Bedrock's shows what the lectern's block actor has.
    #[serde(skip)]
    OpenLectern { window: u8, book: Box<super::item::ItemStack>, page: i32, pos: [i32; 3] },
    /// The page of an open Java lectern screen.
    #[serde(skip)]
    LecternPage { window: u8, page: i32 },
    /// The last stroke of a brush took a suspicious block (`state`) apart: Java clients make
    /// the dust and the sound from level event 3008; Bedrock clients get the block's
    /// breaking particles and the `brush_completed` sound, as Mojang's server sends them.
    Brushed { pos: [i32; 3], state: u16 },
    /// A player's use of an item ran its full time without an effect (a brush kept down for
    /// ten seconds): Java has entity event 9 for it, Mojang's Bedrock server CompletedUsingItem
    /// with use method -1.
    #[serde(skip)]
    UseRanOut { stack: Box<super::item::ItemStack> },
    /// The jukebox at `pos` has played a song for so many ticks: said once a second, for the
    /// Bedrock players who came since it started. They hear it from there on.
    RecordGoes { pos: [i32; 3], song: u16, ticks: i64 },
    /// The name of the song a Bedrock player just put on, for the popup.
    #[serde(skip)]
    NowPlaying { song: u16 },
    /// Something moves a Bedrock player for so many ticks: its client works the way out itself.
    /// (Java's clients see for themselves what does.)
    #[serde(skip)]
    Driven { by: Drive, ticks: i32 },
}

/// What a Bedrock client moves its player by when it is told to, by the packet's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    /// A rocket behind one who glides.
    Rocket = 0,
    /// Dolphins beside one who swims.
    Dolphin = 1,
    /// A geyser below.
    Geyser = 2,
}

impl Fx {
    /// Events one connection gets whatever its distance (they are sent to one player).
    pub fn for_one(&self) -> bool {
        matches!(self, Fx::OpenSign { .. } | Fx::BlockActor { .. } | Fx::OpenBook { .. } | Fx::OpenLectern { .. } | Fx::LecternPage { .. } | Fx::UseRanOut { .. } | Fx::NowPlaying { .. } | Fx::Driven { .. })
    }
}

/// What clients ask for.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Act {
    /// The sign editor closed: the four lines of one side.
    SignText { pos: [i32; 3], front: bool, lines: [String; 4] },
    /// Bedrock's sign editor closed: the whole text of both sides, each one string with
    /// line breaks (the game knows which side the editor was on).
    BedrockSign { pos: [i32; 3], front: String, back: String },
    /// Java `edit_book`: all pages of the book and quill in an inventory slot; with a title
    /// the book is signed.
    EditBook { slot: i32, pages: Vec<String>, title: Option<String> },
    /// Bedrock `BookEdit`: one change to the book and quill in an inventory slot.
    BedrockBook { slot: i32, edit: BookEdit },
    /// Bedrock `LecternUpdate`: the page a player turned the book on a lectern to.
    LecternPage { pos: [i32; 3], page: i32 },
    /// Java `bundle_item_selected`: the stack a player scrolled to inside the bundle in a
    /// slot of the open screen (-1: none).
    BundleSelect { slot: i32, index: i32 },
}

/// One step of editing a book and quill on Bedrock, which sends changes page by page.
#[derive(Debug, Clone, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum BookEdit {
    Replace { page: i32, text: String },
    Add { page: i32, text: String },
    Delete { page: i32 },
    Swap { a: i32, b: i32 },
    /// Sign the book. The author the client names is not trusted.
    Sign { title: String },
}

/// Vanilla `JukeboxBlockEntity.isInPlaylistMode`, from the block on top of a jukebox: a
/// chest of the `jukebox_containers` tag that is not half of a double chest.
pub fn playlist_chest(above: u16) -> bool {
    let r = crate::data::blocks::registry();
    crate::data::items::tags().block("jukebox_containers").is_some_and(|t| t.contains(r.block_index(above))) && r.prop(above, "type").is_none_or(|t| t == "single")
}

// ---------- Bedrock block actors ----------

pub mod components;
pub mod tables;

use crate::nbt::{Compound, Tag};

/// The text colour Bedrock gives a sign for each dye (ARGB), in dye order; black is pure
/// black there.
pub const SIGN_COLORS: [u32; 16] = [
    0xfff0f0f0, 0xfff9801d, 0xffc74ebd, 0xff3ab3da, 0xfffed83d, 0xff80c71f, 0xfff38baa, 0xff474f52, 0xff9d9d97, 0xff169c9c, 0xff8932b8, 0xff3c44aa, 0xff835432, 0xff5e7c16, 0xffb02e26,
    0xff000000,
];

/// Advance of a character in the default font, in pixels (the sign editor's measure).
pub fn char_width(c: char) -> u32 {
    match c {
        '!' | ',' | '.' | ':' | ';' | 'i' | '|' | '\'' => 2,
        'l' | '`' => 3,
        ' ' | 'I' | '[' | ']' | 't' | '"' => 4,
        '(' | ')' | '*' | '<' | '>' | 'f' | 'k' | '{' | '}' => 5,
        '@' | '~' => 7,
        _ => 6,
    }
}

/// The widest line a sign shows, in pixels (`getMaxTextLineWidth`).
pub fn sign_line_width(hanging: bool) -> u32 {
    if hanging { 60 } else { 90 }
}

/// The `§` codes in force at a character of a sign.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Coded {
    color: Option<char>,
    /// Bold, italic and the like, in the order they were written.
    marks: String,
}

impl Coded {
    fn read(&mut self, code: char) {
        match code.to_ascii_lowercase() {
            'r' => *self = Coded::default(),
            c @ ('k' | 'l' | 'o') => {
                if !self.marks.contains(c) {
                    self.marks.push(c);
                }
            }
            c if c.is_ascii_alphanumeric() => self.color = Some(c),
            _ => {}
        }
    }

    /// The codes that lead here from `before`. On Java a colour ends bold and the like, on
    /// Bedrock it does not: they are told again after it, which reads the same on both.
    fn told_after(&self, before: &Coded, out: &mut String) {
        if self == before {
            return;
        }
        let mut before = before.clone();
        if !before.marks.chars().all(|m| self.marks.contains(m)) || (self.color.is_none() && before.color.is_some()) {
            out.push_str("\u{a7}r");
            before = Coded::default();
        }
        if self.color != before.color {
            out.extend(self.color.iter().flat_map(|&c| ['\u{a7}', c]));
            before.marks.clear();
        }
        out.extend(self.marks.chars().filter(|m| !before.marks.contains(*m)).flat_map(|m| ['\u{a7}', m]));
    }
}

/// A text's characters, each with the codes in force there.
fn coded(text: &str) -> Vec<(char, Coded)> {
    let mut now = Coded::default();
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {}
            '\u{a7}' => {
                if let Some(code) = chars.next() {
                    now.read(code);
                }
            }
            _ => out.push((c, now.clone())),
        }
    }
    out
}

/// The text of these characters, from a place where no code is in force.
fn uncoded(chars: &[(char, Coded)]) -> String {
    let mut out = String::new();
    let mut before = &Coded::default();
    for (c, codes) in chars {
        // (What has no ink needs no codes of its own.)
        if *c != '\n' {
            codes.told_after(before, &mut out);
            before = codes;
        }
        out.push(*c);
    }
    out
}

/// One side of a Java sign as Bedrock's `FrontText`/`BackText`: the four lines joined by
/// line breaks, each cut where Java stops drawing it so Bedrock does not wrap it instead.
/// A code goes on into the next lines there, on Java each line starts plain.
fn bedrock_sign_side(side: Option<&Compound>, max_width: u32) -> Compound {
    let mut text = Vec::new();
    if let Some(Tag::List(_, lines)) = side.and_then(|s| s.get("messages")) {
        for l in lines.iter().take(4) {
            let mut width = 0;
            text.extend(coded(&crate::text::Text(l.clone()).to_bedrock()).into_iter().take_while(|(c, _)| {
                width += char_width(*c);
                width <= max_width
            }));
            text.push(('\n', Coded::default()));
        }
    }
    // Trailing line breaks would start Bedrock's editor below the text.
    while text.last().is_some_and(|(c, _)| *c == '\n') {
        text.pop();
    }
    let color = side.and_then(|s| s.str("color")).and_then(|n| super::banner::DYES.iter().position(|d| *d == n)).unwrap_or(15);
    let mut c = Compound::new();
    c.insert("Text", Tag::String(uncoded(&text)));
    c.insert("SignTextColor", Tag::Int(SIGN_COLORS[color] as i32));
    c.insert("IgnoreLighting", Tag::Byte(side.and_then(|s| s.int("has_glowing_text")).is_some_and(|g| g != 0) as i8));
    c.insert("HideGlowOutline", Tag::Byte(0));
    c.insert("PersistFormatting", Tag::Byte(1));
    c.insert("TextOwner", Tag::String(String::new()));
    c
}

/// A decorated pot's four sides as Bedrock lists them (back, left, right, front); a plain side
/// is a brick.
pub fn bedrock_sherds(sherds: Option<&Compound>) -> Tag {
    let sides = ["back", "left", "right", "front"].map(|side| {
        let name = match sherds.and_then(|s| s.get(side)) {
            Some(Tag::String(id)) => id.clone(),
            Some(Tag::Compound(item)) => item.str("id").unwrap_or("minecraft:brick").to_string(),
            _ => "minecraft:brick".to_string(),
        };
        Tag::String(if name.contains(':') { name } else { format!("minecraft:{name}") })
    });
    Tag::List(8, sides.to_vec())
}

/// The Bedrock block actor of a block entity these features own (`ty` is the Java block
/// entity type), from its saved data: signs show their text from it.
pub fn bedrock_actor(ty: &str, x: i32, y: i32, z: i32, be: Option<&Compound>) -> Option<Compound> {
    let mut c = Compound::new();
    match ty {
        "sign" | "hanging_sign" => {
            let hanging = ty == "hanging_sign";
            c.insert("id", Tag::String(if hanging { "HangingSign" } else { "Sign" }.into()));
            let max = sign_line_width(hanging);
            c.insert("FrontText", Tag::Compound(bedrock_sign_side(be.and_then(|b| b.compound("front_text")), max)));
            c.insert("BackText", Tag::Compound(bedrock_sign_side(be.and_then(|b| b.compound("back_text")), max)));
            c.insert("IsWaxed", Tag::Byte(be.and_then(|b| b.int("is_waxed")).is_some_and(|w| w != 0) as i8));
        }
        "decorated_pot" => {
            // `animation` (1: a refused item, 2: an item taken) wobbles the pot.
            c.insert("id", Tag::String("DecoratedPot".into()));
            c.insert("sherds", bedrock_sherds(be.and_then(|b| b.compound("sherds"))));
            if let Some(item) = be.and_then(|b| b.compound("item")).and_then(|i| crate::bedrock::item_disk_nbt(&super::item::ItemStack::from_nbt(i))) {
                c.insert("item", Tag::Compound(item));
            }
            if let Some(a) = be.and_then(|b| b.get("animation")) {
                c.insert("animation", a.clone());
            }
        }
        "lectern" => {
            // Bedrock clients open the book from here: the item, the page (the left one of
            // the two a Bedrock lectern shows) and how many there are.
            c.insert("id", Tag::String("Lectern".into()));
            let book = be.and_then(|b| b.compound("Book")).map(super::item::ItemStack::from_nbt).filter(|s| !s.is_empty());
            let item = book.as_ref().and_then(crate::bedrock::item_disk_nbt);
            c.insert("hasBook", Tag::Byte(item.is_some() as i8));
            if let (Some(book), Some(item)) = (book, item) {
                let pages = book.component("written_book_content").or_else(|| book.component("writable_book_content")).map_or(0, |v| components::book_pages(v).len());
                c.insert("book", Tag::Compound(item));
                c.insert("page", Tag::Int(be.and_then(|b| b.int("Page")).unwrap_or(0) as i32 & !1));
                c.insert("totalPages", Tag::Int(pages as i32));
            }
        }
        "shelf" => {
            // The three stacks in the order they are shown.
            c.insert("id", Tag::String("Shelf".into()));
            let items = super::container::read_items(be.and_then(|b| b.list("Items")), 3);
            let list = items.iter().map(|s| Tag::Compound(crate::bedrock::item_disk_nbt(s).unwrap_or_else(bedrock_no_item))).collect();
            c.insert("Items", Tag::List(10, list));
        }
        _ => return None,
    }
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    Some(c)
}

/// What Bedrock keeps in a book's item data: a book and quill's `pages` (each a compound
/// with `text`), and for a written book also `title`, `author` and `generation`. Written
/// pages are text components on Java; Bedrock shows them with formatting codes.
pub fn bedrock_item_nbt(s: &super::item::ItemStack, c: &mut Compound) {
    let page = |text: String| {
        let mut p = Compound::new();
        p.insert("photoname", Tag::String(String::new()));
        p.insert("text", Tag::String(text));
        Tag::Compound(p)
    };
    if let Some((content, w)) = s.component("written_book_content").and_then(|t| Some((t, t.as_compound()?))) {
        let pages = components::book_pages(content).iter().map(|p| page(crate::text::Text(components::filterable(p).0.clone()).to_bedrock())).collect();
        c.insert("pages", Tag::List(10, pages));
        c.insert("title", Tag::String(w.get("title").map(|t| components::filterable(t).0.as_str().unwrap_or("").to_string()).unwrap_or_default()));
        c.insert("author", Tag::String(w.str("author").unwrap_or("").to_string()));
        c.insert("generation", Tag::Int(w.int("generation").unwrap_or(0).clamp(0, 3) as i32));
        c.insert("xuid", Tag::String(String::new()));
    } else if let Some(content) = s.component("writable_book_content") {
        let pages: Vec<Tag> = components::book_pages(content).iter().map(|p| page(components::filterable(p).0.as_str().unwrap_or("").to_string())).collect();
        if !pages.is_empty() {
            c.insert("pages", Tag::List(10, pages));
        }
    }
}

/// An empty slot in a Bedrock block actor's item list.
fn bedrock_no_item() -> Compound {
    let mut c = Compound::new();
    c.insert("Count", Tag::Byte(0));
    c.insert("Damage", Tag::Short(0));
    c.insert("Name", Tag::String(String::new()));
    c.insert("WasPickedUp", Tag::Byte(0));
    c
}

/// What a block needs from these features on Bedrock.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BedrockKind {
    None,
    Sign,
    HangingSign,
    /// An empty flower pot.
    Pot,
    /// A potted plant: every one is the same Bedrock block, the plant is in its block actor.
    Potted,
    DecoratedPot,
    Shelf,
    Lectern,
    Brushable,
    Conduit,
    Jukebox,
    GolemStatue,
    /// Every bed is the same Bedrock block, its colour is in its block actor.
    Bed,
    /// Heads and skulls: which way one on the floor looks is in its block actor.
    Skull,
}

/// By block: one array read tells that a block is none of these.
fn bedrock_kind(state: u16) -> BedrockKind {
    static T: std::sync::OnceLock<Vec<BedrockKind>> = std::sync::OnceLock::new();
    let r = crate::data::blocks::registry();
    let t = T.get_or_init(|| {
        r.blocks
            .iter()
            .map(|b| match crate::data::block_entities::of_block(b.name) {
                Some("sign") => BedrockKind::Sign,
                Some("hanging_sign") => BedrockKind::HangingSign,
                Some("decorated_pot") => BedrockKind::DecoratedPot,
                Some("shelf") => BedrockKind::Shelf,
                Some("lectern") => BedrockKind::Lectern,
                Some("brushable_block") => BedrockKind::Brushable,
                Some("conduit") => BedrockKind::Conduit,
                Some("jukebox") => BedrockKind::Jukebox,
                Some("copper_golem_statue") => BedrockKind::GolemStatue,
                Some("skull") => BedrockKind::Skull,
                // (One of a plugin's is shown as a vanilla one while somebody is in it: `for_bedrock`.)
                _ if bed_color(r.acts_as(b.default)).is_some() => BedrockKind::Bed,
                _ if b.name == "flower_pot" => BedrockKind::Pot,
                _ if tables::potted(b.default).is_some() => BedrockKind::Potted,
                _ => BedrockKind::None,
            })
            .collect()
    });
    t[r.block_index(state) as usize]
}

/// The Bedrock block actor of a block of these features (`be`: its Java block entity, if it
/// has one and the caller knows it).
pub fn bedrock_block_actor(state: u16, x: i32, y: i32, z: i32, be: Option<&Compound>) -> Option<Compound> {
    match bedrock_kind(state) {
        BedrockKind::None => None,
        BedrockKind::Sign => bedrock_actor("sign", x, y, z, be),
        BedrockKind::HangingSign => bedrock_actor("hanging_sign", x, y, z, be),
        BedrockKind::DecoratedPot => bedrock_actor("decorated_pot", x, y, z, be),
        BedrockKind::Shelf => bedrock_actor("shelf", x, y, z, be),
        BedrockKind::Lectern => bedrock_actor("lectern", x, y, z, be),
        // Sent with what the game knows of the brushing; a bare block update carries none.
        BedrockKind::Brushable => be.map(|be| brushable_actor(state, x, y, z, be)),
        BedrockKind::Pot | BedrockKind::Potted => Some(flower_pot_actor(state, x, y, z)),
        // Sent with what the game knows of the conduit; a bare block update carries none.
        BedrockKind::Conduit => be.map(|be| conduit_actor(x, y, z, be)),
        // The same: a bare update must not silence it.
        BedrockKind::Jukebox => be.map(|be| jukebox_actor(x, y, z, be)),
        BedrockKind::GolemStatue => Some(golem_statue_actor(state, x, y, z)),
        BedrockKind::Bed => {
            let r = crate::data::blocks::registry();
            (!r.is_custom(state) || r.for_bedrock(state).is_some()).then(|| bed_actor(state, x, y, z))
        }
        BedrockKind::Skull => Some(skull_actor(state, x, y, z)),
    }
}

/// The colour of a bed, by the number both editions give it (white is 0).
fn bed_color(name: &str) -> Option<u8> {
    super::banner::dye_id(name.strip_suffix("_bed")?)
}

/// Bedrock's `Bed` block actor, as Mojang's server (1.26.71) sends it.
fn bed_actor(state: u16, x: i32, y: i32, z: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("Bed".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("color", Tag::Byte(bed_color(crate::data::blocks::registry().acts_as(state)).unwrap_or(0) as i8));
    c
}

/// Bedrock's `Skull` block actor, as Mojang's server (1.26.71) sends it: the way a head on
/// the floor looks, in degrees from south, and whether redstone moves its mouth. (Whose head
/// it is shows in the block.)
fn skull_actor(state: u16, x: i32, y: i32, z: i32) -> Compound {
    let r = crate::data::blocks::registry();
    let turned = r.prop(state, "rotation").and_then(|r| r.parse::<u8>().ok()).unwrap_or(0);
    let mut c = Compound::new();
    c.insert("id", Tag::String("Skull".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("DoingAnimation", Tag::Byte((r.prop(state, "powered") == Some("true")) as i8));
    c.insert("MouthTickCount", Tag::Int(0));
    c.insert("Rotation", Tag::Float(turned as f32 * 22.5));
    c.insert("SkullType", Tag::Byte(-1));
    c
}

/// Bedrock's `CopperGolemStatue` block actor, as Mojang's server (1.26.71) sends it: the
/// pose is in here, not in the block, and so is the golem that would wake.
fn golem_statue_actor(state: u16, x: i32, y: i32, z: i32) -> Compound {
    let pose = crate::data::blocks::registry().prop(state, "copper_golem_pose");
    let pose = ["standing", "sitting", "running", "star"].iter().position(|p| pose == Some(p)).unwrap_or(0);
    let mut actor = Compound::new();
    actor.insert("ActorIdentifier", Tag::String("minecraft:copper_golem<>".into()));
    actor.insert("SaveData", Tag::Compound(Compound::new()));
    let mut c = Compound::new();
    c.insert("id", Tag::String("CopperGolemStatue".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("Actor", Tag::Compound(actor));
    c.insert("Pose", Tag::Int(pose as i32));
    c
}

/// Bedrock's `Jukebox` block actor, as Mojang's server (1.26.71) sends it: the disc, and for how
/// long it has played. The client lets the notes rise by it.
fn jukebox_actor(x: i32, y: i32, z: i32, be: &Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("Jukebox".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    let disc = be.compound("RecordItem").map(super::item::ItemStack::from_nbt).filter(|s| !s.is_empty());
    let ticks = be.int("ticks_since_song_started").filter(|_| disc.is_some());
    if let Some(disc) = disc.as_ref().and_then(crate::bedrock::item_disk_nbt) {
        c.insert("RecordItem", Tag::Compound(disc));
    }
    c.insert("FinishedRecording", Tag::Byte(ticks.is_none() as i8));
    c.insert("TicksPlaying", Tag::Int(ticks.map_or(0, |t| t as i32 + 1)));
    c
}

/// Bedrock's `Conduit` block actor, as Mojang's server (1.26.71) sends it: whether it is
/// awake and the unique id of the mob it hunts (-1: none). The client draws the conduit
/// and plays its sounds itself. `be` is the Java block entity with the game's `Active`
/// and `target_id` added (none in chunk data: the conduit wakes up at its next check).
fn conduit_actor(x: i32, y: i32, z: i32, be: &Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("Conduit".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("Active", Tag::Byte(be.int("Active").unwrap_or(0) as i8));
    c.insert("Target", Tag::Long(be.int("target_id").unwrap_or(-1)));
    c
}

/// Bedrock's `BrushableBlock` block actor (suspicious sand and gravel), as Mojang's server
/// (1.26.71) sends it: the block's name, how many strokes it took and from which face
/// (6: none yet), the find once the first stroke settled it, and before that the loot
/// table, which for a block that has none is an empty one. `be` is the Java block entity
/// with the game's `hit_direction` and `brush_count` added while the block is brushed.
fn brushable_actor(state: u16, x: i32, y: i32, z: i32, be: &Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("BrushableBlock".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("type", Tag::String(format!("minecraft:{}", crate::data::blocks::registry().block_of(state).name)));
    let brushing = be.int("brush_count");
    c.insert("brush_count", Tag::Int(brushing.unwrap_or(0) as i32));
    c.insert("brush_direction", Tag::Byte(be.int("hit_direction").map_or(6, |d| d as i8)));
    let item = be.compound("item").map(super::item::ItemStack::from_nbt).filter(|s| !s.is_empty());
    if let Some(item) = item.as_ref().and_then(crate::bedrock::item_disk_nbt) {
        c.insert("item", Tag::Compound(item));
    } else if brushing.is_none() && item.is_none() {
        // The names of the tables in Bedrock's own data (the client does not read them).
        let table = match be.str("LootTable").map(|t| t.trim_start_matches("minecraft:")) {
            Some("archaeology/desert_pyramid") => "desert_pyramid_brushable_block",
            Some("archaeology/desert_well") => "desert_well_brushable_block",
            Some("archaeology/ocean_ruin_cold") => "cold_ocean_ruins_brushable_block",
            Some("archaeology/ocean_ruin_warm") => "warm_ocean_ruins_brushable_block",
            Some("archaeology/trail_ruins_common") => "trail_ruins_brushable_block_common",
            Some("archaeology/trail_ruins_rare") => "trail_ruins_brushable_block_rare",
            _ => "empty_brushable_block",
        };
        c.insert("LootTable", Tag::String(format!("loot_tables/entities/{table}.json")));
        c.insert("LootTableSeed", Tag::Int(be.long("LootTableSeed").unwrap_or(0) as i32));
    }
    c
}

/// Bedrock's `FlowerPot` block actor: the plant is a block state inside it (an empty pot
/// has none).
fn flower_pot_actor(state: u16, x: i32, y: i32, z: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("FlowerPot".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("isMovable", Tag::Byte(1));
    if let Some(plant) = tables::potted(state).and_then(|p| p.bedrock_plant()) {
        c.insert("PlantBlock", Tag::Compound(plant));
    }
    c
}

/// Whether Bedrock is sent the block once more after its block actor: a flower pot's
/// block stays the same when its plant changes, and the client only draws the new plant
/// when the block is updated after the actor arrived.
#[inline]
pub fn bedrock_update_twice(state: u16) -> bool {
    matches!(bedrock_kind(state), BedrockKind::Pot | BedrockKind::Potted)
}

/// Text typed into Bedrock's sign editor (one string with line breaks) as Java's four
/// lines: a line too wide for a Java sign wraps at its last space, as Bedrock shows it.
/// Bedrock's players may write `§` codes; each line gets those in force there.
pub fn sign_lines(text: &str, max_width: u32) -> [String; 4] {
    let mut lines: [Vec<(char, Coded)>; 4] = Default::default();
    let mut i = 0;
    let mut width = 0;
    for (c, codes) in coded(text) {
        let w = if c == '\n' { 0 } else { char_width(c) };
        if c != '\n' && width + w <= max_width {
            lines[i].push((c, codes));
            width += w;
            continue;
        }
        // Past the fourth line Bedrock's text is not shown: drop it.
        if i == 3 {
            break;
        }
        let mut carry = Vec::new();
        if c != '\n' {
            if let Some(at) = lines[i].iter().rposition(|(c, _)| *c == ' ') {
                carry = lines[i].split_off(at + 1);
                lines[i].truncate(at);
            }
            carry.push((c, codes));
        }
        i += 1;
        width = carry.iter().map(|(c, _)| char_width(*c)).sum();
        lines[i] = carry;
    }
    lines.map(|l| uncoded(&l))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_text_becomes_four_java_lines() {
        assert_eq!(sign_lines("Hello\nworld", 90), ["Hello", "world", "", ""]);
        assert_eq!(sign_lines("a\n\nb\nc\nd\ne", 90), ["a", "", "b", "c"]);
        // 15 six-pixel letters fit in 90 pixels; the 16th wraps, taking its word along.
        assert_eq!(sign_lines("aaaaaaa bbbbbbbb", 90), ["aaaaaaa", "bbbbbbbb", "", ""]);
        assert_eq!(sign_lines("aaaaaaaaaaaaaaaab", 90), ["aaaaaaaaaaaaaaa", "ab", "", ""]);
        // Codes take no room, and go on into the next lines.
        assert_eq!(sign_lines("\u{a7}caaaaaaaaaaaaaaa\nb\u{a7}rc\nd", 90), ["\u{a7}caaaaaaaaaaaaaaa", "\u{a7}cb\u{a7}rc", "d", ""]);
        // A colour ends bold on Java alone.
        assert_eq!(sign_lines("\u{a7}la\u{a7}cb\n\u{a7}9\u{a7}l", 90), ["\u{a7}la\u{a7}c\u{a7}lb", "", "", ""]);
    }

    #[test]
    fn coloured_lines_come_back_as_they_were() {
        for text in ["Hello\nyou\nand \u{a7}cyou", "\u{a7}cred\n\nred\u{a7}r plain", "\u{a7}lbold\nbold \u{a7}9\u{a7}lblue\u{a7}r\nplain", "a\n\u{a7}ob"] {
            let mut side = Compound::new();
            let lines = sign_lines(text, 90);
            side.insert("messages", Tag::List(8, lines.iter().map(|l| Tag::String(l.clone())).collect()));
            let shown = bedrock_sign_side(Some(&side), 90);
            assert_eq!(sign_lines(shown.str("Text").unwrap(), 90), lines, "{text:?}");
        }
        // A Java line in red leaves the next one plain.
        let mut red = Compound::new();
        red.insert("text", Tag::String("red".into()));
        red.insert("color", Tag::String("red".into()));
        let mut side = Compound::new();
        side.insert("messages", Tag::List(10, vec![Tag::Compound(red), Tag::String("plain".into())]));
        assert_eq!(bedrock_sign_side(Some(&side), 90).str("Text"), Some("\u{a7}cred\n\u{a7}rplain"));
    }

    #[test]
    fn java_sign_becomes_a_bedrock_actor() {
        let mut side = Compound::new();
        side.insert("messages", Tag::List(8, vec![Tag::String("Hi".into()), Tag::String("there".into()), Tag::String(String::new()), Tag::String(String::new())]));
        side.insert("color", Tag::String("red".into()));
        side.insert("has_glowing_text", Tag::Byte(1));
        let mut be = Compound::new();
        be.insert("front_text", Tag::Compound(side));
        be.insert("is_waxed", Tag::Byte(1));
        let a = bedrock_actor("sign", 1, 2, 3, Some(&be)).unwrap();
        assert_eq!(a.str("id"), Some("Sign"));
        let front = a.compound("FrontText").unwrap();
        assert_eq!(front.str("Text"), Some("Hi\nthere"));
        assert_eq!(front.int("SignTextColor"), Some(0xffb02e26u32 as i32 as i64));
        assert_eq!(front.int("IgnoreLighting"), Some(1));
        assert_eq!(a.compound("BackText").unwrap().str("Text"), Some(""));
        assert_eq!(a.int("IsWaxed"), Some(1));
        assert_eq!(bedrock_actor("hanging_sign", 0, 0, 0, None).unwrap().str("id"), Some("HangingSign"));
        assert!(bedrock_actor("chest", 0, 0, 0, None).is_none());
    }
}
