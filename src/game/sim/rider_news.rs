//! What a Java player on a mount hears besides everyone else (vanilla
//! `ServerPlayer.startRiding` and `removeVehicle`, `LivingEntity.sendEffectToPassengers`):
//! who sits on it, at once, and the mount's effects.
//!
//! At once, because a client ignores where the server puts it while it rides: the word that
//! it got off has to come before the teleport that sets it down. And the effects, because
//! the client itself moves the mount it steers (jump boost, levitation, slow falling).

use super::*;

/// The mount's effects as the rider's client has them.
#[derive(Default)]
#[cfg_attr(test, derive(Debug))]
pub struct MountNews {
    mount: i32,
    told: Vec<effect::Effect>,
}

impl Sim {
    /// A player got on `vehicle` (after the teleport to the seat) or off it (before the one
    /// that sets them down).
    pub(super) fn tell_rider(&mut self, id: i32, vehicle: i32) {
        self.tell_mount_effects(id);
        if let Some(p) = self.players.get(&id).filter(|p| p.snap.bedrock.is_none()) {
            // (Not what clients never see, such as markers.)
            let new = |m: &mob::Mob| m.tracker.ticks == 0 && m.t.tracking > 0 && !m.unheard && m.seen_by.is_none();
            if p.vehicle == Some(vehicle) && self.mobs.list.get(&vehicle).map_or_else(|| self.entities.contains_key(&vehicle), |m| new(m)) {
                p.send(Event::SitsOnNew(vehicle));
            }
            p.send(Event::Riders { vehicle, riders: self.passengers_shown(vehicle) });
        }
    }

    /// The passengers of an entity as Java clients have them: a moving structure's blocks ride
    /// it, too, and so do the bones of a mob with a shape of its own.
    pub(super) fn passengers_shown(&self, vehicle: i32) -> Vec<i32> {
        match self.mobs.list.get(&vehicle) {
            Some(m) if mob::decor::moving::of(m).is_some() => mob::decor::moving::passengers(m),
            Some(m) if m.body.is_some() => mob::body::passengers(m),
            _ => self.passengers_of(vehicle),
        }
    }

    /// Every rider's client hears what became of the mount's effects.
    pub(super) fn track_mount_effects(&mut self) {
        let riders: Vec<i32> = self.players.values().filter(|p| p.vehicle.is_some() || !p.mount_news.told.is_empty()).map(|p| p.snap.id).collect();
        for id in riders {
            self.tell_mount_effects(id);
        }
    }

    fn tell_mount_effects(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.bedrock.is_none()) else { return };
        let mount = p.vehicle.unwrap_or(0);
        let now = self.mobs.list.get(&mount).map_or(&[][..], |m| &m.effects);
        let news = &mut p.mount_news;
        if now.is_empty() && news.told.is_empty() {
            return;
        }
        let mut out = Vec::new();
        let (old, stays) = (news.mount, news.mount == mount);
        news.mount = mount;
        news.told.retain(|t| {
            let has = stays && now.iter().any(|e| e.id == t.id);
            if !has {
                out.push(Event::MountEffect { mount: old, effect: t.id, now: None });
            }
            has
        });
        for e in now {
            // (A running effect only counts down; vanilla repeats it every half minute.)
            let told = news.told.iter_mut().find(|t| t.id == e.id);
            let same = told.as_ref().is_some_and(|t| {
                let runs_on = e.duration == t.duration || e.duration == t.duration - 1 && e.duration % 600 != 0;
                (e.amplifier, e.java_flags(false)) == (t.amplifier, t.java_flags(false)) && runs_on
            });
            if !same {
                out.push(Event::MountEffect { mount, effect: e.id, now: Some((e.amplifier, e.duration, e.java_flags(false))) });
            }
            let e = effect::Effect { hidden: None, ..e.clone() };
            match told {
                Some(t) => *t = e,
                None => news.told.push(e),
            }
        }
        for e in out {
            p.send(e);
        }
    }
}
