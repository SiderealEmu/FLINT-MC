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
    Crates(Vec<Crate>),
    Blocks(Vec<[i32; 3]>),
}

/// How high over the feet a Java player's is: they step up under it, and cannot crouch.
const OVER: f64 = 1.2;
/// How far off it may be before it goes along.
const LAX: f64 = 0.1;
/// Java draws the head of a shulker that nobody is to see up to 1.21.1. So there are four over a player who
/// uses one of these versions, each too small to be seen from where they look at themselves, and so
/// far to every side. (Before 1.20.5 all shulkers are of one size: there the head is seen from outside.)
const DRAWS_HEADS: [&str; 2] = ["1.20.6", "1.21.1"];
const TINY: f64 = 0.0625;
const ASIDE: f64 = 0.28;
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
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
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
        // Where each of them belongs, as seen from the player.
        let tiny = DRAWS_HEADS.contains(&p.played_on.version.as_str());
        let (size, places) = match tiny {
            false => (scale, vec![[0.0; 2]]),
            true => (TINY, [[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]].map(|at| at.map(|v| v * ASIDE * scale)).to_vec()),
        };
        let to = |[x, z]: [f64; 2]| [feet[0] + x, feet[1] + OVER * scale, feet[2] + z];
        match (p.lid.clone(), flat) {
            (Some(Lid::Crates(mut lids)), true) => {
                if lids.iter().zip(&places).any(|(lid, at)| !lid.is_near(to(*at), LAX)) {
                    let mut updates = Vec::new();
                    lids.iter_mut().zip(&places).for_each(|(lid, at)| lid.go(to(*at), &mut updates));
                    p.send(Event::MobUpdates(updates.into()));
                    self.lid_is(id, Some(Lid::Crates(lids)));
                }
            }
            (Some(Lid::Crates(lids)), false) => {
                p.send(Event::MobsHidden(lids.iter().flat_map(Crate::both).collect()));
                self.lid_is(id, None);
            }
            (_, true) => {
                let lids: Vec<Crate> = (0..).zip(&places).map(|(n, at)| Crate::lid([self.alloc_id(), self.alloc_id()], n, to(*at))).collect();
                let mut shown = Vec::new();
                lids.iter().for_each(|lid| lid.show(size, false, &mut shown));
                let p = &self.players[&id];
                p.send(structure_solids::nobody_shoved());
                p.send(Event::MobsShown(shown));
                self.lid_is(id, Some(Lid::Crates(lids)));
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
