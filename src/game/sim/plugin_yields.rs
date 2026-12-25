//! What comes of things, for plugins (plugin API 0.124): how long fuel burns, what a piglin gives for
//! gold, what experience repairs, how many slimes a slime leaves and how many chicks an egg.

use super::plugin_drops::Told;
use super::plugins::{api_loc, api_pos, api_stack, state_string};
use super::*;
use crate::game::mob::kinds::piglin;
use crate::game::mob::{Mob, Spawned, projectile::proj};
use crate::plugin::{Ev, Say};

/// How many ticks a machine stays cold whose fuel a plugin kept.
const COLD: u64 = 100;

/// The most slimes a slime leaves, and chicks an egg.
const MOST_YOUNG: u32 = crate::game::mob::kinds::cube::MOST as u32;

/// What plugins make of a number, up to so many.
fn number(says: Option<Say<u32>>, usual: u32, most: u32) -> u32 {
    match says {
        None | Some(Say::Usual) => usual,
        Some(Say::Nothing) => 0,
        Some(Say::Other(n)) => n.min(most),
    }
}

impl Sim {
    /// How long the fuel lasts that a machine lights in this tick, if it lights any and plugins have a
    /// say in it: 0 when it stays as it is.
    pub(super) fn fuel_says(&mut self, pos: [i32; 3]) -> Option<i32> {
        if !self.plugins.wants(Ev::Fuel) {
            return None;
        }
        let (fuel, lasts) = self.containers.get(&pos).and_then(|c| c.machine.as_ref()?.lights_next(&c.items))?;
        let (at, now) = ((self.dim(), pos), self.worlds.overworld.game_time());
        if self.plugins.cold.get(&at).is_some_and(|&until| now < until) {
            return Some(0);
        }
        let (told, block) = (api_stack(&fuel)?, state_string(self.bs(pos)));
        let there = api_pos(pos, at.0);
        let says = self.with_plugins(|rt, h| rt.on_fuel(h, there, &block, &told, lasts as u32));
        let lasts = number(says, lasts as u32, i16::MAX as u32) as i32;
        if lasts == 0 {
            self.plugins.cold.retain(|_, until| now < *until);
            self.plugins.cold.insert(at, now + COLD);
        }
        Some(lasts)
    }

    /// What a piglin throws for the gold it was given.
    pub(super) fn plugin_barter(&mut self, id: i32, paid: &ItemStack, items: Vec<ItemStack>) {
        let to = self.mobs.list.get(&id).and_then(|m| piglin::gives_to(m));
        let told = Told::new(items.iter().cloned());
        let mut now = items;
        if let (Some(mob), Some(paid)) = (self.api_entity(id), api_stack(paid)) {
            let (player, list) = (to.and_then(|to| self.api_player(to)), told.list());
            match self.with_plugins(|rt, h| rt.on_barter(h, &mob, player.as_ref(), &paid, list)) {
                None | Some(Say::Usual) => {}
                Some(Say::Nothing) => now.clear(),
                Some(Say::Other(list)) => {
                    let mut taken = vec![false; now.len()];
                    now = list.iter().filter_map(|s| told.back(&mut taken, s)).map(|(_, s)| s).collect();
                }
            }
        }
        if !now.is_empty() {
            self.with_mob(id, |m, cx| piglin::throw_items(m, cx, now));
        }
    }

    /// A cube fell apart into these, of which there are as many as there can be: `usual` is how many come.
    pub(super) fn plugin_split(&mut self, from: i32, usual: usize, team: Option<Arc<str>>, young: Vec<Spawned>) {
        let says = self.api_entity(from).and_then(|mob| self.with_plugins(|rt, h| rt.on_split(h, &mob, usual as u32)));
        let n = number(says, usual as u32, MOST_YOUNG) as usize;
        for mob in young.into_iter().take(n) {
            if let Some(t) = &team {
                self.join_team(&mob.0.uuid.to_string(), t);
            }
            self.add_mob(*mob.0);
        }
    }

    /// So many chicks come out of an egg that broke.
    pub(super) fn plugin_hatch(&mut self, m: &mut Mob, thrower: Option<i32>, chicks: u32) -> u32 {
        if !self.plugins.wants(Ev::Hatch) {
            return chicks;
        }
        let Some(egg) = proj(m).and_then(|p| api_stack(&p.item.with_count(1))) else { return chicks };
        let at = api_loc(Pos { x: m.pos[0], y: m.pos[1], z: m.pos[2], yaw: m.yaw, ..Default::default() }, self.dim());
        let says = self.lend(m, |s| s.with_plugins(|rt, h| rt.on_hatch(h, &egg, at, thrower, chicks)));
        number(says, chicks, MOST_YOUNG)
    }

    /// What players picked up of experience, while plugins have a say in what it repairs. The rest is
    /// theirs, if plugins let it (`on-experience`).
    pub(super) fn plugin_mend(&mut self, orbs: Vec<(i32, i32)>) {
        let mut gained = Vec::new();
        for (id, mut amount) in orbs {
            let mut spared = Vec::new();
            while let Some(p) = self.players.get(&id).filter(|_| amount > 0) {
                let Some(w) = enchant_fx::mends(p, amount, &spared) else { break };
                if w.points == 0 {
                    amount = 0;
                    break;
                }
                let item = p.inv.slots[w.slot].clone();
                let (Some(player), Some(told)) = (self.api_player(id), api_stack(&item)) else { break };
                let says = self.with_plugins(|rt, h| rt.on_mend(h, &player, &told, w.points as u32));
                let points = number(says, w.points as u32, item.damage() as u32) as i32;
                // (A plugin may have taken it away meanwhile.)
                let Some(p) = self.players.get_mut(&id).filter(|p| p.inv.slots[w.slot] == item) else { break };
                if points == 0 {
                    spared.push(w.slot);
                    continue;
                }
                enchant_fx::mended(p, w.slot, points);
                amount -= w.costs;
            }
            if amount > 0 {
                gained.push((id, amount));
            }
        }
        self.plugin_experience(gained);
    }
}
