//! Forms: something a plugin asks a player, said once and shown by each edition in its own
//! way. A Bedrock player gets a form (`ModalFormRequest`, JSON the game lays out itself), a
//! Java player a dialog (`show_dialog`, an inline definition), and what they answer comes
//! back here as the same [`Answer`] whichever game sent it.
//!
//! Nothing a client sends is trusted: an answer is read against the form it answers, and
//! one that does not fit (a button the form does not have, a choice out of range) is
//! dropped.

use crate::nbt::{Compound, Tag};
use crate::plugin::pictured::Picture;
use crate::text::Text;
use crate::plugin::{DrawnOver, DrawnPiece, DrawnText, item_boards};
use serde_json::{Value as Json, json};

/// One row of an input form.
#[derive(Debug, Clone, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Field {
    /// A line of text, nothing to fill in.
    Label(String),
    Text {
        label: String,
        placeholder: String,
        initial: String,
        max_len: u32,
    },
    Toggle {
        label: String,
        initial: bool,
    },
    Dropdown {
        label: String,
        options: Vec<String>,
        initial: u32,
    },
    Slider {
        label: String,
        min: f32,
        max: f32,
        step: f32,
        initial: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Form {
    /// A text and buttons to pick from. The pictures are those of the first buttons, in order. Java players
    /// with the pack see `drawn` in place of all that, if it is there.
    Buttons { title: String, body: String, buttons: Vec<String>, pictures: Vec<Option<Picture>>, drawn: Option<Box<Drawn>> },
    /// A question with two answers.
    Confirm { title: String, body: String, yes: String, no: String },
    /// Fields to fill in and a button that sends them.
    Input { title: String, fields: Vec<Field>, submit: String },
}

/// What a plugin draws in place of a form's text and buttons.
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Drawn(#[serde(with = "crate::replay::codec::drawn_text")] pub DrawnText);

impl PartialEq for Drawn {
    fn eq(&self, other: &Drawn) -> bool {
        format!("{self:?}") == format!("{other:?}")
    }
}

/// What one field of an input form holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A label holds nothing.
    Empty,
    Text(String),
    Toggle(bool),
    Choice(u32),
    Number(f32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Closed,
    Button(u32),
    Confirmed(bool),
    Values(Vec<Value>),
}

/// An answer as a client sent it: a Java custom click's payload, or a Bedrock form
/// response's JSON (None: the player closed the form).
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Raw {
    Java(Option<Tag>),
    Bedrock(Option<String>),
}

impl Raw {
    /// Whether the player closed the form without an answer.
    pub fn is_closed(&self) -> bool {
        match self {
            Raw::Java(payload) => matches!(payload, Some(Tag::Compound(p)) if p.get("closed").is_some()),
            Raw::Bedrock(data) => data.as_deref().is_none_or(|d| d.trim() == "null"),
        }
    }
}

/// The id of the custom click a Java dialog's buttons send.
pub const JAVA_CLICK: &str = "flint:form";

const MAX_TEXT: usize = 256;
/// A choice may say more in the lines after its first one.
const MAX_CHOICE: usize = 1024;
const MAX_BODY: usize = 4096;
const MAX_ROWS: usize = 32;
const MAX_BUTTONS: usize = 128;
const MAX_PIECES: usize = 8192;
const MAX_DRAWN: usize = 65536;
const MAX_OPTIONS: usize = 64;

fn short(what: &str, s: &str, max: usize) -> Result<(), String> {
    if s.chars().count() > max { Err(format!("{what} is longer than {max} characters")) } else { Ok(()) }
}

/// The key of field `i` in a Java dialog.
fn key(i: usize) -> String {
    format!("f{i}")
}

pub(crate) fn text(s: &str) -> Tag {
    Text::plain(s).0
}

/// A text as the beginning of a component that says more of it.
fn told(s: String) -> Vec<(&'static str, Tag)> {
    match Text::plain(s).0 {
        t @ Tag::String(_) => vec![("text", t)],
        coloured => vec![("text", text("")), ("extra", Tag::List(10, vec![coloured]))],
    }
}

pub(crate) fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    Tag::Compound(Compound::of(entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}

/// What is on a dialog's button: its words, behind the picture if it has one.
pub(crate) fn pictured(words: &str, picture: Option<&Option<Picture>>) -> Tag {
    let Some(shown) = picture.and_then(|p| p.as_ref()?.java()) else { return text(words) };
    let words = if words.is_empty() { Vec::new() } else { vec![compound(told(format!(" {words}")))] };
    compound(vec![("text", text("")), ("extra", Tag::List(10, [shown].into_iter().chain(words).collect()))])
}

/// A click that tells the server `what` about form `id`. `kind`: what says that it is one.
fn clicked(key: &str, kind: &str, id: u32, what: (&str, Tag)) -> Tag {
    compound(vec![(key, text(kind)), ("id", text(JAVA_CLICK)), ("payload", compound(vec![("form", Tag::Int(id as i32)), what]))])
}

/// A dialog button that tells the server `what` about form `id`.
fn button(label: Tag, id: u32, what: (&str, Tag)) -> Tag {
    compound(vec![("label", label), ("action", clicked("type", "minecraft:custom", id, what))])
}

/// The button for choice `i` of a form with buttons. What its words say after the first line is
/// shown when it is pointed at.
fn choice(words: &str, picture: Option<&Option<Picture>>, id: u32, i: usize) -> Tag {
    let (label, about) = words.split_once('\n').unwrap_or((words, ""));
    let mut b = button(pictured(label, picture), id, ("button", Tag::Int(i as i32)));
    if let Tag::Compound(b) = &mut b
        && !about.is_empty()
    {
        b.insert("tooltip", text(about));
    }
    b
}

/// The button a dialog shows for leaving it, which the Escape key presses too: without
/// one the client closes the dialog and tells nobody.
fn cancel(id: u32) -> Tag {
    button(compound(vec![("translate", text("gui.cancel"))]), id, ("closed", Tag::Byte(1)))
}

pub(crate) fn body(lines: &[&str]) -> Tag {
    let lines = lines.iter().map(|l| compound(vec![("type", text("minecraft:plain_message")), ("contents", text(l)), ("width", Tag::Int(300))])).collect();
    Tag::List(10, lines)
}

/// The id of a font or of a look for items, as the game reads it.
fn is_id(id: &str) -> bool {
    let part = |s: &str, more: &str| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b) || more.as_bytes().contains(&b))
    };
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    id.len() <= 256 && part(ns, "") && part(path, "/")
}

