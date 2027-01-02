//! Who and what is there at one moment of a recording. The recorder keeps one of these for each
//! dimension, to write down now and then all there is (so that a recording can be entered in the
//! middle), and whoever plays a recording keeps one to show it to somebody who comes in late.

use crate::game::mob::data::{Synced, Value};
use crate::game::mob::track::{MobSpawn, MobUpdate, Stance, last_riders, say_once};
use crate::game::mob::types_gen::{LAYOUT, meta};
use crate::game::time::{TimeSync, WeatherUpdate};
use crate::game::{EntitySnapshot, EntityToldAt, Event, PlayerSnapshot};
use std::collections::BTreeMap;
use std::sync::Arc;
use uuid::Uuid;

/// A player's body, with what lasts and is told by events of its own.
#[derive(Debug, Clone)]
pub struct Body {
    pub snap: PlayerSnapshot,
    pub told: EntityToldAt,
    pub using: Option<u8>,
    pub spins: bool,
    pub bed: Option<[i32; 3]>,
}

impl Body {
    pub fn new(snap: PlayerSnapshot, told: EntityToldAt) -> Body {
        Body { snap, told, using: None, spins: false, bed: None }
    }
}

/// (In id order: what is shown is told in the order in which it was made.)
#[derive(Debug, Default)]
pub struct Stage {
    pub bodies: BTreeMap<i32, Body>,
    pub mobs: BTreeMap<i32, MobSpawn>,
    pub things: BTreeMap<i32, EntitySnapshot>,
    /// Who rides items, orbs, falling blocks and TNT.
    pub riders: BTreeMap<i32, Vec<i32>>,
}

impl Stage {
    pub fn has(&self, id: i32) -> bool {
        self.bodies.contains_key(&id) || self.mobs.contains_key(&id) || self.things.contains_key(&id)
    }

    /// Something happened.
    pub fn take(&mut self, ev: &Event) {
        match ev {
            Event::PlayerShown(snap, told) => {
                self.bodies.insert(snap.id, Body::new(snap.clone(), *told));
            }
            Event::PlayerSkin { player: p, .. } => {
                if let Some(b) = self.bodies.get_mut(&p.id) {
                    b.snap.properties = p.properties.clone();
                    b.snap.bedrock = p.bedrock.clone();
                    b.snap.skin = p.skin.clone();
                }
            }
            Event::PlayersHidden(list) => list.iter().for_each(|id| drop(self.bodies.remove(id))),
            // (Who takes over from whom is between the game and who saw both.)
            Event::MobsShown(list) => list.iter().for_each(|m| drop(self.mobs.insert(m.id, MobSpawn { instead: None, ..m.clone() }))),
            Event::MobsHidden(list) => list.iter().for_each(|id| drop(self.mobs.remove(id))),
            Event::EntitySpawned(e) | Event::EntityFlags(e) | Event::EntityHeld(e) | Event::EntityChanged { now: e, .. } => {
                self.things.insert(e.id, e.clone());
            }
            Event::EntitiesRemoved(list) => list.iter().for_each(|id| {
                self.things.remove(id);
                self.riders.remove(id);
            }),
            Event::Riders { vehicle, riders } => {
                match riders.is_empty() {
                    true => self.riders.remove(vehicle),
                    false => self.riders.insert(*vehicle, riders.clone()),
                };
            }
            Event::EntitiesMoved(list) => {
                for (id, pos, vel) in list {
                    if let Some(t) = self.things.get_mut(id) {
                        (t.pos, t.vel) = (*pos, *vel);
                    }
                }
            }
            Event::Moves { moved, java, .. } => {
                for m in moved {
                    if let Some(b) = self.bodies.get_mut(&m.id) {
                        b.snap.pos = m.pos;
                    }
                }
                java.iter().for_each(|u| self.update(u));
            }
            Event::MobUpdates(list) | Event::LightUpdates(list) => list.iter().for_each(|u| self.update(u)),
            Event::Equipment { id, equipment, .. } => self.body(*id, |b| b.snap.equipment = equipment.clone()),
            Event::Look { id, look } | Event::LookAgain { id, look } => self.body(*id, |b| b.snap.look = look.clone()),
            Event::Shoulders { id, shoulders } => self.body(*id, |b| b.snap.shoulders = *shoulders),
            Event::OnBody { id, on } => self.body(*id, |b| b.snap.on_body = on.clone()),
            Event::Using { id, hand } => self.body(*id, |b| b.using = *hand),
            Event::SpinAttack { id, on } => self.body(*id, |b| b.spins = *on),
            Event::Sleeping { id, bed } => self.body(*id, |b| b.bed = *bed),
            Event::Attributes { id, list, .. } => self.body(*id, |b| {
                let mut all = (*b.snap.attrs).clone();
                for a in list {
                    match all.iter_mut().find(|o| o.id == a.id) {
                        Some(o) => *o = a.clone(),
                        None => all.push(a.clone()),
                    }
                }
                b.snap.attrs = Arc::new(all);
            }),
            _ => {}
        }
    }

