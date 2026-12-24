//! Sensors: what fills a brain's memories from the world, every 20 ticks or so (vanilla
//! `net.minecraft.world.entity.ai.sensing`).

use super::memory::{Mem, Val, Visible};
use crate::game::mob::goals::Targeting;
use crate::game::mob::kinds::animal::entity_in;
use crate::game::mob::scene::Ent;
use crate::game::mob::{Cx, Mob, Rng};

/// One kind of sensor (vanilla `Sensor.doTick` and `requires`).
pub trait Sense: Send + Sync + CopySense {
    fn requires(&self) -> &'static [Mem];
    fn scan_rate(&self) -> i32 {
        20
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx);
}

/// Sensors are copied with their mob, as goals and tasks are.
pub trait CopySense {
    fn copied(&self) -> Box<dyn Sense>;
    /// The same into one that is there already: as a rule of the same type, so that nothing has
    /// to be allocated.
    fn copy_to(&self, to: &mut Box<dyn Sense>);
    fn any(&mut self) -> &mut dyn std::any::Any;
}

impl<S: Sense + Clone + 'static> CopySense for S {
    fn copied(&self) -> Box<dyn Sense> {
        Box::new(self.clone())
    }
    fn copy_to(&self, to: &mut Box<dyn Sense>) {
        match (**to).any().downcast_mut::<S>() {
            Some(to) => to.clone_from(self),
            None => *to = self.copied(),
        }
    }
    fn any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Clone for Box<dyn Sense> {
    fn clone(&self) -> Self {
        (**self).copied()
    }
    fn clone_from(&mut self, from: &Self) {
        (**from).copy_to(self);
    }
}

/// A sensor and its clock (vanilla `Sensor`).
pub struct Sensor {
    sense: Box<dyn Sense>,
    time_to_tick: i64,
}

crate::clone_fields!(Sensor {
    sense, time_to_tick,
});

impl Sensor {
    pub fn new(sense: Box<dyn Sense>) -> Sensor {
        Sensor { sense, time_to_tick: 0 }
    }
    pub fn requires(&self) -> &'static [Mem] {
        self.sense.requires()
    }
    /// `randomlyDelayStart`: sensors of mobs made together do not all look at once.
    pub fn delay_start(&mut self, rng: &mut Rng) {
        self.time_to_tick = rng.int(self.sense.scan_rate()) as i64;
    }
    pub fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.time_to_tick -= 1;
        if self.time_to_tick <= 0 {
            self.time_to_tick = self.sense.scan_rate() as i64;
            self.sense.sense(m, cx);
        }
    }
}

fn conditions(m: &Mob, t: &Ent, combat: bool, line_of_sight: bool) -> Targeting {
    // Vanilla keeps one shared set of conditions whose range is whatever the last sensor to
    // run set; each mob uses its own follow range here.
    let mut c = if combat { Targeting::combat() } else { Targeting::non_combat() }.range(m.follow_range());
    if !line_of_sight {
        c = c.ignore_line_of_sight();
    }
    // The mob it is already fighting does not hide by turning invisible.
    if m.ai.mind.entity(Mem::AttackTarget) == Some(t.id) {
        c = c.ignore_invisibility();
    }
    c
}

/// `Sensor.isEntityTargetable`: in follow range and in sight.
pub fn targetable(m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
    conditions(m, t, false, true).test(m, cx, t)
}

/// `Sensor.isEntityAttackable`: targetable, and something this mob may attack.
pub fn attackable(m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
    conditions(m, t, true, true).test(m, cx, t)
}

/// `Sensor.isEntityAttackableIgnoringLineOfSight`.
pub fn attackable_unseen(m: &mut Mob, cx: &Cx, t: &Ent) -> bool {
    conditions(m, t, true, false).test(m, cx, t)
}

/// Work with the mob's `NearestVisibleLivingEntities` and the mob at once (the list is
/// taken out of the mind for the call). None when the memory is empty.
fn with_visible<R>(m: &mut Mob, f: impl FnOnce(&mut Mob, &mut Visible) -> R) -> Option<R> {
    let (v, ttl) = m.ai.mind.take(Mem::NearestVisibleLivingEntities)?;
    let Val::Visible(mut vis) = v else {
        m.ai.mind.put(Mem::NearestVisibleLivingEntities, (v, ttl));
        return None;
    };
    let r = f(m, &mut vis);
    m.ai.mind.put(Mem::NearestVisibleLivingEntities, (Val::Visible(vis), ttl));
    Some(r)
}

