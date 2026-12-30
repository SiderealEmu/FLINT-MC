//! The files plugin authors write their tests in (`tests/*.test`): what happens, a line each, in
//! plain words. This part only reads them; `game::sim::playtest` plays them.

use crate::game::Edition;
use crate::wall::When;

/// A file of tests.
#[derive(Debug, Default, PartialEq)]
pub struct Script {
    /// What comes before every test.
    pub before: Vec<Step>,
    pub tests: Vec<Test>,
}

#[derive(Debug, PartialEq)]
pub struct Test {
    pub name: String,
    pub line: usize,
    pub steps: Vec<Step>,
}

/// A line of a test.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub line: usize,
    /// As it was written.
    pub text: String,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Player(String, Act),
    /// The console runs a command.
    Console(String),
    /// Something is in the console: in the answers to its commands, or in the log.
    Logged(Words, bool),
    /// Nothing happens for so many ticks.
    Wait(u32),
    /// The clock on the wall shows another time, the next time it is that.
    Clock(When),
    /// It is so many seconds later by that clock.
    Later(i64),
    /// A condition of `/execute if` holds (or, with false, does not).
    Check(String, bool),
    /// The server stops and starts again.
    Restart,
    /// A newer version of Flint takes over while everybody stays.
    Update,
}

/// What a player does, or what is so of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Join(Join),
    Leave,
    Say(String),
    /// A command, without its `/`.
    Run(String),
    See(Words, Option<Spot>, bool),
    Hear(String, bool),
    /// Particles of that name.
    Particles(String, bool),
    /// Something drawn into the world for them, by the name the plugin gives it.
    Drawing(String, bool),
    /// So many of an item (None: some).
    Have(Option<u32>, String),
    /// An item in the main hand (None: nothing).
    Hold(Option<String>),
    WalkTo(Place),
    LookAt(Target),
    Sneak(bool),
    Jump,
    /// Glide with what they wear, from a jump if they stand.
    Glide,
    /// Take a slot of the hotbar in hand, or the one with an item.
    Select(Pick),
    /// The use button: in the air, on a side of a block, on something living.
    Use(Option<(Target, u8)>),
    Release,
    /// The attack button.
    Hit(Target, u8),
    Break(Place),
    /// One of what is in hand, or all.
    Drop(bool),
    Press(String),
    Fill(String, String),
    Send,
    /// The lines of the sign that is open to them.
    Write(Vec<String>),
    Close,
    /// A slot of the open menu, or (true) of the player's own inventory.
    Click(Pick, Button, bool),
    /// What a merchant sells, so many times.
    Buy(Pick, u32),
    Respawn,
    BeAt(Place),
    Be(State),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Join {
    /// None: the test is played twice, once on each.
    pub edition: Option<Edition>,
    pub operator: bool,
    pub gamemode: Option<String>,
    pub at: Option<Place>,
    pub language: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Online,
    Offline,
    Dead,
    Alive,
    /// How they hold their body.
    Standing,
    Sitting,
    Lying,
    Crawling,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Left,
    Right,
    Shift,
}

/// A slot by its number (from 0, as commands and plugins count them), or by what is in it.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Slot(usize),
    /// The name the game shows for it.
    Named(String),
    /// An item as commands have it.
    Item(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Place(Place),
    /// A selector, or a player's name.
    Who(String),
}

/// A place as commands have it: `~` counts from where the player stands, and a whole number of a
/// block's stands for its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub [Coord; 3]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coord {
    pub value: f64,
    pub relative: bool,
    pub whole: bool,
}

impl Place {
    /// The block it is in, for somebody who stands at `from`.
    pub fn block(&self, from: [f64; 3]) -> [i32; 3] {
        [0, 1, 2].map(|i| (self.0[i].value + if self.0[i].relative { from[i] } else { 0.0 }).floor() as i32)
    }

    /// Where somebody looks who looks at it: at the middle of a block.
    pub fn aim(&self, from: [f64; 3]) -> [f64; 3] {
        let [x, y, z] = self.spot(from);
        [x, if self.0[1].whole { y + 0.5 } else { y }, z]
    }