    fn body(&mut self, id: i32, f: impl FnOnce(&mut Body)) {
        if let Some(b) = self.bodies.get_mut(&id) {
            f(b);
        }
    }

    fn stands(&mut self, id: i32, at: &Stance, head: f32) {
        if let Some(b) = self.bodies.get_mut(&id) {
            b.told = EntityToldAt { pos: at.pos, yaw: at.yaw, pitch: at.pitch, head, ..b.told };
        } else if let Some(m) = self.mobs.get_mut(&id) {
            (m.pos, m.yaw, m.pitch, m.on_ground) = (at.pos, at.yaw, at.pitch, at.on_ground);
            (m.head_yaw, m.body_yaw) = (head, at.yaw);
        } else if let Some(t) = self.things.get_mut(&id) {
            t.java = EntityToldAt { pos: at.pos, yaw: at.yaw, pitch: at.pitch, head, ..t.java };
        }
    }

    fn update(&mut self, u: &MobUpdate) {
        match u {
            MobUpdate::Move { id, head_yaw, .. } => {
                if let Some(at) = u.stance() {
                    self.stands(*id, &at, *head_yaw);
                }
            }
            MobUpdate::Exact { id, head_yaw, at } | MobUpdate::Head { id, head_yaw, at } => self.stands(*id, at, *head_yaw),
            MobUpdate::Motion { id, vel } | MobUpdate::Unfelt { id, vel } => {
                if let Some(b) = self.bodies.get_mut(id) {
                    b.told.vel = *vel;
                } else if let Some(m) = self.mobs.get_mut(id) {
                    (m.vel, m.told_vel) = (*vel, *vel);
                } else if let Some(t) = self.things.get_mut(id) {
                    t.java.vel = *vel;
                }
            }
            _ => {
                let Some(m) = self.mobs.get_mut(&u.id()) else { return };
                match u {
                    MobUpdate::Data { data, health, max_health, .. } => {
                        m.data = data.clone();
                        (m.health, m.max_health) = (*health, *max_health);
                    }
                    MobUpdate::Air { data, .. } => m.data = data.clone(),
                    MobUpdate::Attributes { list, .. } => {
                        for a in list {
                            match m.attrs.iter_mut().find(|o| o.0 == a.0) {
                                Some(o) => *o = a.clone(),
                                None => m.attrs.push(a.clone()),
                            }
                        }
                    }
                    MobUpdate::Equipment { slots, .. } | MobUpdate::OnShape { slots, .. } => {
                        for (slot, stack) in slots {
                            if let Some(s) = m.equipment.get_mut(*slot as usize) {
                                *s = stack.clone();
                            }
                        }
                    }
                    MobUpdate::Passengers { id, list, seats } => {
                        (m.passengers, m.seats) = (list.clone(), seats.clone());
                        // The mobs among them know it as well.
                        let (id, who, at): (_, Arc<[i32]>, Arc<[_]>) = (*id, list[..].into(), seats[..].into());
                        for (k, o) in self.mobs.iter_mut() {
                            if list.contains(k) {
                                (o.vehicle, o.vehicle_passengers, o.vehicle_seats) = (Some(id), who.clone(), at.clone());
                            } else if o.vehicle == Some(id) {
                                (o.vehicle, o.vehicle_passengers, o.vehicle_seats) = Default::default();
                            }
                        }
                    }
                    MobUpdate::Leash { holder, .. } => m.leash = *holder,
                    _ => {}
                }
            }
        }
    }

