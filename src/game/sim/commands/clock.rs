//! `/time` and `/weather`, on the world clocks and weather of `sim/time.rs`.

use super::*;
use crate::game::envattr;
use crate::game::time::{self as wt, MoveResult};

fn wrap_time(ticks: i64) -> i32 {
    (ticks % i32::MAX as i64) as i32
}

impl Sim {
    pub(super) fn cmd_time(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        // (No clock is needed for the world's age: the Nether has none.)
        if p.get(1..3) == Some(&["query", "gametime"]) {
            let g = self.game_time() as i64;
            ok!(self, src, Text::tr("commands.time.query.gametime", vec![t(g)]), false);
            return Ok(wrap_time(g));
        }
        // `/time of <clock> ...` names a clock; otherwise the dimension's default clock.
        let (clock, rest) = if p.get(1) == Some(&"of") {
            let id = a.str("clock").unwrap_or("");
            let Some(c) = envattr::clock_by_id(id) else {
                return Err(CmdError::tr("argument.resource.not_found", vec![t(id), t("minecraft:world_clock")]));
            };
            (c, &p[3..])
        } else {
            let dim = crate::world::dimtype::get(src.dim).clock;
            (dim.ok_or_else(|| CmdError::tr("commands.time.no_default_clock", vec![t(&crate::data::start_files::full(crate::world::dimtype::id(src.dim)))]))?, &p[1..])
        };
        let name = envattr::clocks()[clock].as_str();
        match (rest.first().copied(), rest.get(1).copied()) {
            (Some("query"), Some("time")) => {
                let total = self.clock_ticks(clock);
                ok!(self, src, Text::tr("commands.time.query.absolute", vec![t(name), t(total)]), false);
                Ok(wrap_time(total))
            }
            (Some("query"), _) => {
                let id = a.str("timeline").unwrap_or("");
                let Some(timeline) = envattr::timelines().iter().find(|x| x.id == id) else {
                    return Err(CmdError::tr("argument.resource.not_found", vec![t(id), t("minecraft:timeline")]));
                };
                let (tl, period) = (timeline.id.as_str(), timeline.period.map(i64::from));
                if timeline.clock != clock {
                    return Err(CmdError::tr("commands.time.wrong_timeline_for_clock", vec![t(tl), t(name)]));
                }
                let total = self.clock_ticks(clock);
                if rest.last() == Some(&"repetition") {
                    let n = period.map_or(0, |p| total / p);
                    ok!(self, src, Text::tr("commands.time.query.timeline.repetitions", vec![t(tl), t(n)]), false);
                    Ok(wrap_time(n))
                } else {
                    let n = period.map_or(total, |p| total % p);
                    ok!(self, src, Text::tr("commands.time.query.timeline", vec![t(tl), t(n)]), false);
                    Ok(wrap_time(n))
                }
            }
            (Some("set"), _) if a.get("time").is_some() => {
                let v = a.int("time").unwrap_or(0) as i64;
                if self.clock_ticks(clock) == v {
                    return Err(CmdError::tr("commands.time.set.already_at_time", vec![t(name), t(v)]));
                }
                self.set_clock(clock, v);
                ok!(self, src, Text::tr("commands.time.set.absolute", vec![t(name), t(v)]), true);
                Ok(v as i32)
            }
            (Some("set"), _) => {
                let id = a.str("timemarker").unwrap_or("");
                let marker = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
                match self.move_clock_to(clock, &marker) {
                    MoveResult::NoMarker => Err(CmdError::tr("commands.time.no_time_marker_found", vec![t(&marker), t(name)])),
                    MoveResult::NotMoved => Err(CmdError::tr("commands.time.set.already_at_time_marker", vec![t(name), t(&marker)])),
                    MoveResult::Moved => {
                        ok!(self, src, Text::tr("commands.time.set.time_marker", vec![t(name), t(&marker)]), true);
                        Ok(wrap_time(self.clock_ticks(clock)))
                    }
                }
            }
            (Some("add"), _) => {
                let total = self.add_clock(clock, a.int("time").unwrap_or(0));
                ok!(self, src, Text::tr("commands.time.set.absolute", vec![t(name), t(total)]), true);
                Ok(wrap_time(total))
            }
            (Some(op @ ("pause" | "resume")), _) => {
                let paused = op == "pause";
                if self.time.clocks[clock].paused == paused {
                    let key = if paused { "commands.time.pause.already_paused" } else { "commands.time.pause.already_running" };
                    return Err(CmdError::tr(key, vec![t(name)]));
                }
                self.set_clock_paused(clock, paused);
                ok!(self, src, Text::tr(if paused { "commands.time.pause" } else { "commands.time.resume" }, vec![t(name)]), true);
                Ok(1)
            }
            (Some("rate"), _) => {
                let rate = a.float("rate").unwrap_or(1.0);
                if self.time.clocks[clock].rate == rate {
                    return Err(CmdError::tr("commands.time.rate.already_same", vec![t(name), jf(rate)]));
                }
                self.set_clock_rate(clock, rate);
                ok!(self, src, Text::tr("commands.time.rate", vec![t(name), jf(rate)]), true);
                Ok(1)
            }
            _ => Err(CmdError::key("command.unknown.command")),
        }
    }

    /// Time markers `/time set` suggests for a clock.
    pub(super) fn time_markers(clock: usize) -> Vec<String> {
        envattr::markers().iter().filter(|m| m.clock == clock && m.show_in_commands).map(|m| m.name.clone()).collect()
    }

    /// The timelines `/time query` suggests for a clock.
    pub(super) fn timelines_of(clock: usize) -> Vec<String> {
        envattr::timelines().iter().filter(|t| t.clock == clock).map(|t| t.id.clone()).collect()
    }

    pub(super) fn cmd_weather(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let given = a.int("duration");
        let pick = |range: (i32, i32)| given.unwrap_or_else(|| wt::sample(range));
        match p.get(1).copied() {
            Some("clear") => {
                self.set_weather(pick(wt::RAIN_DELAY), 0, false, false);
                ok!(self, src, Text::key("commands.weather.set.clear"), true);
            }
            Some("rain") => {
                self.set_weather(0, pick(wt::RAIN_DURATION), true, false);
                ok!(self, src, Text::key("commands.weather.set.rain"), true);
            }
            _ => {
                self.set_weather(0, pick(wt::THUNDER_DURATION), true, true);
                ok!(self, src, Text::key("commands.weather.set.thunder"), true);
            }
        }
        // Vanilla returns the duration typed, -1 when it picked one itself.
        Ok(given.unwrap_or(-1))
    }
}