    /// The spot itself.
    pub fn spot(&self, from: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|i| {
            let c = self.0[i];
            c.value + if c.relative { from[i] } else { 0.0 } + if c.whole && i != 1 { 0.5 } else { 0.0 }
        })
    }
}

/// Where on the screen something is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Chat,
    Title,
    Subtitle,
    ActionBar,
    Sidebar,
    BossBar,
    Toast,
    Form,
    Menu,
    Book,
    PlayerList,
    /// The screen of who died.
    Death,
    /// Why somebody was sent away.
    Goodbye,
    /// The one of touch screens, for whom they look at.
    Button,
    /// Words drawn into the world for them.
    World,
}

impl Spot {
    const ALL: [(Spot, &'static str); 15] = [
        (Spot::Chat, "chat"),
        (Spot::Title, "title"),
        (Spot::Subtitle, "subtitle"),
        (Spot::ActionBar, "action bar"),
        (Spot::Sidebar, "sidebar"),
        (Spot::BossBar, "boss bar"),
        (Spot::Toast, "toast"),
        (Spot::Form, "form"),
        (Spot::Menu, "menu"),
        (Spot::Book, "book"),
        (Spot::PlayerList, "player list"),
        (Spot::Death, "death screen"),
        (Spot::Goodbye, "goodbye"),
        (Spot::Button, "button"),
        (Spot::World, "world"),
    ];

    pub fn name(self) -> &'static str {
        Spot::ALL.iter().find(|(s, _)| *s == self).map_or("", |(_, n)| n)
    }
}

/// Words to look for: a `*` stands for anything between.
#[derive(Clone, Debug, PartialEq)]
pub struct Words(pub String);

impl Words {
    /// Whether they are somewhere in a text.
    pub fn within(&self, text: &str) -> bool {
        let mut rest = text;
        self.0.split('*').all(|part| match rest.find(part) {
            Some(at) => {
                rest = &rest[at + part.len()..];
                true
            }
            None => false,
        })
    }
}

/// The sides of a block, in the order both games number them.
const SIDES: [&str; 6] = ["bottom", "top", "north", "south", "west", "east"];

/// What a line about a player can say, for whoever wrote one that is none of them.
const VERBS: &str = "\
joins, leaves, says, runs, sees, does not see, hears, does not hear, has, holds, walks to, looks at, sneaks, stands up, jumps, glides, selects, uses, releases, hits, \
breaks, drops, presses, fills, sends, writes, closes, clicks, buys, respawns, is";

/// The longest that a line waits: ten minutes.
const LONGEST_WAIT: f64 = 12_000.0;

impl Script {
    /// Read a file. An error says what is wrong and on which line.
    pub fn read(text: &str) -> Result<Script, String> {
        let mut script = Script::default();
        let mut open = false;
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let (line, text) = (i + 1, raw.trim());
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            if let Some(name) = text.strip_prefix("test").filter(|n| n.is_empty() || n.starts_with(char::is_whitespace)) {
                let name = unquoted(name.trim());
                if name.is_empty() {
                    return Err(format!("line {line}: what does this test show? (\"test The shop sells apples\")"));
                }
                if let Some(t) = script.tests.iter().find(|t| t.name == name) {
                    return Err(format!("line {line}: the test on line {} has this name already", t.line));
                }
                script.tests.push(Test { name, line, steps: Vec::new() });
                open = true;
                continue;
            }
            if matches!(text, "before" | "before every test" | "before each test") {
                if !script.tests.is_empty() || open {
                    return Err(format!("line {line}: \"{text}\" stands once, above the first test"));
                }
                open = true;
                continue;
            }
            if !open {
                return Err(format!("line {line}: a file starts with \"test\" and what the test shows, or with \"before every test\""));
            }
            let step = Step { line, text: text.to_string(), what: step(text).map_err(|e| format!("line {line}: {e}"))? };
            match script.tests.last_mut() {
                Some(t) => t.steps.push(step),
                None => script.before.push(step),
            }
        }
        if let Some(t) = script.tests.iter().find(|t| t.steps.is_empty()) {
            return Err(format!("line {}: nothing happens in this test", t.line));
        }
        Ok(script)
    }

    /// All that a test does.
    pub fn steps(&self, test: usize) -> Vec<Step> {
        self.before.iter().chain(&self.tests[test].steps).cloned().collect()
    }

    /// The editions a test is played on: both, unless it says for everybody which it is (None
    /// then).
    pub fn editions(&self, test: usize) -> Vec<Option<Edition>> {
        let open = |s: &Step| matches!(&s.what, What::Player(_, Act::Join(j)) if j.edition.is_none());
        if self.steps(test).iter().any(open) { vec![Some(Edition::Java), Some(Edition::Bedrock)] } else { vec![None] }
    }
}

