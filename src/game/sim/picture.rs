//! The picture of a level's players, mobs and dropped items that mobs read (`Scene`): in
//! their own turns, and when something happens to one of them (a hit, an effect, a click, a
//! summoning). Making one means looking at everything. So the level keeps the last one, also
//! into the next tick, and puts right only what was touched since, which the lists log
//! (`moblist.rs`).
//!
//! Vanilla has no picture: there each entity sees all the others as they are at that moment.
//! This one comes to the same, because it is put right after every turn (`turns.rs`) and
//! whenever it is asked for (`scene_now`). Nobody keeps one across something that may ask for
//! it again: that would make a copy of it all.

use super::moblist::Mark;
use super::mobs::{mob_ent, player_ent};
use super::*;
use crate::game::mob::scene::{Collision, Ent, ItemEnt, TeamRule, Teams};
use crate::game::mob::types_gen::base;
use crate::game::mob::{self, Mob, Scene};
use std::borrow::Cow;

/// The last picture, and what it goes by.
pub struct Kept {
    pub(super) scene: Arc<Scene>,
    /// The tick it is of.
    of: (u64, u64),
    teams: bool,
    /// How far it has read the logs of the mobs, the players and the light entities.
    read: [Mark; 3],
}

/// What a picture has besides the entities.
struct SmallParts {
    teams: Teams,
    /// How players move, and those who carry them; what riders press.
    moves: Option<(Vec<(i32, [f64; 3])>, Vec<mob::steer::RideInput>)>,
    raids: Vec<mob::raid::RaidInfo>,
}

fn item(id: i32, e: &Entity) -> Option<ItemEnt> {
    match &e.body {
        Body::Item { stack, pickup_delay } if !stack.is_empty() => Some(ItemEnt { id, pos: e.pos, stack: stack.clone(), delayed: *pickup_delay > 0 }),
        _ => None,
    }
}

impl Sim {
    /// What a mob's tick may read of all the others: the players and mobs as they are now.
    pub(super) fn mob_scene(&self) -> Scene {
        let mut ents: Vec<Ent> = Vec::with_capacity(self.players.len() + self.mobs.list.len());
        let now = self.world.game_time();
        ents.extend(self.players.values().filter(|p| !p.body_gone()).map(|p| player_ent(p, now)));
        // The list is by id, so these come sorted.
        ents.extend(self.mobs.list.values().filter(|m| !m.removed).map(|m| self.ent_of(m)));
        let mut s = Scene::new(ents);
        s.now = now as i64;
        s.set_ticking(self.ticking_chunks());
        for m in self.mobs.list.values().filter(|m| !m.removed) {
            s.put_kin(m.id, Some(m));
        }
        s.set_items(self.picture_items());
        let parts = self.small_parts(true);
        self.finish_picture(&mut s, parts);
        // (They move when all the turns are over.)
        s.set_ships(self.ships());
        s
    }

    /// A mob as the others see it. `TamableAnimal.getTeam`: a tamed animal on no team counts
    /// for its owner's.
    pub(super) fn ent_of(&self, m: &Mob) -> Ent {
        let mut e = mob_ent(m);
        if e.team.is_none() && m.owner.is_some() && !self.no_teams() && m.t.is_a(base::TAMABLEANIMAL) {
            e.team = m.owner.and_then(|u| self.name_and_team(u)).and_then(|p| p.1.cloned());
        }
        e
    }

