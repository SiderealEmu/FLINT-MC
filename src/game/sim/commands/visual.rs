//! `/particle`.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::particle;
use crate::plugin::sparks;

impl Sim {
    pub(super) fn cmd_particle(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let Some(Arg::Particle(id, opts)) = a.get("name") else { return Err(CmdError::key("commands.particle.failed")) };
        let pos = if a.has("pos") { self.arg_pos(a, "pos", src)? } else { src.pos };
        let delta = if a.has("delta") { self.arg_pos(a, "delta", src)? } else { [0.0; 3] };
        let speed = a.float("speed").unwrap_or(0.0);
        let count = a.int("count").unwrap_or(0);
        let force = a.path().contains(&"force");
        let viewers = if a.has("viewers") { self.arg_players(a, "viewers", src)? } else { self.players.keys().copied().collect() };
        let range = if force { 512.0 } else { 32.0 };
        let delta = delta.map(|v| v as f32);
        let wrong = |e: String| CmdError::tr("particle.invalidOptions", vec![t(&e)]);
        // (One of a plugin's own, or the game's.)
        let ev = Arc::new(match sparks::burst(id, opts.as_ref(), force, pos, delta, speed, count).transpose().map_err(wrong)? {
            Some(burst) => CmdEvent::Burst(burst),
            None => {
                let ty = particle::by_name(id).ok_or_else(|| CmdError::tr("particle.notFound", vec![t(id)]))?;
                CmdEvent::Particle { particle: particle::parse(ty, opts.as_ref()).map_err(wrong)?.asked_for(), force, pos, delta, speed, count }
            }
        });
        let mut n = 0;
        for id in viewers {
            let Some(pl) = self.players.get(&id) else { continue };
            // Vanilla `BlockPos.closerToCenterThan` from the block the player stands in.
            let c = [pl.snap.pos.x.floor() + 0.5, pl.snap.pos.y.floor() + 0.5, pl.snap.pos.z.floor() + 0.5];
            let d: f64 = (0..3).map(|i| (c[i] - pos[i]).powi(2)).sum();
            if d < range * range {
                pl.send(Event::Cmd(ev.clone()));
                n += 1;
            }
        }
        if n == 0 {
            return Err(CmdError::key("commands.particle.failed"));
        }
        ok!(self, src, Text::tr("commands.particle.success", vec![t(id)]), true);
        Ok(n)
    }
}