    /// What somebody is told who comes in now: players first, as those who ride the rest.
    pub fn show(&self) -> Vec<Event> {
        let mut out = Vec::new();
        for (&id, b) in &self.bodies {
            out.push(Event::PlayerShown(b.snap.clone(), b.told));
            if b.using.is_some() {
                out.push(Event::Using { id, hand: b.using });
            }
            if b.spins {
                out.push(Event::SpinAttack { id, on: true });
            }
            if b.bed.is_some() {
                out.push(Event::Sleeping { id, bed: b.bed });
            }
        }
        if !self.mobs.is_empty() {
            let mut list: Vec<MobSpawn> = self.mobs.values().cloned().collect();
            say_once(&mut list);
            // (Who said it for the others may be out of sight.)
            let mut said = last_riders(&list);
            for s in list.iter_mut().rev() {
                if let Some(v) = s.vehicle.filter(|v| !said.contains_key(v)).and_then(|v| self.mobs.get(&v)) {
                    (s.vehicle_passengers, s.vehicle_seats) = (v.passengers[..].into(), v.seats[..].into());
                    said.insert(v.id, s.id);
                }
            }
            out.push(Event::MobsShown(list));
        }
        out.extend(self.things.values().cloned().map(Event::EntitySpawned));
        out.extend(self.riders.iter().map(|(&vehicle, riders)| Event::Riders { vehicle, riders: riders.clone() }));
        out
    }

    /// And what takes all of it away again.
    pub fn hide(&self) -> Vec<Event> {
        let mut out = Vec::new();
        if !self.mobs.is_empty() {
            out.push(Event::MobsHidden(self.mobs.keys().copied().collect()));
        }
        if !self.things.is_empty() {
            out.push(Event::EntitiesRemoved(self.things.keys().copied().collect()));
        }
        if !self.bodies.is_empty() {
            out.push(Event::PlayersHidden(self.bodies.keys().copied().collect()));
        }
        out
    }
}

/// What an event is about, which says whether a recording has any use for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    /// This entity: only if it is there.
    Entity(i32),
    /// Something that happens in a place.
    Place([f64; 3]),
    /// Several entities: a list to be gone through.
    Many,
    /// Everyone.
    All,
    /// Nothing for a recording.
    Private,
}

