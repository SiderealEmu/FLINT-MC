//! The turns of players to whom nothing happens, all at once and on every core.
//!
//! In nearly every tick the world has nothing for nearly every player: no fluid, fire or wall is near,
//! nobody touches them, nothing they wear or use asks for its turn. Their own turn then only counts on
//! (statistics, protection, the pull of gravity on the server's copy of them), but finding that out part by
//! part goes through most of what there is to know of a player, one after another on the game's thread.
//!
//! So everybody is looked at once before the turns begin, by as many threads as are worth it. `Round::foresee` says
//! whether nothing will happen to somebody, strictly: whoever is anything out of the ordinary has
//! their turn as ever (`players_have_their_turns`). The turns of the others are `Player::counts_on`, which changes nothing
//! but themselves and tells nobody. It is as if they had joined before those with a turn.
//!
//! With nearly all of them nothing is left to do for the rest of the tick either: nothing lies around that they would
//! pick up, no score follows them, no advancement asks for anything. Whoever is at hand anyhow is asked that as well
//! (`Round::ends_quietly`), and nobody looks at them again for it (`Sim::has_ended`).
//!
//! Whatever is added to a player's turn has to be thought of in `foresee`, and what is added to its end (`turn_ends`) in
//! `ends_quietly`. In tests every second tick gives everybody the ordinary turn, and compares what came of it with what
//! was foreseen here.

use super::commands::{advcmd::Advancements, border::Borders, props::ConnState};
use super::environment::{FIRE_IMMUNE_TICKS, set_fire};
use super::moblist::{LightList, MobList};
use super::nook::Nook;
use super::player_blocks::minds_steps;
use super::player_meets::ByX;
use super::player_moves::{solid_types, whole_block};
use super::*;
use crate::data::items;
use crate::game::crew::crew;
use crate::game::item::ItemStack;
use crate::game::mob::motion;
use crate::game::mob::types_gen::attr;
use crate::game::mob::view::Region;
use crate::game::mob::way::{self, Move};
use crate::game::physics::{Aabb, Whole};
use crate::game::player::MAX_AIR;
use crate::game::stance::{Stance, pose};
use crate::game::stats::{Stat, custom};
use crate::world::border::Edges;
use parking_lot::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// So many players are looked at in one go.
const PIECE: usize = 6;
/// For so many players another thread is worth waking.
const EACH: usize = 12;

/// Looking at everybody is only worth it where at least one of so many has a quiet turn. Else it is not tried again for a while (ticks).
const ONE_OF: usize = 3;
const REST: u32 = 20;

/// What is the same for all players of a level in their turns.
pub(super) struct Round<'a> {
    world: &'a World,
    mobs: &'a MobList,
    /// There are mobs that others can't walk through.
    solids: bool,
    /// Who stands on something that moves.
    carried: &'a std::collections::BTreeMap<i32, super::structure_solids::Footing>,
    by_x: &'a ByX,
    edges: Edges,
    /// Borders some players have for themselves (`None`: nobody has one).
    own: Option<&'a Borders>,
    /// What is known of connections (`None`: that is not looked at here).
    conns: Option<&'a HashMap<i32, ConnState>>,
    tick: u64,
    /// In peace health and food come back (`tickRegeneration`).
    peaceful: bool,
    /// A plugin wants to know how items wear down.
    wear_asks: bool,
    things: &'a LightList,
    /// (`None`: that is not looked at here, and no turn ends here.)
    adv: Option<&'a Advancements>,
}

/// What a turn leaves of the server's own motion of a player (`server_moves`).
#[derive(Clone, Copy, Debug)]
pub(super) enum Motion {
    /// The ground holds them up.
    Stands { vel: [f64; 3] },
    /// They fly and stay where they are.
    Hovers,
    /// In the server's eyes they fall, rise or drift through nothing but air. `walked`: what it adds to their steps.
    Falls { by: [f64; 3], vel: [f64; 3], walked: f32 },
}

/// What comes of a turn in which nothing happens.
#[derive(Clone, Copy, Debug)]
pub(super) struct Quiet {
    motion: Motion,
    stance: Stance,
}

