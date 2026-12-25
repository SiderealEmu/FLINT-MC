//! `/plugins times`: how much of the game's time the plugins take.

use super::commands::Origin;
use super::*;
use crate::plugin::times::{For, HEAVY, Load, Spent, ms};
use crate::plugin::{AskedBy, Sight};
use std::time::Duration;

/// A plugin that takes less of a tick than this is only named.
const LITTLE: Duration = Duration::from_micros(5);
/// So many lines about what one plugin does.
const LINES: usize = 10;
/// How long one may look at a plugin closely, in seconds.
const LOOK_MAX: u64 = 60;
/// What takes less than this part of a plugin's time is not spoken of.
const SMALL: f64 = 0.02;
/// A call that keeps the game waiting this long is spoken of by itself.
const NOTABLE: Duration = Duration::from_millis(5);

/// `minute`, `12 s`: the time that `ticks` take.
fn stretch(ticks: u32) -> String {
    if ticks >= 1000 { "minute".into() } else { format!("{} s", ticks.div_ceil(20)) }
}

fn color(each: Duration) -> &'static str {
    match each {
        t if t >= HEAVY => "§c",
        t if t >= HEAVY / 5 => "§e",
        _ => "§a",
    }
}

/// `12 jobs in 3.2 s, 340 chunks in 5.1 s`.
fn away(l: &Load) -> String {
    let what = |w: For, n: u64| match (w, n) {
        (For::Other("run_job"), 1) => "1 job".into(),
        (For::Other("run_job"), n) => format!("{n} jobs"),
        (For::Other("make_chunk"), 1) => "1 chunk of land".into(),
        (For::Other("make_chunk"), n) => format!("{n} chunks of land"),
        (w, n) => format!("{} {n} times", w.name()),
    };
    l.away.iter().map(|&(w, s)| format!("{} in {} ms", what(w, s.calls), ms(s.time))).collect::<Vec<_>>().join(", ")
}

fn percent(part: f64) -> String {
    format!("{:.0}%", part * 100.0)
}

/// What the server did for a plugin, the most first: `read_chunk 34%`.
fn asked_for(f: &Sight) -> Vec<String> {
    let all = f.most(&f.server).into_iter().filter(|(_, part)| *part >= SMALL).take(LINES);
    all.map(|(n, p)| format!("{} {}", if n.is_empty() { "small ones" } else { &n }, percent(p))).collect()
}

/// What came of a close look at a plugin.
pub(super) fn found_told(id: &str, f: &Sight) -> Vec<String> {
    let sum = Spent::sum(&f.times);
    if f.beats == 0 {
        return vec![format!("{id} did next to nothing meanwhile: {} ms", ms(sum.time))];
    }
    let each = sum.time / f.ticks.max(1);
    let mut times = f.times.clone();
    times.sort_by_key(|(_, s)| std::cmp::Reverse(s.time));
    let part = |t: Duration| t.as_secs_f64() / sum.time.as_secs_f64().max(1e-9);
    let calls: Vec<String> =
        times.iter().take(5).filter(|(_, s)| part(s.time) >= SMALL).map(|(w, s)| format!("{} {}", w.name(), percent(part(s.time)))).collect();
    let mut out = vec![format!("{}{id}§r took {} ms of each tick: {}", color(each), ms(each), calls.join(", "))];
    let of = |all: &std::collections::HashMap<String, u64>| f.most(all).into_iter().filter(|(_, part)| *part >= SMALL).take(LINES).collect::<Vec<_>>();

    let asked = asked_for(f);
    let server = f.server_part();
    let colon = if asked.is_empty() { "" } else { ": " };
    out.push(format!("§e{}§r of that was the server at work for it{colon}{}", percent(server), asked.join(", ")));
    out.push(format!("§e{}§r was its own code", percent(1.0 - server)));
    if f.named {
        let line = |(n, p): &(String, f64)| format!("  §e{}§r {}", percent(*p), if n.is_empty() { "functions without a name" } else { n });
        out.extend(of(&f.own).iter().map(line));
        out.push("With all that they call:".into());
        out.extend(of(&f.within).iter().map(line));
    }
    if let Some((what, took, in_it)) = f.longest.as_ref().filter(|l| l.1 >= NOTABLE && sum.calls > 1) {
        let mut parts = asked_for(in_it);
        parts.truncate(3);
        parts.push(format!("its own code {}", percent(1.0 - in_it.server_part())));
        let own = in_it.most(&in_it.own).into_iter().filter(|(n, p)| !n.is_empty() && *p >= 0.1).take(3);
        parts.extend(own.map(|(n, p)| format!("{n} {}", percent(p))));
        out.push(format!("The longest call took §e{} ms§r, for {}: {}", ms(*took), what.name(), parts.join(", ")));
    }
    if !f.named {
        out.push("§7(Its functions have no names in the file. Built with strip = \"debuginfo\", it shows here which of them take the time)".into());
    }
    out
}

impl Sim {
    /// The part of a tick that `each` is: `2.5%`.
    fn part_of_tick(&self, each: Duration) -> String {
        format!("{:.1}%", each.as_secs_f64() / self.cmd.tick.period().as_secs_f64() * 100.0)
    }

