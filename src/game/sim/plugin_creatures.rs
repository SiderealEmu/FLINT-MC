//! What plugins know and decide of mobs besides where they are and what they hold: whose they
//! are, how old, on which lead, in love, saddled. And what plugins are asked before a player's
//! lead or a lightning bolt does something.

use super::*;
use crate::game::mob::kinds::{animal, horse, tame};
use crate::game::mob::types_gen::{attr, base, id as ty};
use crate::game::mob::{Leash, Mob, MobType, convert, leash, pickup, slot};
use crate::plugin::{self as pl, Ev};

/// Longer than anything in the game takes, and still a number of ticks everywhere.
const MOST_TICKS: u32 = i32::MAX as u32 / 2;

/// Whether it can be told to sit.
fn sits(m: &Mob) -> bool {
    m.t.is_a(base::TAMABLEANIMAL) && m.ty != ty::NAUTILUS && m.ty != ty::ZOMBIE_NAUTILUS
}

fn has_young(m: &Mob) -> bool {
    m.t.is_a(base::AGEABLEMOB) && m.b.can_be_a_baby(m) || stays_young(m)
}

/// Babies of these never grow up.
fn stays_young(m: &Mob) -> bool {
    m.t.is_a(base::ZOMBIE) || matches!(m.ty, ty::ZOGLIN | ty::PIGLIN)
}

/// What a player ties a lead to.
#[derive(Clone, Copy)]
pub(super) enum LeadTo {
    Entity(i32),
    Fence([i32; 3]),
}

impl Sim {
    /// A mob by its id, with the level it is in made the active one.
    fn creature(&mut self, id: i32) -> Result<&mut Mob, String> {
        self.plug_mob(id)?;
        self.mobs.list.get_mut(&id).map(|m| &mut **m).filter(|m| !m.removed).ok_or_else(|| pl::fails::NO_ENTITY.into())
    }

    pub(super) fn plug_get_mob(&mut self, id: i32) -> Option<pl::MobState> {
        self.plug_mob(id).ok()?;
        let dim = self.dim();
        let m = self.mobs.list.get(&id).filter(|m| !m.removed)?;
        let lead = m.leash.and_then(|l| match l {
            Leash::Entity(holder, _) => Some(pl::LeadEnd::Entity(holder)),
            Leash::Tied(_, at) | Leash::Knot(at) => Some(pl::LeadEnd::Fence(plugins::api_pos(at, dim))),
            Leash::Uuid(_) => None,
        });
        let worn = |s: usize| plugins::api_stack(&m.equipment[s]);
        Some(pl::MobState {
            owner: m.owner.filter(|_| m.t.is_a(base::TAMABLEANIMAL) || m.t.is_a(base::ABSTRACTHORSE)).map(|u| u.to_string()),
            tame: m.tame(),
            sitting: m.sitting,
            baby: m.is_baby(),
            grows_in: (m.is_baby() && !stays_young(m)).then(|| m.baby_age.unsigned_abs()),
            rests: m.baby_age.max(0) as u32,
            in_love: m.in_love.max(0) as u32,
            lead,
            angry_at: m.angry_at.map(|u| u.to_string()),
            thinks: !m.no_ai,
            stays: m.persistent || m.b.requires_persistence(m) || !m.b.remove_when_far_away(m, 1.0e9),
            saddle: worn(slot::SADDLE),
            body: worn(slot::BODY),
        })
    }

    pub(super) fn plug_set_owner(&mut self, id: i32, player: Option<&str>) -> Result<(), String> {
        let owner = player.map(|p| p.parse::<Uuid>().map_err(|_| format!("{p} is no player's UUID"))).transpose()?;
        let m = self.creature(id)?;
        let mount = m.t.is_a(base::ABSTRACTHORSE);
        if !mount && !m.t.is_a(base::TAMABLEANIMAL) {
            return Err(format!("nobody can tame a {}", m.t.name));
        }
        if mount {
            m.set_owner(owner);
            horse::set_tamed(m, owner.is_some());
        } else if let Some(u) = owner {
            // (Who only changes hands is as healthy as before.)
            if m.owner.is_some() { m.set_owner(Some(u)) } else { tame::tame(m, u) }
        } else {
            m.set_owner(None);
            m.sitting = false;
        }
        Ok(())
    }

    pub(super) fn plug_set_sitting(&mut self, id: i32, sitting: bool) -> Result<(), String> {
        let m = self.creature(id)?;
        if !sits(m) {
            return Err(format!("a {} does not sit when told to", m.t.name));
        }
        if sitting && m.owner.is_none() {
            return Err("it belongs to nobody, and does as it likes".into());
        }
        if m.sitting != sitting {
            m.sitting = sitting;
            m.jumping = false;
            mob::goals::nav_of(m).stop();
            m.set_target(None);
        }
        Ok(())
    }

    pub(super) fn plug_set_baby(&mut self, id: i32, grows_in: Option<u32>) -> Result<(), String> {
        let m = self.creature(id)?;
        if !has_young(m) {
            return Err(format!("a {} has no young", m.t.name));
        }
        if stays_young(m) || grows_in.is_none() && m.is_baby() {
            if m.is_baby() != grows_in.is_some() {
                convert::set_baby(m, grows_in.is_some());
            }
        } else if let Some(ticks) = grows_in {
            m.set_baby_age(-(ticks.clamp(1, MOST_TICKS) as i32));
        }
        Ok(())
    }

