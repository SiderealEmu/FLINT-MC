//! `/plugins times`: how much of the game's time the plugins take.

use super::*;
use crate::plugin::times::{For, HEAVY, Load, Spent, ms};
use std::time::Duration;

/// A plugin that takes less of a tick than this is only named.
const LITTLE: Duration = Duration::from_micros(5);
/// So many lines about what one plugin does.
const LINES: usize = 10;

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
        out
    }

    /// The same to the microsecond, as one line of JSON for programs that keep watch:
    /// `{"ticks":1200,"plugins":{"id":{"start_us":..,"game":{"on_timer":[calls, us, longest us]},"away":{..}}}}`.
    pub(super) fn plugin_times_exactly(&self) -> String {
        let (loads, ticks) = self.plugins.runtime().map(|r| r.loads()).unwrap_or_default();
        let us = |t: Duration| t.as_micros() as u64;
        let calls = |all: &[(For, Spent)]| -> serde_json::Map<String, serde_json::Value> {
            all.iter().map(|(w, s)| (w.name(), serde_json::json!([s.calls, us(s.time), us(s.longest)]))).collect()
        };
        let plugins: serde_json::Map<_, _> = loads
            .iter()
            .filter(|l| l.runs)
            .map(|l| (l.id.clone(), serde_json::json!({"start_us": us(l.start), "game": calls(&l.game), "away": calls(&l.away)})))
            .collect();
        serde_json::json!({"ticks": ticks, "plugins": plugins}).to_string()
    }

    /// The plugins that slow the game down, a line for each.
    pub(super) fn heavy_plugins(&self) -> Vec<String> {
        let Some((loads, ticks)) = self.plugins.runtime().map(|r| r.loads()) else { return Vec::new() };
        let each = |l: &Load| Spent::sum(&l.game).time / ticks.max(1);
        let line = |l: &Load| format!("{} takes {} of every tick: /plugins times {} says what for", l.id, self.part_of_tick(each(l)), l.id);
        loads.iter().filter(|l| each(l) >= HEAVY).map(line).collect()
    }
}
