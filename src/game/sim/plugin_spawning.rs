//! How many mobs turn up by themselves where a plugin has a say in it, and the ways mobs would take.

use super::*;
use crate::game::mob::{self, SpawnReason, goals, types::Category, types_gen::id as ty};
use crate::plugin as pl;
use crate::plugin::deeds::Deed;

/// More than this of a group for each player is more than a server can bear.
const MOST: u32 = 10_000;

fn group(g: pl::SpawnGroup) -> Category {
    match g {
        pl::SpawnGroup::Monsters => Category::Monster,
        pl::SpawnGroup::Animals => Category::Creature,
        pl::SpawnGroup::Bats => Category::Ambient,
        pl::SpawnGroup::Axolotls => Category::Axolotls,
        pl::SpawnGroup::GlowSquids => Category::UndergroundWaterCreature,
        pl::SpawnGroup::Squids => Category::WaterCreature,
        pl::SpawnGroup::Fish => Category::WaterAmbient,
    }
}

impl Sim {
    pub(super) fn plug_spawning(&self, d: pl::Dimension, g: pl::SpawnGroup) -> pl::Spawning {
        let s = self.rules.spawning(plugins::game_dim(d), group(g));
        pl::Spawning { most: s.most as u32, every: s.every as u32 }
    }

    /// The deed it is, to be undone when the plugin stops.
    pub(super) fn plug_set_spawning(&mut self, d: pl::Dimension, g: pl::SpawnGroup, to: Option<pl::Spawning>) -> Result<Deed, String> {
        let d = plugins::game_dim(d);
        if !d.there() {
            return Err(format!("this world has no {}", d.key()));
        }
        let to = match to {
            Some(s) if s.most > MOST => return Err(format!("{} are too many: {MOST} at most", s.most)),
            to => to.map(|s| crate::game::rules::Spawning { most: s.most as i32, every: s.every as u64 }),
        };
        let g = group(g);
        self.rules.set_spawning(d, g, to);
        Ok(Deed::Spawning(d, g.index() as u8))
    }

    /// The way a mob would take to a place, or somebody who walks as a player does.
    pub(super) fn plug_find_way(&mut self, id: i32, to: [f64; 3]) -> Result<pl::FoundWay, String> {
        let way = if self.players.get(&id).is_some() {
            self.enter_player(id);
            let p = &self.players[&id];
            if !p.alive() {
                return Err("they are dead".into());
            }
            // Somebody of their size at their place, who is never in the world.
            let mut m = mob::Mob::new(ty::MANNEQUIN, 0, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], SpawnReason::Command);
            (m.on_ground, m.ai.nav.can_open_doors, m.ai.nav.can_pass_doors, m.ai.nav.can_float) = (true, true, true, true);
            self.looking_on(|cx| goals::nav(&mut m, |n, m| n.way_to(m, cx, to)))
        } else {
            self.plug_walker(id)?;
            let m = &self.mobs.list[&id];
            if m.no_ai {
                return Err("it does not think (NoAI)".into());
            }
            if !mob::errand::finds_ways(m) {
                return Err(format!("a {} finds no ways", m.t.name));
            }
            // (Its own way is none of our business: it goes on with that.)
            self.with_mob(id, |m, cx| m.ai.nav.clone().way_to(m, cx, to)).ok_or(pl::fails::NO_ENTITY)?
        };
        let way = way.ok_or("nothing is loaded there, or they cannot walk from where they are")?;
        let dimension = plugins::api_dim(self.dim());
        let steps = way.nodes.iter().map(|n| n.pos()).map(|[x, y, z]| pl::BlockPos { x, y, z, dimension }).collect();
        Ok(pl::FoundWay { steps, arrives: way.reached })
    }
}
