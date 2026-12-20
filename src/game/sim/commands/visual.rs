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
