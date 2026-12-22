//! The picture of a level's players, mobs and dropped items that mobs read when something
//! happens to one of them (`Scene`): a hit, an effect, a click, a summoning. Making one means
//! looking at everything, and a blast or a sword's sweep needs it for each one it reaches. So
//! the level keeps the last one of the tick and puts right only what was touched since, which
//! the lists log (`moblist.rs`).

use super::moblist::Mark;
use super::mobs::{mob_ent, player_ent};
use super::*;
use crate::game::mob::scene::{Collision, Ent, ItemEnt, TeamRule, Teams};
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::{self, Leash, Mob, Scene, kinds};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Whom a mob hangs on or follows, by a lead or in a caravan: that one ticks first.
#[derive(Clone, Copy, Debug)]
struct Follows {
    holder: Option<i32>,
    /// A lead that still looks for its holder (for a tick after a load, as a rule).
    lost: Option<Uuid>,
    caravan: Option<i32>,
}

impl Follows {
    fn of(m: &Mob) -> Option<Follows> {
        let (holder, lost) = match m.leash {
            Some(Leash::Entity(h, _)) if h < m.id => (Some(h), None),
            Some(Leash::Uuid(u)) => (None, Some(u)),
            _ => (None, None),
        };
        // A llama walks to where the older llama it follows is by now.
        let caravan = kinds::horse::state(m).and_then(|s| s.caravan).filter(|&h| h < m.id);
        (holder.is_some() || lost.is_some() || caravan.is_some()).then_some(Follows { holder, lost, caravan })
    }
}

/// The last picture of the tick, and what it goes by.
pub struct Kept {
    scene: Arc<Scene>,
    follows: BTreeMap<i32, Follows>,
    /// The tick it is of.
    of: (u64, u64),
    teams: bool,
    /// How far it has read the logs of the mobs, the players and the light entities.
    read: [Mark; 3],
}

/// One entry of a list by id: changed, added or taken out.
fn set<T>(list: &mut Vec<T>, id: i32, key: impl Fn(&T) -> i32, new: Option<T>) {
    match (list.binary_search_by_key(&id, key), new) {
        (Ok(i), Some(e)) => list[i] = e,
        (Ok(i), None) => _ = list.remove(i),
        (Err(i), Some(e)) => list.insert(i, e),
        (Err(_), None) => {}
    }
}

fn villager(m: &Mob, now: i64) -> Option<mob::scene::VillagerEnt> {
    (m.ty == ty::VILLAGER).then(|| kinds::villager::scene_ent(m, now))
}
fn trader(m: &Mob) -> Option<(i32, i32)> {
    (m.ty == ty::WANDERING_TRADER).then(|| (m.id, kinds::wandering_trader::despawn_delay(m)))
}
fn llama(m: &Mob) -> Option<mob::scene::LlamaEnt> {
    m.t.is_a(base::LLAMA).then(|| kinds::llama::scene_ent(m))
}
fn item(id: i32, e: &Entity) -> Option<ItemEnt> {
    match &e.body {
        Body::Item { stack, pickup_delay } if !stack.is_empty() => {
            let delayed = *pickup_delay > 0;
            let before = if e.ticks == 0 { (e.pos, delayed) } else { e.before };
            Some(ItemEnt { id, pos: e.pos, stack: stack.clone(), delayed, before })
        }
        _ => None,
    }
}

impl Sim {
    /// What a mob's tick may read of all the others: the players and mobs as they are now.
    pub(super) fn mob_scene(&self) -> Scene {
        self.new_picture().0
    }

