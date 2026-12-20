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
}