pub fn about(ev: &Event) -> About {
    use About::*;
    let at = |[x, y, z]: [i32; 3]| Place([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5]);
    match ev {
        Event::Moves { .. } | Event::LightUpdates(_) | Event::EntitiesMoved(_) | Event::ThingsGo { .. } | Event::SeatsMoved(_) | Event::EntitiesRemoved(_) | Event::FallsLanded(_) | Event::PlayersHidden(_) | Event::MobUpdates(_) | Event::MobsShown(_) | Event::MobsHidden(_) => Many,
        Event::Time(_) | Event::Weather(_) => All,
        Event::BlockEntityData { x, y, z, .. } | Event::LevelEvent { x, y, z, .. } | Event::BlockBroken { x, y, z, .. } | Event::FallLanded { x, y, z, .. } | Event::Dug { x, y, z, .. } | Event::BlockAction { x, y, z, .. } | Event::PistonArm { x, y, z, .. } | Event::BedrockBlockEvent { x, y, z, .. } => at([*x, *y, *z]),
        // (One that ends them says no place.)
        Event::BreakProgress { by, .. } => Entity(*by),
        Event::BedrockMovingBlock { pos, .. } | Event::BedrockPistonHead { pos, .. } | Event::GlobalLevelEvent { pos, .. } => at(*pos),
        Event::BedrockLevelEvent { pos, .. } => Place(pos.map(f64::from)),
        Event::BedrockItemBreak { pos, .. } | Event::BedrockLevelEventNbt { pos, .. } | Event::Sound { pos, .. } | Event::LevelSound { pos, .. } | Event::MobSound { pos, .. } => Place(*pos),
        Event::Explosion { center, .. } => Place(*center),
        Event::PlayerSkin { player: PlayerSnapshot { id, .. }, .. } | Event::PlayerShown(PlayerSnapshot { id, .. }, _) => Entity(*id),
        Event::EntitySpawned(e) | Event::EntityFlags(e) | Event::EntityHeld(e) | Event::EntityChanged { now: e, .. } => Entity(e.id),
        Event::Riders { vehicle, .. } => Entity(*vehicle),
        Event::TakeItem { item, .. } => Entity(*item),
        Event::DragonParts { id, .. }
        | Event::Swing { id, .. }
        | Event::SwingFor { id, .. }
        | Event::Emote { id, .. }
        | Event::Emotes { id, .. }
        | Event::Equipment { id, .. }
        | Event::Hurt { id, .. }
        | Event::Crit { id, .. }
        | Event::Died { id }
        | Event::Poof { id }
        | Event::Using { id, .. }
        | Event::Guarded { id, .. }
        | Event::ShieldDown { id, .. }
        | Event::Bite { id, .. }
        | Event::SpinAttack { id, .. }
        | Event::ItemBroke { id, .. }
        | Event::Look { id, .. }
        | Event::LookAgain { id, .. }
        | Event::Shoulders { id, .. }
        | Event::OnBody { id, .. }
        | Event::Totem { id }
        | Event::Teleported { id }
        | Event::KineticHit { id }
        | Event::BedrockPlayerEvent { id, .. }
        | Event::HoneyDrops { id, .. }
        | Event::PlayerSound { id, .. }
        | Event::PlayerBlockSound { id, .. }
        | Event::ActorSound { id, .. }
        | Event::Sleeping { id, .. }
        | Event::Attributes { id, .. }
        | Event::SoundFrom { id, .. } => Entity(*id),
        Event::Cmd(c) => {
            use crate::game::command_out::CmdEvent as C;
            match &**c {
                C::Sound { pos, .. } | C::Particle { pos, .. } | C::Drifting { pos, .. } => Place(*pos),
                C::Burst(b) => Place(b.pos),
                C::SoundFrom { entity: id, .. } | C::SwingArm { id, .. } => Entity(*id),
                _ => Private,
            }
        }
        Event::Fx(f) => {
            use crate::game::blockfx::Fx as F;
            match f {
                F::BedrockSound { pos, .. } | F::Call { pos, .. } => Place(*pos),
                F::Record { pos, .. } | F::RecordGoes { pos, .. } | F::RecordEnds { pos, .. } | F::Brushed { pos, .. } => at(*pos),
                _ => Private,
            }
        }
        _ => Private,
    }
}