    fn new_picture(&self) -> (Scene, BTreeMap<i32, Follows>) {
        let mut ents: Vec<Ent> = Vec::with_capacity(self.players.len() + self.mobs.list.len());
        let now = self.world.game_time();
        ents.extend(self.players.values().map(|p| player_ent(p, now)));
        let mut follows = BTreeMap::new();
        // The list is by id, so these come sorted.
        let (mut villagers, mut traders, mut llamas) = (Vec::new(), Vec::new(), Vec::new());
        for m in self.mobs.list.values().filter(|m| !m.removed) {
            ents.push(self.ent_of(m));
            villagers.extend(villager(m, now as i64));
            traders.extend(trader(m));
            llamas.extend(llama(m));
            if let Some(f) = Follows::of(m) {
                follows.insert(m.id, f);
            }
        }
        let mut s = Scene::new(ents);
        (s.villagers, s.traders, s.llamas) = (villagers, traders, llamas);
        self.picture_items(&mut s);
        self.finish_picture(&mut s, &follows);
        (s, follows)
    }

    /// A mob as the others see it. `TamableAnimal.getTeam`: a tamed animal on no team counts
    /// for its owner's.
    pub(super) fn ent_of(&self, m: &Mob) -> Ent {
        let mut e = mob_ent(m);
        if e.team.is_none() && m.owner.is_some() && !self.cmd.scores.teams.is_empty() && m.t.is_a(base::TAMABLEANIMAL) {
            e.team = self.players.all().find(|p| Some(p.snap.uuid) == m.owner).and_then(|p| p.team.clone());
        }
        e
    }

    /// Dropped items, for the mobs that pick things up.
    fn picture_items(&self, s: &mut Scene) {
        s.set_items(self.entities.iter().filter_map(|(&id, e)| item(id, e)).collect());
    }

    /// The small parts, looked up each time.
    fn finish_picture(&self, s: &mut Scene, follows: &BTreeMap<i32, Follows>) {
        let mut holders: Vec<i32> = Vec::new();
        for (&id, f) in follows {
            holders.extend(f.holder.filter(|h| self.mobs.list.contains_key(h)));
            holders.extend(f.caravan);
            holders.extend(f.lost.and_then(|u| s.by_uuid(u)).filter(|e| !e.player && e.id < id).map(|e| e.id));
        }
        holders.sort_unstable();
        holders.dedup();
        s.lead_holders = holders;
        s.teams = self.scene_teams();
        s.sequences = Some(self.sequences.clone());
        s.open = self.openers.keys().copied().collect();
        s.full_hives = self.eng.spawners.hive.iter().filter(|(_, h)| h.full()).map(|(p, _)| *p).collect();
        // `handleClientTickEnd`: a client that sent no move in its last tick stands still.
        let steered = self.players.values().filter_map(|p| p.vehicle).filter(|v| self.mobs.list.get(v).is_some_and(|m| m.controller.is_some()));
        s.moves = steered.map(|v| (v, self.known_motion(v))).collect();
        s.moves.extend(self.players.keys().map(|&p| (p, self.known_motion(p))).filter(|m| m.1 != [0.0; 3]));
        s.moves.sort_unstable_by_key(|m| m.0);
        s.riders = self
            .players
            .values()
            .filter(|p| p.vehicle.is_some())
            .map(|p| mob::steer::RideInput { player: p.snap.id, keys: p.ride_keys, stick: p.ride_stick, server: p.server_steers })
            .collect();
        s.raids = self.raid_infos();
    }

    /// What the teams of the scoreboard say about shoving and harming.
    pub(super) fn scene_teams(&self) -> Teams {
        let rules = self
            .cmd
            .scores
            .teams
            .iter()
            .map(|t| TeamRule { name: Arc::from(t.name.as_str()), collision: Collision::by_name(&t.collision), friendly_fire: t.friendly_fire })
            .filter(|r| r.collision != Collision::Always || !r.friendly_fire)
            .collect();
        Teams { pvp: self.s.pvp, rules }
    }

