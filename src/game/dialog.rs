//! Dialogs of data packs (`/dialog show`) as forms: what a dialog says, how it is laid out as a
//! [`Form`] for players on Bedrock, and what an answer to that comes to. (Java's game draws
//! dialogs itself and sends what comes of them.)
//!
//! A form is either buttons or fields. A dialog with both is two forms: its fields first, then its
//! buttons. One with fields and a single button has that button's words on the form's own.

use super::form::{Answer, Field, Form, Value};
use super::predicate::json_tag;
use super::sim::macro_template;
use super::{codec, dialog_format, item};
use crate::command::snbt::java_float;
use crate::data;
use crate::nbt::{Compound, Tag};
use crate::plugin::pictured::Picture;
use crate::text::Text;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

mod lines;
mod progress;
pub use lines::can_be_clicked;
pub use progress::{Progress, Screen};

/// How long what a button says when it is pointed at may be: the button has it in a second line.
const LONGEST_HINT: usize = 60;
/// How long what one types may be, as in Java's chat.
const LONGEST_LINE: u32 = 256;
/// How many empty lines in a row a text keeps.
const MOST_EMPTY: usize = 2;
/// How long an address or a text to copy may be.
const LONGEST_COPY: u32 = 4096;

/// What a button does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// A command, as if the player had typed it.
    Run(String),
    /// The same with what the fields hold in it, as `$(name)`.
    Fill(String),
    /// Another dialog: its name, or all of it.
    Show(Tag),
    /// An address to open.
    Link(String),
    /// A text for the clipboard.
    Copy(String),
    /// A text for the line one types in. (In the chat alone.)
    Type(String),
    /// Advancements or statistics. (In those screens alone.)
    Screen(Screen),
}

#[derive(Debug, Clone, PartialEq)]
struct Button {
    label: Text,
    hint: Option<Text>,
    /// None: it does nothing but close the dialog.
    action: Option<Action>,
    /// What is drawn beside its words.
    picture: Option<Picture>,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Text { initial: String, longest: u32 },
    Toggle { initial: bool, on: String, off: String },
    Choice { options: Vec<(String, Text)>, initial: u32 },
    Range(Range),
}

/// Numbers to pick one of.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Range {
    min: f32,
    max: f32,
    /// They are counted from here on.
    from: f32,
    step: f32,
    /// Where it stands at first.
    first: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct Input {
    key: String,
    label: Text,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dialog {
    title: Text,
    body: Vec<Text>,
    inputs: Vec<Input>,
    /// All there are: first those for what can be clicked in the text, last the way out.
    buttons: Vec<Button>,
    /// Which of them leads out of it: closing the dialog does what it does.
    exit: Option<usize>,
    /// It is a question: the first button says yes, the second no.
    asks: bool,
    /// It may be closed without pressing anything.
    escape: bool,
    /// It stays when a button was pressed.
    stays: bool,
}

/// What comes of an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Next<'a> {
    /// This is done. The dialog stays on the screen (`after_action`: `none`), or it does not.
    Do(Option<&'a Action>, bool),
    /// The buttons come now.
    Buttons,
    /// The first form comes again.
    Again,
}

/// Where somebody is in a dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    /// At its fields, or at its buttons if it has no fields.
    First,
    /// At the buttons of one that has fields too.
    Buttons,
    /// An address or a text to copy.
    Copy(Action),
    /// Something to say or to run, to finish first.
    Type(String),
    /// Whether they really want to run this command, which takes an operator.
    Sure(String),
    /// Whether they want to leave the server, for a dialog that cannot be closed.
    WayOut,
}

/// A dialog a player has open.
#[derive(Debug)]
pub struct Open {
    pub dialog: Arc<Dialog>,
    pub page: Page,
    /// What its fields held when they were last sent.
    pub held: Vec<Value>,
    /// The tick it comes back to the screen at. None: it is there.
    pub back: Option<u64>,
    /// How often in a row it was closed that may not be closed.
    pub closed: u8,
}

/// The dialogs of the packs before players.
#[derive(Debug, Default)]
pub struct Dialogs {
    /// By the players' ids.
    pub open: BTreeMap<i32, Open>,
    /// What can be clicked in the chats of players on Bedrock, by their ids too.
    pub chats: BTreeMap<i32, Chat>,
    /// There was something to click on in one of them since the server started.
    pub chat_clicks: bool,
    /// Those that are in the server's menu.
    pub offered: Vec<String>,
    /// Java's players get them as forms too: nobody draws a dialog for the players of a test.
    pub as_forms: bool,
}

impl Dialogs {
    /// Whether the server's menu has something of theirs for somebody.
    pub fn any(&self) -> bool {
        self.chat_clicks || !self.offered.is_empty()
    }

    /// Whether there may be something to do for them in a tick.
    pub fn waiting(&self) -> bool {
        !self.open.is_empty() || !self.chats.is_empty()
    }
}

/// Lines of the chat that came one right after the other.
#[derive(Debug, Default)]
pub struct Burst {
    pub lines: VecDeque<Arc<Text>>,
    /// The ticks of the first and the last of them.
    pub began: u64,
    pub ended: u64,
    /// Something in them can be clicked.
    pub clicks: bool,
    /// What a click would do stands in them for those who cannot click (`plugin::words::plain`).
    pub said: bool,
}

/// What came lately in the chat of a player whose chat cannot be clicked on.
#[derive(Debug, Default)]
pub struct Chat {
    pub bursts: VecDeque<Burst>,
    /// The tick they last ran a command that may answer with buttons.
    pub asked: Option<u64>,
    /// The tick at which the last burst is looked at.
    pub due: Option<u64>,
    /// They know where the buttons are.
    pub told: bool,
}