/// The part of a list that is about those in `there`. None: nothing is left of it.
pub fn only(ev: &Event, there: impl Fn(i32) -> bool) -> Option<Event> {
    // (What is told in each tick is told again in every third one, which is enough to keep.)
    let updates = |l: &[MobUpdate]| -> Vec<MobUpdate> { l.iter().filter(|u| there(u.id()) && !matches!(u, MobUpdate::Near { .. })).cloned().collect() };
    let ids = |l: &[i32]| -> Vec<i32> { l.iter().copied().filter(|&id| there(id)).collect() };
    let some = |n: usize, ev: Event| (n > 0).then_some(ev);
    match ev {
        Event::Moves { moved, java, .. } => {
            let (moved, java): (Vec<_>, _) = (moved.iter().filter(|m| there(m.id)).copied().collect(), updates(java));
            some(moved.len() + java.len(), Event::Moves { moved, java, wire: Default::default(), bedrock: Default::default() })
        }
        Event::LightUpdates(l) => Some(updates(l)).filter(|l| !l.is_empty()).map(|l| Event::LightUpdates(l.into())),
        Event::MobUpdates(l) => Some(updates(l)).filter(|l| !l.is_empty()).map(|l| Event::MobUpdates(l.into())),
        Event::EntitiesMoved(l) => Some(l.iter().filter(|e| there(e.0)).copied().collect::<Vec<_>>()).filter(|l| !l.is_empty()).map(Event::EntitiesMoved),
        Event::SeatsMoved(l) => Some(l.iter().filter(|e| there(e.0)).copied().collect::<Vec<_>>()).filter(|l| !l.is_empty()).map(Event::SeatsMoved),
        Event::EntitiesRemoved(l) => Some(ids(l)).filter(|l| !l.is_empty()).map(Event::EntitiesRemoved),
        Event::FallsLanded(l) => Some(l.iter().filter(|e| there(e.id)).copied().collect::<Vec<_>>()).filter(|l| !l.is_empty()).map(Event::FallsLanded),
        Event::PlayersHidden(l) => Some(ids(l)).filter(|l| !l.is_empty()).map(Event::PlayersHidden),
        Event::MobsHidden(l) => Some(ids(l)).filter(|l| !l.is_empty()).map(Event::MobsHidden),
        Event::MobsShown(l) => Some(l.iter().filter(|m| there(m.id)).cloned().collect::<Vec<_>>()).filter(|l| !l.is_empty()).map(Event::MobsShown),
        _ => None,
    }
}

// ---------- somebody else's numbers ----------

/// Added to the ids of everything in a recording as it is played: whoever watches, and the others
/// who do, have ids of the same kind, and nobody may be taken for the player they were.
const APART: i32 = 1 << 30;

fn id(n: &mut i32) {
    // (0 and -1 are nobody.)
    if *n > 0 && *n < APART {
        *n += APART;
    }
}

/// The id of a recording's `n` as it is played.
pub fn apart(mut n: i32) -> i32 {
    id(&mut n);
    n
}

fn person(p: &mut PlayerSnapshot) {
    id(&mut p.id);
    p.uuid = other(p.uuid);
    p.shoulders.iter_mut().flatten().for_each(|s| id(&mut s.actor));
    on_body(&mut p.on_body);
}

fn on_body(on: &mut Option<Arc<crate::game::on_body::OnBody>>) {
    on.iter_mut().for_each(|on| Arc::make_mut(on).models.iter_mut().for_each(|m| id(&mut m.id)));
}

/// Another UUID for each, of the same kind.
fn other(u: Uuid) -> Uuid {
    Uuid::from_u128(u.as_u128() ^ 0x0000_F117)
}

fn data(d: &mut Arc<Synced>) {
    use crate::game::mob::types_gen::id as ty;
    let d = Arc::make_mut(d);
    [&mut d.leash, &mut d.trade_target, &mut d.target].into_iter().for_each(id);
    let (at, one_more) = match d.ty {
        ty::FISHING_BOBBER => (meta::FISHING_HOOK_HOOKED_ENTITY, true),
        ty::FIREWORK_ROCKET => (meta::FIREWORK_ROCKET_ENTITY_ATTACHED_TO_TARGET, false),
        ty::FROG => (meta::FROG_TONGUE_TARGET, false),
        _ => return,
    };
    match d.vals.get_mut(at as usize) {
        Some(Value::Int(n)) if one_more && *n > 0 => *n += APART,
        Some(Value::OptUint(Some(n))) if *n < APART as u32 => *n += APART as u32,
        _ => {}
    }
}

