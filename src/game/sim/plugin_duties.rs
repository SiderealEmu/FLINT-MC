//! What plugins have mobs and persons do: tasks and orders to fight (`game::mob::duty` does
//! them), and news of who arrived where.

use super::Sim;
use crate::game::mob::duty::{self, Task, Way};
use crate::plugin::{self as pl, Ev};
use uuid::Uuid;

/// The most places of a patrol, and names of kinds in a list.
const PLACES: usize = 64;
const KINDS: usize = 256;

fn point(v: &pl::Vec3) -> Result<[f64; 3], String> {
    let p = [v.x, v.y, v.z];
    if p.iter().all(|c| c.is_finite() && c.abs() <= 3.0e7) { Ok(p) } else { Err("there is no such place".into()) }
}

fn vec3([x, y, z]: [f64; 3]) -> pl::Vec3 {
    pl::Vec3 { x, y, z }
}

fn uuid(s: &str) -> Result<Uuid, String> {
    s.parse().map_err(|_| format!("{s:?} is no UUID"))
}

/// A number of a plugin's between two others.
fn within(what: &str, v: f32, least: f32, most: f32) -> Result<f32, String> {
    if v >= least && v <= most { Ok(v) } else { Err(format!("{what} is {least} to {most}, not {v}")) }
}

fn pace(v: f64) -> Result<f64, String> {
    if v > 0.0 && v <= 10.0 { Ok(v) } else { Err(format!("a speed is more than 0 and at most 10, not {v}")) }
}

fn kinds(names: &[String]) -> Result<Vec<String>, String> {
    if names.len() > KINDS {
        return Err(format!("at most {KINDS} kinds of creatures"));
    }
    duty::kinds(names)
}

fn read_task(t: &pl::MobTask) -> Result<Task, String> {
    Ok(match t {
        pl::MobTask::Follow(f) => {
            let near = within("near", f.near, 0.5, 64.0)?;
            Task::Follow {
                whom: uuid(&f.whom)?,
                near,
                far: within("far", f.far, near, 128.0)?,
                jumps: f.jumps_after.map(|j| within("jumps-after", j, 4.0, 1024.0)).transpose()?,
                speed: pace(f.speed)?,
            }
        }
        pl::MobTask::StayNear(s) => Task::Stay { at: point(&s.at)?, radius: within("a radius", s.radius, 0.0, 128.0)?, speed: pace(s.speed)? },
        pl::MobTask::Patrol(p) => {
            if !(2..=PLACES).contains(&p.places.len()) {
                return Err(format!("a patrol has 2 to {PLACES} places, not {}", p.places.len()));
            }
            let places = p.places.iter().map(point).collect::<Result<_, _>>()?;
            Task::Patrol { places, rest: p.rest.min(1 << 24), back: p.back_and_forth, speed: pace(p.speed)? }
        }
        pl::MobTask::Avoid(a) => {
            if a.kinds.is_empty() {
                return Err("name whom it is to avoid".into());
            }
            Task::Avoid { kinds: kinds(&a.kinds)?, distance: within("a distance", a.distance, 1.0, 32.0)?, speed: pace(a.speed)? }
        }
    })
}

fn told_task(t: &Task) -> pl::MobTask {
    match t {
        &Task::Follow { whom, near, far, jumps, speed } => pl::MobTask::Follow(pl::FollowTask { whom: whom.to_string(), near, far, jumps_after: jumps, speed }),
        &Task::Stay { at, radius, speed } => pl::MobTask::StayNear(pl::StayTask { at: vec3(at), radius, speed }),
        Task::Patrol { places, rest, back, speed } => {
            pl::MobTask::Patrol(pl::PatrolTask { places: places.iter().copied().map(vec3).collect(), rest: *rest, back_and_forth: *back, speed: *speed })
        }
        Task::Avoid { kinds, distance, speed } => pl::MobTask::Avoid(pl::AvoidTask { kinds: kinds.clone(), distance: *distance, speed: *speed }),
    }
}

fn read_fighter(f: &pl::Fighter) -> Result<duty::Fighter, String> {
    let harm = |v: f32| within("damage", v, 0.0, 2048.0);
    Ok(duty::Fighter {
        foes: kinds(&f.foes)?,
        sight: within("sight", f.sight, 1.0, 64.0)?,
        strikes_back: f.strikes_back,
        defends: f.defends.as_deref().map(uuid).transpose()?,
        natural_foes: f.natural_foes,
        way: match f.way {
            pl::FightWay::OwnWay => Way::Own,
            pl::FightWay::Blows(d) => Way::Blows(harm(d)?),
            pl::FightWay::Arrows(d) => Way::Arrows(harm(d)?),
        },
        every: f.every.clamp(1, 12000),
        speed: pace(f.speed)?,
    })
}

fn told_fighter(f: &duty::Fighter) -> pl::Fighter {
    pl::Fighter {
        foes: f.foes.clone(),
        sight: f.sight,
        strikes_back: f.strikes_back,
        defends: f.defends.map(|u| u.to_string()),
        natural_foes: f.natural_foes,
        way: match f.way {
            Way::Own => pl::FightWay::OwnWay,
            Way::Blows(d) => pl::FightWay::Blows(d),
            Way::Arrows(d) => pl::FightWay::Arrows(d),
        },
        every: f.every,
        speed: f.speed,
    }
}

impl Sim {
    pub(super) fn plug_set_task(&mut self, id: i32, task: Option<&pl::MobTask>) -> Result<(), String> {
        self.plug_walker(id)?;
        let task = task.map(read_task).transpose()?;
        self.with_mob(id, |m, _| duty::set_task(m, task)).unwrap_or_else(|| Err(pl::fails::NO_ENTITY.into()))
    }

    pub(super) fn plug_task(&mut self, id: i32) -> Option<pl::MobTask> {
        self.plug_find(id).then(|| self.mobs.list.get(&id)?.duty.as_ref()?.task.as_ref().map(told_task)).flatten()
    }

    pub(super) fn plug_set_fighter(&mut self, id: i32, fighter: Option<&pl::Fighter>) -> Result<(), String> {
        self.plug_walker(id)?;
        let fighter = fighter.map(read_fighter).transpose()?;
        self.with_mob(id, |m, cx| duty::set_fighter(m, cx, fighter)).unwrap_or_else(|| Err(pl::fails::NO_ENTITY.into()))
    }

    pub(super) fn plug_fighter(&mut self, id: i32) -> Option<pl::Fighter> {
        self.plug_find(id).then(|| self.mobs.list.get(&id)?.duty.as_ref()?.fighter.as_ref().map(told_fighter)).flatten()
    }

    /// A mob is where a plugin sent it, or gave up on the way.
    pub(super) fn plugin_arrived(&mut self, id: i32, place: [f64; 3], there: bool) {
        if !self.plugins.wants(Ev::Arrive) {
            return;
        }
        let Some(mob) = self.api_entity(id) else { return };
        self.with_plugins(|rt, h| rt.on_arrive(h, &mob, vec3(place), there));
    }
}