/// The game's 16, or `#rrggbb`.
fn is_color(c: &str) -> bool {
    const NAMES: [&str; 16] = [
        "black",
        "dark_blue",
        "dark_green",
        "dark_aqua",
        "dark_red",
        "dark_purple",
        "gold",
        "gray",
        "dark_gray",
        "blue",
        "green",
        "aqua",
        "red",
        "light_purple",
        "yellow",
        "white",
    ];
    NAMES.contains(&c) || c.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Whether a drawn screen for a form with so many buttons can be shown.
fn check_drawn(d: &DrawnText, buttons: usize) -> Result<(), String> {
    if !(1..=1024).contains(&d.width) || !(20..=400).contains(&d.close_width) {
        return Err(format!("the drawn screen is {} wide and its button {}: that can be 1 to 1024, and 20 to 400", d.width, d.close_width));
    }
    if d.pieces.is_empty() || d.pieces.len() + d.close.len() > MAX_PIECES {
        return Err(format!("the drawn screen has 1 to {MAX_PIECES} pieces, not {}", d.pieces.len() + d.close.len()));
    }
    let mut letters = 0;
    for p in d.pieces.iter().chain(&d.close) {
        letters += p.text.len() + p.hint.as_ref().map_or(0, String::len);
        if let Some(font) = p.font.as_ref().filter(|f| !is_id(f)) {
            return Err(format!("\"{font}\" on the drawn screen is not the id of a font"));
        }
        if let Some(color) = p.color.as_ref().filter(|c| !is_color(c)) {
            return Err(format!("\"{color}\" on the drawn screen is not a color: they are #rrggbb, or called gold, dark_red and so on"));
        }
        if let Some(b) = p.button.filter(|b| *b as usize >= buttons) {
            return Err(format!("the drawn screen has something that presses button {b}, and there are {buttons}, counted from 0"));
        }
        if let Some(hint) = &p.hint {
            short("a hint", hint, MAX_CHOICE)?;
        }
    }
    if letters > MAX_DRAWN {
        return Err(format!("the drawn screen is longer than {MAX_DRAWN} characters"));
    }
    match &d.over {
        Some(DrawnOver::Model(id)) if !is_id(id) => Err(format!("\"{id}\" on the drawn screen is not the id of a look for items")),
        Some(DrawnOver::Items(shown)) => {
            let lines = 1 + d.pieces.iter().map(|p| p.text.matches('\n').count() as u32).sum::<u32>();
            item_boards::fits(shown, [d.width, lines * item_boards::LINE])
        }
        _ => Ok(()),
    }
}

/// The pieces of a drawn screen as one text. What they say nothing of (a shadow, how they are
/// written) is not there. `id`: the form's, if they can press its buttons.
fn drawn_text(pieces: &[DrawnPiece], id: Option<u32>) -> Tag {
    let piece = |p: &DrawnPiece| {
        let mut t = told(p.text.clone());
        t.extend(p.font.as_ref().map(|f| ("font", text(f))));
        t.extend(p.color.as_ref().map(|c| ("color", text(c))));
        if let (Some(b), Some(id)) = (p.button, id) {
            t.push(("click_event", clicked("action", "custom", id, ("button", Tag::Int(b as i32)))));
        }
        t.extend(p.hint.as_ref().map(|h| ("hover_event", compound(vec![("action", text("show_text")), ("value", text(h))]))));
        compound(t)
    };
    compound(vec![("text", text("")), ("color", text("white")), ("shadow_color", Tag::Int(0)), ("extra", Tag::List(10, pieces.iter().map(piece).collect()))])
}

/// A drawn screen as a Java dialog. It stays until the server takes it away or puts another in its
/// place ([`Form::is_drawn`]): if the client closed it with each click, the next page would come to
/// an empty screen, with the mouse back in the middle.
fn drawn(d: &DrawnText, id: u32) -> Tag {
    let mut body =
        vec![compound(vec![("type", text("minecraft:plain_message")), ("contents", drawn_text(&d.pieces, Some(id))), ("width", Tag::Int(d.width as i32))])];
    let look = |id: &str| ("minecraft:item_model", text(id));
    let components = match &d.over {
        None => None,
        Some(DrawnOver::Model(id)) => Some(vec![look(id)]),
        Some(DrawnOver::Items(shown)) => {
            let (id, there) = item_boards::stack(shown);
            Some(vec![look(&id), ("minecraft:custom_model_data", Tag::Compound(there))])
        }
    };
    if let Some(components) = components {
        let item = compound(vec![("id", text("minecraft:paper")), ("count", Tag::Int(1)), ("components", compound(components))]);
        let plain = |what| (what, Tag::Byte(0));
        body.push(compound(vec![
            ("type", text("minecraft:item")),
            ("item", item),
            plain("show_decorations"),
            plain("show_tooltip"),
            ("width", Tag::Int(1)),
            ("height", Tag::Int(1)),
        ]));
    }
    let mut close = cancel(id);
    if let Tag::Compound(c) = &mut close {
        c.insert("width", Tag::Int(d.close_width as i32));
        if !d.close.is_empty() {
            c.insert("label", drawn_text(&d.close, None));
        }
    }
    compound(vec![
        ("type", text("minecraft:notice")),
        ("title", text("")),
        ("body", Tag::List(10, body)),
        ("action", close),
        ("can_close_with_escape", Tag::Byte(1)),
        ("pause", Tag::Byte(0)),
        ("after_action", text("none")),
    ])
}

impl Field {
    /// What stands beside it.
    pub fn label(&self) -> &str {
        match self {
            Field::Label(l) => l,
            Field::Text { label, .. } | Field::Toggle { label, .. } | Field::Dropdown { label, .. } | Field::Slider { label, .. } => label,
        }
    }

    fn check(&self) -> Result<(), String> {
        match self {
            Field::Label(l) => short("a label", l, MAX_BODY),
            Field::Text { label, placeholder, initial, max_len } => {
                short("a field's label", label, MAX_TEXT)?;
                short("a placeholder", placeholder, MAX_TEXT)?;
                if !(1..=MAX_TEXT as u32).contains(max_len) {
                    return Err(format!("a text field takes 1 to {MAX_TEXT} characters, not {max_len}"));
                }
                short("a text field's initial text", initial, *max_len as usize)
            }
            Field::Toggle { label, .. } => short("a field's label", label, MAX_TEXT),
            Field::Dropdown { label, options, initial } => {
                short("a field's label", label, MAX_TEXT)?;
                if options.is_empty() || options.len() > MAX_OPTIONS {
                    return Err(format!("a dropdown has 1 to {MAX_OPTIONS} options, not {}", options.len()));
                }
                for o in options {
                    short("an option", o, MAX_TEXT)?;
                }
                if *initial as usize >= options.len() {
                    Err(format!("a dropdown's initial choice {initial} is not one of its {} options", options.len()))
                } else {
                    Ok(())
                }
            }
            Field::Slider { label, min, max, step, initial } => {
                short("a field's label", label, MAX_TEXT)?;
                if ![min, max, step, initial].iter().all(|v| v.is_finite()) || min >= max || *step <= 0.0 {
                    return Err("a slider needs min below max and a step above 0".into());
                }
                if initial < min || initial > max { Err(format!("a slider's initial value {initial} is outside {min} to {max}")) } else { Ok(()) }
            }
        }
    }
}

impl Form {
    /// Whether the form can be shown: an error says what is wrong with it.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Form::Buttons { title, body, buttons, pictures, drawn } => {
                short("the title", title, MAX_TEXT)?;
                short("the text", body, MAX_BODY)?;
                if buttons.is_empty() || buttons.len() > MAX_BUTTONS {
                    return Err(format!("a form has 1 to {MAX_BUTTONS} buttons, not {}", buttons.len()));
                }
                if pictures.len() > buttons.len() {
                    return Err(format!("the form has more pictures ({}) than buttons ({})", pictures.len(), buttons.len()));
                }
                buttons.iter().try_for_each(|b| short("a button", b, MAX_CHOICE))?;
                pictures.iter().flatten().try_for_each(Picture::check)?;
                drawn.as_ref().map_or(Ok(()), |d| check_drawn(&d.0, buttons.len()))
            }
            Form::Confirm { title, body, yes, no } => {
                short("the title", title, MAX_TEXT)?;
                short("the text", body, MAX_BODY)?;
                short("a button", yes, MAX_TEXT)?;
                short("a button", no, MAX_TEXT)
            }
            Form::Input { title, fields, submit } => {
                short("the title", title, MAX_TEXT)?;
                short("a button", submit, MAX_TEXT)?;
                if fields.is_empty() || fields.len() > MAX_ROWS {
                    return Err(format!("a form has 1 to {MAX_ROWS} fields, not {}", fields.len()));
                }
                fields.iter().try_for_each(Field::check)
            }
        }
    }

    /// All that can be read on it.
    pub fn words(&self) -> Vec<&str> {
        match self {
            Form::Buttons { title, body, buttons, .. } => [title, body].into_iter().chain(buttons).map(String::as_str).collect(),
            Form::Confirm { title, body, yes, no } => vec![title, body, yes, no],
            Form::Input { title, fields, submit } => {
                let mut words = vec![title.as_str()];
                for f in fields {
                    words.push(f.label());
                    match f {
                        Field::Text { placeholder, initial, .. } => words.extend([placeholder.as_str(), initial]),
                        Field::Dropdown { options, .. } => words.extend(options.iter().map(String::as_str)),
                        _ => {}
                    }
                }
                words.push(submit);
                words
            }
        }
    }

    /// What its fields hold before anybody touches them.
    pub fn untouched(&self) -> Vec<Value> {
        let Form::Input { fields, .. } = self else { return Vec::new() };
        let value = |f: &Field| match f {
            Field::Label(_) => Value::Empty,
            Field::Text { initial, .. } => Value::Text(initial.clone()),
            Field::Toggle { initial, .. } => Value::Toggle(*initial),
            Field::Dropdown { initial, .. } => Value::Choice(*initial),
            Field::Slider { initial, .. } => Value::Number(*initial),
        };
        fields.iter().map(value).collect()
    }

    /// An answer to this form as a client of an edition sends it (what [`Form::answer`] reads).
    pub fn reply(&self, id: u32, edition: super::Edition, answer: &Answer) -> Raw {
        if edition == super::Edition::Bedrock {
            let json = match answer {
                Answer::Closed => return Raw::Bedrock(None),
                Answer::Button(b) => json!(b),
                Answer::Confirmed(yes) => json!(yes),
                Answer::Values(values) => values
                    .iter()
                    .map(|v| match v {
                        Value::Empty => Json::Null,
                        Value::Text(t) => json!(t),
                        Value::Toggle(on) => json!(on),
                        Value::Choice(n) => json!(n),
                        Value::Number(n) => json!(n),
                    })
                    .collect(),
            };
            return Raw::Bedrock(Some(json.to_string()));
        }
        let mut c = Compound::new();
        c.insert("form", Tag::Int(id as i32));
        match answer {
            Answer::Closed => c.insert("closed", Tag::Byte(1)),
            Answer::Button(b) => c.insert("button", Tag::Int(*b as i32)),
            Answer::Confirmed(yes) => c.insert("confirmed", Tag::Byte(*yes as i8)),
            Answer::Values(values) => {
                for (i, v) in values.iter().enumerate() {
                    let tag = match v {
                        Value::Empty => continue,
                        Value::Text(t) => text(t),
                        Value::Toggle(on) => Tag::Byte(*on as i8),
                        Value::Choice(n) => Tag::String(n.to_string()),
                        Value::Number(n) => Tag::Float(*n),
                    };
                    c.insert(&key(i), tag);
                }
            }
        }
        Raw::Java(Some(Tag::Compound(c)))
    }

    /// What closing the form without an answer means.
    pub fn closed(&self) -> Answer {
        match self {
            Form::Buttons { buttons, .. } if buttons.len() == 1 => Answer::Button(0),
            Form::Confirm { .. } => Answer::Confirmed(false),
            _ => Answer::Closed,
        }
    }

    /// Whether Java players may see something the plugin draws, which they do not close themselves.
    pub fn is_drawn(&self) -> bool {
        matches!(self, Form::Buttons { drawn: Some(_), .. })
    }

    /// The form as players of Java see it who have the server's pack and the newest version of the
    /// game: what the plugin draws, if it does.
    pub fn java_with_pack(&self, id: u32) -> Tag {
        match self {
            Form::Buttons { drawn: Some(d), .. } => drawn(&d.0, id),
            _ => self.java(id),
        }
    }

    /// The form as a Java dialog (an inline `minecraft:dialog` definition). Every button
    /// sends the custom click [`JAVA_CLICK`] with the form's `id` in its payload.
    pub fn java(&self, id: u32) -> Tag {
        let mut d = Compound::new();
        let common = |d: &mut Compound, kind: &str, title: &str, lines: &[&str]| {
            d.insert("type", text(kind));
            d.insert("title", text(title));
            if !lines.is_empty() {
                d.insert("body", body(lines));
            }
        };
        let lines = |b: &str| if b.is_empty() { vec![] } else { vec![b.to_string()] };
        match self {
            Form::Buttons { title, body, buttons, pictures, .. } if buttons.len() == 1 => {
                let l = lines(body);
                common(&mut d, "minecraft:notice", title, &l.iter().map(String::as_str).collect::<Vec<_>>());
                d.insert("action", choice(&buttons[0], pictures.first(), id, 0));
            }
            Form::Buttons { title, body, buttons, pictures, .. } => {
                let l = lines(body);
                common(&mut d, "minecraft:multi_action", title, &l.iter().map(String::as_str).collect::<Vec<_>>());
                let action = |(i, b): (usize, &String)| choice(b, pictures.get(i), id, i);
                d.insert("actions", Tag::List(10, buttons.iter().enumerate().map(action).collect()));
                d.insert("columns", Tag::Int(1));
                d.insert("exit_action", cancel(id));
            }
            Form::Confirm { title, body, yes, no } => {
                let l = lines(body);
                common(&mut d, "minecraft:confirmation", title, &l.iter().map(String::as_str).collect::<Vec<_>>());
                d.insert("yes", button(text(yes), id, ("confirmed", Tag::Byte(1))));
                d.insert("no", button(text(no), id, ("confirmed", Tag::Byte(0))));
            }
            Form::Input { title, fields, submit } => {
                // A dialog has its text above its inputs: the labels go there, in order.
                let labels: Vec<&str> = fields
                    .iter()
                    .filter_map(|f| match f {
                        Field::Label(l) => Some(l.as_str()),
                        _ => None,
                    })
                    .collect();
                common(&mut d, "minecraft:multi_action", title, &labels);
                let mut inputs = Vec::new();
                for (i, f) in fields.iter().enumerate() {
                    let mut e = vec![("key", Tag::String(key(i)))];
                    match f {
                        Field::Label(_) => continue,
                        Field::Text { label, initial, max_len, .. } => {
                            e.push(("type", text("minecraft:text")));
                            e.push(("label", text(label)));
                            e.push(("initial", text(initial)));
                            e.push(("max_length", Tag::Int(*max_len as i32)));
                        }
                        Field::Toggle { label, initial } => {
                            e.push(("type", text("minecraft:boolean")));
                            e.push(("label", text(label)));
                            e.push(("initial", Tag::Byte(*initial as i8)));
                        }
                        Field::Dropdown { label, options, initial } => {
                            e.push(("type", text("minecraft:single_option")));
                            e.push(("label", text(label)));
                            let options = options
                                .iter()
                                .enumerate()
                                .map(|(n, o)| {
                                    compound(vec![
                                        ("id", Tag::String(n.to_string())),
                                        ("display", text(o)),
                                        ("initial", Tag::Byte((n as u32 == *initial) as i8)),
                                    ])
                                })
                                .collect();
                            e.push(("options", Tag::List(10, options)));
                        }
                        Field::Slider { label, min, max, step, initial } => {
                            e.push(("type", text("minecraft:number_range")));
                            e.push(("label", text(label)));
                            e.push(("start", Tag::Float(*min)));
                            e.push(("end", Tag::Float(*max)));
                            e.push(("step", Tag::Float(*step)));
                            e.push(("initial", Tag::Float(*initial)));
                        }
                    }
                    inputs.push(compound(e));
                }
                if !inputs.is_empty() {
                    d.insert("inputs", Tag::List(10, inputs));
                }
                // The one button that sends what the inputs hold, each under its key.
                let send = compound(vec![
                    ("type", text("minecraft:dynamic/custom")),
                    ("id", text(JAVA_CLICK)),
                    ("additions", compound(vec![("form", Tag::Int(id as i32))])),
                ]);
                d.insert("actions", Tag::List(10, vec![compound(vec![("label", text(submit)), ("action", send)])]));
                d.insert("columns", Tag::Int(1));
                d.insert("exit_action", cancel(id));
            }
        }
        d.insert("can_close_with_escape", Tag::Byte(1));
        d.insert("pause", Tag::Byte(0));
        d.insert("after_action", text("close"));
        Tag::Compound(d)
    }

    /// The form as the JSON a Bedrock client lays out.
    pub fn bedrock(&self) -> String {
        crate::text::for_bedrock(&self.laid_out()).into_owned()
    }

    fn laid_out(&self) -> String {
        let own = crate::plugin::content::get().is_some_and(|r| r.restyles_forms());
        let light = |s: &str| if own { s.to_owned() } else { on_light(s) };
        match self {
            Form::Buttons { title, body, buttons, pictures, .. } => {
                let picture = |i: usize| pictures.get(i)?.as_ref()?.bedrock();
                let button = |(i, b): (usize, &String)| match picture(i) {
                    Some(path) => json!({ "text": light(b), "image": { "type": "path", "data": path } }),
                    None => json!({ "text": light(b) }),
                };
                json!({ "type": "form", "title": light(title), "content": body, "buttons": buttons.iter().enumerate().map(button).collect::<Vec<_>>() })
            }
            Form::Confirm { title, body, yes, no } => {
                json!({ "type": "modal", "title": light(title), "content": body, "button1": light(yes), "button2": light(no) })
            }
            Form::Input { title, fields, submit } => {
                let rows: Vec<Json> = fields
                    .iter()
                    .map(|f| match f {
                        Field::Label(l) => json!({ "type": "label", "text": l }),
                        Field::Text { label, placeholder, initial, .. } => {
                            json!({ "type": "input", "text": label, "placeholder": placeholder, "default": initial })
                        }
                        Field::Toggle { label, initial } => json!({ "type": "toggle", "text": label, "default": initial }),
                        Field::Dropdown { label, options, initial } => json!({ "type": "dropdown", "text": label, "options": options, "default": initial }),
                        Field::Slider { label, min, max, step, initial } => {
                            // (0.1 and not the 0.10000000149011612 that the same number is with more digits.)
                            let short = |v: &f32| v.to_string().parse::<f64>().unwrap_or(f64::from(*v));
                            json!({ "type": "slider", "text": label, "min": short(min), "max": short(max), "step": short(step), "default": short(initial) })
                        }
                    })
                    .collect();
                json!({ "type": "custom_form", "title": light(title), "content": rows, "submit": light(submit) })
            }
        }
        .to_string()
    }

    /// Read a client's answer to this form, shown under `id`. None when it is not an
    /// answer this form can have (it is then ignored and the form stays open, as far as
    /// the server knows).
    pub fn answer(&self, id: u32, raw: &Raw) -> Option<Answer> {
        match raw {
            Raw::Java(payload) => self.java_answer(id, payload.as_ref()?),
            Raw::Bedrock(None) => Some(self.closed()),
            Raw::Bedrock(Some(data)) => self.bedrock_answer(serde_json::from_str(data.trim()).ok()?),
        }
    }

    fn java_answer(&self, id: u32, payload: &Tag) -> Option<Answer> {
        let Tag::Compound(p) = payload else { return None };
        if p.int("form") != Some(id as i64) {
            return None;
        }
        if p.get("closed").is_some() {
            return Some(self.closed());
        }
        match self {
            Form::Buttons { buttons, .. } => {
                let b = p.int("button")?;
                (0..buttons.len() as i64).contains(&b).then_some(Answer::Button(b as u32))
            }
            Form::Confirm { .. } => Some(Answer::Confirmed(p.int("confirmed")? != 0)),
            Form::Input { fields, .. } => {
                let mut out = Vec::with_capacity(fields.len());
                for (i, f) in fields.iter().enumerate() {
                    let v = p.get(&key(i));
                    out.push(match f {
                        Field::Label(_) => Value::Empty,
                        Field::Text { max_len, .. } => Value::Text(v?.as_str()?.chars().take(*max_len as usize).collect()),
                        // The game sends a byte; text is taken too.
                        Field::Toggle { .. } => Value::Toggle(match v? {
                            Tag::String(s) => s == "true" || s == "1",
                            t => t.as_i64()? != 0,
                        }),
                        Field::Dropdown { options, .. } => {
                            let n: u32 = v?.as_str()?.parse().ok()?;
                            ((n as usize) < options.len()).then_some(Value::Choice(n))?
                        }
                        Field::Slider { min, max, .. } => Value::Number(number(v?.as_f64()?, *min, *max)?),
                    });
                }
                Some(Answer::Values(out))
            }
        }
    }

    fn bedrock_answer(&self, data: Json) -> Option<Answer> {
        if data.is_null() {
            return Some(self.closed());
        }
        match self {
            Form::Buttons { buttons, .. } => {
                let b = data.as_u64()?;
                (b < buttons.len() as u64).then_some(Answer::Button(b as u32))
            }
            Form::Confirm { .. } => Some(Answer::Confirmed(data.as_bool()?)),
            Form::Input { fields, .. } => {
                let got = data.as_array()?;
                // One entry for every row; some versions of the game leave the labels out.
                let inputs = fields.iter().filter(|f| !matches!(f, Field::Label(_))).count();
                let skip_labels = got.len() == inputs && inputs != fields.len();
                if got.len() != fields.len() && !skip_labels {
                    return None;
                }
                let mut got = got.iter();
                let mut out = Vec::with_capacity(fields.len());
                for f in fields {
                    if matches!(f, Field::Label(_)) {
                        if !skip_labels {
                            got.next();
                        }
                        out.push(Value::Empty);
                        continue;
                    }
                    let v = got.next()?;
                    out.push(match f {
                        Field::Label(_) => Value::Empty,
                        Field::Text { max_len, .. } => Value::Text(v.as_str()?.chars().take(*max_len as usize).collect()),
                        Field::Toggle { .. } => Value::Toggle(v.as_bool()?),
                        Field::Dropdown { options, .. } => {
                            let n = v.as_u64()?;
                            (n < options.len() as u64).then_some(Value::Choice(n as u32))?
                        }
                        Field::Slider { min, max, .. } => Value::Number(number(v.as_f64()?, *min, *max)?),
                    });
                }
                Some(Answer::Values(out))
            }
        }
    }
}