fn unquoted(s: &str) -> String {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s).to_string()
}

/// The words of a line that are still to be read.
struct Rest<'a>(&'a str);

impl<'a> Rest<'a> {
    fn new(s: &'a str) -> Self {
        Rest(s.trim())
    }

    fn done(&self) -> bool {
        self.0.is_empty()
    }

    /// The next word, as it stands.
    fn peek(&self) -> &'a str {
        self.0.split_whitespace().next().unwrap_or("")
    }

    fn word(&mut self) -> &'a str {
        let w = self.peek();
        self.0 = self.0[w.len()..].trim_start();
        w
    }

    /// Whether these words come next; then they are read.
    fn takes(&mut self, words: &str) -> bool {
        let mut ahead = Rest(self.0);
        if words.split(' ').all(|w| ahead.word() == w) {
            self.0 = ahead.0;
            return true;
        }
        false
    }

    /// All that is left.
    fn all(&mut self) -> &'a str {
        std::mem::take(&mut self.0)
    }

    /// Words in quotes; `\"` is a quote in them.
    fn quoted(&mut self, what: &str) -> Result<String, String> {
        let wrong = || format!("{what} stands in quotes, like \"this\"");
        let inside = self.0.strip_prefix('"').ok_or_else(wrong)?;
        let (mut out, mut escaped) = (String::new(), false);
        for (i, c) in inside.char_indices() {
            match c {
                _ if escaped => {
                    if !matches!(c, '"' | '\\') {
                        out.push('\\');
                    }
                    out.push(c);
                    escaped = false;
                }
                '\\' => escaped = true,
                '"' => {
                    self.0 = inside[i + 1..].trim_start();
                    return Ok(out);
                }
                c => out.push(c),
            }
        }
        Err(wrong())
    }

    /// Whether particles come next: `minecraft:flame particles`.
    fn names_particles(&self) -> bool {
        !self.0.starts_with('"') && self.0.split_whitespace().nth(1) == Some("particles")
    }

    fn particles(&mut self) -> String {
        let id = self.word().to_string();
        self.word();
        id
    }

    fn words(&mut self) -> Result<Words, String> {
        let w = self.quoted("what to look for")?;
        if w.trim_matches(['*', ' ']).is_empty() { Err("there is nothing to look for in these quotes".into()) } else { Ok(Words(w)) }
    }

    fn number<T: std::str::FromStr>(&mut self, what: &str) -> Result<T, String> {
        let w = self.word();
        w.parse().map_err(|_| if w.is_empty() { format!("{what} is missing") } else { format!("\"{w}\" is not {what}") })
    }

    /// Whether a place comes next.
    fn at_place(&self) -> bool {
        self.0.starts_with(|c: char| c == '~' || c == '-' || c.is_ascii_digit())
    }

    fn place(&mut self) -> Result<Place, String> {
        let mut coord = || -> Result<Coord, &str> {
            let w = self.word();
            let (relative, digits) = w.strip_prefix('~').map_or((false, w), |d| (true, d));
            let value = if relative && digits.is_empty() { 0.0 } else { digits.parse::<f64>().ok().filter(|v| v.abs() < 3.0e7).ok_or(w)? };
            Ok(Coord { value, relative, whole: !relative && !digits.contains('.') })
        };
        let mut read = || Ok(Place([coord()?, coord()?, coord()?]));
        read().map_err(|w: &str| match w {
            "" => "a place is three numbers: x, y and z".to_string(),
            w => format!("\"{w}\" is no coordinate: a place is three numbers, x, y and z"),
        })
    }

    /// A place, or who.
    fn target(&mut self) -> Result<Target, String> {
        if self.at_place() {
            return self.place().map(Target::Place);
        }
        // A selector may have spaces between its brackets.
        let (mut deep, mut quoted) = (0, false);
        let end = self.0.find(|c: char| {
            match c {
                '"' => quoted = !quoted,
                '[' | '{' if !quoted => deep += 1,
                ']' | '}' if !quoted => deep -= 1,
                _ => {}
            }
            c.is_whitespace() && deep == 0 && !quoted
        });
        let who = &self.0[..end.unwrap_or(self.0.len())];
        self.0 = self.0[who.len()..].trim_start();
        if who.is_empty() { Err("whom, or which place?".into()) } else { Ok(Target::Who(who.to_string())) }
    }

    /// The side of a block, if one is named (its top otherwise).
    fn side(&mut self) -> Result<u8, String> {
        self.takes("on");
        self.takes("the");
        match self.word() {
            "" => Ok(1),
            w => SIDES.iter().position(|s| *s == w).map(|i| i as u8).ok_or_else(|| format!("\"{w}\" is no side of a block: they are {}", SIDES.join(", "))),
        }
    }

    /// A slot by its number, or by what is in it.
    fn pick(&mut self) -> Result<Pick, String> {
        if self.takes("slot") {
            return self.number("a slot's number").map(Pick::Slot);
        }
        if self.0.starts_with('"') {
            return self.quoted("").map(Pick::Named);
        }
        self.item().map(Pick::Item)
    }

    /// An item as commands have it: components may have spaces.
    fn item(&mut self) -> Result<String, String> {
        match self.target()? {
            Target::Who(item) => Ok(item),
            Target::Place(_) => Err("which item?".into()),
        }
    }

    fn spot(&mut self) -> Result<Option<Spot>, String> {
        if self.done() {
            return Ok(None);
        }
        let all = self.0;
        if !self.takes("in") && !self.takes("on") && !self.takes("as") {
            return Err(format!("\"{all}\" is too much here: only where it is seen can follow, like \"in chat\""));
        }
        let _ = self.takes("the") || self.takes("a");
        let name = self.all();
        let found = Spot::ALL.iter().find(|(_, n)| *n == name).map(|(s, _)| Some(*s));
        found.ok_or_else(|| format!("\"{name}\" is no place on the screen: they are {}", Spot::ALL.map(|(_, n)| n).join(", ")))
    }
}