/// Items that have something to do in every tick, or may have.
fn ticks_in_bag(s: &ItemStack) -> bool {
    static COMPASS: OnceLock<u16> = OnceLock::new();
    !s.is_empty() && (s.id == *COMPASS.get_or_init(|| items::item_id("compass").unwrap()) || items::tags().item("clonable_maps").is_some_and(|t| t.contains(s.id)))
}

impl Round<'_> {
    /// Whether nothing at all will happen to a player in their turn, and what it leaves then.
    pub(super) fn foresee(&self, p: &Player) -> Option<Quiet> {
        let e = &p.env;
        // ---- who they are, and what goes on with them
        let plain = p.snap.edition == Edition::Java && p.alive() && p.gamemode != 3 && p.vehicle.is_none() && p.sleep.bed.is_none() && p.sleep.counter == 0;
        let goes_on = p.portal.trip.is_some() || p.portal.timer.is_some() || p.fall_flying || p.using.is_some() || p.flat.is_some();
        let hurt = p.hurt_by.is_some() || p.hurt_by_player.is_some() || p.fx.is_some() || p.boots.runs() || !p.effects.is_empty();
        let later = !(p.broke_later.is_empty() && p.wear_asked.is_empty() && p.stats_later.is_empty() && p.inv.replaced == 0) || p.emit.using.is_some() || p.emit.put_away;
        if !plain || goes_on || hurt || later || p.wear_asks != self.wear_asks {
            return None;
        }
        // ---- fire, water, cold, breath, what sticks in them
        let wet = e.in_water || e.in_lava || e.under || e.in_powder_snow || e.lava_depth != 0.0 || e.fire > 0 || e.burns;
        let suffers = e.air != MAX_AIR || e.air_sent != e.air || e.frozen != 0 || e.arrows > 0 || e.stingers > 0;
        if wet || suffers || p.snap.look.on_fire || p.snap.look.frozen != 0 {
            return None;
        }
        // ---- hunger and health
        let full = p.health == p.max_health() && p.absorption <= p.max_absorption() && p.food > 0 && p.exhaustion <= 4.0;
        let fed = self.peaceful && (p.age % 20 == 0 && p.saturation < 20.0 || p.age % 10 == 0 && p.food < 20);
        if !full || fed || p.shoulder.iter().any(|c| !c.0.is_empty()) {
            return None;
        }
        // ---- what they wear, hold and carry
        let slots = &p.inv.slots;
        let boots = &slots[inventory::FEET];
        let same = p.inv.held().id == p.last_held && p.emit.armor == Some(super::equip::WORN.map(|s| p.inv.at(s).id)) && !p.changed_clothes();
        if !same || boots.enchantment("frost_walker") > 0 || boots.enchantment("soul_speed") > 0 || slots[inventory::HEAD].info().name == "turtle_helmet" || slots.iter().any(ticks_in_bag) {
            return None;
        }
        // ---- their connection: who hangs in the air is counted
        if self.conns.is_some_and(|c| c.get(&p.snap.id).is_none_or(|c| c.floating || c.vehicle_floating || c.above_ground != 0 || c.vehicle_above_ground != 0 || c.steers.is_some())) {
            return None;
        }
        // ---- the blocks around them
        let (at, bb, nook) = (p.feet(), p.bb(), Nook::of(self.world, p));
        let edges = self.own.and_then(|o| o.own(p.snap.id, self.world.dim())).map_or(self.edges, |b| b.edges());
        if at[1] < (p.snap.dim.min_y() - 64) as f64 || self.carried.contains_key(&p.snap.id) {
            return None;
        }
        let (motion, slid, met) = self.motion(p, &nook)?;
        let size = [p.width(), p.height()];
        let sees_air = |m: &Move| {
            let (lo, hi) = way::around(m, size);
            nook.is_air(lo, hi)
        };
        if !met || !p.moves_now().iter().all(sees_air) || !sees_air(&Move::straight(p.moves_now().last().map_or(at, |m| m.to), at)) {
            return None;
        }
        // (The eyes are in the box, whatever they do; what is around them is asked a little wider.)
        let eye = p.eye();
        let reaches = Aabb { min: bb.min.map(|v| v - 1.0e-6), max: [bb.max[0] + 1.0e-6, bb.max[1].max(eye[1]) + 1.0e-6, bb.max[2] + 1.0e-6] };
        let (lo, hi) = ([bb.min[0].below(), bb.min[1].below(), bb.min[2].below()], reaches.max.map(Whole::below));
        // ---- what they hold themselves like: there is room for it
        let desired = if e.sneaking && !p.is_flying() { pose::CROUCHING } else { pose::STANDING };
        let tall = Aabb::at([0, 1, 2].map(|a| at[a] + slid[a]), size[0], size[1]);
        let way = Aabb { min: [0, 1, 2].map(|a| bb.min[a].min(tall.min[a])), max: [0, 1, 2].map(|a| bb.max[a].max(tall.max[a])) };
        if p.stance.pose != desired || p.stance.swimming || !nook.is_open(lo, hi) || !nook.no_walls(&way) || Region::new(self.world).moves_in(&way) {
            return None;
        }
        if !edges.contains_box(&reaches) || !edges.contains_box(&way) || p.scale_now != p.attr(attr::SCALE) {
            return None;
        }
        // ---- and nobody near
        if self.somebody_near(p, &tall) || self.solids && self.mobs.any_near(&way, |m| m.solid && m.alive()) {
            return None;
        }
        let moving = p.move_tick != 0 && self.tick.saturating_sub(p.move_tick) <= 1;
        Some(Quiet { motion, stance: Stance { crouching: e.sneaking, sprinting: p.sprinting, swimming: false, pose: desired, moving, flat: false } })
    }

    /// Whether nothing comes of the rest of their tick after a quiet turn: of what they pick up (`pickups`,
    /// `projectile_pickups`), and of the end of the turn (`turn_ends`, `adv_new_recipes`). If so their turn has ended.
    pub(super) fn ends_quietly(&self, p: &mut Player) -> bool {
        let Some(adv) = self.adv else { return false };
        // (Every 20 ticks it is asked where they are, and whether a fight is over.)
        let asks = p.body_gone() || p.age % 20 == 0 || !p.wear_later.is_empty() || p.fell.is_some() || p.began.falls() && p.fall_distance <= 0.0;
        if asks || p.scores_of_dead || p.scores_seen != p.scores_now() || !adv.knows_recipes(p.snap.id, p.book.known.len()) {
            return false;
        }
        // (Mobs were looked for around where their turn left them.)
        let reach = p.bb().inflate(1.0, 0.5, 1.0);
        if self.things.any_near(&reach, |_| true) || p.melee.slid != [0.0; 3] && self.mobs.any_near(&reach, |_| true) {
            return false;
        }
        p.turn_ended = self.tick;
        p.notes_climbing(&Region::new(self.world));
        true
    }

    /// `server_moves` as far as nothing comes of it: what it leaves, how far it goes, and whether what
    /// is under their feet leaves them alone.
    fn motion(&self, p: &Player, nook: &Nook) -> Option<(Motion, [f64; 3], bool)> {
        let (m, at, flies) = (&p.melee, p.feet(), p.is_flying());
        let v = m.server_vel;
        // (Whoever was pushed drifts for a while.)
        let drifts = v[0] * v[0] + v[2] * v[2] >= 9.0e-6;
        if p.env.held != [0.0; 3] || drifts && (flies || m.grounded || p.env.sneaking) || flies && p.fall_distance > 0.0 {
            return None;
        }
        let up = if v[1].abs() < 0.003 { 0.0 } else { v[1] };
        let drag = |of: f32| motion::modified_friction(of, p.attr(attr::AIR_DRAG_MODIFIER) as f32) as f64;
        if flies {
            return (up == 0.0).then_some((Motion::Hovers, [0.0; 3], !m.grounded));
        }
        let g = p.pull();
        // (A step they still owe is taken as soon as there is something to step on: `walked`.)
        let due = p.emit.move_dist > p.emit.next_step;
        if m.grounded {
            if due {
                return None;
            }
            let under = at[1].below() - 1;
            if !(up < 0.0 && -up <= g && at[1] == at[1].floor() && whole_block(self.world.get_block(at[0].below(), under, at[2].below()))) {
                return None;
            }
            let half = p.width() / 2.0;
            let (x, z) = ((at[0] - half).below()..=(at[0] + half).below(), (at[2] - half).below()..=(at[2] + half).below());
            let felt = x.into_iter().any(|x| z.clone().any(|z| minds_steps(self.world.get_block(x, under, z))));
            return Some((Motion::Stands { vel: [0.0, -g * drag(0.98), 0.0] }, [0.0; 3], !felt));
        }
        // (Nothing to climb, and nothing to land on: `no_walls` is asked of all the way.)
        let by = if drifts { [v[0], up, v[2]] } else { [0.0, up, 0.0] };
        let far = [0, 1, 2].map(|a| at[a] + by[a]);
        let open = |p: [f64; 3]| nook.is_open(p.map(Whole::below), p.map(Whole::below));
        if up == 0.0 || !open(at) || !open([far[0], far[1] - 1.0e-5, far[2]]) {
            return None;
        }
        // What is under them where they drift to would slow them down (`block_speed_at`), or hear a step (`walked`).
        let walked = ((by[0] * by[0] + by[2] * by[2]).sqrt() * 0.6_f32 as f64) as f32;
        let (foot, under) = (far.map(Whole::below), [far[0], far[1] - 0.500002, far[2]].map(Whole::below));
        if (drifts || p.emit.move_dist > p.emit.next_step) && !nook.is_air(under, foot) {
            return None;
        }
        let way = Move { from: at, to: far, asked: Some(by) };
        let (lo, hi) = way::around(&way, [p.width(), p.height()]);
        let free = nook.is_air(lo, hi) && nook.no_walls(&motion::expand_towards(&p.bb(), by));
        let along = if drifts { drag(0.91) } else { 0.0 };
        free.then_some((Motion::Falls { by, vel: [by[0] * along, (up - g) * drag(0.98), by[2] * along], walked }, by, true))
    }

    /// Whether anybody is near enough to shove them or to be shoved (`player_meets`).
    fn somebody_near(&self, p: &Player, bb: &Aabb) -> bool {
        let reach = bb.inflate(1.0, 0.5, 1.0);
        let (from, to) = (bb.min[0] - self.by_x.half - 1.0, bb.max[0] + self.by_x.half + 1.0);
        let all = &self.by_x.all[self.by_x.all.partition_point(|e| e.x < from)..];
        let players = all.iter().take_while(|e| e.x <= to).any(|o| {
            let aside = self.by_x.half + 1.0;
            o.id != p.snap.id && (bb.min[2] - aside..=bb.max[2] + aside).contains(&o.z) && o.y <= bb.max[1] + 1.0 && o.y + self.by_x.tall >= bb.min[1] - 1.0
        });
        players || self.mobs.any_near(&reach, |m| !m.removed && m.bb().intersects(&reach))
    }
}