fn update(u: &mut MobUpdate) {
    match u {
        MobUpdate::Move { id: n, .. }
        | MobUpdate::Exact { id: n, .. }
        | MobUpdate::Far { id: n, .. }
        | MobUpdate::Near { id: n, .. }
        | MobUpdate::Head { id: n, .. }
        | MobUpdate::Motion { id: n, .. }
        | MobUpdate::Unfelt { id: n, .. }
        | MobUpdate::Power { id: n, .. }
        | MobUpdate::Attributes { id: n, .. }
        | MobUpdate::Equipment { id: n, .. }
        | MobUpdate::OnShape { id: n, .. }
        | MobUpdate::Event { id: n, .. }
        | MobUpdate::JavaEvent { id: n, .. }
        | MobUpdate::Drank { id: n, .. }
        | MobUpdate::BedrockAttack { id: n }
        | MobUpdate::LandingDust { id: n }
        | MobUpdate::Fed { id: n, .. }
        | MobUpdate::Hearts { id: n }
        | MobUpdate::BedrockEvent { id: n, .. }
        | MobUpdate::Fish { id: n, .. }
        | MobUpdate::Shrugged { id: n, .. }
        | MobUpdate::Swing { id: n, .. }
        | MobUpdate::Flight { id: n, .. }
        | MobUpdate::Piece { id: n, .. }
        | MobUpdate::CartSteps { id: n, .. } => id(n),
        MobUpdate::Data { id: n, data: d, .. } | MobUpdate::Air { id: n, data: d, .. } => {
            id(n);
            data(d);
        }
        MobUpdate::Damage { id: n, attacker, direct, .. } => {
            id(n);
            attacker.iter_mut().chain(direct).for_each(id);
        }
        MobUpdate::Passengers { id: n, list, .. } => {
            id(n);
            list.iter_mut().for_each(id);
        }
        MobUpdate::Leash { id: n, holder } => {
            id(n);
            holder.iter_mut().for_each(id);
        }
    }
}