/// The `lineOfSightTest` of `NearestVisibleLivingEntities`: asked once per entity, then
/// remembered until the sensor looks again.
fn sees(m: &mut Mob, cx: &Cx, vis: &mut Visible, t: &Ent) -> bool {
    if let Some(&(_, ok)) = vis.seen.iter().find(|s| s.0 == t.id) {
        return ok;
    }
    let ok = targetable(m, cx, t);
    vis.seen.push((t.id, ok));
    ok
}

/// `NearestVisibleLivingEntities.contains(entity)`: the entity is near and in sight.
pub fn visible(m: &mut Mob, cx: &Cx, id: i32) -> bool {
    with_visible(m, |m, vis| {
        if !vis.nearby.contains(&id) {
            return false;
        }
        match cx.scene.get(id) {
            Some(t) => sees(m, cx, vis, t),
            None => false,
        }
    })
    .unwrap_or(false)
}

/// `NearestVisibleLivingEntities.findClosest`: the nearest entity in sight that passes
/// the filter (the filter is asked first, as in vanilla).
pub fn find_closest(m: &mut Mob, cx: &Cx, mut filter: impl FnMut(&mut Mob, &Ent) -> bool) -> Option<i32> {
    with_visible(m, |m, vis| {
        for i in 0..vis.nearby.len() {
            let Some(t) = cx.scene.get(vis.nearby[i]) else { continue };
            if filter(m, t) && sees(m, cx, vis, t) {
                return Some(t.id);
            }
        }
        None
    })
    .flatten()
}

/// `NearestVisibleLivingEntities.findAll`: every entity in sight that passes the filter,
/// nearest first.
pub fn find_all(m: &mut Mob, cx: &Cx, mut filter: impl FnMut(&mut Mob, &Ent) -> bool) -> Vec<i32> {
    with_visible(m, |m, vis| {
        let mut out = Vec::new();
        for i in 0..vis.nearby.len() {
            let Some(t) = cx.scene.get(vis.nearby[i]) else { continue };
            if filter(m, t) && sees(m, cx, vis, t) {
                out.push(t.id);
            }
        }
        out
    })
    .unwrap_or_default()
}

/// `NearestLivingEntitySensor`: every living thing within follow range, nearest first.
#[derive(Clone)]
pub struct NearestLiving;

impl Sense for NearestLiving {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestLivingEntities, Mem::NearestVisibleLivingEntities]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let nearby = living_near(m, cx);
        m.ai.mind.set(Mem::NearestLivingEntities, Val::Entities(nearby.clone()));
        // An empty list is still a list here (`NearestVisibleLivingEntities` is not a
        // collection), so the memory always has a value once the sensor has run.
        m.ai.mind.set(Mem::NearestVisibleLivingEntities, Val::Visible(Visible { nearby, seen: Vec::new() }));
    }
}

/// The living entities whose boxes are within follow range of the mob's, nearest first.
pub fn living_near(m: &Mob, cx: &Cx) -> Vec<i32> {
    let r = m.follow_range();
    let area = m.bb().inflate(r, r, r);
    let mut near: Vec<(f64, i32)> =
        cx.scene.near(&area).filter(|e| e.id != m.id && e.living() && e.alive() && e.bb.intersects(&area)).map(|e| (m.dist_sqr(e.pos), e.id)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().map(|e| e.1).collect()
}

/// `PlayerSensor`: the players within follow range, and the nearest it can see and attack.
#[derive(Clone)]
pub struct Players;

impl Sense for Players {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestPlayers, Mem::NearestVisiblePlayer, Mem::NearestVisibleAttackablePlayer, Mem::NearestVisibleAttackablePlayers]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let r = m.follow_range();
        let mut players: Vec<(f64, i32)> =
            cx.scene.players().filter(|p| !p.has(Ent::SPECTATOR)).map(|p| (m.dist_sqr(p.pos), p.id)).filter(|p| p.0 < r * r).collect();
        players.sort_by(|a, b| a.0.total_cmp(&b.0));
        let players: Vec<i32> = players.into_iter().map(|p| p.1).collect();
        let mut seen = Vec::new();
        let mut attackable_seen = Vec::new();
        for &id in &players {
            let Some(p) = cx.scene.get(id) else { continue };
            if targetable(m, cx, p) {
                seen.push(id);
                if attackable(m, cx, p) {
                    attackable_seen.push(id);
                }
            }
        }
        let mind = &mut m.ai.mind;
        mind.set(Mem::NearestPlayers, Val::Entities(players));
        mind.set_opt(Mem::NearestVisiblePlayer, seen.first().map(|&id| Val::Entity(id)));
        mind.set_opt(Mem::NearestVisibleAttackablePlayer, attackable_seen.first().map(|&id| Val::Entity(id)));
        mind.set(Mem::NearestVisibleAttackablePlayers, Val::Entities(attackable_seen));
    }
}