    /// Every plugin, the one that takes the most first.
    pub(super) fn plugin_times(&self) -> Vec<String> {
        let Some((loads, ticks)) = self.plugins.runtime().map(|r| r.loads()) else { return vec!["§7No plugins".into()] };
        let mut all: Vec<(&Load, Spent)> = loads.iter().filter(|l| l.runs || !l.game.is_empty()).map(|l| (l, Spent::sum(&l.game))).collect();
        all.sort_by_key(|(_, s)| std::cmp::Reverse(s.time));
        let each = |s: &Spent| s.time / ticks.max(1);
        let sum: Duration = all.iter().map(|(_, s)| each(s)).sum();
        let mut out =
            vec![format!("In the last {} the plugins took §l{} ms§r of each tick, {} of what it has", stretch(ticks), ms(sum), self.part_of_tick(sum))];
        let little = all.iter().position(|(_, s)| each(s) < LITTLE).unwrap_or(all.len());
        for (l, s) in &all[..little] {
            let most: Vec<String> = l.game.iter().take(2).map(|(w, _)| w.name()).collect();
            out.push(format!(
                "{}{}§r {} ms ({}), the longest call {} ms: {}",
                color(each(s)),
                l.id,
                ms(each(s)),
                self.part_of_tick(each(s)),
                ms(s.longest),
                most.join(", ")
            ));
        }
        if little < all.len() {
            let rest: Vec<&str> = all[little..].iter().map(|(l, _)| l.id.as_str()).collect();
            out.push(format!("§7Next to nothing: {}", rest.join(", ")));
        }
        out.extend(all.iter().filter(|(l, _)| !l.away.is_empty()).map(|(l, _)| format!("§7Besides the game, on other cores: {} {}", l.id, away(l))));
        out
    }

    /// What one plugin spends its time on.
    pub(super) fn times_of_plugin(&self, id: &str) -> Vec<String> {
        let Some((loads, ticks)) = self.plugins.runtime().map(|r| r.loads()) else { return vec!["§7No plugins".into()] };
        let Some(l) = loads.iter().find(|l| l.id == id) else { return vec![format!("§cThere is no plugin {id}")] };
        let per_tick = |t: Duration| t / ticks.max(1);
        let all = per_tick(Spent::sum(&l.game).time);
        let mut out =
            vec![format!("In the last {} {}{id}§r took {} ms of each tick, {} of what it has", stretch(ticks), color(all), ms(all), self.part_of_tick(all))];
        for (what, s) in l.game.iter().take(LINES) {
            let calls = if s.calls == 1 { "1 call".into() } else { format!("{} calls", s.calls) };
            let one = s.time / s.calls.max(1) as u32;
            out.push(format!("§e{}§r {} ms a tick: {calls}, {} ms each, the longest {} ms", what.name(), ms(per_tick(s.time)), ms(one), ms(s.longest)));
        }
        if l.game.len() > LINES {
            out.push(format!("§7and {} more kinds of calls", l.game.len() - LINES));
        }
        if !l.away.is_empty() {
            out.push(format!("§7Besides the game, on other cores: {}", away(l)));
        }
        out.extend(l.start.map(|t| format!("§7It took {} ms to start", ms(t))));
        out
    }

    /// The plugins that slow the game down, a line for each.
    pub(super) fn heavy_plugins(&self) -> Vec<String> {
        let Some((loads, ticks)) = self.plugins.runtime().map(|r| r.loads()) else { return Vec::new() };
        let each = |l: &Load| Spent::sum(&l.game).time / ticks.max(1);
        let line = |l: &Load| format!("{} takes {} of every tick: /plugins times {} says what for", l.id, self.part_of_tick(each(l)), l.id);
        loads.iter().filter(|l| each(l) >= HEAVY).map(line).collect()
    }

    /// Look at what a plugin does for some seconds; what comes of it is told then.
    pub(super) fn look_at_plugin(&mut self, origin: Origin, id: &str, long: &str) -> Vec<String> {
        let Some(long) = long.trim_end_matches('s').parse().ok().filter(|n| (1..=LOOK_MAX).contains(n)) else {
            return vec![format!("§cHow many seconds? From 1 to {LOOK_MAX}, such as /plugins times {id} 10")];
        };
        let by = if let Origin::Player(id) = origin { AskedBy::Player(id) } else { AskedBy::Console };
        let what = match self.plugins.look_closely(id, by, Duration::from_secs(long)) {
            Err(why) => format!("§c{why}"),
            // (RCON gets what is said by now, and nothing later.)
            Ok(()) if by == AskedBy::Console => format!("§7Looking at {id} for {long} s: the log says what it does"),
            Ok(()) => format!("§7Looking at {id} for {long} s"),
        };
        vec![what]
    }

    /// Tell those who asked what came of looks that are over.
    pub(super) fn plugins_looked_at(&mut self) {
        for (by, id, found) in self.plugins.looked() {
            let lines = found.map_or_else(|| vec![format!("§c{id} was loaded again meanwhile, or is gone")], |f| found_told(&id, &f));
            lines.into_iter().for_each(|l| self.tell_who_asked(by, l));
        }
    }
}