impl Open {
    pub fn new(dialog: Dialog) -> Open {
        Open { dialog: Arc::new(dialog), page: Page::First, held: Vec::new(), back: None, closed: 0 }
    }

    /// What is on the screen now, in the language of who reads it (`text::read_by`).
    pub fn form(&self) -> Form {
        let said = |key: &str| Text::key(key).to_bedrock();
        match &self.page {
            Page::First => self.dialog.form(&self.held),
            Page::Buttons => self.dialog.choice(false),
            Page::Copy(action) => self.dialog.to_copy(action),
            Page::Type(line) => Form::Input {
                title: self.dialog.title.to_bedrock(),
                fields: vec![Field::Text { label: String::new(), placeholder: String::new(), initial: line.clone(), max_len: LONGEST_LINE }],
                submit: said("gui.continue"),
            },
            Page::Sure(line) => Form::Confirm {
                title: said("multiplayer.confirm_command.title"),
                body: Text::tr("multiplayer.confirm_command.permissions_required", vec![Text::plain(line)]).to_bedrock(),
                yes: said("multiplayer.confirm_command.run_command"),
                no: said("gui.back"),
            },
            Page::WayOut => Form::Confirm {
                title: said("menu.custom_screen_info.title"),
                body: said("menu.custom_screen_info.contents"),
                yes: said("menu.disconnect"),
                no: said("gui.back"),
            },
        }
    }
}

/// A dialog of the game or of a pack, by its name.
pub fn known(id: &str) -> Option<Tag> {
    let file = data::items::datapack_json(&format!("dialog/{}", id.strip_prefix("minecraft:").unwrap_or(id)))?;
    codec::of_json(|| dialog_format::dialog(&json_tag(&file))).result().ok()
}

fn short(kind: &str) -> &str {
    kind.strip_prefix("minecraft:").unwrap_or(kind)
}

fn text(c: &Compound, key: &str) -> Option<Text> {
    c.get(key).cloned().map(Text)
}

fn list<'a>(c: &'a Compound, key: &str) -> Vec<&'a Compound> {
    match c.get(key) {
        Some(Tag::List(_, l)) => l.iter().filter_map(Tag::as_compound).collect(),
        Some(Tag::Compound(one)) => vec![one],
        _ => Vec::new(),
    }
}

fn float(c: &Compound, key: &str) -> Option<f32> {
    c.get(key)?.as_f64().map(|v| v as f32)
}

impl Action {
    /// What a click in the chat does.
    fn of_chat(c: &Compound) -> Option<Action> {
        match c.str("action")? {
            "suggest_command" => c.str("command").map(|line| Action::Type(line.into())),
            _ => Action::read(c),
        }
    }

    /// What a click event or a button's own action does. (`suggest_command` does nothing in
    /// dialogs, and nobody hears a `custom` one.)
    pub fn read(c: &Compound) -> Option<Action> {
        let said = |key| c.str(key).map(String::from);
        match short(c.str("type").or_else(|| c.str("action"))?) {
            "run_command" => said("command").map(Action::Run),
            "dynamic/run_command" => said("template").map(Action::Fill),
            "show_dialog" => c.get("dialog").cloned().map(Action::Show),
            "open_url" => said("url").map(Action::Link),
            "copy_to_clipboard" => said("value").map(Action::Copy),
            _ => None,
        }
    }
}

impl Button {
    fn read(c: &Compound) -> Button {
        let action = c.get("action").and_then(Tag::as_compound).and_then(Action::read);
        Button { label: text(c, "label").unwrap_or_else(|| Text::plain("")), hint: text(c, "tooltip"), action, picture: None }
    }

    /// The button that shows a dialog of a list.
    fn to(dialog: &Tag) -> Option<Button> {
        let named = dialog.as_str().and_then(known);
        let said = named.as_ref().unwrap_or(dialog).as_compound()?;
        Some(Button {
            label: text(said, "external_title").or_else(|| text(said, "title"))?,
            hint: None,
            action: Some(Action::Show(dialog.clone())),
            picture: None,
        })
    }

    /// Its words: what it says when it is pointed at stands below them.
    fn words(&self) -> String {
        let label = self.label.to_bedrock().replace('\n', " ");
        let hint = self.hint.as_ref().map(Text::to_bedrock).unwrap_or_default();
        let lines = || hint.lines().map(str::trim);
        let hint = lines().find(|l| has_words(l)).or_else(|| lines().find(|l| !blank(l))).unwrap_or_default();
        if hint.is_empty() {
            return label;
        }
        let hint = if hint.chars().count() <= LONGEST_HINT {
            hint.to_string()
        } else {
            let cut: String = hint.chars().take(LONGEST_HINT).collect();
            let cut = cut.rfind(' ').map_or(&*cut, |at| &cut[..at]);
            format!("{}...", cut.trim_end_matches('§'))
        };
        // (A picture alone has its name below it, and an empty place is what it says.)
        if blank(&label) { hint } else { format!("{}\n{hint}", label.trim()) }
    }
}

impl Range {
    fn read(c: &Compound) -> Option<Range> {
        let (start, end) = (float(c, "start")?, float(c, "end")?);
        let (min, max) = (start.min(end), start.max(end));
        let first = float(c, "initial").unwrap_or((start + end) / 2.0);
        Some(match float(c, "step") {
            // (What Java's slider can be put on: whole steps from where it stands at first.)
            Some(step) => {
                Range { min: first - ((first - min) / step).floor() * step, max: first + ((max - first) / step).floor() * step, from: first, step, first }
            }
            // Java's has as many places as it is wide. Here it goes in about a hundred steps of 1, 2 or 5.
            None => {
                let wide = ((max - min) / 100.0).max(f32::MIN_POSITIVE);
                let ten = 10f32.powf(wide.log10().floor());
                let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|n| n * ten).find(|s| *s >= wide * 0.99).unwrap_or(wide);
                Range { min, max, from: min, step, first }
            }
        })
        .filter(|r| [r.min, r.max, r.from, r.step].iter().all(|v| v.is_finite()) && r.step > 0.0)
    }

    /// The number nearest to this one.
    fn nearest(&self, v: f32) -> f32 {
        let n = self.from + ((v - self.from) / self.step + 0.5).floor() * self.step;
        // (`clamp` ends the server if one of these is above the other.)
        n.max(self.min).min(self.max)
    }
}

