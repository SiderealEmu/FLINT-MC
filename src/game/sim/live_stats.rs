//! `/stats`: the server's live figures on a player's screen, in the sidebar of either edition: how
//! many ticks a second it makes and what they take, its processor time and memory, and how much
//! there is in the world. Who may see them is up to `[live_stats]` in flint.toml.
//!
//! The figures are of the whole server. What single plugins cost is not told in the game
//! (`plugin_times.rs`). The console may ask too; RCON and plugins are not answered.
//!
//! What a tick took is noted anyway (two numbers each), and every ten seconds the processor time.
//! All else is only looked up while somebody has the figures before them, once a second for all
//! of them.

use super::commands::Origin;
use super::*;
use crate::command::tree::Extra;
use crate::config::{LiveStatsConfig, StatsFor};
use crate::game::command_out::CmdEvent;
use crate::machine::{about, process};
use crate::nbt::{Compound, Tag};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

const NAME: &str = "stats";
/// What it is called when a plugin has a `/stats` of its own.
const OTHER_NAME: &str = "livestats";
/// The level of an operator who may run the game.
const OPERATOR: u8 = 2;
/// The objective whose sidebar they are in.
const OBJECTIVE: &str = "flint.live_stats";
const TITLE: &str = "§6Server stats";
/// Ticks that are noted: a minute of them.
const KEPT: usize = 1200;
/// What averages are made of.
const RECENT: Duration = Duration::from_secs(10);
/// The figures are told once a second. (A little less, as ticks are not exactly on time.)
const EVERY: Duration = Duration::from_millis(975);

/// When the last ticks began, and what each took.
#[derive(Default)]
pub(super) struct Pace(VecDeque<(Instant, Duration)>);

/// What came of it.
#[derive(Debug, PartialEq, Default)]
pub(super) struct Paced {
    /// Ticks a second, counted by the clock.
    rate: Option<f64>,
    /// What a tick took, on average.
    each: Duration,
    /// The longest one of all that are noted.
    worst: Duration,
}

impl Pace {
    pub fn note(&mut self, began: Instant, took: Duration) {
        if self.0.len() >= KEPT {
            self.0.pop_front();
        }
        self.0.push_back((began, took));
    }

    /// The game stands still, as nobody is there: time passes without ticks from here on.
    pub fn rests(&mut self) {
        self.0.clear();
    }

    pub fn told(&self) -> Paced {
        let Some(&(last, _)) = self.0.back() else { return Paced::default() };
        let recent = self.0.iter().rev().take_while(|(began, _)| last.duration_since(*began) <= RECENT);
        let (mut n, mut all, mut first) = (0u32, Duration::ZERO, last);
        for &(began, took) in recent {
            (n, all, first) = (n + 1, all + took, began);
        }
        let over = last.duration_since(first).as_secs_f64();
        Paced { rate: (over > 0.0).then(|| (n - 1) as f64 / over), each: all / n.max(1), worst: self.0.iter().map(|t| t.1).max().unwrap_or_default() }
    }
}

/// Who has the figures before them.
#[derive(Default)]
pub(super) struct LiveStats {
    /// By player id: the lines their game shows. (None: it knows nothing of them yet.)
    shown: BTreeMap<i32, Option<Vec<String>>>,
    /// When they were told last.
    told: Option<Instant>,
    /// The processor time used by then, as of the last seconds.
    cpu: VecDeque<(Instant, Duration)>,
}

impl LiveStats {
    /// How many cores were at work on average since the oldest look. None at the first one.
    fn cores(&mut self, now: Instant, used: Option<Duration>) -> Option<f64> {
        // (Looks of a time long ago say nothing of now.)
        self.cpu.retain(|(at, _)| now.duration_since(*at) <= RECENT + EVERY);
        self.cpu.push_back((now, used?));
        let (then, before) = *self.cpu.front()?;
        let over = now.duration_since(then).as_secs_f64();
        (over > 0.5).then(|| used.unwrap_or_default().saturating_sub(before).as_secs_f64() / over)
    }
}

