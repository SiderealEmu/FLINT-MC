//! `/tick` and the tick rate it controls (vanilla `ServerTickRateManager`): the target
//! rate, freezing, stepping a frozen game, sprinting, and tick time statistics.

use super::*;
use crate::game::command_out::CmdEvent;
use std::time::{Duration, Instant};

const SPAN: usize = 100;

pub(in crate::game::sim) struct TickRate {
    rate: f32,
    frozen: bool,
    frozen_ticks_to_run: i32,
    run_game: bool,
    sprint_remaining: i64,
    sprint_scheduled: i64,
    sprint_spent: u64,
    sprint_start: Option<Instant>,
    previous_frozen: bool,
    /// Tick times in nanoseconds (the last 100 ticks, vanilla `tickTimesNanos`).
    times: [u64; SPAN],
    index: usize,
    /// The ticks of the last minute by the clock (`/stats`).
    pub pace: super::super::live_stats::Pace,
}

impl Default for TickRate {
    fn default() -> Self {
        TickRate { rate: 20.0, frozen: false, frozen_ticks_to_run: 0, run_game: true, sprint_remaining: 0, sprint_scheduled: 0, sprint_spent: 0, sprint_start: None, previous_frozen: false, times: [0; SPAN], index: 0, pace: Default::default() }
    }
}

/// How fast all machines of a world go.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pace {
    rate: f32,
    frozen: bool,
    steps: i32,
}

impl TickRate {
    pub fn pace(&self) -> Pace {
        Pace { rate: self.rate, frozen: self.frozen, steps: self.frozen_ticks_to_run }
    }
    pub fn period(&self) -> Duration {
        Duration::from_nanos(self.nanos_per_tick())
    }
    fn nanos_per_tick(&self) -> u64 {
        (1_000_000_000f64 / self.rate as f64) as u64
    }
    pub fn sprinting(&self) -> bool {
        self.sprint_scheduled > 0
    }
    /// How many ticks a second there are, by what the last ones took.
    pub fn per_second(&self) -> f64 {
        (self.rate as f64).min(1e9 / self.average().max(1) as f64)
    }
    fn average(&self) -> u64 {
        self.times.iter().sum::<u64>() / SPAN as u64
    }
}

fn ms(nanos: u64) -> String {
    crate::command::snbt::java_fixed((nanos as f32 / 1_000_000.0) as f64, 1)
}

impl Sim {
    /// Vanilla `tickServer` with nobody online: the game keeps ticking for
    /// `pause-when-empty-seconds`, then pauses (0: it never does).
    pub(in crate::game::sim) fn awake_while_empty(&self) -> bool {
        let limit = (self.s.cmd.pause_when_empty_seconds.max(0) as u32).saturating_mul(20);
        limit == 0 || self.cmd.empty_ticks < limit || self.cmd.tick.sprinting() || self.plugin_worlds_wait() || self.replays_wait() || self.taking_back()
    }

    /// Count one loop tick for pausing; false when the game should not tick (paused).
    pub(in crate::game::sim) fn count_empty_tick(&mut self) -> bool {
        let limit = (self.s.cmd.pause_when_empty_seconds.max(0) as u32).saturating_mul(20);
        if limit == 0 || !self.players.nobody() || self.cmd.tick.sprinting() || self.plugin_worlds_wait() || self.replays_wait() || self.taking_back() {
            self.cmd.empty_ticks = 0;
            return true;
        }
        self.cmd.empty_ticks = self.cmd.empty_ticks.saturating_add(1);
        if self.cmd.empty_ticks < limit {
            return true;
        }
        self.cmd.tick.pace.rests();
        if self.cmd.empty_ticks == limit {
            log::info!("Server empty for {} seconds, pausing", self.s.cmd.pause_when_empty_seconds);
            // `autoSave`.
            self.save_everything();
            self.mobs.kept = None;
        }
        false
    }

    /// `TickRateManager.runsNormally`: the game is not frozen.
    pub(in crate::game::sim) fn tick_runs_normally(&self) -> bool {
        self.cmd.tick.run_game
    }

    /// The time between ticks, and whether ticks run back to back (`/tick sprint`).
    pub(in crate::game::sim) fn tick_period(&self) -> (Duration, bool) {
        (self.cmd.tick.period(), self.cmd.tick.sprinting())
    }

    /// Start of a server tick: sprint bookkeeping, then vanilla `TickRateManager.tick`.
    /// False while the game is frozen (only players tick).
    pub(in crate::game::sim) fn tick_rate_begin(&mut self) -> bool {
        let tr = &mut self.cmd.tick;
        // `checkShouldSprintThisTick`: the first tick out of a frozen game is not counted.
        if tr.sprinting() && tr.run_game {
            if tr.sprint_remaining > 0 {
                tr.sprint_remaining -= 1;
                tr.sprint_start = Some(Instant::now());
            } else {
                self.finish_sprint(None);
            }
        }
        let tr = &mut self.cmd.tick;
        tr.run_game = !tr.frozen || tr.frozen_ticks_to_run > 0;
        if tr.frozen_ticks_to_run > 0 {
            tr.frozen_ticks_to_run -= 1;
        }
        tr.run_game
    }