fn step(text: &str) -> Result<What, String> {
    let mut r = Rest::new(text);
    let what = match r.word() {
        "wait" => {
            let n: f64 = r.number("a number of ticks, seconds or minutes")?;
            let ticks = match r.word() {
                "tick" | "ticks" => n,
                "second" | "seconds" => n * 20.0,
                "minute" | "minutes" => n * 1200.0,
                _ => return Err("wait how many ticks, seconds or minutes?".into()),
            };
            if !(1.0..=LONGEST_WAIT).contains(&ticks) {
                return Err("a test waits between 1 tick and 10 minutes".into());
            }
            What::Wait(ticks.round() as u32)
        }
        "check" => {
            let holds = !r.takes("not");
            let condition = r.all();
            if condition.is_empty() {
                return Err("check what? Any condition of /execute if goes, like \"check block 0 -61 0 minecraft:grass_block\"".into());
            }
            What::Check(condition.to_string(), holds)
        }
        "console" => match r.word() {
            "runs" => What::Console(command(&mut r)?),
            "sees" => What::Logged(r.words()?, true),
            "does" if r.takes("not see") => What::Logged(r.words()?, false),
            _ => return Err("the console runs a command, or sees (or does not see) something".into()),
        },
        "it" if r.takes("is") => clock(r.all())?,
        "the" if r.takes("server restarts") => What::Restart,
        "server" if r.takes("restarts") => What::Restart,
        "the" if r.takes("server is updated") => What::Update,
        "server" if r.takes("is updated") => What::Update,
        name => {
            if !(name.len() <= 16 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
                return Err(format!("\"{name}\" cannot be a player's name: a line says who does what, like \"Alex runs /shop\""));
            }
            What::Player(name.to_string(), act(name, &mut r)?)
        }
    };
    if r.done() { Ok(what) } else { Err(format!("\"{}\" is too much on this line", r.0)) }
}