    fn ticking_chunks(&self) -> mob::scene::Ticking {
        let mut held: rustc_hash::FxHashSet<_> = self.forced.whose_entities_tick().collect();
        if self.arena_active() {
            let r = super::dragon_fight::ARENA_RADIUS - 2;
            held.extend((-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))));
        }
        mob::scene::Ticking { dist: self.s.simulation_distance, near: self.kept_going(), held }
    }

    /// Dropped items, for the mobs that pick things up.
    fn picture_items(&self) -> Vec<ItemEnt> {
        let mut items: Vec<ItemEnt> = self.entities.iter().filter_map(|(&id, e)| item(id, e)).collect();
        items.sort_unstable_by_key(|i| i.id);
        items
    }

    /// The small parts, looked up each time; `moved`: how players move, and those who carry
    /// them, may have changed too.
    fn small_parts(&self, moved: bool) -> SmallParts {
        let moves = moved.then(|| {
            // `handleClientTickEnd`: a client that sent no move in its last tick stands still.
            let steered = self.players.values().filter_map(|p| p.vehicle).filter(|v| self.mobs.list.get(v).is_some_and(|m| m.controller.is_some()));
            let mut moves: Vec<_> = steered.map(|v| (v, self.known_motion(v))).collect();
            moves.extend(self.players.keys().map(|&p| (p, self.known_motion(p))).filter(|m| m.1 != [0.0; 3]));
            moves.sort_unstable_by_key(|m| m.0);
            moves.dedup_by_key(|m| m.0);
            let riders = self
                .players
                .values()
                .filter(|p| p.vehicle.is_some())
                .map(|p| mob::steer::RideInput { player: p.snap.id, keys: p.ride_keys, stick: p.ride_stick, server: p.server_steers })
                .collect();
            (moves, riders)
        });
        SmallParts { teams: self.scene_teams(), moves, raids: self.raid_infos() }
    }

    fn finish_picture(&self, s: &mut Scene, parts: SmallParts) {
        s.set_teams(parts.teams);
        if s.sequences.is_none() {
            s.sequences = Some(self.sequences.clone());
        }
        s.set_open(self.openers.keys().copied());
        if let Some((moves, riders)) = parts.moves {
            s.set_moves(moves);
            s.set_riders(riders);
        }
        s.set_raids(parts.raids);
    }

    /// Whether a picture has the small parts as they are now.
    fn is_finished(&self, s: &Scene, parts: &SmallParts) -> bool {
        let (now, raids, _) = s.moves_and_more();
        *s.teams() == parts.teams
            && s.sequences.is_some()
            && self.openers.keys().eq(s.open())
            && parts.moves.as_ref().is_none_or(|(moves, riders)| now == moves && s.riders() == riders)
            && raids == parts.raids
    }

    /// The teams and who is on them.
    #[inline]
    pub(super) fn teams(&self) -> &Arc<super::commands::scoreboard::Sides> {
        self.knows().map_or_else(|| &self.cmd.scores.sides, |s| &s.sides)
    }

    #[inline]
    pub(super) fn no_teams(&self) -> bool {
        self.teams().teams.is_empty()
    }

    /// What the teams of the scoreboard say about shoving and harming.
    pub(super) fn scene_teams(&self) -> Teams {
        let rules = self
            .teams()
            .teams
            .iter()
            .map(|t| TeamRule { name: Arc::from(t.name.as_str()), collision: Collision::by_name(&t.collision), friendly_fire: t.friendly_fire })
            .filter(|r| r.collision != Collision::Always || !r.friendly_fire)
            .collect();
        Teams { pvp: self.s.pvp, rules }
    }

    /// The same as `mob_scene`, from the last one of this tick where there is one.
    pub(super) fn scene_now(&mut self) -> Arc<Scene> {
        if self.mobs.shoves.some_told() {
            self.settle_shoves();
        }
        // (It tells who came where first.)
        self.mobs.list.settle();
        let kept = self.mobs.kept.take().and_then(|k| self.put_right(k)).unwrap_or_else(|| {
            let read = self.picture_marks();
            Kept { scene: Arc::new(self.mob_scene()), of: self.picture_tick(), teams: !self.no_teams(), read }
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

    /// The same for one who puts it right by hand (`Scene::had_turn`) while going through the
    /// mobs, and gives it back (`keep_picture`) before anything else happens.
    pub(super) fn lend_picture(&mut self) -> Kept {
        drop(self.scene_now());
        self.mobs.kept.take().expect("it was made just now")
    }

    /// `carried`: a player rides the one who moved last.
    pub(super) fn keep_picture(&mut self, mut k: Kept, carried: bool) {
        if carried {
            let parts = self.small_parts(true);
            self.finish_picture(Arc::make_mut(&mut k.scene), parts);
        }
        k.read = self.picture_marks();
        self.mobs.kept = Some(k);
    }

    /// Whether nobody but this one was touched since the last picture was put right.
    pub(super) fn only_touched(&self, id: i32) -> bool {
        self.mobs.kept.as_ref().and_then(|k| self.mobs.list.touched.since(k.read[0])).is_some_and(|l| l.iter().all(|i| *i == id))
    }

    /// Whether no mob at all was.
    pub(super) fn nobody_touched(&self) -> bool {
        self.mobs.kept.as_ref().and_then(|k| self.mobs.list.touched.since(k.read[0])).is_some_and(|l| l.is_empty())
    }

    /// The picture knows all that the log of the mobs tells of by now.
    pub(super) fn picture_has_read(&mut self) {
        if let Some(k) = &mut self.mobs.kept {
            k.read[0] = self.mobs.list.touched.mark();
        }
    }

    /// Mobs were shoved, and nothing else happened since `only_touched` said yes of `by`: the
    /// picture learns how fast they go now. It still has to look at `by` itself.
    pub(super) fn were_shoved(&mut self, by: i32, speeds: Vec<(i32, [f64; 3])>) {
        let Some(k) = &mut self.mobs.kept else { return };
        // (Somebody else reads it: the usual way.)
        let Some(s) = Arc::get_mut(&mut k.scene) else { return };
        for (id, speed) in speeds {
            s.shoved(id, speed);
        }
        k.read[0] = self.mobs.list.touched.mark();
        self.mobs.list.touched.one(by);
    }

    /// Everything may be about to look different (data packs are read anew).
    pub(super) fn forget_scene(&mut self) {
        self.wake_all_beside();
        self.mobs.kept = None;
        self.mobs.list.touched.all();
        // (What can be climbed is for tags to say.)
        self.players.values().for_each(|p| *p.nook.lock() = Default::default());
        self.scene_rests();
    }

    /// The tick is over. The picture is kept for the next one, but for players: they change all the
    /// time, and are looked at anew then (`put_right`).
    pub(super) fn scene_rests(&mut self) {
        self.players.touched.all();
    }

    fn picture_tick(&self) -> (u64, u64) {
        (self.tick, self.world.game_time())
    }

    fn picture_marks(&mut self) -> [Mark; 3] {
        [self.mobs.list.touched.mark(), self.players.touched.mark(), self.entities.touched.mark()]
    }

    /// Bring what was touched since into a kept picture; `None` if a new one has to be made.
    /// In a new tick that is every player, too, and what goes by the time. (Also when something
    /// went through all of them.)
    fn put_right(&mut self, mut k: Kept) -> Option<Kept> {
        let teams = !self.no_teams();
        if k.teams != teams {
            return None;
        }
        let new_tick = k.of != self.picture_tick();
        let mobs = self.mobs.list.touched.since(k.read[0])?;
        let players = self.players.touched.since(k.read[1]).filter(|_| !new_tick);
        let lights = self.entities.touched.since(k.read[2]);
        if mobs.len() > self.mobs.list.len() || new_tick && k.scene.worn() || players.is_none() && !k.scene.players().map(|p| p.id).eq(self.players.values().filter(|p| !p.body_gone()).map(|p| p.snap.id)) {
            return None;
        }
        let now = self.world.game_time();
        let players: Cow<[i32]> = players.map_or_else(|| self.players.keys().copied().collect(), Into::into);
        let mut moved = new_tick || !players.is_empty() || lights.is_none();
        // Most of what was touched looks as it did.
        let (mut other, mut gone) = (Vec::new(), Vec::new());
        for &id in &*players {
            let old = k.scene.get(id);
            match self.players.get_here(&id).filter(|p| !p.body_gone()) {
                // Players come before all mobs, in the list's own order.
                Some(_) if !k.scene.knows(id) => return None,
                Some(p) => {
                    let e = player_ent(p, now);
                    // Tamed animals go by their owner's team.
                    if teams && old.is_some_and(|old| old.team != e.team) {
                        return None;
                    }
                    if old != Some(&e) {
                        other.push(e);
                    }
                }
                // (Who asks for a player by the id of a mob is in the log too.)
                None if old.is_some_and(|e| e.player) => gone.push(id),
                None => {}
            }
        }
        let items = if lights.is_none() { Some(self.picture_items()).filter(|i| i != k.scene.moves_and_more().2) } else { None };
        let lights = lights.unwrap_or_default();
        if !new_tick && mobs.is_empty() && other.is_empty() && gone.is_empty() && items.is_none() && lights.is_empty() {
            let parts = self.small_parts(moved);
            if self.is_finished(&k.scene, &parts) {
                // (Mobs may go on being thought ahead by it.)
                k.read = self.picture_marks();
                return Some(k);
            }
        }
        // (Copied if somebody up the stack still reads the last one.)
        if let Some(loans) = self.mobs.loans.as_ref().filter(|_| Arc::strong_count(&k.scene) > 1) {
            loans.recall();
        }
        let s = Arc::make_mut(&mut k.scene);
        if new_tick {
            s.new_tick(now as i64);
            s.sequences = Some(self.sequences.clone());
            s.set_ticking(self.ticking_chunks());
            for id in s.villagers_there() {
                s.put_kin(id, self.mobs.list.get(&id).filter(|m| !m.removed).map(|m| &**m));
            }
        }
        // (One that was made, moved or taken away since is there for the next turn, whoever's it is.)
        if new_tick || mobs.iter().any(|id| self.mobs.moving.contains_key(id) || s.has_ship(*id)) {
            s.set_ships(self.ships());
        }
        other.into_iter().for_each(|e| s.put(e));
        gone.into_iter().for_each(|id| s.take_out(id));
        if let Some(items) = items {
            s.set_items(items);
        }
        let mut put = |id: i32| {
            let m = self.mobs.list.get(&id).filter(|m| !m.removed);
            match m {
                Some(_) if !s.knows(id) && s.newest_mob().is_some_and(|n| n > id) => return false,
                Some(m) => {
                    moved |= m.passengers.iter().any(|p| self.players.contains_key(p));
                    s.put(self.ent_of(m));
                }
                None if !s.knows(id) || s.get(id).is_some_and(|e| e.player) => return true,
                None => {
                    moved = true;
                    s.take_out(id);
                }
            }
            s.put_kin(id, m.map(|m| &**m));
            true
        };
        // In rising order, so that new ones come in as in a new picture.
        let all = match mobs {
            [] => true,
            &[id] => put(id),
            mobs => {
                let mut mobs = mobs.to_vec();
                mobs.sort_unstable();
                mobs.dedup();
                mobs.into_iter().all(put)
            }
        };
        if !all {
            return None;
        }
        let mut lights = Cow::Borrowed(lights);
        if lights.len() > 1 {
            lights.to_mut().sort_unstable();
            lights.to_mut().dedup();
        }
        let mut gone = Vec::new();
        let told = |id: &i32| {
            let e = self.entities.get(id);
            moved |= e.is_some_and(|e| e.ride.as_ref().is_some_and(|r| !r.passengers.is_empty()));
            match e.and_then(|e| item(*id, e)) {
                Some(i) => s.item(*id) == Some(&i) || s.put_item(i),
                None => {
                    gone.push(*id);
                    true
                }
            }
        };
        if lights.iter().all(told) {
            s.take_items(&gone);
        } else {
            s.set_items(self.picture_items());
        }
        let parts = self.small_parts(moved);
        self.finish_picture(s, parts);
        (k.read, k.of) = (self.picture_marks(), self.picture_tick());
        Some(k)
    }
}

#[cfg(test)]
mod tests {
    use super::super::redstone_tests::sim;
    use super::*;
    use crate::game::mob::Leash;
    use crate::game::mob::Rng;
    use crate::plugin::Host;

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
                match rng.int(14) {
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
                    // Solid structures come, move, turn and let everybody through again.
                    10 => _ = super::super::structure_solid_tests::raft(&mut s, [to[0] / 2.0, to[1], to[2] / 2.0], 1),
                    11 => {
                        let on = rng.int(2) == 0;
                        if let Some(&raft) = s.mobs.moving.keys().nth(rng.int(3) as usize) {
                            _ = s.set_structure_solid(raft, on);
                            s.mobs.list.get_mut(&raft).into_iter().for_each(|m| m.pos = to);
                        }
                    }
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
