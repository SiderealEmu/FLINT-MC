//! Players whom a plugin has lie down or crawl (`set-pose`, plugin API 0.138).
//!
//! A game works out by itself how its own player holds their body: flat only where there is no
//! room to crouch. So as long as a plugin wants them flat there is something over their head that
//! nobody sees, and it goes where they go: for a Java player a shulker on what takes it along, as
//! those that make moving structures solid (`structure_solids`), high enough for a step up; for a
//! Bedrock player the game's own barriers, where there is air. Whoever lies does not get on, either
//! (`Player::stays_put`), and others see them as in a bed.

use super::plugins::api_pos;
use super::structure_solids::Crate;
use super::*;
use crate::game::stance::Flat;
use crate::plugin as pl;

/// What is over the head of a player who is to stay flat.
#[derive(Clone, Debug, PartialEq)]
pub enum Lid {
    Crate(Crate),
    Blocks(Vec<[i32; 3]>),
}

/// How high over the feet a Java player's is: they step up under it, and cannot crouch.
const OVER: f64 = 1.2;
/// How far off it may be before it goes along.
const LAX: f64 = 0.1;
/// How high somebody is who crawls.
const FLAT: f64 = 0.6;

fn api_pose(flat: Flat) -> pl::BodyPose {
    match flat {
        Flat::Lying => pl::BodyPose::Lying,
        Flat::Crawling => pl::BodyPose::Crawling,
    }
}

impl Sim {
    pub(super) fn plug_pose(&self, id: i32) -> Option<pl::BodyPose> {
        self.players.get(&id)?.flat.map(api_pose)
    }

    pub(super) fn plug_set_pose(&mut self, id: i32, pose: Option<pl::BodyPose>) -> Result<(), String> {
        let Some(p) = self.players.get_mut(&id) else { return Err("no such player".into()) };
        let Some(pose) = pose else {
            self.stand_up(id);
            return Ok(());
        };
        let not = [
            (p.dead, "dead"),
            (p.sleep.bed.is_some(), "asleep"),
            (p.vehicle.is_some(), "riding something"),
            (p.gamemode == 3, "a spectator"),
            (p.is_flying() || p.fall_flying, "flying"),
        ];
        if let Some((_, how)) = not.iter().find(|(is, _)| *is) {
            return Err(format!("they are {how}"));
        }
        let flat = match pose {
            pl::BodyPose::Lying => Flat::Lying,
            pl::BodyPose::Crawling => Flat::Crawling,
        };
        let was = p.stays_put();
        p.flat = Some(flat);
        p.puts_stay(was);
        Ok(())
    }

    /// A player gets up from how a plugin had them, by what they do themselves.
    pub(super) fn gets_up(&mut self, id: i32) {
        let Some(flat) = self.players.get(&id).and_then(|p| p.flat) else { return };
        self.stand_up(id);
        if self.plugins.subscribed(pl::Ev::GetUp)
            && let Some(p) = self.api_player(id)
        {
            self.plugins.news.push(pl::News::GetUp(p, api_pose(flat)));
        }
    }

    /// No plugin has them lie or crawl any more.
    pub(super) fn stand_up(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.flat.is_some()) else { return };
        let was = p.stays_put();
        p.flat = None;
        p.puts_stay(was);
        self.move_lid(id);
    }

    /// What some of this level's players have over their heads goes along with them.
    pub(super) fn keep_flat(&mut self) {
        let mut ids: Vec<i32> = self.players.values().filter(|p| p.flat.is_some() || p.lid.is_some()).map(|p| p.snap.id).collect();
        ids.sort_unstable();
        for id in ids {
            self.move_lid(id);
        }
    }

    fn move_lid(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let (flat, feet, scale) = (p.flat.is_some() && !p.dead, p.feet(), p.scale_now);
        if p.snap.edition == Edition::Bedrock {
            let over = flat.then(|| {
                let [x, y, z] = [feet[0].floor(), (feet[1] + FLAT * scale - 1.0e-3).ceil(), feet[2].floor()].map(|v| v as i32);
                Lid::Blocks((x - 1..=x + 1).flat_map(|x| (z - 1..=z + 1).map(move |z| [x, y, z])).collect())
            });
            let Some(p) = self.players.get_mut(&id).filter(|p| p.lid != over) else { return };
            p.lid = over;
            p.send(Event::Lights(Arc::new(Self::lights_in(p, p.snap.dim))));
            return;
        }
        let to = [feet[0], feet[1] + OVER * scale, feet[2]];
        match (p.lid.clone(), flat) {
            (Some(Lid::Crate(mut lid)), true) => {
                if !lid.is_near(to, LAX) {
                    let mut updates = Vec::new();
                    lid.go(to, &mut updates);
                    p.send(Event::MobUpdates(updates.into()));
                    self.lid_is(id, Some(Lid::Crate(lid)));
                }
            }
            (Some(Lid::Crate(lid)), false) => {
                p.send(Event::MobsHidden(lid.both().to_vec()));
                self.lid_is(id, None);
            }
            (_, true) => {
                let lid = Crate::lid([self.alloc_id(), self.alloc_id()], to);
                let mut shown = Vec::new();
                lid.show(scale, false, &mut shown);
                let p = &self.players[&id];
                p.send(structure_solids::nobody_shoved());
                p.send(Event::MobsShown(shown));
                self.lid_is(id, Some(Lid::Crate(lid)));
            }
            _ => {}
        }
    }

    fn lid_is(&mut self, id: i32, lid: Option<Lid>) {
        if let Some(p) = self.players.get_mut(&id) {
            p.lid = lid;
        }
    }

    /// The block under who sits at `at`, if there is one: they sit on it.
    pub(super) fn plug_sit_at(&mut self, id: i32, at: pl::Location) -> Result<(), String> {
        let dim = super::plugins::game_dim(at.dimension);
        let point = [at.x, at.y, at.z];
        self.plug_block(api_pos(under(point), dim))?;
        self.sit_anywhere(id, point, at.yaw)
    }
}

/// The block that a point is in or right on top of.
pub(super) fn under(at: [f64; 3]) -> [i32; 3] {
    [at[0], at[1] - 0.01, at[2]].map(|v| v.floor() as i32)
}

impl Player {
    /// Whether they stay put may have changed: `was` it so before?
    fn puts_stay(&mut self, was: bool) {
        if self.stays_put() != was {
            self.refresh_attrs();
            self.send_flight();
        }
    }
}
