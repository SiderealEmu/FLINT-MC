//! `/gamerule`, and passing rule changes on to the simulation and clients.

use super::*;
use crate::game::rules::{RULES, find};

impl Sim {
    /// Copy the rules the rest of the simulation reads into its settings.
    pub(in crate::game::sim) fn apply_rules(&mut self) {
        let r = &self.rules;
        self.s.pvp = r.bool("pvp");
        self.s.keep_inventory = r.bool("keep_inventory");
        self.s.natural_regeneration = r.bool("natural_health_regeneration");
        self.s.fall_damage = r.bool("fall_damage");
        self.s.show_death_messages = r.bool("show_death_messages");
    }

    pub(super) fn cmd_gamerule(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let rule = path.get(1).copied().unwrap_or("");
        let short = rule.strip_prefix("minecraft:").unwrap_or(rule);
        let Some(i) = find(short) else { return Err(CmdError::key("command.unknown.argument")) };
        let is_bool = RULES[i].1;
        let show = |v: i32| if is_bool { (v != 0).to_string() } else { v.to_string() };
        let cur = self.rules.get(short);
        let Some(arg) = a.get("value") else {
            self.ok(src, Text::tr("commands.gamerule.query", vec![t(short), t(show(cur))]), false);
            return Ok(cur);
        };
        let v = match arg {
            Arg::Bool(b) => *b as i32,
            Arg::Int(n) => *n,
            _ => cur,
        };
        if v == cur {
            return Err(CmdError::tr("commands.gamerule.not_set", vec![t(format!("minecraft:{short}")), t(show(v))]));
        }
        self.rules.set(short, v);
        self.apply_rules();
        self.rule_changed(short, v);
        self.ok(src, Text::tr("commands.gamerule.set", vec![t(short), t(show(v))]), true);
        Ok(v)
    }

    /// Tell clients about rules they act on.
    pub(super) fn rule_changed(&mut self, rule: &str, v: i32) {
        if rule == "advance_time" {
            self.advance_time_changed();
        }
        self.broadcast(Event::Cmd(Arc::new(command_out::CmdEvent::GameRule { rule: rule.to_string(), value: v })));
    }
}