impl Sim {
    /// `/dialog show|clear` (vanilla `DialogCommand`).
    pub(super) fn cmd_dialog(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let show = a.path().get(1) == Some(&"show");
        let ev = if show {
            let dialog = match a.get("dialog") {
                Some(Arg::Inline(crate::command::args::IdOrInline::Inline(tag))) => {
                    // (Reading it put "type" after the fields as vanilla does, which shares
                    // a hash bucket with "title".)
                    let mut tag = tag.clone();
                    crate::nbt::java_map_order(&mut tag);
                    command_out::Dialog::Inline(tag)
                }
                Some(Arg::Inline(crate::command::args::IdOrInline::Id(id))) => {
                    // Registry names are kept without "minecraft:".
                    let short = id.strip_prefix("minecraft:").unwrap_or(id);
                    let i = crate::data::java_registry("minecraft:dialog").iter().position(|&n| n == short).unwrap_or(0);
                    command_out::Dialog::Registered(i as i32)
                }
                _ => return Err(CmdError::key("command.unknown.argument")),
            };
            command_out::CmdEvent::ShowDialog(dialog)
        } else {
            command_out::CmdEvent::ClearDialog
        };
        let ev = Arc::new(ev);
        let mut tr = super::entity::Tracker::new();
        for id in targets {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Cmd(ev.clone()));
            }
            tr.track(id, 1);
        }
        let (single, multiple) = if show {
            ("commands.dialog.show.single", "commands.dialog.show.multiple")
        } else {
            ("commands.dialog.clear.single", "commands.dialog.clear.multiple")
        };
        self.respond(src, &tr, false, true, None, |name, _| Text::tr(single, vec![name]), |n, _| Text::tr(multiple, vec![t(n.to_string())]))
    }

    // ------------------------------------------------------------ /posteffect

    /// Send a player their post effects: on joining, after a dimension change and to a new
    /// body, which keeps them.
    pub(in crate::game::sim) fn send_post_effects(&mut self, id: i32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.tell_post_effects();
        }
    }

    /// `/posteffect add|remove|clear|list` (vanilla `PostEffectCommand`).
    pub(super) fn cmd_posteffect(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let op = p.get(1).copied().unwrap_or("");
        if op == "list" {
            let id = *self.arg_players(a, "target", src)?.first().ok_or_else(|| CmdError::key("argument.entity.notfound.player"))?;
            let list = self.players.get(&id).map(Player::post_effects).unwrap_or_default();
            let name = self.display_name(id);
            if list.is_empty() {
                ok!(self, src, Text::tr("commands.posteffect.list.empty", vec![name]), false);
            } else {
                ok!(self, src, Text::tr("commands.posteffect.list.success", vec![name, t(list.len().to_string()), t(list.join(", "))]), false);
            }
            return Ok(list.len() as i32);
        }
        let targets = self.arg_players(a, "targets", src)?;
        let effect = a.str("posteffect").map(|s| if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") });
        let mut tr = super::entity::Tracker::new();
        for id in targets {
            let Some(p) = self.players.get_mut(&id) else { continue };
            let mut list = p.post_effects();
            let changed = match (op, &effect) {
                ("add", Some(e)) => !list.contains(e) && {
                    list.push(e.clone());
                    true
                },
                ("remove", Some(e)) => list.iter().position(|x| x == e).map(|i| list.remove(i)).is_some(),
                _ => !list.is_empty() && {
                    list.clear();
                    true
                },
            };
            // (Its client hears of it once a tick, however often a function changes them.)
            if changed {
                p.set_post_effects(list);
            }
            tr.track(id, changed as i32);
        }
        let e = t(effect.clone().unwrap_or_default());
        let (fail, single, multiple) = match op {
            "add" => ("commands.posteffect.add.failed", "commands.posteffect.add.success.single", "commands.posteffect.add.success.multiple"),
            "remove" => ("commands.posteffect.remove.failed", "commands.posteffect.remove.success.single", "commands.posteffect.remove.success.multiple"),
            _ => ("commands.posteffect.clear.failed", "commands.posteffect.clear.success.single", "commands.posteffect.clear.success.multiple"),
        };
        let with_effect = op != "clear";
        let e2 = e.clone();
        self.respond(
            src,
            &tr,
            true,
            true,
            Some(fail),
            |name, _| if with_effect { Text::tr(single, vec![e.clone(), name]) } else { Text::tr(single, vec![name]) },
            |n, _| if with_effect { Text::tr(multiple, vec![e2.clone(), t(n.to_string())]) } else { Text::tr(multiple, vec![t(n.to_string())]) },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::environment_tests::join;
    use super::super::super::redstone_tests::sim;
    use super::*;

    /// A fade changes the effect every tick by taking one away and giving the next: the client
    /// hears of the outcome, not of the moment without any (`postEffectsDirty`).
    #[test]
    fn post_effects_are_told_once_a_tick() {
        let mut s = sim("post-effects");
        let (_, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let mut told = |s: &mut Sim| {
            s.tell_of_players();
            let mut out = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::Cmd(c) = &*e
                    && let CmdEvent::PostEffects(l) = &**c
                {
                    out.push(l.join(" "));
                }
            }
            out
        };
        told(&mut s);
        s.console_command("posteffect add @a creeper", false);
        assert_eq!(told(&mut s), ["minecraft:creeper"]);
        s.console_command("posteffect remove @a creeper", false);
        s.console_command("posteffect add @a spider", false);
        assert_eq!(told(&mut s), ["minecraft:spider"]);
        s.console_command("posteffect add @a spider", false);
        assert!(told(&mut s).is_empty(), "nothing new");
        s.console_command("posteffect clear @a", false);
        assert_eq!(told(&mut s), [""]);
    }
}