    /// The same as `mob_scene`, from the last one of this tick where there is one.
    pub(super) fn scene_now(&mut self) -> Arc<Scene> {
        // (It tells who came where first.)
        self.mobs.list.settle();
        let kept = self.mobs.kept.take().and_then(|k| self.put_right(k)).unwrap_or_else(|| {
            let read = [self.mobs.list.touched.mark(), self.players.touched.mark(), self.entities.touched.mark()];
            let (scene, follows) = self.new_picture();
            Kept { scene: Arc::new(scene), follows, of: self.picture_tick(), teams: !self.cmd.scores.teams.is_empty(), read }
        });
        #[cfg(test)]
        {
            let (kept, new) = (kept.scene.told(), self.mob_scene().told());
            let odd = |a: &[String], b: &[String]| a.iter().filter(|l| !b.contains(l)).cloned().collect::<Vec<_>>();
            assert!(kept == new, "a kept picture differs from a new one: {:#?}\nnew: {:#?}", odd(&kept, &new), odd(&new, &kept));
        }
        let scene = kept.scene.clone();
        self.mobs.kept = Some(kept);
        scene
    }

    /// The same for a turn that changes the picture itself as it goes: nobody else keeps it.
    pub(super) fn take_scene(&mut self) -> Scene {
        let scene = self.scene_now();
        self.forget_scene();
        Arc::unwrap_or_clone(scene)
    }

    /// The tick is over, or everything is about to change: nobody needs the picture again.
    pub(super) fn forget_scene(&mut self) {
        if self.mobs.kept.take().is_some() {
            self.mobs.list.touched.all();
            self.players.touched.all();
            self.entities.touched.all();
        }
    }

    fn picture_tick(&self) -> (u64, u64) {
        (self.tick, self.world.game_time())
    }

    /// Bring what was touched since into a kept picture; `None` if a new one has to be made.
    fn put_right(&mut self, mut k: Kept) -> Option<Kept> {
        let teams = !self.cmd.scores.teams.is_empty();
        if k.of != self.picture_tick() || k.teams != teams {
            return None;
        }
        let (mobs, players) = (self.mobs.list.touched.since(k.read[0])?, self.players.touched.since(k.read[1])?);
        let lights = self.entities.touched.since(k.read[2])?;
        let now = self.world.game_time();
        // (Copied if somebody up the stack still reads the last one.)
        let s = Arc::make_mut(&mut k.scene);
        for &id in players {
            match self.players.get(&id).filter(|p| p.snap.dim == self.players.dim) {
                // Players come before all mobs, in the list's own order.
                Some(_) if !s.knows(id) => return None,
                Some(p) => {
                    let e = player_ent(p, now);
                    // Tamed animals go by their owner's team.
                    if teams && s.get(id).is_some_and(|old| old.team != e.team) {
                        return None;
                    }
                    s.put(e);
                }
                // (Who asks for a player by the id of a mob is in the log too.)
                None if s.get(id).is_some_and(|e| e.player) => s.take_out(id),
                None => {}
            }
        }
        // In rising order, so that new ones come in as in a new picture.
        let mut mobs = mobs.to_vec();
        mobs.sort_unstable();
        mobs.dedup();
        for id in mobs {
            let m = self.mobs.list.get(&id).filter(|m| !m.removed);
            match m {
                Some(_) if !s.knows(id) && s.newest_mob().is_some_and(|n| n > id) => return None,
                Some(m) => s.put(self.ent_of(m)),
                None if !s.knows(id) || s.get(id).is_some_and(|e| e.player) => continue,
                None => s.take_out(id),
            }
            set(&mut s.villagers, id, |v| v.id, m.and_then(|m| villager(m, now as i64)));
            set(&mut s.traders, id, |t| t.0, m.and_then(|m| trader(m)));
            set(&mut s.llamas, id, |l| l.id, m.and_then(|m| llama(m)));
            match m.and_then(|m| Follows::of(m)) {
                Some(f) => _ = k.follows.insert(id, f),
                None => _ = k.follows.remove(&id),
            }
        }
        let told = |id: &i32| match self.entities.get(id).and_then(|e| item(*id, e)) {
            Some(i) => s.put_item(i),
            None => s.item(*id).is_none(),
        };
        if !lights.iter().all(told) {
            self.picture_items(s);
        }
        self.finish_picture(s, &k.follows);
        k.read = [self.mobs.list.touched.mark(), self.players.touched.mark(), self.entities.touched.mark()];
        Some(k)
    }
}