/// `AdultSensor`: the nearest grown mob of the mob's own type that it sees.
#[derive(Clone)]
pub struct Adult;

impl Sense for Adult {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestVisibleAdult, Mem::NearestVisibleLivingEntities]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.ai.mind.has(Mem::NearestVisibleLivingEntities) {
            return;
        }
        let ty = m.ty;
        let adult = find_closest(m, cx, |_, e| e.ty == ty && !e.has(Ent::BABY));
        m.ai.mind.set_opt(Mem::NearestVisibleAdult, adult.map(Val::Entity));
    }
}

/// `AdultSensorAnyType`: the nearest grown animal of any friendly kind.
#[derive(Clone)]
pub struct AdultOfAnyType;

impl Sense for AdultOfAnyType {
    fn requires(&self) -> &'static [Mem] {
        Adult.requires()
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.ai.mind.has(Mem::NearestVisibleLivingEntities) {
            return;
        }
        let adult = find_closest(m, cx, |_, e| !e.has(Ent::BABY) && entity_in(e.ty, "followable_friendly_mobs"));
        m.ai.mind.set_opt(Mem::NearestVisibleAdult, adult.map(Val::Entity));
    }
}

/// `HurtBySensor`: what hurt the mob in the last two seconds, and the living thing behind
/// it for as long as that lives.
#[derive(Clone)]
pub struct HurtBy;

impl Sense for HurtBy {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::HurtBy, Mem::HurtByEntity]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        // `getLastDamageSource`: forgotten 40 ticks after the hit.
        let recent = cx.tick.saturating_sub(m.last_damage_tick) <= 40;
        match m.last_damage.as_ref().filter(|_| recent) {
            Some(d) => {
                let attacker = d.attacker.and_then(|id| cx.scene.get(id)).filter(|e| e.living()).map(|e| e.id);
                m.ai.mind.set(Mem::HurtBy, Val::Unit);
                if let Some(id) = attacker {
                    m.ai.mind.set(Mem::HurtByEntity, Val::Entity(id));
                }
            }
            None => m.ai.mind.erase(Mem::HurtBy),
        }
        if m.ai.mind.entity(Mem::HurtByEntity).is_some_and(|id| !cx.scene.get(id).is_some_and(|e| e.alive())) {
            m.ai.mind.erase(Mem::HurtByEntity);
        }
    }
}

/// `NearestItemSensor`: the nearest dropped item in sight that the mob would pick up
/// (within 32 blocks, 16 up or down).
#[derive(Clone)]
pub struct NearestItems;

impl Sense for NearestItems {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestVisibleWantedItem]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let scene = cx.scene;
        let mut found = None;
        if !scene.no_items() {
            let area = m.bb().inflate(32.0, 16.0, 32.0);
            let mut items: Vec<(f64, &crate::game::mob::scene::ItemEnt)> = scene.items_near(&area).map(|i| (m.dist_sqr(i.pos), i)).collect();
            items.sort_by(|a, b| a.0.total_cmp(&b.0));
            let b = m.b;
            found = items
                .into_iter()
                .find(|(d, i)| b.wants_to_pick_up(m, cx, &i.stack) && *d < 32.0 * 32.0 && crate::game::mob::goals::has_line_of_sight(m, cx, [i.pos[0], i.pos[1] + 0.2125, i.pos[2]]))
                .map(|(_, i)| Val::Entity(i.id));
        }
        m.ai.mind.set_opt(Mem::NearestVisibleWantedItem, found);
    }
}