    /// End of a server tick: record how long it took.
    pub(in crate::game::sim) fn tick_rate_end(&mut self, started: Instant) {
        let tr = &mut self.cmd.tick;
        let took = started.elapsed();
        tr.pace.note(started, took);
        let took = took.as_nanos() as u64;
        tr.times[tr.index] = took;
        tr.index = (tr.index + 1) % SPAN;
        if let Some(s) = tr.sprint_start.take() {
            tr.sprint_spent += s.elapsed().as_nanos() as u64;
        }
        if tr.index % 20 == 0 {
            let load = if tr.sprinting() { 100 } else { tr.average() * 100 / tr.nanos_per_tick().max(1) } as u32;
            self.cmd.control.load.store(load, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// What a joining player's client needs (vanilla `updateJoiningPlayer`).
    pub(in crate::game::sim) fn tick_rate_sync(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let tr = &self.cmd.tick;
        p.send(Event::Cmd(Arc::new(CmdEvent::TickingState { rate: tr.rate, frozen: tr.frozen })));
        p.send(Event::Cmd(Arc::new(CmdEvent::TickingStep(tr.frozen_ticks_to_run))));
    }

    fn tick_state_changed(&self) {
        let tr = &self.cmd.tick;
        self.broadcast(Event::Cmd(Arc::new(CmdEvent::TickingState { rate: tr.rate, frozen: tr.frozen })));
    }

    fn tick_steps_changed(&self) {
        self.broadcast(Event::Cmd(Arc::new(CmdEvent::TickingStep(self.cmd.tick.frozen_ticks_to_run))));
    }

    /// As the lead has it.
    pub(in crate::game::sim) fn keep_pace(&mut self, p: &Pace) {
        let was = self.cmd.tick.pace();
        let tr = &mut self.cmd.tick;
        (tr.rate, tr.frozen, tr.frozen_ticks_to_run) = (p.rate, p.frozen, p.steps);
        if (was.rate, was.frozen) != (p.rate, p.frozen) {
            self.tick_state_changed();
        }
        if was.steps != p.steps {
            self.tick_steps_changed();
        }
    }

    fn set_frozen(&mut self, frozen: bool) {
        self.cmd.tick.frozen = frozen;
        self.tick_state_changed();
    }

    /// Vanilla `finishTickSprint`: report the sprint and go back to the old frozen state.
    fn finish_sprint(&mut self, src: Option<&Source>) {
        let tr = &mut self.cmd.tick;
        let done = tr.sprint_scheduled - tr.sprint_remaining;
        let millis = (tr.sprint_spent as f64).max(1.0) / 1_000_000.0;
        let tps = (1000.0 * done as f64 / millis) as i32;
        let mspt = crate::command::snbt::java_fixed(if done == 0 { tr.nanos_per_tick() as f64 / 1_000_000.0 } else { millis / done as f64 }, 2);
        tr.sprint_scheduled = 0;
        tr.sprint_spent = 0;
        tr.sprint_remaining = 0;
        tr.sprint_start = None;
        let previous = tr.previous_frozen;
        let msg = Text::tr("commands.tick.sprint.report", vec![t(tps), t(mspt)]);
        match src {
            Some(s) => ok!(self, s, msg, true),
            // Vanilla `sendSuccessAsServer`: the log, and operators when the console's
            // commands are broadcast to them.
            None => {
                log::info!("{}", msg.to_plain());
                if self.rules.bool("send_command_feedback") && self.cmd.admin.settings.broadcast_console_to_ops {
                    let line = Arc::new(Text::tr("chat.type.admin", vec![Text::plain("Server"), msg]).color("gray").italic());
                    for p in self.players.all().filter(|p| self.cmd.admin.is_op(p.snap.uuid, &p.snap.name)) {
                        p.send(Event::Message { text: line.clone(), overlay: false });
                    }
                }
            }
        }
        self.set_frozen(previous);
    }

    pub(super) fn cmd_tick(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        match path.get(1).copied() {
            Some("query") => {
                let tr = &self.cmd.tick;
                let busy = ms(tr.average());
                let rate = crate::command::snbt::java_fixed(tr.rate as f64, 1);
                let mut lines = Vec::new();
                if tr.sprinting() {
                    lines.push(Text::key("commands.tick.status.sprinting"));
                    lines.push(Text::tr("commands.tick.query.rate.sprinting", vec![t(&rate), t(&busy)]));
                } else {
                    lines.push(Text::key(if tr.frozen {
                        "commands.tick.status.frozen"
                    } else if tr.nanos_per_tick() < tr.average() {
                        "commands.tick.status.lagging"
                    } else {
                        "commands.tick.status.running"
                    }));
                    lines.push(Text::tr("commands.tick.query.rate.running", vec![t(&rate), t(&busy), t(ms(tr.nanos_per_tick()))]));
                }
                let mut s = tr.times;
                s.sort_unstable();
                let n = s.len();
                lines.push(Text::tr("commands.tick.query.percentiles", vec![t(ms(s[n / 2])), t(ms(s[(n as f64 * 0.95) as usize])), t(ms(s[(n as f64 * 0.99) as usize])), t(n)]));
                let r = tr.rate as i32;
                for l in lines {
                    ok!(self, src, l, false);
                }
                Ok(r)
            }
            Some("rate") => {
                let rate = a.float("rate").unwrap_or(20.0).max(1.0);
                self.cmd.tick.rate = rate;
                self.tick_state_changed();
                ok!(self, src, Text::tr("commands.tick.rate.success", vec![t(crate::command::snbt::java_fixed(rate as f64, 1))]), true);
                Ok(rate as i32)
            }
            Some("step") => {
                if path.get(2) == Some(&"stop") {
                    if self.cmd.tick.frozen_ticks_to_run <= 0 {
                        return Err(CmdError::key("commands.tick.step.stop.fail"));
                    }
                    self.cmd.tick.frozen_ticks_to_run = 0;
                    self.tick_steps_changed();
                    ok!(self, src, Text::key("commands.tick.step.stop.success"), true);
                    return Ok(1);
                }
                let n = a.int("time").unwrap_or(1);
                if !self.cmd.tick.frozen {
                    return Err(CmdError::key("commands.tick.step.fail"));
                }
                self.cmd.tick.frozen_ticks_to_run = n;
                self.tick_steps_changed();
                ok!(self, src, Text::tr("commands.tick.step.success", vec![t(n)]), true);
                Ok(1)
            }
            Some("sprint") => {
                if path.get(2) == Some(&"stop") {
                    if self.cmd.tick.sprint_remaining <= 0 {
                        return Err(CmdError::key("commands.tick.sprint.stop.fail"));
                    }
                    self.finish_sprint(Some(src));
                    ok!(self, src, Text::key("commands.tick.sprint.stop.success"), true);
                    return Ok(1);
                }
                let n = a.int("time").unwrap_or(1) as i64;
                let tr = &mut self.cmd.tick;
                let interrupted = tr.sprint_remaining > 0;
                tr.sprint_spent = 0;
                tr.sprint_scheduled = n;
                tr.sprint_remaining = n;
                tr.previous_frozen = tr.frozen;
                self.set_frozen(false);
                if interrupted {
                    ok!(self, src, Text::key("commands.tick.sprint.stop.success"), true);
                }
                ok!(self, src, Text::key("commands.tick.status.sprinting"), true);
                Ok(1)
            }
            Some(which @ ("freeze" | "unfreeze")) => {
                let freeze = which == "freeze";
                if freeze {
                    if self.cmd.tick.sprinting() {
                        self.finish_sprint(Some(src));
                    }
                    if self.cmd.tick.frozen_ticks_to_run > 0 {
                        self.cmd.tick.frozen_ticks_to_run = 0;
                        self.tick_steps_changed();
                    }
                }
                self.set_frozen(freeze);
                ok!(self, src, Text::key(if freeze { "commands.tick.status.frozen" } else { "commands.tick.status.running" }), true);
                Ok(freeze as i32)
            }
            _ => Err(CmdError::key("command.unknown.command")),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game::sim::redstone_tests::sim;

    /// `MinecraftServer.tickServer`: a sprint is no empty time, and starts the count again.
    #[test]
    fn a_sprint_runs_with_nobody_online() {
        let mut t = sim("empty-sprint");
        t.s.cmd.pause_when_empty_seconds = 1;
        for _ in 0..19 {
            assert!(t.count_empty_tick());
        }
        assert!(!t.count_empty_tick() && !t.awake_while_empty(), "paused after a second");
        t.console_command("tick sprint 3", false);
        assert!(t.tick_period().1 && t.awake_while_empty() && t.count_empty_tick());
        for _ in 0..4 {
            t.tick_rate_begin();
        }
        assert!(!t.tick_period().1 && t.awake_while_empty(), "a second more after it");
    }

    /// Vanilla runs one tick more than asked for when the game was frozen before.
    #[test]
    fn a_sprint_out_of_a_frozen_game() {
        let mut t = sim("frozen-sprint");
        let ran = |t: &mut crate::game::sim::Sim, c: &str| {
            t.console_command(c, false);
            (0..12).filter(|_| t.tick_rate_begin()).count()
        };
        assert_eq!(ran(&mut t, "tick freeze"), 0);
        assert_eq!(ran(&mut t, "tick sprint 3"), 4);
        assert_eq!(ran(&mut t, "tick step 3"), 3);
        assert_eq!(ran(&mut t, "tick unfreeze"), 12);
    }
}