/// A number as Java's game puts it into a command: whole ones without a point.
fn number(v: f32) -> String {
    if v as i32 as f32 == v { (v as i32).to_string() } else { java_float(v as f64, true) }
}

/// `StringTag.escapeWithoutQuotes`: what somebody typed, as it stands between the quotation marks
/// of a command.
fn escaped(typed: &str) -> String {
    let mut out = String::with_capacity(typed.len());
    for c in typed.chars() {
        match c {
            '"' | '\'' | '\\' => out.extend(['\\', c]),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

impl Input {
    fn read(c: &Compound) -> Option<Input> {
        let kind = match short(c.str("type")?) {
            "boolean" => {
                Kind::Toggle { initial: c.flag("initial"), on: c.str("on_true").unwrap_or("true").into(), off: c.str("on_false").unwrap_or("false").into() }
            }
            "number_range" => Kind::Range(Range::read(c)?),
            "single_option" => {
                let options = list(c, "options");
                let named =
                    |o: &&Compound| Some((o.str("id")?.to_string(), text(o, "display").unwrap_or_else(|| Text::plain(o.str("id").unwrap_or_default()))));
                Kind::Choice {
                    initial: options.iter().position(|o| o.flag("initial")).unwrap_or(0) as u32,
                    options: options.iter().filter_map(named).collect(),
                }
            }
            _ => Kind::Text { initial: c.str("initial").unwrap_or_default().into(), longest: c.int("max_length").unwrap_or(32).max(1) as u32 },
        };
        let hidden = c.bool("label_visible") == Some(false);
        let label = text(c, "label").filter(|_| !hidden).unwrap_or_else(|| Text::plain(""));
        Some(Input { key: c.str("key")?.into(), label, kind })
    }

    /// Its row in a form; `held`: what it held when the form was sent.
    fn field(&self, held: Option<&Value>) -> Field {
        let label = self.label.to_bedrock();
        match &self.kind {
            Kind::Text { initial, longest } => {
                let initial = if let Some(Value::Text(t)) = held { t } else { initial };
                Field::Text { label, placeholder: String::new(), initial: initial.clone(), max_len: *longest }
            }
            Kind::Toggle { initial, .. } => Field::Toggle { label, initial: if let Some(Value::Toggle(on)) = held { *on } else { *initial } },
            Kind::Choice { options, initial } => {
                let initial = if let Some(Value::Choice(n)) = held { *n } else { *initial };
                Field::Dropdown { label, options: options.iter().map(|(_, shown)| shown.to_bedrock()).collect(), initial }
            }
            // (Nothing to pick from: Bedrock's slider needs two ends.)
            Kind::Range(r) if r.min >= r.max => Field::Label(format!("{label}: {}", number(r.min))),
            Kind::Range(r) => {
                let initial = r.nearest(if let Some(Value::Number(n)) = held { *n } else { r.first });
                Field::Slider { label, min: r.min, max: r.max, step: r.step, initial }
            }
        }
    }

    /// What a command gets of it.
    fn said(&self, value: Option<&Value>) -> String {
        match (&self.kind, value) {
            (Kind::Text { .. }, Some(Value::Text(t))) => escaped(t),
            (Kind::Text { initial, .. }, _) => escaped(initial),
            (Kind::Toggle { on, .. }, Some(Value::Toggle(true))) => on.clone(),
            (Kind::Toggle { off, .. }, _) => off.clone(),
            (Kind::Choice { options, initial }, v) => {
                let n = if let Some(Value::Choice(n)) = v { n } else { initial };
                options.get(*n as usize).map(|o| o.0.clone()).unwrap_or_default()
            }
            (Kind::Range(r), v) => number(r.nearest(if let Some(Value::Number(n)) = v { *n } else { r.first })),
        }
    }
}

/// What the parts of a text have from the whole.
const HANDED_ON: [&str; 9] = ["color", "font", "bold", "italic", "underlined", "strikethrough", "obfuscated", "click_event", "hover_event"];

/// The texts in a text that do something when they are clicked: a button for each thing they do, with
/// what they say when they are pointed at. `whole`: the text this is a part of.
fn clicks(t: &Tag, whole: &Compound, out: &mut Vec<Button>) {
    let mut c = Text(t.clone()).into_compound();
    for (key, v) in whole.0.iter().filter(|(key, _)| HANDED_ON.contains(&key.as_str())) {
        if c.get(key).is_none() {
            c.insert(key.clone(), v.clone());
        }
    }
    let Some(action) = c.get("click_event").and_then(Tag::as_compound).and_then(Action::read) else {
        for part in ["with", "extra"].iter().filter_map(|key| c.get(key)?.as_list()).flatten() {
            clicks(part, &c, out);
        }
        return;
    };
    let hint = c.get("hover_event").and_then(Tag::as_compound).and_then(told_of);
    let button = Button { label: Text(Tag::Compound(c)), hint, action: Some(action), picture: None };
    // (A place without a word, over a picture, says what it is only when it is pointed at.)
    let blank = button.hint.is_none() && button.label.to_plain().trim().is_empty();
    if !blank && out.iter().all(|b| b.action != button.action) {
        out.push(button);
    }
}

/// What a text says when it is pointed at.
fn told_of(hover: &Compound) -> Option<Text> {
    match hover.str("action")? {
        "show_text" => text(hover, "value"),
        "show_item" => Some(super::sim::item_name(&item::template_stack(&Tag::Compound(hover.clone())))),
        _ => text(hover, "name"),
    }
}

/// Whether nothing is to be seen of a text as Bedrock's game gets it.
fn blank(said: &str) -> bool {
    let mut chars = said.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if !c.is_whitespace() {
            return false;
        }
    }
    true
}

/// Whether there is a word in a text as Bedrock's game gets it. (The signs of packs' fonts are none.)
fn has_words(said: &str) -> bool {
    let mut chars = said.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if c.is_alphanumeric() {
            return true;
        }
    }
    false
}

/// An item in a dialog: what is said beside it, or what it is.
fn thing(c: &Compound) -> Option<Text> {
    match c.get("description") {
        Some(Tag::Compound(d)) if d.get("contents").is_some() => text(d, "contents"),
        Some(said) => Some(Text(said.clone())),
        None => {
            let stack = item::template_stack(c.get("item")?);
            let name = super::sim::item_name(&stack);
            Some(if stack.count > 1 { Text::plain(&format!("{}x ", stack.count)).append(name) } else { name })
        }
    }
}

impl Dialog {
    /// What a dialog says that has been looked over (`dialog_format::dialog`). `links`: the
    /// addresses the server has for its players, and what they are called.
    pub fn read(t: &Tag, links: &[(Text, String)]) -> Option<Dialog> {
        let c = t.as_compound()?;
        let one = |key| c.get(key).and_then(Tag::as_compound).map(Button::read);
        let kind = short(c.str("type")?);
        let mut buttons = Vec::new();
        let mut body = Vec::new();
        for part in list(c, "body") {
            let said = match short(part.str("type").unwrap_or_default()) {
                "item" => thing(part),
                _ => text(part, "contents"),
            };
            if let Some(said) = said {
                clicks(&said.0, &Compound::default(), &mut buttons);
                body.push(said);
            }
        }
        let count = buttons.len();
        let ok = || Button { label: Text::key("gui.ok"), hint: None, action: None, picture: None };
        let own = match kind {
            "notice" => vec![one("action").unwrap_or_else(ok)],
            "confirmation" => vec![one("yes")?, one("no")?],
            "multi_action" => list(c, "actions").into_iter().map(Button::read).collect(),
            "server_links" => {
                links.iter().map(|(label, url)| Button { label: label.clone(), hint: None, action: Some(Action::Link(url.clone())), picture: None }).collect()
            }
            _ => match c.get("dialogs")? {
                Tag::String(tag) if tag.starts_with('#') => {
                    let ids = data::start_files::tag_ids("dialog", tag).unwrap_or_default();
                    ids.into_iter().filter_map(|id| Button::to(&Tag::String(id))).collect()
                }
                Tag::List(_, l) => l.iter().filter_map(Button::to).collect(),
                one => Button::to(one).into_iter().collect(),
            },
        };
        buttons.extend(own);
        let inputs: Vec<Input> = list(c, "inputs").into_iter().filter_map(Input::read).collect();
        let exit = match kind {
            // (Who closes a form that has fields sends nothing: that is no press on its one button.)
            "notice" => inputs.is_empty().then_some(count),
            "confirmation" => Some(count + 1),
            _ => one("exit_action").map(|b| {
                buttons.push(b);
                buttons.len() - 1
            }),
        };
        Some(Dialog {
            title: text(c, "title")?,
            body,
            inputs,
            asks: kind == "confirmation" && count == 0,
            buttons,
            exit,
            escape: c.bool("can_close_with_escape") != Some(false),
            stays: c.str("after_action") == Some("none"),
        })
    }

    /// How a button that leads to it is called (`external_title`).
    pub fn called(t: &Tag) -> Option<Text> {
        Button::to(t).map(|b| b.label)
    }

    fn told(&self) -> String {
        let parts: Vec<String> = self.body.iter().map(Text::to_bedrock).collect();
        // (Books of packs leave whole pages of empty lines for their pictures.)
        let mut said = String::new();
        let mut empty = 0;
        for line in parts.join("\n\n").split('\n').map(str::trim_end) {
            empty = if blank(line) { empty + 1 } else { 0 };
            if empty <= MOST_EMPTY {
                said.push_str(line);
                said.push('\n');
            } else {
                // (What it says of colours counts on.)
                said.pop();
                said.extend(line.chars().filter(|c| !c.is_whitespace()).chain(['\n']));
            }
        }
        said.trim_end().to_string()
    }

    /// Whether its fields and its buttons need a form each.
    fn twice(&self) -> bool {
        !self.inputs.is_empty() && !self.asks && self.buttons.len() - self.exit.filter(|_| self.buttons.len() > 1).map_or(0, |_| 1) > 1
    }

    /// The form it begins with, in the language of who reads it (`text::read_by`). `held`: what
    /// the fields held before.
    pub fn form(&self, held: &[Value]) -> Form {
        if self.inputs.is_empty() {
            return self.choice(true);
        }
        let told = self.told();
        let above = (!told.is_empty()).then_some(Field::Label(told));
        let rows = self.inputs.iter().enumerate().map(|(i, input)| input.field(held.get(i)));
        let submit = match self.buttons.first().filter(|_| !self.twice()) {
            Some(b) => b.label.to_bedrock(),
            None => Text::key("gui.continue").to_bedrock(),
        };
        Form::Input { title: self.title.to_bedrock(), fields: above.into_iter().chain(rows).collect(), submit }
    }

    /// Whether it is still there when a button was pressed.
    pub fn stays(&self) -> bool {
        self.stays
    }

    /// Its buttons.
    fn choice(&self, whole: bool) -> Form {
        let title = self.title.to_bedrock();
        let body = if whole { self.told() } else { String::new() };
        match &self.buttons[..] {
            [yes, no] if self.asks && yes.hint.is_none() && no.hint.is_none() => {
                Form::Confirm { title, body, yes: yes.label.to_bedrock(), no: no.label.to_bedrock() }
            }
            all => Form::Buttons { title, body, buttons: all.iter().map(Button::words).collect(), pictures: self.pictures(), drawn: None },
        }
    }

    fn pictures(&self) -> Vec<Option<Picture>> {
        let some = self.buttons.iter().rposition(|b| b.picture.is_some()).map_or(0, |last| last + 1);
        self.buttons[..some].iter().map(|b| b.picture.clone()).collect()
    }

    /// What the fields hold, of an answer to [`Dialog::form`].
    pub fn held(&self, answer: &Answer) -> Vec<Value> {
        let Answer::Values(all) = answer else { return Vec::new() };
        all[all.len().saturating_sub(self.inputs.len())..].to_vec()
    }

    fn press(&self, button: usize) -> Next<'_> {
        self.buttons.get(button).map_or(Next::Again, |b| Next::Do(b.action.as_ref(), self.stays))
    }

    /// What comes of an answer to its form, or to the one with its buttons that came after its
    /// fields (`second`). None: it was closed.
    pub fn next(&self, answer: Option<&Answer>, second: bool) -> Next<'_> {
        match answer {
            None if second => Next::Again,
            // (The form with the fields shows no way out: closing it is that.)
            None => match self.exit {
                Some(exit) if self.escape || !self.inputs.is_empty() || self.asks => Next::Do(self.buttons[exit].action.as_ref(), false),
                None if self.escape => Next::Do(None, false),
                _ => Next::Again,
            },
            Some(Answer::Button(b)) => self.press(*b as usize),
            Some(Answer::Confirmed(yes)) => self.press(!yes as usize),
            Some(Answer::Values(_)) if self.twice() => Next::Buttons,
            Some(Answer::Values(_)) if self.buttons.is_empty() => Next::Do(None, false),
            Some(Answer::Values(_)) => self.press(0),
            Some(Answer::Closed) => self.next(None, second),
        }
    }

    /// A command with what the fields hold in it.
    pub fn filled(&self, template: &str, held: &[Value]) -> String {
        let Ok((texts, names)) = macro_template(template) else { return template.into() };
        let said: BTreeMap<&str, String> = self.inputs.iter().enumerate().map(|(i, input)| (&*input.key, input.said(held.get(i)))).collect();
        let mut line = String::new();
        for (i, text) in texts.iter().enumerate() {
            line.push_str(text);
            line.push_str(names.get(i).and_then(|n| said.get(&**n)).map_or("", String::as_str));
        }
        line
    }

    /// The form with an address or a text in a field: no server can open or copy it for a player on
    /// Bedrock.
    fn to_copy(&self, action: &Action) -> Form {
        let (what, value) = match action {
            Action::Link(url) => ("chat.link.open", url.clone()),
            Action::Copy(text) => ("chat.copy", text.clone()),
            _ => ("chat.copy", String::new()),
        };
        let field = Field::Text { label: Text::key(what).to_bedrock(), placeholder: String::new(), initial: value, max_len: LONGEST_COPY };
        Form::Input { title: self.title.to_bedrock(), fields: vec![field], submit: Text::key("gui.done").to_bedrock() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::snbt::parse_str;

    fn read(s: &str) -> Dialog {
        let tag = dialog_format::dialog(&parse_str(s).unwrap()).result().unwrap();
        Dialog::read(&tag, &[(Text::plain("Mistakes"), "https://example.com/bugs".into())]).unwrap()
    }

    fn on(form: &Form) -> Vec<&str> {
        match form {
            Form::Buttons { buttons, .. } => buttons.iter().map(String::as_str).collect(),
            Form::Confirm { yes, no, .. } => vec![yes, no],
            Form::Input { submit, .. } => vec![submit],
        }
    }

    #[test]
    fn dialogs_become_buttons_and_questions() {
        // A notice has one button, which closing presses.
        let d = read(
            "{type:notice,title:Hi,body:[{type:plain_message,contents:One},{type:item,item:{id:diamond,count:3}},{type:item,item:{id:stick},description:Two}]}",
        );
        let Form::Buttons { title, body, buttons, .. } = d.form(&[]) else { panic!() };
        assert_eq!((&*title, &*body, &buttons[..]), ("Hi", "One\n\n3x Diamond\n\nTwo", &["Ok".to_string()][..]));
        assert_eq!(d.next(None, false), Next::Do(None, false));
        assert_eq!(d.next(Some(&Answer::Button(0)), false), Next::Do(None, false));

        // A question: closing it is a no, also where a dialog may not be closed.
        let d = read(
            "{type:confirmation,title:Sure,can_close_with_escape:0b,yes:{label:Yes,action:{type:run_command,command:'/trigger a'}},no:{label:No,action:{type:run_command,command:b}}}",
        );
        assert!(matches!(d.form(&[]), Form::Confirm { .. }));
        let run = |line: &str| Action::Run(line.into());
        assert_eq!(d.next(Some(&Answer::Confirmed(true)), false), Next::Do(Some(&run("/trigger a")), false));
        assert_eq!(d.next(Some(&Answer::Confirmed(false)), false), Next::Do(Some(&run("b")), false));
        assert_eq!(d.next(None, false), Next::Do(Some(&run("b")), false));

        // What a button says when it is pointed at stands below its words, not all of it.
        let hint = "All that there is to know about the many ways of winter in the far north, and more";
        let d = read(&format!(
            "{{type:multi_action,title:T,can_close_with_escape:0b,pause:0b,after_action:none,actions:[{{label:A,tooltip:'{hint}'}},{{label:B,action:{{type:open_url,url:'https://example.com'}}}}],exit_action:{{label:Out}}}}"
        ));
        let form = d.form(&[]);
        assert_eq!(on(&form), ["A\nAll that there is to know about the many ways of winter in...", "B", "Out"]);
        assert_eq!(d.next(Some(&Answer::Button(1)), false), Next::Do(Some(&Action::Link("https://example.com".into())), true));
        assert_eq!(d.next(Some(&Answer::Button(2)), false), Next::Do(None, true));
        // (There is a way out among the buttons.)
        assert_eq!(d.next(None, false), Next::Again);

        // The game's own list of the server's addresses, and what can be clicked in a text.
        let d = read("{type:server_links,title:Links}");
        assert_eq!(on(&d.form(&[])), ["Mistakes"]);
        assert_eq!(d.next(None, false), Next::Do(None, false));
        let d = read(
            "{type:notice,title:Guide,body:{type:plain_message,contents:['See ',{text:snow,click_event:{action:show_dialog,dialog:server_links}},' and ',{text:snow,click_event:{action:show_dialog,dialog:server_links}}]}}",
        );
        let Form::Buttons { body, buttons, .. } = d.form(&[]) else { panic!() };
        assert_eq!((&*body.replace("§r", ""), buttons.len()), ("See snow and snow", 2));
        assert!(matches!(d.next(Some(&Answer::Button(0)), false), Next::Do(Some(Action::Show(_)), false)));
        assert_eq!(d.next(None, false), Next::Do(None, false));
        // Not the whole page of empty lines that a picture has on Java.
        let d = read("{type:notice,title:Book,body:{type:plain_message,contents:'a\n\n  \n\n \n§4  \nb\n\nc\n \n'}}");
        let Form::Buttons { body, .. } = d.form(&[]) else { panic!() };
        assert_eq!(body, "a\n\n§4\nb\n\nc");
        // An empty place over a picture is what it says when it is pointed at, once for each thing it does. One
        // that says nothing cannot be found. Parts of a text look as the whole does.
        let run = |command: &str| format!("click_event:{{action:run_command,command:'{command}'}}");
        let d = read(&format!(
            "{{type:notice,title:Book,body:{{type:plain_message,contents:[{{text:'',color:red}},{{text:'   ',{next},hover_event:{{action:show_text,value:' \n- Go on\nnow'}}}},\
             {{text:'\n  ',{next}}},{{text:' ',{b}}},{{text:c,{c},hover_event:{{action:show_item,id:stick}}}}]}}}}",
            next = run("/a"),
            b = run("/b"),
            c = run("/c")
        ));
        assert_eq!(on(&d.form(&[])), ["- Go on", "§r§cc§r\nStick", "Ok"]);
        assert_eq!(d.next(Some(&Answer::Button(1)), false), Next::Do(Some(&Action::Run("/c".into())), false));
    }

    #[test]
    fn fields_are_filled_in_and_reach_commands() {
        let inputs = "inputs:[{type:text,key:name,label:Name,initial:Al,max_length:5},{type:boolean,key:on,label:On,on_true:yes},\
            {type:single_option,key:way,label:Way,label_visible:0b,options:[{id:n,display:North},{id:s,display:South,initial:1b},w]},\
            {type:number_range,key:n,label:N,start:0,end:10,step:3,initial:4},{type:number_range,key:x,label:X,start:0,end:1}]";
        let template = "'/say $(name) $(on) $(way) $(n) $(x) $(gone).'";
        let d = read(&format!(
            "{{type:notice,title:T,body:{{type:plain_message,contents:'Fill in'}},{inputs},action:{{label:Go,action:{{type:'dynamic/run_command',template:{template}}}}}}}"
        ));
        let form = d.form(&[]);
        let Form::Input { fields, submit, .. } = &form else { panic!() };
        assert_eq!((submit.as_str(), fields.len()), ("Go", 6));
        assert_eq!(fields[0], Field::Label("Fill in".into()));
        assert_eq!(fields[3], Field::Dropdown { label: String::new(), options: vec!["North".into(), "South".into(), "w".into()], initial: 1 });
        // (Steps are counted from where the slider stands at first, as in Java's game.)
        assert_eq!(fields[4], Field::Slider { label: "N".into(), min: 1.0, max: 10.0, step: 3.0, initial: 4.0 });
        assert_eq!(fields[5], Field::Slider { label: "X".into(), min: 0.0, max: 1.0, step: 0.01, initial: 0.5 });

        // As it is, and with something in it.
        let held = d.held(&Answer::Values(form.untouched()));
        let Next::Do(Some(Action::Fill(t)), false) = d.next(Some(&Answer::Values(form.untouched())), false) else { panic!() };
        assert_eq!(d.filled(t, &held), "/say Al false s 4 0.5 .");
        let typed = vec![Value::Empty, Value::Text("O'\"\\".into()), Value::Toggle(true), Value::Choice(2), Value::Number(9.9), Value::Number(0.251)];
        let held = d.held(&Answer::Values(typed));
        assert_eq!(d.filled(t, &held), "/say O\\'\\\"\\\\ yes w 10 0.25 .");
        // They hold it still when they come again.
        let Form::Input { fields, .. } = d.form(&held) else { panic!() };
        assert!(matches!(&fields[1], Field::Text { initial, max_len: 5, .. } if initial == "O'\"\\"));
        assert!(matches!(&fields[3], Field::Dropdown { initial: 2, .. }));
        // Who closes them sends nothing.
        assert_eq!(d.next(None, false), Next::Do(None, false));

        // Fields and several buttons are two forms.
        let d = read(&format!(
            "{{type:multi_action,title:T,{inputs},actions:[{{label:A}},{{label:B,action:{{type:'dynamic/run_command',template:'b $(n)'}}}}],exit_action:{{label:Out}}}}"
        ));
        let form = d.form(&[]);
        assert_eq!(on(&form), ["Continue"]);
        assert_eq!(d.next(Some(&Answer::Values(form.untouched())), false), Next::Buttons);
        assert_eq!(on(&d.choice(false)), ["A", "B", "Out"]);
        assert_eq!(d.next(Some(&Answer::Button(1)), true), Next::Do(Some(&Action::Fill("b $(n)".into())), false));
        assert_eq!(d.next(None, true), Next::Again);
        assert_eq!(d.next(None, false), Next::Do(None, false));

        // One button beside the way out is the form's own; a question's yes too.
        let d =
            read(&format!("{{type:multi_action,title:T,{inputs},actions:[{{label:A}}],exit_action:{{label:Out,action:{{type:run_command,command:out}}}}}}"));
        assert_eq!(on(&d.form(&[])), ["A"]);
        assert_eq!(d.next(None, false), Next::Do(Some(&Action::Run("out".into())), false));
        let d = read(&format!("{{type:confirmation,title:T,{inputs},yes:{{label:Send}},no:{{label:No,action:{{type:run_command,command:no}}}}}}"));
        assert_eq!(on(&d.form(&[])), ["Send"]);
        assert_eq!(d.next(None, false), Next::Do(Some(&Action::Run("no".into())), false));
    }

    #[test]
    fn sliders_have_the_places_java_has() {
        let range = |s: &str| Range::read(parse_str(s).unwrap().as_compound().unwrap()).unwrap();
        let r = range("{start:0,end:100}");
        assert_eq!((r.min, r.max, r.step), (0.0, 100.0, 1.0));
        assert_eq!(range("{start:0,end:64}").step, 1.0);
        assert_eq!(range("{start:0,end:1000}").step, 10.0);
        // The other way round, with one place only, and around zero.
        let r = range("{start:5,end:-5,step:2}");
        assert_eq!((r.min, r.max, r.nearest(-3.9), r.nearest(5.0)), (-4.0, 4.0, -4.0, 4.0));
        let r = range("{start:1,end:2,step:5,initial:1}");
        assert!(r.min == 1.0 && r.max == 1.0);
        assert_eq!([number(3.0), number(-0.5), number(1e10)], ["3", "-0.5", "1.0E10"]);
        // (The game refuses to load this one.)
        let r = range("{start:5,end:10,step:20,initial:0}");
        assert_eq!(r.nearest(7.0), 0.0);
    }

    /// Words of all kinds, cut anywhere.
    fn some_words(rng: &mut fastrand::Rng) -> String {
        const PARTS: [&str; 24] = [
            "",
            " ",
            "\n",
            "§",
            "§l",
            "§f",
            "a",
            "[",
            "]",
            "ß",
            "漢字",
            "👩‍🚀",
            "\u{e300}",
            "\u{fdd0}",
            "\u{fdd1}",
            "\u{fdd2}",
            "$(",
            "$(a)",
            ")",
            "\\",
            "\"",
            "% ",
            "Welcome to the shop",
            "https://example.org/a%20very/long/address/that/has/no/end/to/it/at/all/and/goes/on",
        ];
        (0..rng.usize(..8)).map(|_| PARTS[rng.usize(..PARTS.len())]).collect()
    }

    fn some_text(rng: &mut fastrand::Rng, deep: u32) -> Tag {
        if deep == 0 || rng.u8(..4) == 0 {
            return Tag::String(some_words(rng));
        }
        let mut c = Compound::new();
        match rng.u8(..3) {
            0 => c.insert("translate", Tag::String(["gui.ok", "advancements.progress", "%2$s %1$s %%"][rng.usize(..3)].into())),
            1 => c.insert("keybind", Tag::String("key.sneak".into())),
            _ => c.insert("text", Tag::String(some_words(rng))),
        }
        for key in ["with", "extra"] {
            if rng.bool() {
                let all: Vec<Tag> = (0..rng.usize(1..4)).map(|_| some_text(rng, deep - 1)).collect();
                c.insert(key, crate::text::parts(all));
            }
        }
        if rng.bool() {
            c.insert("click_event", some_action(rng, deep - 1));
        }
        if rng.u8(..4) == 0 {
            c.insert(
                "hover_event",
                Tag::Compound(Compound::of(vec![("action".into(), Tag::String("show_text".into())), ("value".into(), some_text(rng, deep - 1))])),
            );
        }
        if rng.bool() {
            c.insert("color", Tag::String(["white", "gold", "#12ab9f"][rng.usize(..3)].into()));
        }
        Tag::Compound(c)
    }

    fn some_action(rng: &mut fastrand::Rng, deep: u32) -> Tag {
        let (kind, what) = [
            ("run_command", "command"),
            ("suggest_command", "command"),
            ("minecraft:dynamic/run_command", "template"),
            ("open_url", "url"),
            ("copy_to_clipboard", "value"),
            ("show_dialog", "dialog"),
        ][rng.usize(..6)];
        let what_for = if kind == "show_dialog" { some_dialog(rng, deep) } else { Tag::String(some_words(rng)) };
        let kind = Tag::String(kind.into());
        Tag::Compound(Compound::of(vec![("type".into(), kind.clone()), ("action".into(), kind), (what.into(), what_for)]))
    }

    fn some_dialog(rng: &mut fastrand::Rng, deep: u32) -> Tag {
        let mut c = Compound::new();
        let compound = |of: Vec<(&str, Tag)>| Tag::Compound(Compound::of(of.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
        let button = |rng: &mut fastrand::Rng| {
            let mut of = vec![("label", some_text(rng, deep.min(1)))];
            if rng.bool() {
                of.push(("tooltip", some_text(rng, deep.min(1))));
            }
            if rng.bool() && deep > 0 {
                of.push(("action", some_action(rng, deep - 1)));
            }
            compound(of)
        };
        let kind = ["notice", "confirmation", "multi_action", "server_links", "dialog_list"][rng.usize(..5)];
        c.insert("type", Tag::String(kind.into()));
        c.insert("title", some_text(rng, deep.min(2)));
        for key in ["action", "yes", "no", "exit_action"] {
            if rng.bool() || kind == "confirmation" {
                c.insert(key, button(rng));
            }
        }
        c.insert("actions", Tag::List(10, (0..rng.usize(1..4)).map(|_| button(rng)).collect()));
        c.insert("dialogs", Tag::List(10, (0..rng.usize(..3)).filter(|_| deep > 0).map(|_| some_dialog(rng, deep - 1)).collect()));
        let body = (0..rng.usize(..4)).map(|_| match rng.bool() {
            true => compound(vec![("type", Tag::String("plain_message".into())), ("contents", some_text(rng, deep))]),
            false => {
                compound(vec![("type", Tag::String("item".into())), ("item", compound(vec![("id", Tag::String("stick".into())), ("count", Tag::Int(3))]))])
            }
        });
        c.insert("body", Tag::List(10, body.collect()));
        let float = |rng: &mut fastrand::Rng| Tag::Float([0.0, -1.0, 7.5, 1e-9, 3.3e38, -3.3e38, 100.0][rng.usize(..7)]);
        let input = (0..rng.usize(..4)).map(|_| {
            let mut of = vec![("key", Tag::String(["a", "b"][rng.usize(..2)].into())), ("label", some_text(rng, 1))];
            match rng.u8(..4) {
                0 => of.extend([("type", Tag::String("text".into())), ("initial", Tag::String(some_words(rng))), ("max_length", Tag::Int(64))]),
                1 => of.extend([("type", Tag::String("boolean".into())), ("on_true", Tag::String(some_words(rng)))]),
                2 => {
                    let option = |rng: &mut fastrand::Rng| compound(vec![("id", Tag::String(some_words(rng))), ("display", some_text(rng, 1))]);
                    of.extend([("type", Tag::String("single_option".into())), ("options", Tag::List(10, (0..rng.usize(1..4)).map(|_| option(rng)).collect()))]);
                }
                _ => {
                    of.extend([("type", Tag::String("number_range".into())), ("start", float(rng)), ("end", float(rng))]);
                    for key in ["step", "initial"] {
                        if rng.bool() {
                            of.push((key, float(rng)));
                        }
                    }
                }
            }
            compound(of)
        });
        c.insert("inputs", Tag::List(10, input.collect()));
        Tag::Compound(c)
    }

    /// Packs write what they like, and the server goes on whatever it is.
    #[test]
    fn whatever_a_pack_says_comes_out_as_a_form() {
        let rounds = std::env::var("FLINT_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(1500);
        let mut taken = 0;
        for seed in 0..rounds {
            let mut rng = fastrand::Rng::with_seed(seed);
            let tag = some_dialog(&mut rng, 3);
            let links = [(Text(some_text(&mut rng, 1)), some_words(&mut rng))];
            // (What comes by a click in a text was not looked over as the packs' files are.)
            let read = dialog_format::dialog(&tag).result().ok();
            taken += read.is_some() as u32;
            let lines: Vec<_> = (0..rng.usize(1..5)).map(|_| Arc::new(Text(some_text(&mut rng, 3)))).collect();
            let all = [read.and_then(|t| Dialog::read(&t, &links)), Dialog::read(&tag, &links), Dialog::of_chat(&lines)];
            for d in all.into_iter().flatten() {
                d.in_short();
                let mut open = Open::new(d.clone());
                for page in [
                    Page::First,
                    Page::Buttons,
                    Page::Type(some_words(&mut rng)),
                    Page::Sure(some_words(&mut rng)),
                    Page::Copy(Action::Copy(some_words(&mut rng))),
                ] {
                    open.page = page;
                    let form = open.form();
                    let json: serde_json::Value = serde_json::from_str(&form.bedrock()).unwrap();
                    let rows = json["content"].as_array().map_or(0, Vec::len);
                    for row in json["content"].as_array().into_iter().flatten().filter(|r| r["type"] == "slider") {
                        let [min, max, step, now] = ["min", "max", "step", "default"].map(|k| row[k].as_f64().unwrap());
                        assert!(min < max && step > 0.0 && (min..=max).contains(&now), "{seed}: {row}");
                    }
                    let mut answers = vec![Answer::Closed, Answer::Button(0), Answer::Button(200), Answer::Confirmed(false)];
                    answers.push(Answer::Values(
                        (0..rows)
                            .map(|_| [Value::Empty, Value::Text(some_words(&mut rng)), Value::Choice(9), Value::Number(5e9)][rng.usize(..4)].clone())
                            .collect(),
                    ));
                    for answer in answers {
                        let held = d.held(&answer);
                        d.form(&held);
                        d.filled("say $(a) $(b) $(c)", &held);
                        if let Next::Do(Some(Action::Fill(template)), _) = d.next(Some(&answer), rng.bool()) {
                            d.filled(template, &held);
                        }
                    }
                }
            }
        }
        assert!(taken > rounds as u32 / 10, "{taken}");
    }
}