impl Player {
    /// A turn in which nothing happens. (Nothing of it may change what mobs or selectors see of a player: the log
    /// does not tell of it, see `get_mut_aside`.)
    pub(super) fn counts_on(&mut self, q: &Quiet) {
        let e = &mut self.env;
        e.touched_water = false;
        e.extinguish_cooldown -= 1;
        set_fire(self, -FIRE_IMMUNE_TICKS);
        self.hurt_time = self.hurt_time.saturating_sub(1);
        self.attack_ticker = self.attack_ticker.saturating_add(1);
        self.spawn_protection = self.spawn_protection.saturating_sub(1);
        self.xp_delay = self.xp_delay.saturating_sub(1);
        self.impulse_grace = self.impulse_grace.saturating_sub(1);
        self.warden.tick();
        for (stat, counts) in [(custom::PLAY_TIME, true), (custom::TOTAL_WORLD_TIME, true), (custom::TIME_SINCE_DEATH, true), (custom::CROUCH_TIME, self.env.sneaking), (custom::TIME_SINCE_REST, true)] {
            if counts {
                self.stats.add(Stat::custom(stat), 1);
            }
        }
        (self.fall_fly_ticks, self.food_timer) = (0, 0);
        // `server_moves`.
        self.melee.slid = [0.0; 3];
        let at = self.feet();
        match q.motion {
            Motion::Stands { vel } => (self.melee.server_vel, self.melee.stopped_below) = (vel, true),
            Motion::Hovers => {
                self.melee.server_vel = [0.0; 3];
                self.env.moves_since = self.placed.load(Relaxed);
            }
            Motion::Falls { by, vel, walked } => {
                (self.melee.server_vel, self.melee.slid, self.melee.stopped_below) = (vel, by, false);
                self.stands(false, [0, 1, 2].map(|a| at[a] + by[a]), by);
                self.emit.move_dist += walked;
                self.env.moves_since = self.placed.load(Relaxed);
            }
        }
        self.env.moves.clear();
        self.stance = q.stance;
        self.tracker.facing = self.snap.pos.yaw;
        if !self.portal.changing && self.portal.cooldown > 0 {
            self.portal.cooldown -= 1;
        }
    }
}

