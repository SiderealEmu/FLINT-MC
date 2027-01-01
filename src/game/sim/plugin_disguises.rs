//! Players who look like something else to everybody but themself (plugin API 0.90): who has which
//! costume (`game::disguise`) and which clients are told of it. A client that has a player's
//! costume has a mob with the player's id, and so passes over all it hears of the player's body.

use super::plugin_mob_words::in_the_games_words;
use super::plugins::parse_snbt;
use super::*;
use crate::game::disguise::{self, Costume};
use crate::game::mob::types_gen::id as ty;
use crate::nbt::{Compound, Tag};
use crate::plugin as pl;

/// Costumes by their players' ids.
pub type Costumes = std::collections::BTreeMap<i32, Costume>;

/// Take players' bodies off somebody's client, whatever they look like there.
pub(super) fn bodies_gone(p: &Player, ids: Vec<i32>, worn: &Costumes) {
    if !worn.is_empty() {
        let costumes: Vec<i32> = ids.iter().filter_map(|id| worn.get(id)).flat_map(Costume::ids).collect();
        if !costumes.is_empty() {
            p.send(Event::MobsHidden(costumes));
        }
    }
    p.send(Event::PlayersHidden(ids));
}

impl Sim {
    /// Make what a plugin wants a player to look like.
    pub(super) fn costume(&mut self, plugin: &str, id: i32, d: &pl::Disguise) -> Result<Costume, String> {
        let own = format!("{plugin}:{}", d.kind);
        let kind = if !d.kind.contains(':') && mob::own::find(&own).is_some() { &own } else { &d.kind };
        let (t, _) = mob::own::named(kind).ok_or_else(|| format!("there is no kind of creature {}", d.kind))?;
        if !disguise::can_be(t) {
            return Err(format!("nobody can look like {}", d.kind));
        }
        let mut c = if d.data.trim().is_empty() { Compound::new() } else { parse_snbt(&d.data)? };
        in_the_games_words(kind.strip_prefix("minecraft:").unwrap_or(kind), &mut c)?.write(&mut c);
        c.insert("id", Tag::String(kind.clone()));
        c.remove("Passengers");
        // (Its own game would add steps and other noises to those that the player makes.)
        if c.get("Silent").is_none() {
            c.insert("Silent", Tag::Byte(1));
        }
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        // (Not the player's: that one is on the player list.)
        let uuid = Uuid::from_u128(p.snap.uuid.as_u128() ^ 0xD15E_0000_0000_0000_0000_0000_0000_D15E);
        if t == ty::MANNEQUIN {
            if let Some(skin) = &d.skin {
                c.insert("profile", Tag::Compound(super::plugin_npcs::profile(plugin, skin, None, uuid)?));
            }
            if c.get("description").is_none() {
                c.insert("hide_description", Tag::Byte(1));
            }
        } else if d.skin.is_some() {
            return Err(format!("only a person (minecraft:mannequin) has a skin, not {}", d.kind));
        }
        let mut m = mob::save::read(&c, id).ok_or_else(|| format!("{} cannot be like that", d.kind))?;
        (m.uuid, m.vel, m.seen_by) = (uuid, [0.0; 3], None);
        mob::decor::display::settle_look(&mut m);
        let bones = mob::body::parts(&m);
        if bones > 0 {
            let first = self.alloc_id();
            (1..bones).for_each(|_| _ = self.alloc_id());
            mob::body::number(&mut m, first);
        }
        Ok(Costume::new(d.clone(), m))
    }

    pub(super) fn plug_set_disguise(&mut self, plugin: &str, id: i32, d: Option<&pl::Disguise>) -> Result<(), String> {
        let new = d.map(|d| self.costume(plugin, id, d)).transpose()?;
        if !self.players.contains_key(&id) {
            return Err(pl::fails::NO_PLAYER.into());
        }
        if new.is_some() || self.plugins.disguises.get(&id).is_some_and(|c| !c.face) {
            let new = new.or_else(|| self.face(id));
            self.change_costume(id, new);
        }
        Ok(())
    }

