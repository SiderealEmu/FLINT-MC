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
        let cur = self.rules.server(short);
        let Some(arg) = a.get("value") else {
            ok!(self, src, Text::tr("commands.gamerule.query", vec![t(short), t(show(cur))]), false);
            return Ok(cur);
        };
        let v = match arg {
            Arg::Bool(b) => *b as i32,
            Arg::Int(n) => *n,
            _ => cur,
        };
        if v == cur {
            return Err(CmdError::tr("commands.gamerule.not_set", vec![t(short), t(show(v))]));
        }
        if !self.set_rule(short, v) {
            return Err(CmdError::new(Text::plain(format!("A plugin keeps {short} as it is"))));
        }
        ok!(self, src, Text::tr("commands.gamerule.set", vec![t(short), t(show(v))]), true);
        Ok(v)
    }

    /// Tell clients about rules they act on, in every dimension.
    pub(in crate::game::sim) fn rule_changed(&mut self, rule: &str, v: i32) {
        self.reach(None);
        if rule == "advance_time" {
            self.advance_time_changed();
        }
        if rule == "limited_crafting" {
            let r = &self.rules;
            self.players.all_mut().filter(|p| !r.has_own(p.snap.dim, rule)).for_each(|p| p.limited_crafting = v != 0);
        }
        self.tell_rule(rule, v);
    }
}

#[cfg(test)]
mod tests {
    use crate::game::sim::redstone_tests::{sim, st};
    use crate::game::sim::{Body, Sim};

    fn items(s: &Sim, name: &str) -> usize {
        s.entities.values().filter(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == name)).count()
    }

    /// Who joins hears of the difficulty and the rules as they are, not as the world began.
    #[test]
    fn newcomers_are_told_of_changed_rules() {
        use super::super::super::{Edition, ToGame};
        use std::sync::Arc;
        let mut t = sim("rules-newcomer");
        for c in ["difficulty hard", "gamerule immediate_respawn true", "gamerule limited_crafting true"] {
            t.console_command(c, false);
        }
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let (reply, mut got) = tokio::sync::oneshot::channel();
        t.handle(ToGame::Join { uuid: uuid::Uuid::from_u128(7), name: "New".into(), edition: Edition::Java, properties: Arc::new([]), bedrock: None, skin: None, ip: None, saved: None, resume: None, tx: tx.into(), reply });
        let info = got.try_recv().unwrap().unwrap_or_else(|e| panic!("{}", e.text().to_plain()));
        assert_eq!(info.difficulty, 3);
        assert!(info.rules.bool("immediate_respawn") && !info.rules.bool("reduced_debug_info"));
        assert!(t.players[&info.id].limited_crafting);
        t.console_command("gamerule limited_crafting false", false);
        assert!(!t.players[&info.id].limited_crafting);
    }

    /// Vanilla `Block.popResource` and `popExperience` do nothing with `block_drops` off.
    #[test]
    fn block_drops_rule_stops_blocks_dropping_items() {
        let mut t = sim("rules-block-drops");
        t.set_block(3, -60, 0, st("dirt", &[]), false);
        assert!(t.destroy_block_world([3, -60, 0], true, 512));
        assert_eq!(items(&t, "dirt"), 1);
        let out = t.console_command("gamerule block_drops false", false);
        assert_eq!(out, vec!["Game rule block_drops is now set to false".to_string()]);
        t.set_block(3, -60, 0, st("dirt", &[]), false);
        assert!(t.destroy_block_world([3, -60, 0], true, 512));
        assert_eq!(items(&t, "dirt"), 1, "nothing new with the rule off");
        // A container still spills what it holds (`Containers.dropContents` asks no rule).
        t.console_command("setblock 12 -60 0 chest{Items:[{Slot:0b,id:\"minecraft:diamond\",count:3}]}", false);
        t.console_command("setblock 12 -60 0 air destroy", false);
        assert_eq!((items(&t, "diamond"), items(&t, "chest")), (1, 0));
        // Explosions use the same door.
        t.set_block(6, -60, 0, st("cobblestone", &[]), false);
        let out = t.console_command("summon tnt 6.5 -59 0.5 {fuse:0}", false);
        assert_eq!(out, vec!["Summoned new Primed TNT".to_string()]);
        for _ in 0..5 {
            t.tick_level();
            t.tick_entities();
        }
        assert_eq!(t.bs([6, -60, 0]), st("air", &[]));
        assert_eq!(items(&t, "cobblestone"), 0);
    }
}