#[cfg(test)]
mod tests {
    use super::super::redstone_tests::sim;
    use super::*;
    use crate::game::mob::Rng;

    /// Whatever happens between two looks, the kept picture tells what a new one would, in the
    /// same order (`scene_now` compares them itself in tests).
    #[test]
    fn a_kept_picture_is_as_good_as_a_new_one() {
        let mut s = sim("picture");
        let mut rng = Rng::seeded(7);
        let kinds = ["pig", "villager", "llama", "wandering_trader", "trader_llama", "oak_boat", "shulker", "wolf", "bee", "zombie"];
        let place = |rng: &mut Rng| [rng.int(90) as f64 - 45.0, -60.0 + rng.int(5) as f64, rng.int(90) as f64 - 45.0];
        let (player, _rx) = super::super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
        let mut kept = 0;
        for round in 0..400 {
            if round % 80 == 0 {
                for _ in 0..12 {
                    s.summon_nbt(kinds[rng.int(10) as usize], place(&mut rng), &Default::default()).unwrap();
                }
            }
            for _ in 0..rng.int(4) {
                let ids: Vec<i32> = s.mobs.list.keys().copied().collect();
                let (a, b) = (ids[rng.int(ids.len() as i32) as usize], ids[rng.int(ids.len() as i32) as usize]);
                let to = place(&mut rng);
                match rng.int(12) {
                    0 => _ = s.summon_nbt(kinds[rng.int(10) as usize], to, &Default::default()),
                    1 => s.mobs.list.get_mut(&a).unwrap().removed = true,
                    2 => {
                        // Away and back, as a shot during its turn.
                        let m = s.mobs.list.remove(&a).unwrap();
                        s.scene_now();
                        s.mobs.list.insert(a, m);
                    }
                    3 => _ = s.mobs.list.remove(&a),
                    4 => {
                        let u = s.mobs.list[&b].uuid;
                        s.mobs.list.get_mut(&a).unwrap().leash = Some(if rng.int(2) == 0 { Leash::Entity(b, u) } else { Leash::Uuid(u) });
                    }
                    5 => {
                        s.mobs.list.get_mut(&a).unwrap().leash = None;
                        // Somebody looks for a player there, or for a mob where a player is.
                        assert!(s.players.get_mut(&b).is_none() && s.mobs.list.get_mut(&player).is_none());
                    }
                    6 => {
                        _ = s.spawn_entity(
                            to,
                            [0.0; 3],
                            Body::Item { stack: ItemStack { id: rng.int(40) as u16 + 1, count: 1, components: None }, pickup_delay: 10 },
                        )
                    }
                    7 => {
                        let items: Vec<i32> = s.entities.keys().copied().collect();
                        if let Some(&i) = items.first() {
                            if rng.int(2) == 0 { _ = s.entities.remove(&i) } else { s.entities.get_mut(&i).unwrap().pos = to }
                        }
                    }
                    8 => _ = s.start_riding(a, b, true),
                    9 => _ = s.with_mob(a, |m, _| m.solid = !m.solid),
                    _ => s.mobs.list.get_mut(&a).unwrap().pos = to,
                }
            }
            kept += s.mobs.kept.is_some() as i32;
            s.scene_now();
            if round % 50 == 49 {
                s.forget_scene();
            }
        }
        assert!(kept > 350, "{kept}");
        s.scene_now();
        let read = s.mobs.kept.as_ref().unwrap().read;
        assert!(s.mobs.list.touched.since(read[0]).is_some_and(|t| t.is_empty()));
    }
}