/// A slider's value as a client sent it, kept inside the slider.
fn number(v: f64, min: f32, max: f32) -> Option<f32> {
    v.is_finite().then(|| (v as f32).clamp(min, max))
}

/// Words for a button or a title of a form. Those are light grey in Bedrock's game, with dark words, and dark
/// with white words in Java's: white and grey become the game's own colour here, and a bright colour the dark
/// one of its kind. (What is under the title is dark in both.)
fn on_light(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    // What `§r` would end along with the colour.
    let mut ways = String::new();
    let mut rest = words.chars();
    while let Some(c) = rest.next() {
        let code = if c == '§' { rest.next() } else { None };
        let Some(code) = code else {
            out.push(c);
            continue;
        };
        out.push('§');
        match code {
            'f' | '7' | 'h' | 'i' => {
                out.push('r');
                out += &ways;
                continue;
            }
            'r' => ways.clear(),
            'k' | 'l' | 'o' => ways.extend(['§', code]),
            _ => {}
        }
        out.push(match code {
            'a' => '2',
            'b' | 's' => '3',
            'c' => '4',
            'd' => '5',
            // (Copper: Java has no dark yellow.)
            'e' | '6' | 'g' | 'p' => 'n',
            other => other,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Edition;

    fn menu() -> Form {
        Form::Buttons { title: "Kits".into(), body: "Pick one".into(), buttons: vec!["Miner".into(), "Farmer".into(), "§cNone".into()], pictures: Vec::new(), drawn: None }
    }

    fn settings() -> Form {
        Form::Input {
            title: "Settings".into(),
            fields: vec![
                Field::Label("Your home".into()),
                Field::Text { label: "Name".into(), placeholder: "home".into(), initial: "base".into(), max_len: 8 },
                Field::Toggle { label: "Public".into(), initial: false },
                Field::Dropdown { label: "Colour".into(), options: vec!["Red".into(), "Green".into(), "Blue".into()], initial: 1 },
                Field::Slider { label: "Size".into(), min: 1.0, max: 10.0, step: 1.0, initial: 3.0 },
            ],
            submit: "Save".into(),
        }
    }

    fn java(entries: Vec<(&str, Tag)>) -> Raw {
        Raw::Java(Some(compound(entries)))
    }

    fn bedrock(s: &str) -> Raw {
        Raw::Bedrock(Some(s.to_string()))
    }

    #[test]
    fn buttons_have_pictures_beside_their_words() {
        let sword = Some(Picture::Item("minecraft:iron_sword".into()));
        let shown = |buttons: &[&str], pictures| Form::Buttons {
            title: "Kits".into(),
            body: String::new(),
            buttons: buttons.iter().map(|b| b.to_string()).collect(),
            pictures,
            drawn: None,
        };
        let form = shown(&["Miner", "Fighter", "Nobody"], vec![None, sword.clone()]);
        assert_eq!(form.check(), Ok(()));
        let json: Json = serde_json::from_str(&form.bedrock()).unwrap();
        assert_eq!(
            json["buttons"],
            json!([{ "text": "Miner" }, { "text": "Fighter", "image": { "type": "path", "data": "textures/items/iron_sword" } }, { "text": "Nobody" }])
        );
        // Java has them in the words of the button.
        let labels = |form: &Form| -> Vec<Tag> {
            let Tag::Compound(d) = form.java(7) else { panic!() };
            let of = |t: &Tag| if let Tag::Compound(a) = t { a.get("label").unwrap().clone() } else { panic!() };
            match d.get("actions") {
                Some(Tag::List(_, l)) => l.iter().map(of).collect(),
                _ => vec![of(d.get("action").unwrap())],
            }
        };
        let picture = sword.as_ref().and_then(Picture::java).unwrap();
        let with = |words: &str| compound(vec![("text", text("")), ("extra", Tag::List(10, vec![picture.clone(), compound(vec![("text", text(words))])]))]);
        assert_eq!(labels(&form), [text("Miner"), with(" Fighter"), text("Nobody")]);
        assert_eq!(labels(&shown(&["OK"], vec![sword.clone()])), [with(" OK")]);
        // A picture nobody has, and one too many.
        let none = Some(Picture::Item("minecraft:nothing".into()));
        assert_eq!(shown(&["A"], vec![none]).check().unwrap_err(), "a button cannot show \"minecraft:nothing\": there is no such item");
        assert_eq!(shown(&["A"], vec![None, sword]).check().unwrap_err(), "the form has more pictures (2) than buttons (1)");
    }

    #[test]
    fn forms_with_mistakes_are_refused_with_the_reason() {
        assert_eq!(menu().check(), Ok(()));
        assert_eq!(settings().check(), Ok(()));
        let none = Form::Buttons { title: "t".into(), body: String::new(), buttons: vec![], pictures: vec![], drawn: None };
        assert_eq!(none.check().unwrap_err(), "a form has 1 to 128 buttons, not 0");
        // A choice may say a good deal in its further lines.
        let one =
            |more: usize| Form::Buttons { title: "t".into(), body: String::new(), buttons: vec![format!("A quest\n{}", "x".repeat(more))], pictures: vec![], drawn: None };
        assert_eq!(one(1016).check(), Ok(()));
        assert_eq!(one(1017).check().unwrap_err(), "a button is longer than 1024 characters");
        let bad = |f: Field| Form::Input { title: "t".into(), fields: vec![f], submit: "ok".into() }.check().unwrap_err();
        assert_eq!(
            bad(Field::Text { label: "l".into(), placeholder: String::new(), initial: "too long".into(), max_len: 3 }),
            "a text field's initial text is longer than 3 characters"
        );
        assert_eq!(
            bad(Field::Dropdown { label: "l".into(), options: vec!["a".into()], initial: 1 }),
            "a dropdown's initial choice 1 is not one of its 1 options"
        );
        assert_eq!(bad(Field::Slider { label: "l".into(), min: 5.0, max: 1.0, step: 1.0, initial: 2.0 }), "a slider needs min below max and a step above 0");
        assert_eq!(bad(Field::Slider { label: "l".into(), min: 0.0, max: 1.0, step: 0.5, initial: 2.0 }), "a slider's initial value 2 is outside 0 to 1");
    }

    #[test]
    fn bright_words_are_darker_on_light_buttons() {
        assert_eq!(on_light("Buy §aone§r or §etwo"), "Buy §2one§r or §ntwo");
        assert_eq!(on_light("§l§fBold §7still§r not"), "§l§r§lBold §r§lstill§r not");
        assert_eq!(on_light("§8dark §1stays§"), "§8dark §1stays§");
        let ask = Form::Confirm { title: "§fSure?".into(), body: "§fReally".into(), yes: "§aYes".into(), no: "§cNo".into() };
        let j: Json = serde_json::from_str(&ask.bedrock()).unwrap();
        assert_eq!(j, json!({"type": "modal", "title": "§rSure?", "content": "§fReally", "button1": "§2Yes", "button2": "§4No"}));
    }

    #[test]
    fn a_bedrock_form_is_the_json_the_game_lays_out() {
        let j: Json = serde_json::from_str(&menu().bedrock()).unwrap();
        assert_eq!(j, json!({"type": "form", "title": "Kits", "content": "Pick one", "buttons": [{"text": "Miner"}, {"text": "Farmer"}, {"text": "§4None"}]}));
        let ask = Form::Confirm { title: "Sure?".into(), body: "Really".into(), yes: "Yes".into(), no: "No".into() };
        let j: Json = serde_json::from_str(&ask.bedrock()).unwrap();
        assert_eq!(j, json!({"type": "modal", "title": "Sure?", "content": "Really", "button1": "Yes", "button2": "No"}));
        let j: Json = serde_json::from_str(&settings().bedrock()).unwrap();
        assert_eq!(j["type"], "custom_form");
        assert_eq!(j["submit"], "Save");
        assert_eq!(j["content"][0], json!({"type": "label", "text": "Your home"}));
        assert_eq!(j["content"][1], json!({"type": "input", "text": "Name", "placeholder": "home", "default": "base"}));
        assert_eq!(j["content"][2], json!({"type": "toggle", "text": "Public", "default": false}));
        assert_eq!(j["content"][3], json!({"type": "dropdown", "text": "Colour", "options": ["Red", "Green", "Blue"], "default": 1}));
        let fine = Field::Slider { label: "l".into(), min: 0.0, max: 0.7, step: 0.1, initial: 0.3 };
        let fine: Json = serde_json::from_str(&Form::Input { title: "t".into(), fields: vec![fine], submit: "Go".into() }.bedrock()).unwrap();
        assert_eq!(fine["content"][0], json!({"type": "slider", "text": "l", "min": 0.0, "max": 0.7, "step": 0.1, "default": 0.3}));
        assert_eq!(j["content"][4], json!({"type": "slider", "text": "Size", "min": 1.0, "max": 10.0, "step": 1.0, "default": 3.0}));
    }

    #[test]
    fn a_java_dialog_names_the_form_in_every_button() {
        let Tag::Compound(d) = menu().java(7) else { panic!() };
        assert_eq!(d.get("type").and_then(Tag::as_str), Some("minecraft:multi_action"));
        assert_eq!(d.get("title").and_then(Tag::as_str), Some("Kits"));
        let Some(Tag::List(10, actions)) = d.get("actions") else { panic!() };
        assert_eq!(actions.len(), 3);
        let Tag::Compound(second) = &actions[1] else { panic!() };
        assert_eq!(second.get("label").and_then(Tag::as_str), Some("Farmer"));
        let action = second.compound("action").unwrap();
        assert_eq!((action.get("type").and_then(Tag::as_str), action.get("id").and_then(Tag::as_str)), (Some("minecraft:custom"), Some("flint:form")));
        let payload = action.compound("payload").unwrap();
        assert_eq!((payload.int("form"), payload.int("button")), (Some(7), Some(1)));
        // Escape presses the exit button, so the server hears of it.
        let exit = d.compound("exit_action").unwrap().compound("action").unwrap().compound("payload").unwrap();
        assert_eq!((exit.int("form"), exit.int("closed")), (Some(7), Some(1)));

        // A single button is a notice; a question a confirmation.
        let one = Form::Buttons { title: "Hi".into(), body: String::new(), buttons: vec!["OK".into()], pictures: vec![], drawn: None };
        let Tag::Compound(d) = one.java(1) else { panic!() };
        assert_eq!(d.get("type").and_then(Tag::as_str), Some("minecraft:notice"));
        assert!(d.get("body").is_none() && d.get("action").is_some());
        let ask = Form::Confirm { title: "Sure?".into(), body: "Really".into(), yes: "Yes".into(), no: "No".into() };
        let Tag::Compound(d) = ask.java(2) else { panic!() };
        assert_eq!(d.get("type").and_then(Tag::as_str), Some("minecraft:confirmation"));
        assert!(d.get("yes").is_some() && d.get("no").is_some());

        // An input form: the label is text above, each input has its key, one button
        // sends them all.
        let Tag::Compound(d) = settings().java(9) else { panic!() };
        let Some(Tag::List(10, body)) = d.get("body") else { panic!() };
        assert_eq!(body.len(), 1);
        let Some(Tag::List(10, inputs)) = d.get("inputs") else { panic!() };
        let kinds: Vec<(&str, &str)> = inputs
            .iter()
            .map(|i| {
                let Tag::Compound(i) = i else { panic!() };
                (i.get("key").and_then(Tag::as_str).unwrap(), i.get("type").and_then(Tag::as_str).unwrap())
            })
            .collect();
        assert_eq!(kinds, vec![("f1", "minecraft:text"), ("f2", "minecraft:boolean"), ("f3", "minecraft:single_option"), ("f4", "minecraft:number_range")]);
        let Some(Tag::List(10, actions)) = d.get("actions") else { panic!() };
        let Tag::Compound(send) = &actions[0] else { panic!() };
        let action = send.compound("action").unwrap();
        assert_eq!(action.get("type").and_then(Tag::as_str), Some("minecraft:dynamic/custom"));
        assert_eq!(action.compound("additions").unwrap().int("form"), Some(9));
    }

    /// What a player of a plugin's test answers is understood as what they meant.
    #[test]
    fn replies_are_read_back() {
        let ask = Form::Confirm { title: "Sure?".into(), body: "Really".into(), yes: "Yes".into(), no: "No".into() };
        let filled = Answer::Values(vec![Value::Empty, Value::Text("a \"b\"".into()), Value::Toggle(true), Value::Choice(2), Value::Number(7.0)]);
        for edition in [Edition::Java, Edition::Bedrock] {
            let same = |form: &Form, answer: &Answer| assert_eq!(form.answer(7, &form.reply(7, edition, answer)).as_ref(), Some(answer), "{edition:?}");
            same(&menu(), &Answer::Button(2));
            same(&menu(), &Answer::Closed);
            same(&ask, &Answer::Confirmed(true));
            same(&ask, &Answer::Confirmed(false));
            same(&settings(), &filled);
            same(&settings(), &Answer::Values(settings().untouched()));
            assert_eq!(ask.answer(7, &ask.reply(7, edition, &Answer::Closed)), Some(Answer::Confirmed(false)));
        }
        assert_eq!(menu().words(), ["Kits", "Pick one", "Miner", "Farmer", "§cNone"]);
    }

    #[test]
    fn both_editions_answers_read_the_same() {
        let m = menu();
        assert_eq!(m.answer(7, &java(vec![("form", Tag::Int(7)), ("button", Tag::Int(2))])), Some(Answer::Button(2)));
        assert_eq!(m.answer(7, &bedrock("2\n")), Some(Answer::Button(2)));
        assert_eq!(m.answer(7, &java(vec![("form", Tag::Int(7)), ("closed", Tag::Byte(1))])), Some(Answer::Closed));
        assert_eq!(m.answer(7, &Raw::Bedrock(None)), Some(Answer::Closed));
        assert_eq!(m.answer(7, &bedrock("null")), Some(Answer::Closed));
        // not this form, not a button it has, not an answer at all
        assert_eq!(m.answer(7, &java(vec![("form", Tag::Int(6)), ("button", Tag::Int(0))])), None);
        assert_eq!(m.answer(7, &java(vec![("form", Tag::Int(7)), ("button", Tag::Int(3))])), None);
        assert_eq!(m.answer(7, &bedrock("3")), None);
        assert_eq!(m.answer(7, &bedrock("-1")), None);
        assert_eq!(m.answer(7, &bedrock("{")), None);
        assert_eq!(m.answer(7, &Raw::Java(None)), None);

        let ask = Form::Confirm { title: "Sure?".into(), body: String::new(), yes: "Yes".into(), no: "No".into() };
        assert_eq!(ask.answer(1, &java(vec![("form", Tag::Int(1)), ("confirmed", Tag::Byte(1))])), Some(Answer::Confirmed(true)));
        assert_eq!(ask.answer(1, &bedrock("true")), Some(Answer::Confirmed(true)));
        assert_eq!(ask.answer(1, &bedrock("false")), Some(Answer::Confirmed(false)));
        assert_eq!(ask.answer(1, &Raw::Bedrock(None)), Some(Answer::Confirmed(false)), "closing a question is a no");
        let one = Form::Buttons { title: "Hi".into(), body: String::new(), buttons: vec!["OK".into()], pictures: vec![], drawn: None };
        assert_eq!(one.answer(1, &Raw::Bedrock(None)), Some(Answer::Button(0)), "closing a notice is its button");

        let s = settings();
        let want = Some(Answer::Values(vec![Value::Empty, Value::Text("den".into()), Value::Toggle(true), Value::Choice(2), Value::Number(7.0)]));
        let j = java(vec![("form", Tag::Int(4)), ("f1", text("den")), ("f2", Tag::Byte(1)), ("f3", text("2")), ("f4", Tag::Float(7.0))]);
        assert_eq!(s.answer(4, &j), want);
        assert_eq!(s.answer(4, &bedrock(r#"[null,"den",true,2,7.0]"#)), want);
        assert_eq!(s.answer(4, &bedrock(r#"["den",true,2,7]"#)), want, "a game that leaves the labels out");
        // Text is cut to the field's length and numbers are kept inside the slider.
        let long = s.answer(4, &bedrock(r#"[null,"a very long name",false,0,99]"#));
        assert_eq!(long, Some(Answer::Values(vec![Value::Empty, Value::Text("a very l".into()), Value::Toggle(false), Value::Choice(0), Value::Number(10.0)])));
        // A choice the dropdown does not have, a missing field, a wrong type: no answer.
        assert_eq!(s.answer(4, &bedrock(r#"[null,"den",true,3,7]"#)), None);
        assert_eq!(s.answer(4, &bedrock(r#"[null,"den",true]"#)), None);
        assert_eq!(s.answer(4, &bedrock(r#"[null,5,true,1,7]"#)), None);
        assert_eq!(
            s.answer(4, &java(vec![("form", Tag::Int(4)), ("f1", text("den")), ("f2", Tag::Byte(1)), ("f3", text("9")), ("f4", Tag::Float(7.0))])),
            None
        );
        assert_eq!(s.answer(4, &java(vec![("form", Tag::Int(4)), ("f1", text("den"))])), None);
    }

    fn piece(text: &str) -> DrawnPiece {
        DrawnPiece { text: text.into(), font: None, color: None, button: None, hint: None }
    }

    fn with_drawn(d: DrawnText) -> Form {
        let Form::Buttons { title, body, buttons, pictures, .. } = menu() else { panic!() };
        Form::Buttons { title, body, buttons, pictures, drawn: Some(Box::new(Drawn(d))) }
    }

    #[test]
    fn a_drawn_screen_presses_the_forms_buttons() {
        let farmer = DrawnPiece { font: Some("kits:signs".into()), color: Some("#ffcc00".into()), button: Some(1), hint: Some("Hoes".into()), ..piece("F") };
        let mut d = DrawnText { width: 300, pieces: vec![piece("Kits\n"), farmer], close: vec![piece("Leave")], close_width: 80, over: Some(DrawnOver::Model("kits:wheel".into())) };
        let f = with_drawn(d.clone());
        assert_eq!(f.check(), Ok(()));
        // Whoever has no pack, and Bedrock, get what they always did.
        assert_eq!((f.java(7), f.bedrock()), (menu().java(7), menu().bedrock()));
        let java = f.java_with_pack(7);
        let dialog = java.as_compound().unwrap();
        assert_eq!((dialog.get("type"), dialog.get("after_action")), (Some(&text("minecraft:notice")), Some(&text("none"))));
        let body = dialog.list("body").unwrap();
        let words = body[0].as_compound().unwrap();
        assert_eq!(words.get("width"), Some(&Tag::Int(300)));
        let pieces = words.compound("contents").unwrap().list("extra").unwrap();
        let farmer = pieces[1].as_compound().unwrap();
        assert_eq!((farmer.get("font"), farmer.get("color")), (Some(&text("kits:signs")), Some(&text("#ffcc00"))));
        // A click on it is an answer to the form.
        let click = farmer.compound("click_event").unwrap();
        assert_eq!((click.get("action"), click.get("id")), (Some(&text("custom")), Some(&text(JAVA_CLICK))));
        assert_eq!(f.answer(7, &Raw::Java(click.get("payload").cloned())), Some(Answer::Button(1)));
        let close = dialog.compound("action").unwrap();
        assert_eq!(close.get("width"), Some(&Tag::Int(80)));
        assert_eq!(f.answer(7, &Raw::Java(close.compound("action").unwrap().get("payload").cloned())), Some(Answer::Closed));
        // What lies over it is an item with that look.
        let item = body[1].as_compound().unwrap().compound("item").unwrap();
        assert_eq!(item.compound("components").unwrap().get("minecraft:item_model"), Some(&text("kits:wheel")));

        let wrong = |change: &dyn Fn(&mut DrawnText)| {
            let mut d = d.clone();
            change(&mut d);
            with_drawn(d).check().unwrap_err()
        };
        assert!(wrong(&|d| d.pieces[0].button = Some(3)).contains("presses button 3"));
        assert!(wrong(&|d| d.pieces[0].font = Some("Kits:Signs".into())).contains("font"));
        assert!(wrong(&|d| d.pieces[0].color = Some("orange".into())).contains("color"));
        assert!(wrong(&|d| d.width = 0).contains("wide"));
        assert!(wrong(&|d| d.over = Some(DrawnOver::Items(crate::plugin::BoardItems { board: "kits:shelf".into(), items: vec![] }))).contains("no item board"));
        d.pieces.clear();
        assert!(with_drawn(d).check().unwrap_err().contains("pieces"));
    }
}
