//! `/particle`.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::particle;

impl Sim {
    pub(super) fn cmd_particle(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let Some(Arg::Particle(id, opts)) = a.get("name") else { return Err(CmdError::key("commands.particle.failed")) };
        let ty = particle::by_name(id).ok_or_else(|| CmdError::tr("particle.notFound", vec![t(id)]))?;
        let p = particle::parse(ty, opts.as_ref()).map_err(|e| CmdError::tr("particle.invalidOptions", vec![t(&e)]))?;
        let pos = if a.has("pos") { self.arg_pos(a, "pos", src)? } else { src.pos };
        let delta = if a.has("delta") { self.arg_pos(a, "delta", src)? } else { [0.0; 3] };
        let speed = a.float("speed").unwrap_or(0.0);
        let count = a.int("count").unwrap_or(0);
        let force = a.path().contains(&"force");
        let viewers = if a.has("viewers") { self.arg_players(a, "viewers", src)? } else { self.players.keys().copied().collect() };
        let range = if force { 512.0 } else { 32.0 };
        let ev = Arc::new(CmdEvent::Particle { particle: p, force, pos, delta: delta.map(|v| v as f32), speed, count });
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
        self.ok(src, Text::tr("commands.particle.success", vec![t(id)]), true);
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
                    let mut tag = tag.clone();
                    // Vanilla writes the dialog back through its dispatch codec, which adds
                    // "type" after the fields (it shares a hash bucket with "title").
                    if let crate::nbt::Tag::Compound(c) = &mut tag {
                        if let Some(ty) = c.remove("type") {
                            c.insert("type", ty);
                        }
                    }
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

    /// A player's post effects (vanilla `ServerPlayer.postEffects`, saved as `post_effects`).
    fn post_effects(&self, id: i32) -> Vec<String> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        match p.extra.get("post_effects") {
            Some(crate::nbt::Tag::List(_, l)) => l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect(),
            _ => Vec::new(),
        }
    }

    /// Store a player's post effects and send them (`sendPostEffects`).
    fn set_post_effects(&mut self, id: i32, list: Vec<String>) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let tags = list.iter().map(|s| crate::nbt::Tag::String(s.clone())).collect();
        p.extra.insert("post_effects", crate::nbt::Tag::List(8, tags));
        p.send(Event::Cmd(Arc::new(command_out::CmdEvent::PostEffects(list))));
    }

    /// Send a player their post effects: on joining and after a dimension change (vanilla
    /// sends them on the first tick and from `teleport`).
    pub(in crate::game::sim) fn send_post_effects(&mut self, id: i32) {
        let list = self.post_effects(id);
        self.set_post_effects(id, list);
    }

    /// A respawned player starts without post effects (vanilla makes a new `ServerPlayer`
    /// and does not copy them).
    pub(in crate::game::sim) fn reset_post_effects(&mut self, id: i32) {
        self.set_post_effects(id, Vec::new());
    }

    /// `/posteffect add|remove|clear|list` (vanilla `PostEffectCommand`).
    pub(super) fn cmd_posteffect(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let op = p.get(1).copied().unwrap_or("");
        if op == "list" {
            let id = *self.arg_players(a, "target", src)?.first().ok_or_else(|| CmdError::key("argument.entity.notfound.player"))?;
            let list = self.post_effects(id);
            let name = self.display_name(id);
            if list.is_empty() {
                self.ok(src, Text::tr("commands.posteffect.list.empty", vec![name]), false);
            } else {
                self.ok(src, Text::tr("commands.posteffect.list.success", vec![name, t(list.len().to_string()), t(list.join(", "))]), false);
            }
            return Ok(list.len() as i32);
        }
        let targets = self.arg_players(a, "targets", src)?;
        let effect = a.str("posteffect").map(|s| if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") });
        let mut tr = super::entity::Tracker::new();
        for id in targets {
            let mut list = self.post_effects(id);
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
            if changed {
                self.set_post_effects(id, list);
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
            Some(CmdError::key(fail)),
            |name, _| if with_effect { Text::tr(single, vec![e.clone(), name]) } else { Text::tr(single, vec![name]) },
            |n, _| if with_effect { Text::tr(multiple, vec![e2.clone(), t(n.to_string())]) } else { Text::tr(multiple, vec![t(n.to_string())]) },
        )
    }
}