/// Has the event be about the ones in the recording, not about those in the game who have the
/// same ids.
pub fn set_apart(ev: &mut Event) {
    match ev {
        Event::PlayerShown(p, _) | Event::PlayerSkin { player: p, .. } => person(p),
        Event::Moves { moved, java, .. } => {
            moved.iter_mut().for_each(|m| id(&mut m.id));
            java.iter_mut().for_each(update);
        }
        Event::LightUpdates(l) | Event::MobUpdates(l) => l.list.iter_mut().for_each(update),
        Event::EntitiesMoved(l) => l.iter_mut().for_each(|e| id(&mut e.0)),
        Event::SeatsMoved(l) => l.iter_mut().for_each(|e| id(&mut e.0)),
        Event::EntitiesRemoved(l) | Event::PlayersHidden(l) | Event::MobsHidden(l) => l.iter_mut().for_each(id),
        Event::FallsLanded(l) => l.iter_mut().for_each(|e| id(&mut e.id)),
        Event::MobsShown(l) => l.iter_mut().for_each(|m| {
            id(&mut m.id);
            m.uuid = other(m.uuid);
            m.instead = None;
            m.vehicle.iter_mut().chain(&mut m.leash).chain(&mut m.passengers).chain(Arc::make_mut(&mut m.vehicle_passengers)).for_each(id);
            // (What shot it: other types say something else by it.)
            if crate::game::mob::projectile::class(m.ty).is_some() {
                id(&mut m.spawn_data);
            }
            data(&mut m.data);
        }),
        Event::EntitySpawned(e) | Event::EntityFlags(e) | Event::EntityHeld(e) => {
            id(&mut e.id);
            e.uuid = other(e.uuid);
        }
        Event::EntityChanged { now, was } => {
            id(&mut now.id);
            now.uuid = other(now.uuid);
            if let Some(w) = was {
                id(&mut w.id);
                w.uuid = other(w.uuid);
            }
        }
        Event::Riders { vehicle, riders } => {
            id(vehicle);
            riders.iter_mut().for_each(id);
        }
        Event::TakeItem { collector, item, .. } => {
            id(collector);
            id(item);
        }
        Event::Hurt { id: n, attacker, direct, .. } => {
            id(n);
            attacker.iter_mut().chain(direct).for_each(id);
        }
        Event::BlockBroken { by: n, .. } | Event::BreakProgress { by: n, .. } | Event::Dug { by: n, .. } => id(n),
        Event::HatShown { uuid, .. } => *uuid = other(*uuid),
        Event::DragonParts { id: n, .. }
        | Event::Swing { id: n, .. }
        | Event::SwingFor { id: n, .. }
        | Event::Emote { id: n, .. }
        | Event::Emotes { id: n, .. }
        | Event::Equipment { id: n, .. }
        | Event::Crit { id: n, .. }
        | Event::Died { id: n }
        | Event::Poof { id: n }
        | Event::Using { id: n, .. }
        | Event::Guarded { id: n, .. }
        | Event::ShieldDown { id: n, .. }
        | Event::Bite { id: n, .. }
        | Event::SpinAttack { id: n, .. }
        | Event::ItemBroke { id: n, .. }
        | Event::Look { id: n, .. }
        | Event::LookAgain { id: n, .. }
        | Event::Totem { id: n }
        | Event::Teleported { id: n }
        | Event::KineticHit { id: n }
        | Event::BedrockPlayerEvent { id: n, .. }
        | Event::HoneyDrops { id: n, .. }
        | Event::PlayerSound { id: n, .. }
        | Event::PlayerBlockSound { id: n, .. }
        | Event::ActorSound { id: n, .. }
        | Event::Sleeping { id: n, .. }
        | Event::Attributes { id: n, .. }
        | Event::SoundFrom { id: n, .. } => id(n),
        Event::OnBody { id: n, on } => {
            id(n);
            on_body(on);
        }
        Event::Shoulders { id: n, shoulders } => {
            id(n);
            shoulders.iter_mut().flatten().for_each(|s| id(&mut s.actor));
        }
        Event::Cmd(c) => {
            use crate::game::command_out::CmdEvent as C;
            if let Some(C::SoundFrom { entity: n, .. } | C::SwingArm { id: n, .. }) = Arc::get_mut(c) {
                id(n);
            }
        }
        _ => {}
    }
}

// ---------- what a file may say ----------

fn fits(d: &Synced) -> bool {
    let Some(layout) = LAYOUT.get(d.ty as usize) else { return false };
    layout.len() == d.vals.len() && layout.iter().zip(d.vals.iter()).all(|(&s, v)| std::mem::discriminant(&Value::zero(s)) == std::mem::discriminant(v))
}