    pub(super) fn plug_set_in_love(&mut self, id: i32, ticks: u32, by: Option<i32>) -> Result<(), String> {
        let cause = by.map(|p| self.players.get(&p).map(|p| p.snap.uuid).ok_or(pl::fails::NO_PLAYER)).transpose()?;
        let m = self.creature(id)?;
        if !m.t.is_a(base::ANIMAL) {
            return Err(format!("a {} does not breed", m.t.name));
        }
        if ticks == 0 {
            m.in_love = 0;
            return Ok(());
        }
        if m.is_baby() {
            return Err("it is too young for that".into());
        }
        if m.baby_age > 0 {
            return Err(format!("it has had a young one and rests for {} more ticks", m.baby_age));
        }
        self.with_mob(id, |m, cx| animal::set_in_love(m, cx, cause));
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.in_love = ticks.min(MOST_TICKS) as i32;
        }
        Ok(())
    }

    pub(super) fn plug_set_lead(&mut self, id: i32, to: Option<pl::LeadEnd>) -> Result<(), String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        let m = self.mobs.list.get(&id).filter(|m| !m.removed).ok_or(pl::fails::NO_ENTITY)?;
        let Some(to) = to else {
            self.leash_drop(id, false);
            return Ok(());
        };
        if !leash::can_be_leashed(m) {
            return Err(format!("no lead goes on this {}", m.t.name));
        }
        let holder = match to {
            pl::LeadEnd::Entity(holder) if holder == id => return Err("nothing leads itself".into()),
            pl::LeadEnd::Entity(holder) => holder,
            pl::LeadEnd::Fence(at) => {
                if plugins::game_dim(at.dimension) != self.dim() {
                    return Err("that fence is in another dimension".into());
                }
                self.knot_for(id, [at.x, at.y, at.z])?
            }
        };
        if !self.can_leash_to(id, holder) {
            return Err("too far away for a lead, or not here".into());
        }
        // (One from another holder is no second lead: it goes over.)
        self.leash_to(id, holder);
        Ok(())
    }

    pub(super) fn plug_set_thinks(&mut self, id: i32, thinks: bool) -> Result<(), String> {
        let m = self.creature(id)?;
        if m.no_ai == thinks {
            m.set_no_ai(!thinks);
        }
        Ok(())
    }

    pub(super) fn plug_set_stays(&mut self, id: i32, stays: bool) -> Result<(), String> {
        self.creature(id)?.persistent = stays;
        Ok(())
    }

    /// Something on a mob's back or body (`slot::SADDLE`, `slot::BODY`), or nothing.
    pub(super) fn plug_set_gear(&mut self, id: i32, s: usize, item: Option<&pl::ItemStack>) -> Result<(), String> {
        let stack = plugins::slot_stack(item)?;
        let m = self.creature(id)?;
        if !stack.is_empty() && !pickup::equippable_in_slot(m, &stack, s) {
            return Err(format!("a {} does not wear {} there", m.t.name, stack.info().name));
        }
        m.set_item(s, stack);
        // (What a player put on drops for sure, as vanilla has it.)
        m.drop_chances[s] = 2.0;
        Ok(())
    }

    // ---------- asked before ----------

    /// A player is about to put a lead on `entity`, to tie it elsewhere or to take it off
    /// (`to` none): false when a plugin says no, or when it took one of them away.
    pub(super) fn plugin_lead(&mut self, player: i32, entity: i32, to: Option<LeadTo>) -> bool {
        if !self.plugins.wants(Ev::Lead) {
            return true;
        }
        self.reach(None);
        let (Some(p), Some(e)) = (self.api_player(player), self.api_entity(entity)) else { return true };
        let dim = self.dim();
        let holder = match to {
            Some(LeadTo::Entity(h)) => Some(h),
            _ => None,
        };
        let end = to.map(|to| match to {
            LeadTo::Fence(at) => pl::LeadEnd::Fence(plugins::api_pos(at, dim)),
            LeadTo::Entity(h) => match self.mobs.list.get(&h).filter(|m| m.ty == ty::LEASH_KNOT).and_then(|m| mob::decor::hang(m)) {
                Some(knot) => pl::LeadEnd::Fence(plugins::api_pos(knot.pos, dim)),
                None => pl::LeadEnd::Entity(h),
            },
        });
        let goes = self.with_plugins(|rt, h| rt.on_lead(h, &p, &e, end)).unwrap_or(true);
        let there = |s: &Sim, id: i32| s.players.contains_key(&id) || s.mobs.list.get(&id).is_some_and(|m| !m.removed);
        goes && there(self, player) && there(self, entity) && holder.is_none_or(|h| there(self, h))
    }

    /// Lightning is about to strike at `pos`: false when a plugin says no.
    pub(super) fn plugin_lightning(&mut self, pos: [f64; 3], cause: pl::BoltCause, by: Option<i32>) -> bool {
        if !self.plugins.wants(Ev::Lightning) {
            return true;
        }
        // (Whoever threw the trident may be in another dimension by now.)
        self.reach(None);
        let at = plugins::api_loc(Pos { x: pos[0], y: pos[1], z: pos[2], ..Default::default() }, self.dim());
        let by = by.and_then(|id| self.api_entity(id));
        self.with_plugins(|rt, h| rt.on_lightning(h, at, cause, by.as_ref())).unwrap_or(true)
    }
}
