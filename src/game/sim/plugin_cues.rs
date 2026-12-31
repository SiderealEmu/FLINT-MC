//! What the movements of a plugin's own mobs give off (`plugin::cues`), for the players who see them.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::mob;

impl Sim {
    /// Tell the players who see them what mobs with a shape of their own gave off in this tick.
    pub(super) fn tell_cues(&mut self) {
        let of = |id: &i32| self.mobs.list.get(id).is_some_and(|m| mob::body::gives_off(m));
        let ids: Vec<i32> = self.mobs.bodies.keys().copied().filter(of).collect();
        for id in ids {
            let given = mob::body::given_off(self.mobs.list.get_mut(&id).unwrap(), || fastrand::i64(..));
            let sees = |p: &Player| self.mobs.seen.get(&p.snap.id).is_some_and(|s| s.binary_search(&id).is_ok());
            self.tell_given(given, sees);
        }
    }

    /// Tell those of them who are near enough.
    pub(super) fn tell_given(&self, given: Vec<(CmdEvent, [f64; 3], f64)>, sees: impl Fn(&Player) -> bool) {
        for (event, at, range) in given {
            let event = Arc::new(event);
            for p in self.players.values().filter(|p| sees(p)) {
                let pos = p.snap.pos;
                if [pos.x - at[0], pos.y - at[1], pos.z - at[2]].iter().map(|v| v * v).sum::<f64>() <= range * range {
                    p.send(Event::Cmd(event.clone()));
                }
            }
        }
    }
    /// The same for the animations that players' bodies play.
    pub(super) fn moves_give_off(&mut self) {
        let Some(content) = crate::plugin::content::get() else { return };
        let place = self.place();
        let mut all = Vec::new();
        for (&id, playing) in &mut self.plugins.playing {
            let (Some(p), Some(m)) = (self.players.get_near(&id), content.moves().get(playing.play)) else { continue };
            let pos = p.snap.pos;
            let given = m.given_off(playing.told, [pos.x, pos.y, pos.z], pos.yaw, p.attr(crate::game::attribute::SCALE), || fastrand::i64(..));
            playing.told += 1;
            if !given.is_empty() {
                all.push((id, given));
            }
        }
        for (id, given) in all {
            self.enter_player(id);
            self.tell_given(given, |p| p.snap.id == id || p.sees.binary_search(&id).is_ok());
        }
        if self.place() != place {
            self.go_back(place);
        }
    }
}