/// `it is 17:59`, `it is 17:59 on a friday`, `it is 2027-01-01 00:00`, `it is 3 days later`.
fn clock(said: &str) -> Result<What, String> {
    let words: Vec<&str> = said.split_whitespace().collect();
    if let [n, unit, "later"] = words[..] {
        let seconds = match unit.trim_end_matches('s') {
            "minute" => 60,
            "hour" => 3600,
            "day" => 86_400,
            "week" => 604_800,
            _ => return Err("it is how many minutes, hours, days or weeks later?".into()),
        };
        return match n.parse::<u32>().ok().map(|n| n as i64 * seconds) {
            Some(n @ 1..=315_360_000) => Ok(What::Later(n)),
            _ => Err("it can be up to ten years later".into()),
        };
    }
    let when = match words[..] {
        [ref time @ .., "on", "a", day] | [ref time @ .., "on", day] if !time.is_empty() => When::read(&format!("{day} {}", time.concat())),
        _ => When::read(said),
    };
    match when? {
        When::Weekly { hour: None, .. } => Err("at which hour is it?".into()),
        when => Ok(What::Clock(when)),
    }
}

fn command(r: &mut Rest) -> Result<String, String> {
    let all = r.all();
    let line = all.strip_prefix('/').unwrap_or(all);
    if line.is_empty() { Err("which command?".into()) } else { Ok(line.to_string()) }
}

fn act(name: &str, r: &mut Rest) -> Result<Act, String> {
    Ok(match r.word() {
        "joins" => Act::Join(join(r)?),
        "leaves" => Act::Leave,
        "says" => match unquoted(r.all()) {
            s if s.is_empty() => return Err(format!("{name} says what?")),
            s => Act::Say(s),
        },
        "runs" => Act::Run(command(r)?),
        "sees" if r.names_particles() => Act::Particles(r.particles(), true),
        "sees" if r.takes("the drawing") => Act::Drawing(r.quoted("a drawing")?, true),
        "sees" => Act::See(r.words()?, r.spot()?, true),
        "hears" => Act::Hear(r.word().to_string(), true),
        "does" if r.takes("not see") => match r.names_particles() {
            true => Act::Particles(r.particles(), false),
            false if r.takes("the drawing") => Act::Drawing(r.quoted("a drawing")?, false),
            false => Act::See(r.words()?, r.spot()?, false),
        },
        "does" if r.takes("not hear") => Act::Hear(r.word().to_string(), false),
        "does" if r.takes("not have") => Act::Have(Some(0), r.item()?),
        "has" if r.takes("no") => Act::Have(Some(0), r.item()?),
        "has" => {
            let count = r.peek().parse().ok();
            if count.is_some() {
                r.word();
            }
            Act::Have(count, r.item()?)
        }
        "holds" if r.takes("nothing") => Act::Hold(None),
        "holds" => Act::Hold(Some(r.item()?)),
        "walks" if r.takes("to") => Act::WalkTo(r.place()?),
        "looks" if r.takes("at") => Act::LookAt(r.target()?),
        "sneaks" => Act::Sneak(true),
        "stands" if r.takes("up") => Act::Sneak(false),
        "jumps" => Act::Jump,
        "glides" => Act::Glide,
        "selects" => Act::Select(r.pick()?),
        "uses" if r.done() => Act::Use(None),
        "uses" => match r.target()? {
            t @ Target::Place(_) => Act::Use(Some((t, r.side()?))),
            who => Act::Use(Some((who, 0))),
        },
        "releases" => Act::Release,
        "hits" => match r.target()? {
            t @ Target::Place(_) => Act::Hit(t, r.side()?),
            who => Act::Hit(who, 0),
        },
        "breaks" => Act::Break(r.place()?),
        "drops" => Act::Drop(r.takes("all")),
        "presses" => Act::Press(r.quoted("a button")?),
        "fills" => {
            let field = r.quoted("a field")?;
            if !r.takes("with") {
                return Err(format!("{name} fills \"{field}\" with \"what\"?"));
            }
            Act::Fill(field, r.quoted("what goes into a field")?)
        }
        "sends" => Act::Send,
        "writes" => {
            let mut lines = Vec::new();
            while !r.done() {
                lines.push(r.quoted("each line of a sign")?);
            }
            if !(1..=4).contains(&lines.len()) {
                return Err(format!("{name} writes one to four lines on a sign, each in quotes"));
            }
            Act::Write(lines)
        }
        "closes" => Act::Close,
        "clicks" => {
            let what = r.pick()?;
            let own = r.takes("in the inventory");
            let button = match r.all() {
                "" => Button::Left,
                "with the right button" | "with right" => Button::Right,
                "with shift" => Button::Shift,
                other => return Err(format!("\"{other}\": a slot is clicked just so, \"with the right button\" or \"with shift\"")),
            };
            Act::Click(what, button, own)
        }
        "buys" => {
            let what = match r.pick()? {
                Pick::Slot(_) => return Err("goods are named: \"Bread\" or minecraft:bread".into()),
                what => what,
            };
            let times = if r.done() { 1 } else { r.number("how many times")? };
            if times != 1 && !r.takes("times") || !(1..=1000).contains(&times) {
                return Err(format!("{name} buys it how many times? \"3 times\" (up to 1000)"));
            }
            Act::Buy(what, times)
        }
        "respawns" => Act::Respawn,
        "is" if r.takes("at") => Act::BeAt(r.place()?),
        "is" => Act::Be(match r.word() {
            "online" => State::Online,
            "offline" => State::Offline,
            "dead" => State::Dead,
            "alive" => State::Alive,
            "standing" => State::Standing,
            "sitting" => State::Sitting,
            "lying" => State::Lying,
            "crawling" => State::Crawling,
            _ => return Err(format!("{name} is online, offline, dead, alive, standing, sitting, lying, crawling, or at a place")),
        }),
        "" => return Err(format!("{name} does what? A player {VERBS}")),
        verb => return Err(format!("\"{verb}\" is nothing a player does in a test. A player {VERBS}")),
    })
    .and_then(|act| match act {
        Act::Hear(s, _) if s.is_empty() => Err("which sound? By its id, like minecraft:entity.pig.ambient".into()),
        act => Ok(act),
    })
}