    /// Everybody who sees the player sees them as this from now on.
    pub(super) fn change_costume(&mut self, id: i32, new: Option<Costume>) {
        let whole = new.iter().chain(self.plugins.disguises.get(&id)).any(|c| !c.face);
        self.in_ent_level(id, |s| {
            s.take_body_from(id, |viewer| whole || viewer.snap.edition == Edition::Java);
            match new {
                Some(c) => _ = s.plugins.disguises.insert(id, c),
                None => _ = s.plugins.disguises.remove(&id),
            }
            s.track_players();
        });
    }

    pub(super) fn plug_disguise(&self, id: i32) -> Option<pl::Disguise> {
        self.plugins.disguises.get(&id).filter(|c| !c.face).map(|c| c.asked.clone())
    }

    /// The plugins stop: everybody looks like themself.
    pub(super) fn plugin_disguises_clear(&mut self) {
        let ids: Vec<i32> = self.plugins.disguises.keys().copied().collect();
        for id in ids {
            self.change_costume(id, None);
        }
    }

    /// A disguised player for someone who did not have them.
    pub(super) fn show_disguise(&mut self, viewer: i32, id: i32) {
        let spins = self.eng.spins.contains_key(&id);
        let (Some(to), Some(p)) = (self.players.get(&viewer), self.players.get(&id)) else { return };
        let Some(c) = self.plugins.disguises.get_mut(&id) else { return };
        let mut list = c.show(p, spins, to.snap.edition == Edition::Java);
        let on = p.snap.on_body.clone().filter(|_| c.face);
        if p.vehicle.is_some() {
            self.fill_riding(list.get_mut(..1).unwrap_or_default(), &mut Default::default());
        }
        self.players[&viewer].send(Event::MobsShown(list));
        if on.is_some() {
            self.players[&viewer].send(Event::OnBody { id, on });
        }
    }

    /// They swung an arm (`Event::Swing`, `Event::SwingFor`).
    pub(super) fn disguise_swings(&mut self, id: i32, offhand: bool, motion: Option<arm::Motion>) {
        if let Some(c) = self.plugins.disguises.get_mut(&id) {
            let whole = arm::Motion::attack(&ItemStack::EMPTY);
            c.swing(offhand, motion.unwrap_or(whole));
        }
    }

    /// Tell those around that a player was hurt.
    pub(super) fn tell_hurt(&mut self, ev: Event) {
        if let Event::Hurt { id, kind, attacker, direct, from, .. } = ev
            && let Some(c) = self.plugins.disguises.get_mut(&id)
        {
            c.hurt(kind, attacker, direct, from);
        }
        self.broadcast(ev);
    }

    /// What the disguised players of the active level did in this tick.
    pub(super) fn tick_disguises(&mut self) {
        if self.plugins.disguises.is_empty() {
            return;
        }
        let mut all = std::mem::take(&mut self.plugins.disguises);
        all.retain(|&id, c| {
            let Some(p) = self.players.get(&id) else {
                // They left the game.
                for p in self.players.all() {
                    p.send(Event::MobsHidden(c.ids().collect()));
                }
                return false;
            };
            if p.snap.dim != self.dim() {
                return true;
            }
            let java = self.players.values().any(|v| v.snap.edition == Edition::Java && v.sees.binary_search(&id).is_ok());
            c.watch(java);
            if let Some(places) = c.wants_light() {
                c.set_light(self.light_for_bones(places));
            }
            let updates = c.tick(p, self.eng.spins.contains_key(&id));
            if !updates.is_empty() {
                self.broadcast(Event::MobUpdates(updates.into()));
            }
            self.tell_given(c.given_off(|| fastrand::i64(..)), |p| p.sees.binary_search(&id).is_ok() && c.is_for(p));
            true
        });
        self.plugins.disguises = all;
    }
}