/// Whether the connections can make something of what a file says: an entity of a kind there is,
/// with the data that kind has, in a place there can be. (Everything a server records itself is
/// so; one that a newer version recorded or somebody's own tool made may not be.)
pub fn sound(ev: &Event) -> bool {
    let at = |p: &[f64; 3]| p.iter().all(|c| c.is_finite() && c.abs() < 3.2e7);
    let kind = |ty: u16| (ty as usize) < LAYOUT.len();
    let update = |u: &MobUpdate| match u {
        MobUpdate::Move { ty, from, to, .. } => kind(*ty) && at(from) && at(to),
        MobUpdate::Exact { at: s, .. } | MobUpdate::Head { at: s, .. } | MobUpdate::Far { at: s, .. } | MobUpdate::Near { at: s, .. } => kind(s.ty) && at(&s.pos),
        MobUpdate::Data { data, .. } | MobUpdate::Air { data, .. } => fits(data),
        MobUpdate::Flight { pos, .. } => at(pos),
        MobUpdate::Piece { pos, turn, .. } => at(pos) && turn.iter().all(|c| c.is_finite()),
        _ => true,
    };
    let state = |s: u16| (s as usize) < crate::data::blocks::registry().state_count();
    let thing = |e: &EntitySnapshot| {
        at(&e.pos)
            && at(&e.java.pos)
            && match e.kind {
                crate::game::EntityKind::FallingBlock(s, _) | crate::game::EntityKind::Tnt { state: s, .. } => state(s),
                _ => true,
            }
    };
    let person = |p: &PlayerSnapshot| at(&[p.pos.x, p.pos.y, p.pos.z]) && p.name.chars().count() <= 64;
    match ev {
        Event::PlayerShown(p, told) => person(p) && at(&told.pos),
        Event::PlayerSkin { player, told, .. } => person(player) && at(&told.pos),
        Event::Moves { moved, java, .. } => moved.iter().all(|m| at(&[m.pos.x, m.pos.y, m.pos.z])) && java.iter().all(update),
        Event::LightUpdates(l) | Event::MobUpdates(l) => l.iter().all(update),
        Event::MobsShown(l) => l.iter().all(|m| kind(m.ty) && at(&m.pos) && fits(&m.data)),
        Event::EntitySpawned(e) | Event::EntityFlags(e) | Event::EntityHeld(e) => thing(e),
        Event::EntityChanged { now, was } => thing(now) && was.as_ref().is_none_or(|w| thing(w)),
        Event::EntitiesMoved(l) => l.iter().all(|e| at(&e.1)),
        Event::BlockBroken { state: s, .. } | Event::FallLanded { state: s, .. } | Event::LevelSound { state: s, .. } | Event::BedrockMovingBlock { moved: s, .. } | Event::BedrockPistonHead { state: s, .. } => state(*s),
        Event::FallsLanded(l) => l.iter().all(|e| at(&e.at.map(f64::from)) && state(e.state)),
        Event::Dug { .. } => true,
        _ => match about(ev) {
            About::Place(p) => at(&p),
            _ => true,
        },
    }
}

/// The time of day and the weather.
#[derive(Debug, Default, Clone)]
pub struct Sky {
    time: Option<(u32, TimeSync)>,
    raining: bool,
    rain: f32,
    thunder: f32,
}

impl Sky {
    /// Something was told in tick `now`.
    pub fn take(&mut self, now: u32, ev: &Event) {
        match ev {
            Event::Time(t) => {
                let mut all = self.time_at(now).unwrap_or_else(|| t.clone());
                all.game_time = t.game_time;
                for (clock, net) in &t.clocks {
                    match all.clocks.iter_mut().find(|c| c.0 == *clock) {
                        Some(c) => c.1 = *net,
                        None => all.clocks.push((*clock, *net)),
                    }
                }
                self.time = Some((now, all));
            }
            Event::Weather(w) => {
                self.raining = w.started.unwrap_or(self.raining);
                self.rain = w.rain.unwrap_or(self.rain);
                self.thunder = w.thunder.unwrap_or(self.thunder);
            }
            _ => {}
        }
    }

    /// The clocks have gone on since they were told.
    pub fn time_at(&self, now: u32) -> Option<TimeSync> {
        let (told, mut t) = self.time.clone()?;
        let since = now.saturating_sub(told);
        t.game_time += since as i64;
        t.clocks.iter_mut().for_each(|(_, c)| c.total += (since as f64 * c.rate as f64) as i64);
        Some(t)
    }

    pub fn weather(&self) -> WeatherUpdate {
        WeatherUpdate { started: Some(self.raining), rain: Some(self.rain), thunder: Some(self.thunder) }
    }

    pub fn show(&self, now: u32) -> Vec<Event> {
        let mut out: Vec<Event> = self.time_at(now).map(Event::Time).into_iter().collect();
        out.push(Event::Weather(self.weather()));
        out
    }
}