fn join(r: &mut Rest) -> Result<Join, String> {
    let mut j = Join::default();
    while !r.done() {
        match r.word() {
            "on" => {
                j.edition = Some(match r.word() {
                    "java" | "Java" => Edition::Java,
                    "bedrock" | "Bedrock" => Edition::Bedrock,
                    _ => return Err("on java or on bedrock?".into()),
                })
            }
            "as" => {
                let _ = r.takes("an") || r.takes("a");
                if !r.takes("operator") {
                    return Err("as an operator, or not at all".into());
                }
                j.operator = true;
            }
            "in" => match r.word() {
                m @ ("survival" | "creative" | "adventure" | "spectator") => j.gamemode = Some(m.to_string()),
                m => return Err(format!("\"{m}\" is no game mode: they are survival, creative, adventure, spectator")),
            },
            "at" => j.at = Some(r.place()?),
            "speaking" => match r.word() {
                "" => return Err("speaking which language? As the game has it, like de_de".into()),
                l => j.language = Some(l.to_string()),
            },
            w => return Err(format!("\"{w}\": a player joins on java or on bedrock, as an operator, in a game mode, at a place, speaking a language")),
        }
    }
    Ok(j)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> What {
        step(line).unwrap_or_else(|e| panic!("{line}: {e}"))
    }

    fn does(line: &str) -> Act {
        let What::Player(name, act) = one(line) else { panic!("{line}") };
        assert_eq!(name, "Alex");
        act
    }

    fn at(x: f64, y: f64, z: f64) -> Place {
        Place([x, y, z].map(|value| Coord { value, relative: false, whole: true }))
    }

    #[test]
    fn a_file_of_tests() {
        let s = Script::read(
            "# Greetings\n\nbefore every test\n  console runs /gamerule pvp false\n\ntest The plugin greets who joins\n  Alex joins\n  Alex sees \"Welcome, Alex\"\n\
             test Two editions\n  Alex joins on java\n  Steve joins on bedrock as an operator in creative at 3 -60 3 speaking de_de\n  the server restarts\n  the server is updated\n",
        )
        .unwrap();
        assert_eq!(s.before.len(), 1);
        assert_eq!(
            s.tests.iter().map(|t| (t.name.as_str(), t.line, t.steps.len())).collect::<Vec<_>>(),
            [("The plugin greets who joins", 6, 2), ("Two editions", 9, 4)]
        );
        // Everybody's edition is said, or the test is for both.
        assert_eq!(s.editions(0), [Some(Edition::Java), Some(Edition::Bedrock)]);
        assert_eq!(s.editions(1), [None]);
        assert_eq!(s.steps(0).iter().map(|s| s.line).collect::<Vec<_>>(), [4, 7, 8]);
        let steve = Join {
            edition: Some(Edition::Bedrock),
            operator: true,
            gamemode: Some("creative".into()),
            at: Some(at(3.0, -60.0, 3.0)),
            language: Some("de_de".into()),
        };
        assert_eq!(s.tests[1].steps[1].what, What::Player("Steve".into(), Act::Join(steve)));
        assert_eq!(s.tests[1].steps[2].what, What::Restart);
        assert_eq!(s.tests[1].steps[3].what, What::Update);
    }

    #[test]
    fn what_players_do() {
        assert_eq!(does("Alex runs /pay Bob 5"), Act::Run("pay Bob 5".into()));
        assert_eq!(does("Alex says \"hello there\""), Act::Say("hello there".into()));
        assert_eq!(does("Alex sees \"5 \\\"coins\\\"\" in the action bar"), Act::See(Words("5 \"coins\"".into()), Some(Spot::ActionBar), true));
        assert_eq!(does("Alex sees \"Talk\" on the button"), Act::See(Words("Talk".into()), Some(Spot::Button), true));
        assert_eq!(does("Alex does not see \"Hi\" as a title"), Act::See(Words("Hi".into()), Some(Spot::Title), false));
        assert_eq!(does("Alex has 3 minecraft:emerald"), Act::Have(Some(3), "minecraft:emerald".into()));
        assert_eq!(does("Alex has gems:ruby"), Act::Have(None, "gems:ruby".into()));
        assert_eq!(does("Alex has no minecraft:stick[custom_name=\"a b\"]"), Act::Have(Some(0), "minecraft:stick[custom_name=\"a b\"]".into()));
        assert_eq!(does("Alex uses 0 -61 2"), Act::Use(Some((Target::Place(at(0.0, -61.0, 2.0)), 1))));
        assert_eq!(does("Alex uses 0 -61 2 on the north"), Act::Use(Some((Target::Place(at(0.0, -61.0, 2.0)), 2))));
        assert_eq!(does("Alex hits @e[type=cow, limit=1]"), Act::Hit(Target::Who("@e[type=cow, limit=1]".into()), 0));
        assert_eq!(does("Alex clicks \"Red apple\" with shift"), Act::Click(Pick::Named("Red apple".into()), Button::Shift, false));
        assert_eq!(does("Alex clicks minecraft:apple in the inventory with shift"), Act::Click(Pick::Item("minecraft:apple".into()), Button::Shift, true));
        assert_eq!(does("Alex clicks slot 3"), Act::Click(Pick::Slot(3), Button::Left, false));
        assert_eq!(does("Alex buys \"Red apple\""), Act::Buy(Pick::Named("Red apple".into()), 1));
        assert_eq!(does("Alex buys minecraft:apple 3 times"), Act::Buy(Pick::Item("minecraft:apple".into()), 3));
        assert_eq!(does("Alex fills \"Name\" with \"\""), Act::Fill("Name".into(), String::new()));
        assert_eq!(does("Alex writes \"[Buy]\" \"\" \"5\""), Act::Write(["[Buy]", "", "5"].map(String::from).into()));
        assert_eq!(one("wait 2.5 seconds"), What::Wait(50));
        let friday = What::Clock(When::Weekly { days: 1 << 4, hour: Some(17), minute: 59 });
        assert_eq!([one("it is 17:59 on a friday"), one("it is Fri 5:59 pm")], [friday.clone(), friday]);
        assert_eq!(one("it is 2027-01-01 00:00"), What::Clock(When::read("2027-01-01 00:00").unwrap()));
        assert_eq!(one("it is 3 days later"), What::Later(3 * 86_400));
        assert_eq!(one("check not entity @e[type=cow]"), What::Check("entity @e[type=cow]".into(), false));
        assert_eq!(one("console does not see \"error\""), What::Logged(Words("error".into()), false));
    }

    /// `~` counts from the player, and whole numbers mean the middle of a block.
    #[test]
    fn places() {
        let Act::WalkTo(p) = does("Alex walks to 3 ~1 ~-2.5") else { panic!() };
        assert_eq!((p.spot([0.5, -60.0, 0.5]), p.aim([0.5, -60.0, 0.5])), ([3.5, -59.0, -2.0], [3.5, -59.0, -2.0]));
        assert_eq!(at(1.0, 2.0, 3.0).aim([0.0; 3]), [1.5, 2.5, 3.5]);
        assert_eq!(p.block([0.5, -60.0, 0.5]), [3, -59, -2]);
        assert_eq!(at(-1.0, 0.0, 2.0).block([0.0; 3]), [-1, 0, 2]);
    }

    #[test]
    fn words_with_gaps() {
        let w = Words("You have * coins".into());
        assert!(w.within("Hi! You have 5 gold coins now"));
        assert!(!w.within("You have nothing") && !w.within("coins You have "));
        assert!(Words("a*a".into()).within("aba") && !Words("a*a".into()).within("a"));
    }

    /// Who writes something wrong reads what it is, and on which line.
    #[test]
    fn mistakes_are_told() {
        let wrong = |text: &str, says: &str| {
            let e = Script::read(text).expect_err(text);
            assert!(e.contains(says), "{text}: {e}");
        };
        wrong("Alex joins", "line 1: a file starts with \"test\"");
        wrong("test", "line 1: what does this test show?");
        wrong("test a\nAlex joins\n\ntest a\nAlex joins", "line 4: the test on line 1 has this name already");
        wrong("test a\ntest b\nAlex joins", "line 1: nothing happens");
        wrong("test a\nbefore every test", "above the first test");
        wrong("test a\nAlex dances", "line 2: \"dances\" is nothing a player does in a test. A player joins, leaves");
        wrong("test a\nAlex sees Hello", "in quotes");
        wrong("test a\nAlex sees \"Hello", "in quotes");
        wrong("test a\nAlex sees \"**\"", "nothing to look for");
        wrong("test a\nAlex sees \"a\" in the sky", "\"sky\" is no place on the screen: they are chat, title");
        wrong("test a\nAlex sees \"a\" twice", "\"twice\" is too much here");
        wrong("test a\nAlex walks to 1 x 3", "\"x\" is no coordinate");
        wrong("test a\nAlex walks to 1 2", "three numbers");
        wrong("test a\nAlex uses 1 2 3 left", "\"left\" is no side of a block");
        wrong("test a\nAlex leaves now", "\"now\" is too much");
        wrong("test a\nAlex joins on xbox", "on java or on bedrock?");
        wrong("test a\nAlex clicks slot one", "\"one\" is not a slot's number");
        wrong("test a\nAlex buys minecraft:apple 3", "how many times");
        wrong("test a\nAlex buys slot 3", "goods are named");
        wrong("test a\nAlex writes", "one to four lines");
        wrong("test a\nAlex writes [Buy]", "each line of a sign stands in quotes");
        wrong("test a\nwait 5", "how many ticks, seconds or minutes");
        wrong("test a\nwait 1 hour", "how many ticks, seconds or minutes");
        wrong("test a\nwait 5000 seconds", "between 1 tick and 10 minutes");
        wrong("test a\n@a joins", "cannot be a player's name");
        wrong("test a\nit is late", "\"late\" is no time: write \"20:00\"");
        wrong("test a\nit is *:30", "at which hour is it?");
        wrong("test a\nit is 25:00", "is no time");
        wrong("test a\nit is 2027-02-30 00:00", "there is no such day");
        wrong("test a\nit is 3 moons later", "how many minutes, hours, days or weeks later?");
        wrong("test a\nit is 0 days later", "up to ten years");
        wrong("test a\nconsole stop", "the console runs a command");
    }
}
