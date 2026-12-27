//! How much of the game's time each plugin takes (`plugins times`). A clock runs while a
//! plugin does something. What it says is told to the owner, and nothing in the game depends
//! on it.

use super::Ev;
use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// The ticks of a stretch, and how many stretches are remembered: a minute in all.
const STRETCH: u32 = 200;
const KEPT: usize = 6;
/// A plugin that takes this much of every tick slows the game down: a tick has 50 ms for all
/// there is to do.
pub const HEAVY: Duration = Duration::from_millis(15);
/// One call that takes this long is a hitch that everyone in the game sees.
const LONG: Duration = Duration::from_millis(150);
/// The log says the same about the same plugin once in this long.
const QUIET: Duration = Duration::from_secs(300);

/// What a plugin is called for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// Its start and its end, which are not counted.
    Itself,
    Event(Ev),
    Other(&'static str),
}

impl For {
    /// As the plugin's author knows it: `on_block_break`.
    pub fn name(self) -> String {
        match self {
            For::Itself => "enable".into(),
            For::Other(name) => name.into(),
            For::Event(ev) => called(&format!("{ev:?}")),
        }
    }
}

/// The event an author calls `on_block_break` or `on-block-break`.
pub fn event(name: &str) -> Option<Ev> {
    static ALL: LazyLock<HashMap<String, Ev>> = LazyLock::new(|| Ev::ALL.iter().map(|&ev| (For::Event(ev).name(), ev)).collect());
    let mut snake = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !snake.is_empty() {
            snake.push('_');
        }
        snake.push(if c == '-' { '_' } else { c.to_ascii_lowercase() });
    }
    ALL.get(&snake).or_else(|| ALL.get(&format!("on_{snake}"))).copied()
}