impl Sim {
    /// What is the same for all of the active level's players, and the players themselves. None: everybody has to have
    /// their turn, as something looks at all of them.
    pub(super) fn quiet_round<'a>(&'a mut self, by_x: &'a ByX) -> Option<(Round<'a>, &'a mut Players)> {
        if self.has_stat_objectives() || !self.eng.spins.is_empty() || self.passes_are_watched() || crate::game::enchant_fx::any() {
            return None;
        }
        let common = self.knows().is_some_and(|s| s.common_borders);
        let round = Round {
            world: &self.world,
            mobs: &self.mobs.list,
            solids: self.mobs.list.sections.may_have(solid_types()),
            carried: &self.mobs.solids.feet,
            by_x,
            edges: self.world.border(),
            // (Areas that only reach for what commands share would wait for each other.)
            own: (!common).then(|| &self.cmd.borders).filter(|b| !b.none_own()),
            conns: self.apart.is_none().then(|| &self.cmd.conns),
            tick: self.tick,
            peaceful: self.s.difficulty == 0 && self.s.natural_regeneration,
            wear_asks: self.plugins.subscribed(crate::plugin::Ev::ItemWear),
            things: &self.entities,
            adv: self.knows().is_none().then(|| &self.cmd.adv),
        };
        Some((round, &mut self.players))
    }

    /// The turns of those players of the active level to whom nothing happens in this tick: their ids, in order.
    pub(super) fn quiet_turns(&mut self, by_x: &ByX) -> Vec<i32> {
        if self.eng.none_quiet > 0 {
            self.eng.none_quiet -= 1;
            return Vec::new();
        }
        // (The land around them is there, or they wait for it.)
        let waits: Vec<i32> = if self.land.all_wait() { Vec::new() } else { by_x.all.iter().filter(|o| !self.land_there(self.world.dim(), o.x, o.z)).map(|o| o.id).collect() };
        let Some((round, players)) = self.quiet_round(by_x) else { return Vec::new() };
        let mut all: Vec<(&mut Player, [bool; 2])> = players.values_mut_aside().filter(|p| !waits.contains(&p.snap.id)).map(|p| (p, [false; 2])).collect();
        let (n, next) = (all.len(), AtomicUsize::new(0));
        let pieces: Vec<Mutex<&mut [_]>> = all.chunks_mut(PIECE).map(Mutex::new).collect();
        crew().run_by(n.div_ceil(EACH), &|_| {
            while let Some(piece) = pieces.get(next.fetch_add(1, Relaxed)) {
                for (p, [quiet, ended]) in piece.lock().iter_mut() {
                    let q = round.foresee(p);
                    q.iter().for_each(|q| p.counts_on(q));
                    *quiet = q.is_some();
                    *ended = q.is_some() && round.ends_quietly(p);
                }
            }
        });
        drop(pieces);
        let [quiet, ended] = [0, 1].map(|i| {
            let mut ids: Vec<i32> = all.iter().filter(|a| a.1[i]).map(|a| a.0.snap.id).collect();
            ids.sort_unstable();
            ids
        });
        drop(all);
        self.eng.ended = (self.tick, ended);
        self.eng.none_quiet = if quiet.len() * ONE_OF < n { REST } else { 0 };
        quiet
    }

    /// Whether the turn of a player of the active level has ended already in this tick, with nothing for them to pick up.
    /// (Anybody else is not known here.)
    pub(super) fn has_ended(&self, id: i32) -> bool {
        self.eng.ended.0 == self.tick && self.eng.ended.1.binary_search(&id).is_ok()
    }
}
