//! What plugins add to an attribute of a player or a mob for the moment (`server.add-bonus`): modifiers as the
//! game has them, under a name of the plugin's own. The world does not keep them, so nobody is left with one
//! when the plugin is gone.

use super::*;
use crate::game::attribute::{self, Modifier};
use crate::plugin::{AttributeBonus, AttributeChange};

/// So many a plugin may have on one player or mob: they are looked through whenever anything about it changes.
const MOST: usize = 64;

/// By the game's numbers for what a modifier does.
const CHANGES: [AttributeChange; 3] = [AttributeChange::Add, AttributeChange::AddShare, AttributeChange::Multiply];

/// Whether a name (`create:grip`) is one of this plugin's.
fn is_of(id: &str, plugin: &str) -> bool {
    id.strip_prefix(plugin).is_some_and(|rest| rest.starts_with(':'))
}

impl Sim {
    /// For an entity that is in the active area.
    pub(super) fn plug_add_bonus(&mut self, id: i32, name: &str, bonus: &AttributeBonus) -> Result<(), String> {
        let at = self.attr_of(id, name)?;
        let op = CHANGES.iter().position(|c| *c == bonus.change).unwrap_or(0) as u8;
        let plugin = bonus.id.split(':').next().unwrap_or_default();
        let too_many = || Err(format!("no plugin can have more than {MOST} bonuses on one player or mob"));
        // (`/attribute` may have given one of that name, which the world keeps.)
        if let Some(p) = self.players.get(&id) {
            let new = Modifier { id: bonus.id.clone(), amount: bonus.amount, op };
            let there = p.bonuses.iter().position(|(a, m)| *a == at && m.id == new.id);
            let kept = attribute::saved(p).iter().any(|s| s.0 == at && s.2.iter().any(|m| m.id == new.id));
            if !kept && there.is_some_and(|i| p.bonuses[i].1 == new) {
                return Ok(());
            }
            if there.is_none() && p.bonuses.iter().filter(|(_, m)| is_of(&m.id, plugin)).count() >= MOST {
                return too_many();
            }
            if kept {
                self.edit_player_attr(id, at, |_, mods| mods.retain(|m| m.id != new.id));
            }
            let Some(p) = self.players.get_mut(&id) else { return Ok(()) };
            match there {
                Some(i) => p.bonuses[i].1 = new,
                None => p.bonuses.push((at, new)),
            }
            p.refresh_attrs();
        } else if let Some(m) = self.mob_mut(id) {
            let its = m.attrs.modifiers().iter().filter(|m| m.transient && !m.from_equipment && is_of(&m.id, plugin));
            if m.attrs.modifier(at, &bonus.id).is_none() && its.count() >= MOST {
                return too_many();
            }
            if m.attrs.modifier(at, &bonus.id).is_some_and(|m| !m.transient) {
                m.attrs.remove_modifier(at, &bonus.id);
            }
            m.attrs.set_transient(at, bonus.id.clone(), bonus.amount, op);
            fits(m);
        }
        Ok(())
    }

    pub(super) fn plug_remove_bonus(&mut self, id: i32, name: &str, bonus: &str) -> Result<bool, String> {
        let at = self.attr_of(id, name)?;
        if let Some(p) = self.players.get_mut(&id) {
            let had = p.bonuses.len();
            p.bonuses.retain(|(a, m)| *a != at || m.id != bonus);
            let mut gone = p.bonuses.len() != had;
            if attribute::saved(p).iter().any(|s| s.0 == at && s.2.iter().any(|m| m.id == bonus)) {
                gone = true;
                self.edit_player_attr(id, at, |_, mods| mods.retain(|m| m.id != bonus));
            } else if gone {
                p.refresh_attrs();
            }
            return Ok(gone);
        }
        let Some(m) = self.mob_mut(id).filter(|m| m.attrs.modifier(at, bonus).is_some_and(|m| !m.from_equipment)) else { return Ok(false) };
        m.attrs.remove_modifier(at, bonus);
        fits(m);
        Ok(true)
    }

    pub(super) fn plug_bonuses(&self, id: i32, name: &str) -> Vec<AttributeBonus> {
        let Ok(at) = self.attr_of(id, name) else { return Vec::new() };
        let one = |id: &str, amount: f64, op: u8| AttributeBonus { id: id.into(), change: CHANGES[(op as usize).min(2)], amount };
        if let Some(p) = self.players.get(&id) {
            return p.attrs.iter().filter(|a| a.id == at).flat_map(|a| &a.mods).map(|m| one(&m.id, m.amount, m.op)).collect();
        }
        self.mob(id).into_iter().flat_map(|m| m.attrs.modifiers()).filter(|m| m.attr == at).map(|m| one(&m.id, m.amount, m.op)).collect()
    }

    /// A plugin stopped: everybody is without what it added.
    pub(super) fn plug_bonuses_go(&mut self, plugin: &str) {
        self.each_level(|s| {
            for p in s.players.values_mut() {
                let had = p.bonuses.len();
                p.bonuses.retain(|(_, m)| !is_of(&m.id, plugin));
                if p.bonuses.len() != had {
                    p.refresh_attrs();
                }
            }
            for m in s.mobs.list.values_mut() {
                let its: Vec<(u8, String)> = m.attrs.modifiers().iter().filter(|m| m.transient && !m.from_equipment && is_of(&m.id, plugin)).map(|m| (m.attr, m.id.to_string())).collect();
                for (at, id) in &its {
                    m.attrs.remove_modifier(*at, id);
                }
                if !its.is_empty() {
                    fits(m);
                }
            }
        });
    }
}

/// Who can have less health now has no more than that at once.
fn fits(m: &mut mob::Mob) {
    if m.health > m.max_health() {
        m.set_health(m.max_health());
    }
}