/// `BlockBreak` as `on_block_break`.
fn called(ev: &str) -> String {
    let mut name = String::from("on");
    for c in ev.chars() {
        if c.is_ascii_uppercase() {
            name.push('_');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

/// How often something was done and how long that took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    pub calls: u64,
    pub time: Duration,
    pub longest: Duration,
}

impl Spent {
    fn add(&mut self, o: Spent) {
        self.calls += o.calls;
        self.time += o.time;
        self.longest = self.longest.max(o.longest);
    }

    pub fn sum(all: &[(For, Spent)]) -> Spent {
        let mut sum = Spent::default();
        all.iter().for_each(|(_, s)| sum.add(*s));
        sum
    }
}

/// What one plugin spent its time on lately.
#[derive(Default)]
pub struct Times {
    /// The newest stretch first.
    stretches: VecDeque<Vec<(For, Spent)>>,
    /// When the log said last that it takes much of every tick, and that a call took long.
    heavy: Option<Instant>,
    long: Option<Instant>,
}

impl Times {
    pub fn add(&mut self, what: For, took: Duration) {
        if self.stretches.is_empty() {
            self.stretches.push_front(Vec::new());
        }
        put(&mut self.stretches[0], what, Spent { calls: 1, time: took, longest: took });
    }

    /// A stretch is over.
    pub fn turn(&mut self) {
        let mut next = if self.stretches.len() == KEPT { self.stretches.pop_back() } else { None }.unwrap_or_default();
        next.clear();
        self.stretches.push_front(next);
    }

    /// All that is remembered, what took the most time first.
    pub fn all(&self) -> Vec<(For, Spent)> {
        let mut all = Vec::new();
        self.stretches.iter().flatten().for_each(|&(what, s)| put(&mut all, what, s));
        all.sort_by_key(|(_, s)| std::cmp::Reverse(s.time));
        all
    }

    /// What to say in the log about a call that took this long, if anything.
    pub fn hitch(&mut self, id: &str, what: For, took: Duration) -> Option<String> {
        if took < LONG || !due(&mut self.long) {
            return None;
        }
        Some(format!("plugin {id} kept the game waiting for {} ms in {} (plugins times {id} says more)", took.as_millis(), what.name()))
    }

    /// What to say in the log about the stretch that is over now, if anything.
    pub fn burden(&mut self, id: &str) -> Option<String> {
        let last = self.stretches.front()?;
        let each = Spent::sum(last).time / STRETCH;
        if each < HEAVY || !due(&mut self.heavy) {
            return None;
        }
        let most = last.iter().max_by_key(|(_, s)| s.time).map(|(what, _)| what.name()).unwrap_or_default();
        Some(format!(
            "plugin {id} takes {} ms of every tick, and a tick has 50 ms for the whole game: most of it goes to {most} (plugins times {id} says more)",
            ms(each)
        ))
    }
}

pub fn put(list: &mut Vec<(For, Spent)>, what: For, s: Spent) {
    match list.iter_mut().find(|(w, _)| *w == what) {
        Some((_, all)) => all.add(s),
        None => list.push((what, s)),
    }
}

fn due(said: &mut Option<Instant>) -> bool {
    let due = said.is_none_or(|at| at.elapsed() >= QUIET);
    if due {
        *said = Some(Instant::now());
    }
    due
}

/// Milliseconds with as many digits as say something: `0.04`, `1.25`, `12.5`, `312`.
pub fn ms(t: Duration) -> String {
    let ms = t.as_secs_f64() * 1000.0;
    match ms {
        ..9.995 => format!("{ms:.2}"),
        ..99.95 => format!("{ms:.1}"),
        _ => format!("{ms:.0}"),
    }
}

/// Counts the ticks that the times are spread over.
#[derive(Default)]
pub struct Ticks {
    now: u32,
    over: u32,
}

impl Ticks {
    /// A tick begins. True when it is the first one of a new stretch.
    pub fn count(&mut self) -> bool {
        self.now += 1;
        let turn = self.now > STRETCH;
        if turn {
            self.now = 1;
            self.over = (self.over + 1).min(KEPT as u32 - 1);
        }
        turn
    }

    /// How many ticks the times that are remembered are from.
    pub fn covered(&self) -> u32 {
        self.over * STRETCH + self.now
    }
}

/// How much one plugin did lately.
pub struct Load {
    pub id: String,
    pub runs: bool,
    /// How long it took to start, if it did.
    pub start: Option<Duration>,
    /// In the game's own time, and besides it on other cores, what took the most time first.
    pub game: Vec<(For, Spent)>,
    pub away: Vec<(For, Spent)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn events_are_called_what_plugins_call_them() {
        assert_eq!(For::Event(Ev::BlockBreak).name(), "on_block_break");
        assert_eq!(For::Event(Ev::Move).name(), "on_move");
        assert_eq!(For::Other("on_timer").name(), "on_timer");
        // Each of them stands in the API under that name.
        let wit = include_str!("../../plugin-sdk/wit/flint.wit").replace('-', "_");
        for &ev in Ev::ALL {
            let name = For::Event(ev).name();
            assert!(wit.contains(&format!("    {name}: func(")), "{name} is no event of the API");
            assert_eq!((event(&name), event(&name.replace('_', "-"))), (Some(ev), Some(ev)));
        }
        // And as JavaScript and Python have it.
        assert_eq!(["onBlockBreak", "block_break", "block-break", "blockBreak"].map(event), [Some(Ev::BlockBreak); 4]);
        assert_eq!(["", "on", "onbreak", "Ö"].map(event), [None; 4]);
    }

    #[test]
    fn a_minute_is_remembered() {
        let (mut t, mut ticks) = (Times::default(), Ticks::default());
        // A millisecond in each tick, and once a long one.
        for i in 0..3000 {
            if ticks.count() {
                t.turn();
            }
            t.add(For::Event(Ev::Move), MS);
            if i == 2500 {
                t.add(For::Other("on_timer"), 40 * MS);
            }
        }
        assert_eq!(ticks.covered(), 1200);
        let move_ = Spent { calls: 1200, time: 1200 * MS, longest: MS };
        let timer = Spent { calls: 1, time: 40 * MS, longest: 40 * MS };
        assert_eq!(t.all(), vec![(For::Event(Ev::Move), move_), (For::Other("on_timer"), timer)]);
        assert_eq!(Spent::sum(&t.all()), Spent { calls: 1201, time: 1240 * MS, longest: 40 * MS });
        // It fades when nothing more happens.
        for _ in 0..KEPT {
            t.turn();
        }
        assert!(t.all().is_empty());
        let mut few = Ticks::default();
        (0..30).for_each(|_| assert!(!few.count()));
        assert_eq!(few.covered(), 30);
    }

    #[test]
    fn the_log_says_it_once() {
        let mut t = Times::default();
        assert_eq!(t.hitch("a", For::Other("on_timer"), 100 * MS), None);
        let said = t.hitch("a", For::Other("on_timer"), 312 * MS).unwrap();
        assert!(said.contains("plugin a kept the game waiting for 312 ms in on_timer"), "{said}");
        assert_eq!(t.hitch("a", For::Other("on_timer"), 312 * MS), None);
        t.add(For::Event(Ev::Move), 200 * 14 * MS);
        assert_eq!(t.burden("a"), None);
        t.add(For::Other("on_timer"), 200 * 9 * MS);
        let said = t.burden("a").unwrap();
        assert!(said.contains("takes 23.0 ms of every tick") && said.contains("goes to on_move"), "{said}");
        assert_eq!(t.burden("a"), None);
    }

    #[test]
    fn milliseconds_are_short() {
        let said = |us: u64| ms(Duration::from_micros(us));
        assert_eq!([said(4), said(40), said(1250), said(12_460), said(312_400)], ["0.00", "0.04", "1.25", "12.5", "312"]);
    }
}
