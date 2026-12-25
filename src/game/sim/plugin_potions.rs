//! Potions that reach somebody, effects on mobs, beacons, mobs that are somewhere else at once,
//! and villagers who take up a job or have something to sell: what plugins make of it (plugin API
//! 0.123).

use super::plugins::{api_effect, api_loc, api_pos, api_stack};
use super::projectile::Target;
use super::*;
use crate::game::effect::{self, Effect};
use crate::game::mob::kinds::{shulker, villager};
use crate::game::mob::teleport::Gone;
use crate::game::mob::{self, Action, Mob};
use crate::plugin::{self as pl, Ev};
use mob::brain::memory::Mem;

/// How many ticks a mob that a plugin kept where it is stays there.
const KEPT_PLACE: u64 = 20;
/// The same of a villager that would have lost its job.
const KEPT_JOB: u64 = 100;

impl Sim {
    // ---------- potions ----------

    /// A bottle broke (`item`), or a cloud does its work: whom it reaches, and how much of it they
    /// get, after plugins had their say. None: as it was.
    pub(super) fn plugin_splash(
        &mut self,
        m: &mut Mob,
        item: Option<&ItemStack>,
        thrower: Option<i32>,
        effects: &[Effect],
        reached: &[(Target, f64)],
    ) -> Option<Vec<(i32, f64)>> {
        if reached.is_empty() || !self.plugins.wants(Ev::Splash) {
            return None;
        }
        let splash = pl::Splash {
            at: api_loc(Pos { x: m.pos[0], y: m.pos[1], z: m.pos[2], yaw: m.yaw, pitch: m.pitch, ..Default::default() }, self.dim()),
            potion: item.and_then(api_stack),
            cloud: item.is_none().then_some(m.id),
            thrower,
            effects: effects.iter().map(api_effect).collect(),
            reached: reached.iter().map(|(t, strength)| pl::Splashed { target: t.id, strength: *strength }).collect(),
        };
        let now = self.lend(m, |s| s.with_plugins(|rt, h| rt.on_splash(h, splash))).flatten()?;
        Some(now.into_iter().map(|r| (r.target, r.strength)).collect())
    }

    // ---------- effects ----------

    /// A mob is about to get an effect: false when a plugin will not have it. One it has as strong
    /// already, or cannot have, is not asked about.
    pub(super) fn plugin_mob_effect(&mut self, id: i32, new: &Effect, source: Option<i32>) -> bool {
        if !self.plugins.wants(Ev::MobEffect) || effect::is_instant(new.id) {
            return true;
        }
        let news =
            |m: &Box<Mob>| m.alive() && mob::combat::can_be_affected(m, new) && !m.effects.iter().any(|e| e.id == new.id && e.amplifier >= new.amplifier);
        if !self.mobs.list.get(&id).is_some_and(news) {
            return true;
        }
        let Some(m) = self.api_entity(id) else { return true };
        let effect = api_effect(new);
        self.with_plugins(|rt, h| rt.on_mob_effect(h, &m, &effect, source)).unwrap_or(true) && self.mobs.list.contains_key(&id)
    }

    /// Whether a beacon gives a player its effect.
    pub(super) fn plugin_beacon(&mut self, beacon: [i32; 3], player: i32, effect: &Effect) -> bool {
        if !self.plugins.wants(Ev::Beacon) {
            return true;
        }
        let Some(p) = self.api_player(player) else { return true };
        let (at, effect) = (api_pos(beacon, self.dim()), api_effect(effect));
        self.with_plugins(|rt, h| rt.on_beacon(h, at, &p, &effect)).unwrap_or(true)
    }

    // ---------- mobs that are elsewhere at once ----------

    /// A mob teleported in its turn, and what is seen and heard of that waits: it all happens, unless
    /// a plugin will not have it. Then the mob is where it was.
    pub(super) fn mob_teleported(&mut self, gone: Gone, more: &mut Vec<Action>) {
        let id = gone.id;
        let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed) else { return };
        // (For plugins it is still where it was.)
        let (to, stands) = (m.pos, gone.face.map(|_| shulker::face(m)));
        put(m, gone.from, gone.face);
        let allowed = match self.api_entity(id) {
            Some(e) => {
                let to = api_loc(Pos { x: to[0], y: to[1], z: to[2], yaw: e.location.yaw, pitch: e.location.pitch, ..Default::default() }, self.dim());
                self.with_plugins(|rt, h| rt.on_mob_teleport(h, &e, to)).unwrap_or(true)
            }
            None => true,
        };
        let until = self.world.game_time() + KEPT_PLACE;
        // (A plugin may have put it somewhere else meanwhile.)
        let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed && m.pos == gone.from) else { return };
        if allowed {
            put(m, to, stands);
            more.extend(gone.then);
        } else {
            m.no_jumps_until = until;
        }
    }

    // ---------- villagers ----------

    /// A villager is about to take up a job, or to lose the one it has.
    pub(super) fn villager_job(&mut self, id: i32, job: i32) {
        let was = match self.mobs.list.get(&id) {
            Some(m) if m.ty == mob::types_gen::id::VILLAGER && m.alive() => villager::get(m).profession,
            _ => return,
        };
        let name = |job: i32| (job != villager::NONE).then(|| villager::PROFESSIONS[job as usize]);
        let allowed = match self.api_entity(id) {
            Some(v) => self.with_plugins(|rt, h| rt.on_villager_job(h, &v, name(job), name(was))).unwrap_or(true),
            None => true,
        };
        let until = self.world.game_time() + KEPT_JOB;
        self.with_mob(id, |m, cx| {
            if allowed {
                villager::set_profession(m, job);
                villager::refresh_brain_later(m);
            } else if job == villager::NONE {
                m.keeps_job_until = until;
            } else {
                // The block is free again.
                villager::release_job(m, cx);
                m.ai.mind.erase(Mem::JobSite);
            }
        });
    }
}

/// Put a mob somewhere, a shulker with this face to hold on to.
fn put(m: &mut Mob, at: [f64; 3], face: Option<u8>) {
    (m.pos, m.old_pos) = (at, at);
    if let Some(face) = face {
        shulker::put(m, face);
    }
}