/// `1,234`
fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn millis(t: Duration) -> String {
    let ms = t.as_secs_f64() * 1e3;
    if ms < 10.0 { format!("{ms:.2}") } else { format!("{ms:.1}") }
}

/// How good it is that a tick takes `t` of the time there is for it.
fn color(t: Duration, budget: Duration) -> &'static str {
    match t {
        t if t <= budget / 2 => "§a",
        t if t <= budget => "§e",
        _ => "§c",
    }
}

fn holder(i: usize) -> String {
    format!("{OBJECTIVE}.{i:02}")
}

/// The command, for those who may use it. `taken`: names that are a plugin's.
pub(super) fn extra(s: &LiveStatsConfig, taken: impl Fn(&str) -> bool) -> Option<Extra> {
    let level = match s.who() {
        Ok(StatsFor::Everyone) => 0,
        Ok(StatsFor::Operators) => OPERATOR,
        _ => return None,
    };
    let name = [NAME, OTHER_NAME].into_iter().find(|n| !taken(n))?;
    Some(Extra { name: name.into(), level, description: "The server's live figures on your screen, or off it".into(), shown: true, forms: Default::default() })
}

impl Sim {
    /// Run `/stats`. False when `line` is something else.
    pub(super) fn try_live_stats(&mut self, origin: Origin, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line).trim();
        if line != NAME && line != OTHER_NAME || self.plugins.command(line).is_some() {
            return false;
        }
        match origin {
            // (To others the command is not there.)
            Origin::Player(id) if self.may_see_stats(id) => {
                let text = if self.cmd.live.shown.contains_key(&id) {
                    self.stats_go(id);
                    "The server's stats are off your screen.".into()
                } else {
                    self.cmd.live.shown.insert(id, None);
                    self.tell_live_stats();
                    format!("The server's stats are on your screen: averages of the last {} seconds, and the slowest tick of the last {KEPT}. /{line} takes them away again.", RECENT.as_secs())
                };
                self.send_to(origin, Text::plain(text));
            }
            Origin::Console if self.cmd.asked.is_none() => {
                for l in self.live_lines() {
                    self.send_to(origin, Text::plain(super::plugins::strip_codes(&l)));
                }
            }
            _ => return false,
        }
        true
    }

    fn may_see_stats(&self, id: i32) -> bool {
        match self.s.live_stats.who() {
            Ok(StatsFor::Everyone) => true,
            Ok(StatsFor::Operators) => self.level_of(id) >= OPERATOR,
            _ => false,
        }
    }

    /// Somebody came. `carried`: a live update did not take them away, and whether they had the
    /// figures before them.
    pub(super) fn live_stats_join(&mut self, id: i32, carried: Option<bool>) {
        if carried.unwrap_or(self.s.live_stats.on_join) && self.may_see_stats(id) {
            self.cmd.live.shown.insert(id, None);
        }
    }

    pub(super) fn live_stats_leave(&mut self, id: i32) {
        self.cmd.live.shown.remove(&id);
    }

    pub(super) fn sees_stats(&self, id: i32) -> bool {
        self.cmd.live.shown.contains_key(&id)
    }

    /// A live update: whoever has the figures before them gets them anew from the next process.
    pub(super) fn live_stats_rest(&mut self) {
        for id in self.cmd.live.shown.keys().copied().collect::<Vec<_>>() {
            self.stats_go(id);
        }
    }

    /// At the end of a tick.
    pub(super) fn tick_live_stats(&mut self) {
        let live = &mut self.cmd.live;
        if live.shown.is_empty() {
            // (So that whoever asks need not wait for it.)
            if self.tick % 200 == 0 {
                live.cores(Instant::now(), process::look().cpu);
            }
            return;
        }
        if live.told.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        // (Somebody may be an operator no longer.)
        for id in self.cmd.live.shown.keys().copied().filter(|&id| !self.may_see_stats(id)).collect::<Vec<_>>() {
            self.stats_go(id);
        }
        self.tell_live_stats();
    }

    fn tell_live_stats(&mut self) {
        let lines = self.live_lines();
        self.cmd.live.told = Some(Instant::now());
        for id in self.cmd.live.shown.keys().copied().collect::<Vec<_>>() {
            let old = self.cmd.live.shown.insert(id, Some(lines.clone())).flatten();
            let Some(p) = self.players.get(&id) else { continue };
            let send = |ev: CmdEvent| p.send(Event::Cmd(Arc::new(ev)));
            if old.is_none() {
                // (Java shows the lines without the numbers that order them.)
                let format = Some(Tag::Compound(Compound::of(vec![("type".into(), Tag::String("minecraft:blank".into()))])));
                send(CmdEvent::Objective { name: OBJECTIVE.into(), method: 0, display: Text::plain(TITLE), hearts: false, format });
            }
            // (There are always as many.)
            for (i, line) in lines.iter().enumerate().filter(|(i, l)| old.as_ref().and_then(|o| o.get(*i)) != Some(l)) {
                let value = (lines.len() - i) as i32;
                send(CmdEvent::Score { holder: holder(i), objective: OBJECTIVE.into(), value, display: Some(Text::plain(line.as_str())), format: None });
            }
            // (Said every time: `/scoreboard` may have put another one there.)
            send(CmdEvent::DisplayObjective { slot: 1, name: OBJECTIVE.into() });
        }
    }

    /// They go, and the sidebar that was there before is back.
    pub(super) fn stats_go(&mut self, id: i32) {
        if self.cmd.live.shown.remove(&id).flatten().is_none() {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        p.send(Event::Cmd(Arc::new(CmdEvent::Objective { name: OBJECTIVE.into(), method: 1, display: Text::plain(""), hearts: false, format: None })));
        self.own_sidebar_back(id);
    }

    /// The figures, as of the ticks that are over.
    fn live_lines(&mut self) -> Vec<String> {
        let now = process::look();
        let cores = self.cmd.live.cores(Instant::now(), now.cpu);
        let tick = &self.cmd.tick;
        let (paced, budget) = (tick.pace.told(), tick.period());
        let goal = 1.0 / budget.as_secs_f64();
        let rate = match paced.rate {
            Some(r) => format!("{}{r:.1}", if r >= goal * 0.975 { "§a" } else if r >= goal * 0.9 { "§e" } else { "§c" }),
            None => "-".into(),
        };
        let time = |t: Duration| format!("{}{}", color(t, budget), millis(t));
        let (mut java, mut bedrock) = (0, 0);
        for p in self.players.all() {
            *if p.snap.edition == Edition::Java { &mut java } else { &mut bedrock } += 1;
        }
        let entities: usize = Dim::all().flat_map(|d| self.lists_of(d)).map(|(mobs, others)| mobs.len() + others.len()).sum();
        let chunks: usize = Dim::all().filter_map(|d| self.worlds.opened(d)).map(|w| w.loaded_chunks()).sum();
        let dash = || "-".to_string();
        vec![
            format!("§fTPS: {rate} §7of {goal:.0}"),
            format!("§fTick time: {} ms §7of {:.0}", time(paced.each), budget.as_secs_f64() * 1e3),
            format!("§fSlowest tick: {} ms", time(paced.worst)),
            format!("§fCPU: §b{} §7of {} cores", cores.map_or_else(dash, |c| format!("{c:.2}")), about::cores()),
            format!("§fMemory: §b{} MB", now.memory.map_or_else(dash, |m| number((m >> 20) as usize))),
            format!("§fPlayers: §b{}", number(java + bedrock)),
            format!("§fJava §b{} §fBedrock §b{}", number(java), number(bedrock)),
            format!("§fEntities: §b{}", number(entities)),
            format!("§fChunks: §b{}", number(chunks)),
            concat!("§7Flint ", env!("CARGO_PKG_VERSION")).into(),
        ]
    }
}
