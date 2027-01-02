//! Mobs in the simulation: ticking them in vanilla's order, applying what they did to the
//! world and to other entities, and telling each player about the mobs in tracking range
//! (vanilla `ChunkMap.TrackedEntity` and `ServerEntity`).

mod customs;
mod patrols;
mod raids;
mod shulkers;
mod spells;
mod sulfur;
pub(super) mod spawner;
mod traders;
mod withers;
use crate::game::sim::near::ChunkSet;
use crate::game::sim::moblist::MobList;
#[cfg(test)]
pub(super) use traders::TraderData;
pub(super) use spawner::spawn_box;

use super::*;
use crate::game::mob::kinds::Interact;
use crate::game::mob::own::OwnMob;
use crate::game::mob::scene::Ent;
use crate::game::mob::track::{self, MobSpawn, MobUpdate};
use crate::game::mob::view::Region;
use crate::game::mob::{self, Action, BlockView, Cx, Difficulty, Dim, Mob, Scene, SpawnReason, combat};
use crate::game::sim::plugin_fights::Lit;
use crate::nbt::Tag;
use super::areas::{self, Census};
use super::at_rest::Lying;
use crate::plugin::{Ev, FireCause, KnockbackCause};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::structure::FINALIZE;
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, BTreeSet};

/// The random of the land that the mobs of its structures get their looks and gear by, from one
/// to the next.
#[derive(Default)]
pub(crate) struct LandDice {
    from: Vec<i64>,
    now: Option<Box<Random>>,
}

/// Every mob in the world and who sees which.
#[derive(Default)]
pub(super) struct Mobs {
    /// By id; ids grow, so this is also the order mobs joined (vanilla ticks entities in
    /// the order they were added).
    pub list: super::moblist::MobList,
    /// Where the world ended when items at rest were last asked about it.
    pub items_border: Option<crate::world::border::Edges>,
    /// Mobs taken out of the world to be saved (a chunk unloading, a mount leaving with its
    /// rider), until the sweep of removed mobs has seen them: they keep their scores.
    pub saved_away: std::collections::HashSet<i32>,
    /// Killed mobs whose scores are gone already, until that sweep.
    pub scoreless: rustc_hash::FxHashSet<i32>,
    /// The last picture made of them this tick (`picture.rs`).
    pub kept: Option<super::picture::Kept>,
    /// Every cart has a turn of its own, as they all did once.
    #[cfg(test)]
    pub carts_apart: bool,
    /// The minecarts among them (ids; ones that left the list are dropped when the cart
    /// pass next meets them).
    pub carts: std::collections::BTreeSet<i32>,
    /// The moving structures among them, and the numbers of the client entities each has
    /// beside its own (`mob::decor::moving`).
    pub moving: BTreeMap<i32, Vec<i32>>,
    /// What clients are told of the mobs' turns, all at once when they are over
    /// (sim/turns.rs).
    pub updates: Option<Vec<MobUpdate>>,
    /// What clients are told of mobs right after they were shown them: commands may make one
    /// do something in the tick it came.
    pub at_sight: Vec<Event>,
    /// How many had ever caught fire (`mob::motion::lit_so_far`) when plugins were last asked
    /// about those here, and how many times more to look for them (`plugins_mind_fires`).
    pub lit_heard: (u64, u8),
    /// Mobs, items and orbs that came in this tick and that plugins have still to hear of, in the order
    /// they came (`ask_of_new`).
    pub unheard: Vec<i32>,
    /// The same for changed blocks, and for chunks that came into play or left it.
    pub changed: Vec<crate::plugin::changes::Change>,
    pub came_and_went: Vec<(crate::world::dim::Dim, (i32, i32), super::plugins::ChunkNews)>,
    /// What each player has to click on blocks of moving structures with
    /// (`sim/structure_clicks.rs`).
    pub grips: BTreeMap<i32, super::structure_clicks::Grips>,
    /// Those that are solid, and what players have to stand on them (`structure_solids.rs`).
    pub solids: super::structure_solids::Solids,
    /// What they look like from afar (`structure_shades.rs`).
    pub shades: super::structure_shades::Shades,
    /// The mobs with a shape of their own, and how many client entities each has beside its
    /// own on Java (`mob::body`).
    pub bodies: BTreeMap<i32, i32>,
    /// The displays that went, for others to take over from them on Java clients.
    stand_ins: mob::decor::stand_in::StandIns,
    /// Item frames by the block they hang in (`sim/decor.rs`: comparators look them up).
    pub frames: BTreeMap<[i32; 3], Vec<i32>>,
    /// The maps in frames, in the ticks in which players are told of them (`note_framed_maps`).
    pub framed: Vec<super::decor::Framed>,
    /// The mobs each player has been shown, lowest id first.
    pub seen: FxHashMap<i32, Vec<i32>>,
    /// The items, orbs, falling blocks and lit TNT each player has been shown, lowest id first
    /// (`Sim::track_entities`). Kept here so that it goes with the level.
    pub seen_entities: FxHashMap<i32, Vec<i32>>,
    /// The items, orbs, falling blocks and lit TNT that ride something or carry something
    /// (sim/stacks.rs), and those that got off since clients last heard.
    pub stacked: BTreeSet<i32>,
    pub unseated: Vec<i32>,
    /// How thinking mobs ahead went so far (sim/ahead.rs).
    pub luck: super::ahead::Luck,
    /// They think while blocks have their turns (sim/meanwhile.rs).
    pub loans: Option<Arc<super::meanwhile::Loans>>,
    pub(super) began: Option<super::meanwhile::Began>,
    /// Shoves that wait for whom they are for.
    pub shoves: super::shoves::Shoves,
    /// Which players see each other (`Sim::track_players`).
    pub(super) sight: super::player_tracking::Sight,
    /// How far pistons moved each entity this game tick on each axis (vanilla
    /// `Entity.pistonDeltas`), and that tick.
    piston: HashMap<i32, [f64; 3]>,
    piston_tick: u64,
    /// Entity region files (opened on first use).
    pub(super) store: Option<Arc<mob::store::Store>>,
    /// Chunks whose saved entities are being read or are in the world.
    chunks: InPlay,
    /// Where the players of this level were when idle mobs were last asked whether they stay.
    pub watched_from: FxHashMap<i32, (i32, i32)>,
    /// The level's random for spawning.
    pub(super) rng: mob::Rng,
    /// The dice of the next tick's natural spawning, and what the crew has found out about it.
    next_dice: Option<u64>,
    pub early_spawns: Option<spawner::Early>,
    /// The chunks the last natural spawning went through, and the same in order.
    spawn_chunks: (ChunkSet, Arc<Vec<(i32, i32)>>),
    /// None of them was to go then (`Sim::removed_mobs`).
    none_gone: Option<super::moblist::Mark>,
    /// Those that count for the mob caps, as they were after their last turns.
    for_caps: Option<(super::moblist::Mark, Vec<spawner::Capped>)>,
    /// Points of interest (job blocks, beds, bells...) of the chunks whose entities are in
    /// the world: read and written with them (`poi.rs`).
    pub poi: super::meanwhile::Lent<mob::poi::Poi>,
    /// The wandering trader spawner (the overworld's; `mobs/traders.rs`).
    traders: traders::TraderSpawner,
    /// The pillager patrol spawner (the overworld's; `mobs/patrols.rs`).
    patrols: patrols::PatrolSpawner,
    pub(in crate::game::sim) customs: customs::Customs,
    /// These three are in another area of the level for this tick (`lend_visitors`).
    no_visitors: bool,
    /// Somebody has come into the level: the entities around them are asked for at once. (Vanilla waits for them
    /// before the player comes, `ServerLevel.waitForEntities`.)
    pub(super) look_now: bool,
    /// The mobs of the level's other areas, as the tick began.
    pub(super) census: Census,
    /// Those that were counted here last.
    pub(super) counted: Census,
    /// The level's raids (`mobs/raids.rs`).
    pub(super) raids: raids::Raids,
    /// The boss bars of the level's withers, by mob (`mobs/withers.rs`).
    pub(super) bars: BTreeMap<i32, withers::Bar>,
}

/// Who does it in one of `Mobs::at_sight`.
fn whose(ev: &Event) -> i32 {
    match ev {
        Event::Cmd(c) if let command_out::CmdEvent::SwingArm { id, .. } = **c => id,
        Event::SoundFrom { id, .. } => *id,
        _ => 0,
    }
}

impl Mobs {
    /// What belongs to mobs, players and land that others have now goes to them. (The mobs
    /// themselves went before.)
    pub(super) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        let of = |id: &i32| deal.one(*id);
        for id in self.carts.extract_if(.., |id| of(id).is_some()) {
            areas::here(to, of(&id).expect("it goes")).mobs.carts.insert(id);
        }
        for id in self.stacked.extract_if(.., |id| of(id).is_some()) {
            areas::here(to, of(&id).expect("it goes")).mobs.stacked.insert(id);
        }
        for (id, n) in self.moving.extract_if(.., |id, _| of(id).is_some()) {
            areas::here(to, of(&id).expect("it goes")).mobs.moving.insert(id, n);
        }
        self.solids.hand_over(deal, to);
        for (id, n) in self.bodies.extract_if(.., |id, _| of(id).is_some()) {
            areas::here(to, of(&id).expect("it goes")).mobs.bodies.insert(id, n);
        }
        for (id, bar) in self.bars.extract_if(.., |id, _| of(id).is_some()) {
            areas::here(to, of(&id).expect("it goes")).mobs.bars.insert(id, bar);
        }
        for (id, g) in self.grips.extract_if(.., |id, _| of(id).is_some()) {
            areas::here(to, of(&id).expect("it goes")).mobs.grips.insert(id, g);
        }
        deal.tree(&mut self.frames, to, |l| &mut l.mobs.frames);
        deal.ids(&mut self.unseated, |id| *id, to, |l| &mut l.mobs.unseated);
        deal.ids(&mut self.unheard, |id| *id, to, |l| &mut l.mobs.unheard);
        let block = |at: [f64; 3]| at.map(|v| v.floor() as i32);
        deal.list(&mut self.stand_ins.left, |l| block(l.at), to, |l| &mut l.mobs.stand_ins.left);
        deal.list(&mut self.stand_ins.came, |c| block(c.at), to, |l| &mut l.mobs.stand_ins.came);
        deal.list(&mut self.changed, |c| c.at, to, |l| &mut l.mobs.changed);
        deal.list(&mut self.came_and_went, |c| [c.1.0 << 4, 0, c.1.1 << 4], to, |l| &mut l.mobs.came_and_went);
        deal.ids(&mut self.at_sight, whose, to, |l| &mut l.mobs.at_sight);
        deal.keyed(&mut self.seen, of, to, |l| &mut l.mobs.seen);
        deal.keyed(&mut self.seen_entities, of, to, |l| &mut l.mobs.seen_entities);
        deal.keyed(&mut self.watched_from, of, to, |l| &mut l.mobs.watched_from);
        deal.keyed(&mut self.piston, of, to, |l| &mut l.mobs.piston);
        deal.keyed(self.chunks.to_deal(), |c| (deal.land)(*c), to, |l| l.mobs.chunks.to_deal());
        self.poi.hand_over(|c| (deal.land)(c), |a, poi| areas::here(to, a).mobs.poi.take_over(poi));
        self.raids.hand_over(deal, to);
        for l in to.iter_mut().flatten() {
            l.mobs.piston_tick = l.mobs.piston_tick.max(self.piston_tick);
            if l.mobs.store.is_none() {
                l.mobs.store.clone_from(&self.store);
            }
        }
    }

    /// Nothing that was worked out about who and what is here holds any more.
    pub(super) fn look_again(&mut self) {
        self.kept = None;
        self.early_spawns = None;
        self.for_caps = None;
        self.sight = Default::default();
    }

    /// Those of an area: what it has of its own begins as here.
    pub(super) fn beside(&self) -> Mobs {
        let mut m = Mobs { rng: mob::Rng::seeded(fastrand::u64(..)), no_visitors: true, shades: self.shades.beside(), ..Mobs::default() };
        m.customs.goes_beside(&self.customs);
        m
    }

    /// The area is about to get what is in its land.
    pub(super) fn goes_beside(&mut self, all: &Mobs, area: usize, of: usize) {
        self.raids.goes_beside(&all.raids, area as i32, of as i32);
        self.store.clone_from(&all.store);
    }

    /// Where the entities of this level are saved.
    pub(super) fn store_of(&mut self, world: &World) -> &mob::store::Store {
        self.store.get_or_insert_with(|| Arc::new(mob::store::Store::open(world.entities_dir())))
    }

    /// The areas are about to tick again: what was with one of them for a tick, and what all of them
    /// count.
    pub(super) fn follows(&mut self, of: &mut Mobs) {
        self.raids.counts_on(&of.raids);
        of.shades.follow(&self.shades);
        if !of.no_visitors {
            of.lend_visitors(self);
        }
    }

    /// An area has given back all that was in its land: and now what belongs to no place.
    pub(super) fn after(&mut self, of: &mut Mobs) {
        self.saved_away.extend(of.saved_away.drain());
        self.scoreless.extend(of.scoreless.drain());
        self.framed.append(&mut of.framed);
        self.raids.after(&mut of.raids);
        self.shades.after(&mut of.shades);
        if !of.no_visitors {
            of.lend_visitors(self);
        }
        of.store = None;
    }

    pub(super) fn entities_loaded(&self, chunk: (i32, i32)) -> bool {
        matches!(self.chunks.get(&chunk), Some(Saved::Loaded { .. }))
    }

    #[cfg(test)]
    pub(super) fn all_in_play(&mut self, chunk: (i32, i32)) {
        self.chunks.insert(chunk, Saved::Loaded { had: false });
    }

    #[cfg(test)]
    pub(super) fn out_of_play(&mut self, chunk: (i32, i32)) {
        self.chunks.remove(&chunk);
    }

    /// The chunks whose entities are in the world, or about to be (in no order).
    pub(super) fn chunks_in_play(&self) -> Vec<(i32, i32)> {
        self.chunks.keys().copied().collect()
    }

    pub(super) fn in_play(&self, chunk: (i32, i32)) -> bool {
        self.chunks.contains_key(&chunk)
    }

    /// Finish with the entity files: the dimension goes for good.
    pub(super) fn close_store(&mut self) {
        if let Some(s) = self.store.take().and_then(Arc::into_inner) {
            s.close();
        }
    }

    /// No mob and no chunk's entities in the world.
    pub fn is_settled(&self) -> bool {
        self.chunks.is_empty() && self.list.is_empty()
    }
}

/// A chunk's saved entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saved {
    Loading,
    /// In the world; `had`: its file holds entities (so an empty chunk must be written).
    Loaded {
        had: bool,
    },
}

/// The chunks whose saved entities are being read or are in the world.
#[derive(Default)]
struct InPlay {
    all: FxHashMap<(i32, i32), Saved>,
    /// Those whose entities are in the world; None: to be looked up.
    loaded: Option<ChunkSet>,
}

impl std::ops::Deref for InPlay {
    type Target = FxHashMap<(i32, i32), Saved>;
    fn deref(&self) -> &Self::Target {
        &self.all
    }
}

impl InPlay {
    fn insert(&mut self, c: (i32, i32), saved: Saved) {
        if let Some(l) = &mut self.loaded {
            match saved {
                Saved::Loaded { .. } => l.insert(c),
                Saved::Loading => l.remove(c),
            }
        }
        self.all.insert(c, saved);
    }

    fn remove(&mut self, c: &(i32, i32)) {
        if let Some(l) = &mut self.loaded {
            l.remove(*c);
        }
        self.all.remove(c);
    }

    /// Many come or go at once.
    fn to_deal(&mut self) -> &mut FxHashMap<(i32, i32), Saved> {
        self.loaded = None;
        &mut self.all
    }

    fn loaded(&mut self) -> &ChunkSet {
        let look = || self.all.iter().filter(|(_, s)| matches!(s, Saved::Loaded { .. })).map(|(c, _)| *c).collect();
        #[cfg(test)]
        assert!(self.loaded.as_ref().is_none_or(|l| *l == look()), "a chunk came or went and nobody noticed");
        self.loaded.get_or_insert_with(look)
    }
}

/// The world state a mob tick reads, worked out once per tick.
#[derive(Clone, PartialEq)]
pub(super) struct Env {
    tick: u64,
    day_time: i64,
    now: Now,
    pub(super) difficulty: Difficulty,
    mob_griefing: bool,
    raining: bool,
    thundering: bool,
    /// Where it rains and thunders, if plugins say so.
    skies: Option<Arc<[crate::game::skies::Area]>>,
    sky_darken: i32,
    fast_lava: bool,
    max_cramming: i32,
    mob_drops: bool,
    entity_drops: bool,
    tnt_explodes: bool,
    universal_anger: bool,
    forgive_dead_players: bool,
    spawn_monsters: bool,
    /// The active level's dimension type.
    dim: &'static Dim,
    sea_level: i32,
    fight: Option<mob::dragon::FightInfo>,
    /// A plugin listens for mobs being hurt (`Cx::ask_damage`).
    ask_damage: bool,
    /// And for those who die (`Cx::ask_dying`).
    ask_dying: bool,
    /// A plugin listens for whom mobs go after (`Cx::ask_targets`).
    ask_targets: bool,
    /// For mobs that teleport and villagers' jobs.
    ask_teleports: bool,
    ask_barters: bool,
    ask_splits: bool,
    ask_jobs: bool,
    /// An operator's client asked for mobs' paths (`Cx::tell_paths`)...
    tell_paths: bool,
    /// ...or for the blocks things go through (`Cx::tell_blocks`).
    tell_blocks: bool,
}

impl Env {
    /// The same for a mob or a place, with the weather it has there.
    pub(super) fn cx_at<'a>(&'a self, view: &'a dyn BlockView, scene: &'a Scene, out: &'a mut Vec<Action>, [x, z]: [f64; 2]) -> Cx<'a> {
        let mut cx = self.cx(view, scene, out);
        if let Some(areas) = &self.skies {
            let sky = crate::game::skies::at(areas, x, z);
            (cx.raining, cx.thundering) = (crate::game::skies::rains(sky), crate::game::skies::thunders(sky));
        }
        cx
    }

    pub(super) fn cx<'a>(&'a self, view: &'a dyn BlockView, scene: &'a Scene, out: &'a mut Vec<Action>) -> Cx<'a> {
        Cx {
            view,
            scene,
            tick: self.tick,
            day_time: self.day_time,
            now: &self.now,
            difficulty: self.difficulty,
            mob_griefing: self.mob_griefing,
            raining: self.raining,
            thundering: self.thundering,
            dim: self.dim,
            sea_level: self.sea_level,
            sky_darken: self.sky_darken,
            fast_lava: self.fast_lava,
            max_cramming: self.max_cramming,
            mob_drops: self.mob_drops,
            entity_drops: self.entity_drops,
            tnt_explodes: self.tnt_explodes,
            universal_anger: self.universal_anger,
            forgive_dead_players: self.forgive_dead_players,
            spawn_monsters: self.spawn_monsters,
            fight: self.fight,
            poi: &mob::poi::NONE,
            hive_full: &|_| false,
            out,
            ask_damage: self.ask_damage,
            ask_dying: self.ask_dying,
            ask_targets: self.ask_targets,
            ask_teleports: self.ask_teleports,
            ask_barters: self.ask_barters,
            ask_splits: self.ask_splits,
            ask_jobs: self.ask_jobs,
            tell_paths: self.tell_paths,
            tell_blocks: self.tell_blocks,
            guard: None,
            by: None,
        }
    }
}

/// Whether a weapon cooks the loot of what it kills (`#smelts_loot`: Fire Aspect).
fn smelts_loot(held: &ItemStack) -> bool {
    use crate::game::enchant;
    held.components.is_some() && enchant::read(held, "enchantments").iter().any(|(id, _)| enchant::tag("smelts_loot").contains(id))
}

/// Where entities tick: in chunks within simulation distance of a player, in force-loaded
/// chunks, and on the End's arena during the dragon fight.
pub(super) struct Awake {
    pub rules: AwakeRules,
    /// The chunks asked about so far.
    known: std::cell::RefCell<Known>,
    /// The one asked about last: whoever is next is mostly there too.
    last: std::cell::Cell<((i32, i32), bool)>,
}

/// Chunks, and whether what is in them ticks.
pub(super) type Known = rustc_hash::FxHashMap<(i32, i32), bool>;

pub(super) struct AwakeRules {
    /// (None: neighbours are waited for.)
    world: Option<Arc<World>>,
    dist: i32,
    near: Vec<(i32, i32)>,
    /// What tickets keep going. (As of now: those that come while entities have their turns, a
    /// pearl's say, count from the next tick on, whoever asks first.)
    held: rustc_hash::FxHashSet<(i32, i32)>,
    arena: bool,
}

/// The chunk an entity ticks with.
#[inline]
fn chunk_at(pos: [f64; 3]) -> (i32, i32) {
    ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4)
}

impl Awake {
    pub fn at(&self, region: &Region, pos: [f64; 3]) -> bool {
        let (chunk, awake) = self.last.get();
        if chunk == chunk_at(pos) {
            return awake;
        }
        let awake = self.rules.at(&mut self.known.borrow_mut(), region, pos);
        self.last.set((chunk_at(pos), awake));
        awake
    }
}

impl AwakeRules {
    /// Only the land around players, and where dragons are fought.
    pub fn without_tickets(self) -> AwakeRules {
        AwakeRules { held: Default::default(), ..self }
    }

    /// The same with somebody's own list of what is `known`.
    pub fn at(&self, known: &mut Known, region: &Region, pos: [f64; 3]) -> bool {
        *known.entry(chunk_at(pos)).or_insert_with_key(|&c| self.ask(region, c))
    }

    fn ask(&self, region: &Region, (cx, cz): (i32, i32)) -> bool {
        (self.near.iter().any(|&(px, pz)| (cx - px).abs() <= self.dist && (cz - pz).abs() <= self.dist)
            || self.held.contains(&(cx, cz))
            || (self.arena && cx.abs() <= super::dragon_fight::ARENA_RADIUS - 2 && cz.abs() <= super::dragon_fight::ARENA_RADIUS - 2))
            && region.loaded(cx << 4, cz << 4)
            // What is next to it may be asked for any moment: nothing comes to the end of the land.
            && self.world.as_ref().is_none_or(|w| w.surrounded(ChunkPos { x: cx, z: cz }))
    }
}

/// A mob as other entities see it this tick.
pub(super) fn mob_ent(m: &Mob) -> Ent {
    let mut flags = 0;
    let mut set = |f: u64, on: bool| {
        if on {
            flags |= f;
        }
    };
    set(Ent::ALIVE, m.alive());
    set(Ent::LIVING, m.t.has(mob::MobType::LIVING));
    let climbs = m.b.climbing(m);
    set(Ent::PUSHABLE, m.b.pushable(m) && climbs != Some(true));
    set(Ent::NO_LADDERS, climbs.is_some() || m.ty == mob::types_gen::id::PARROT);
    set(Ent::INVISIBLE, m.has_effect(crate::game::effect::INVISIBILITY));
    set(Ent::BABY, m.is_baby());
    set(Ent::ON_GROUND, m.on_ground);
    set(Ent::IN_WATER, m.in_water());
    set(Ent::ON_FIRE, m.on_fire());
    set(Ent::TAME, m.tame());
    set(Ent::PERSISTENT, m.persistent);
    set(Ent::SMELTS_LOOT, smelts_loot(&m.equipment[slot::MAINHAND]));
    set(Ent::SPRINTING, m.sprinting);
    set(Ent::CROUCHING, m.crouching);
    set(Ent::NOT_TARGETABLE, m.is_invulnerable());
    set(Ent::IN_LOVE, m.in_love > 0);
    set(Ent::PANICKING, m.ai.goals.running::<mob::goals::basic::Panic>() || m.ai.mind.has(mob::brain::Mem::IsPanicking));
    set(Ent::SITTING, m.in_sitting_pose());
    set(Ent::SLEEPING, mob::sleep::sleeping(m));
    set(Ent::CAT_RELAXED, m.ty == mob::types_gen::id::CAT && (m.data.bool(mob::types_gen::meta::CAT_IS_LYING) || m.data.bool(mob::types_gen::meta::CAT_RELAX_STATE_ONE)));
    set(Ent::SILENT, m.silent);
    set(Ent::RIDDEN, !m.passengers.is_empty());
    if m.t.is_a(mob::types_gen::base::ABSTRACTHORSE) {
        set(Ent::CAN_PARENT, mob::kinds::horse::can_parent(m));
        set(Ent::BRED, mob::kinds::horse::bred(m));
    }
    set(Ent::SOLID, m.solid);
    set(Ent::CHARGED, m.ty == mob::types_gen::id::CREEPER && m.data.bool(mob::types_gen::meta::CREEPER_IS_POWERED));
    set(Ent::SCARED, m.ty == mob::types_gen::id::ARMADILLO && m.data.int(mob::types_gen::meta::ARMADILLO_ARMADILLO_STATE) != 0);
    set(Ent::COLD, m.ty == mob::types_gen::id::STRIDER && mob::kinds::strider::is_suffocating(m));
    set(Ent::NO_AI, m.no_ai);
    set(Ent::IN_RAID, mob::kinds::raider::in_raid(m));
    set(Ent::RAID_RECRUIT, !mob::kinds::raider::in_raid(m) && mob::kinds::raider::may_join_raids(m));
    set(Ent::BLUE_WOOL, m.ty == mob::types_gen::id::SHEEP && mob::kinds::animal::sheep_color(m) == 11);
    set(Ent::ILLAGER_OWNED, mob::kinds::vex::owned_by_illager(m));
    set(Ent::NOT_HUNTABLE, m.ty == mob::types_gen::id::HOGLIN && !mob::kinds::hoglin::can_be_hunted(m));
    set(Ent::HURT_RECENTLY, m.ai.mind.has(mob::brain::Mem::HurtBy));
    set(Ent::HUNTED_RECENTLY, m.ai.mind.has(mob::brain::Mem::HuntedRecently));
    if let mob::kinds::Kind::Fish(f) = &m.kind {
        set(Ent::FOLLOWS_SCHOOL, f.leader.is_some());
        set(Ent::LEADS_SCHOOL, mob::kinds::fish::can_be_followed(m.ty, f));
    }
    flags |= m.b.scene_flags(m);
    let id = |s: usize| m.equipment[s].id;
    use mob::slot;
    Ent {
        id: m.id,
        uuid: m.uuid,
        ty: m.ty,
        own: m.own.map(|o| o.id.as_str()),
        player: false,
        pos: m.pos,
        vel: m.vel,
        bb: m.bb(),
        eye_height: m.eye_height(),
        yaw: m.yaw,
        head_yaw: m.head_yaw,
        pitch: m.pitch,
        flags,
        health: m.health,
        max_health: m.max_health(),
        hands: [id(slot::MAINHAND), id(slot::OFFHAND)],
        armor: [slot::FEET, slot::LEGS, slot::CHEST, slot::HEAD].map(|s| m.equipment[s].acts_as()),
        // A vex's summoner counts as its owner for ally checks (it is not tamed).
        owner: m.owner.or_else(|| mob::kinds::vex::owner_uuid(m)),
        target: m.target,
        looting: m.equipment[slot::MAINHAND].enchantment_level("looting") as u8,
        team: m.team.clone(),
        hurt_by: m.last_hurt_by_mob.map(|id| (id, m.last_hurt_by_mob_time as u64)),
        hurt_mob: m.last_hurt_mob.map(|id| (id, m.last_hurt_mob_time as u64)),
        vehicle: m.vehicle,
        turn: super::sections::turn(&m.listed, m.pos),
        effects: m.effects.iter().fold(0, |a, e| a | 1 << e.id),
        hides: crate::game::item_ways::hides([slot::MAINHAND, slot::OFFHAND, slot::FEET, slot::LEGS, slot::CHEST, slot::HEAD].map(|s| &m.equipment[s])),
    }
}

/// A mob that /summon makes from `saved` at `pos`.
fn summoned(m: &mut Mob, saved: &crate::nbt::Compound, pos: [f64; 3]) {
    m.pos = pos;
    m.old_pos = pos;
    // `snapTo` on something that hangs: it takes the block that holds the spot.
    mob::decor::moved_to(m);
    if saved.get("UUID").is_none() {
        m.uuid = crate::game::ids::new_uuid();
    }
    m.spawn_reason = SpawnReason::Command;
}

/// A player as mobs see it.
pub(super) fn player_ent(p: &Player, now: u64) -> Ent {
    let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
    let mut flags = Ent::LIVING;
    if p.alive() {
        flags |= Ent::ALIVE | Ent::PUSHABLE;
    }
    if p.sleep.bed.is_some() {
        flags |= Ent::SLEEPING;
    }
    if p.gamemode == 1 {
        flags |= Ent::CREATIVE;
    }
    // (Mobs leave alone whom a plugin hides from them, as they do spectators.)
    if !p.draws_mobs() {
        flags |= Ent::SPECTATOR;
    }
    if p.gamemode == 2 || p.gamemode == 3 {
        flags |= Ent::NO_BUILD;
    }
    if p.on_ground() {
        flags |= Ent::ON_GROUND;
    }
    if p.sprinting {
        flags |= Ent::SPRINTING;
    }
    if p.env.sneaking {
        flags |= Ent::CROUCHING;
    }
    if p.is_flying() {
        flags |= Ent::FLYING;
    }
    if p.stance.swimming {
        flags |= Ent::SWIMMING;
    }
    if p.env.in_water {
        flags |= Ent::IN_WATER;
    }
    if p.env.in_powder_snow {
        flags |= Ent::IN_POWDER_SNOW;
    }
    if p.effect(crate::game::effect::INVISIBILITY).is_some() {
        flags |= Ent::INVISIBLE;
    }
    // getLastDamageSource(100), unless the damage is no_wolf_retaliation.
    if p.last_damage.is_some_and(|(k, t)| now.saturating_sub(t) <= 100 && !k.no_wolf_retaliation()) {
        flags |= Ent::RETALIATES;
    }
    let held = p.inv.held();
    if smelts_loot(held) {
        flags |= Ent::SMELTS_LOOT;
    }
    Ent {
        id: p.snap.id,
        uuid: p.snap.uuid,
        ty: mob::types_gen::id::PLAYER,
        own: None,
        player: true,
        pos,
        vel: [0.0; 3],
        bb: p.bb(),
        eye_height: p.eye_height(),
        yaw: p.snap.pos.yaw,
        head_yaw: p.snap.pos.yaw,
        pitch: p.snap.pos.pitch,
        flags,
        health: p.health,
        max_health: p.attr(super::attribute::MAX_HEALTH) as f32,
        hands: [held.id, p.inv.slots[inventory::OFFHAND].id],
        armor: [inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD].map(|s| p.inv.slots[s].acts_as()),
        owner: None,
        target: None,
        looting: held.enchantment_level("looting") as u8,
        team: p.team.clone(),
        hurt_by: p.hurt_by.map(|by| (by.id, by.at)),
        hurt_mob: p.hurt_mob,
        vehicle: p.vehicle,
        turn: super::sections::turn(&p.listed, pos),
        effects: p.effects.iter().fold(0, |a, e| a | 1 << e.id),
        hides: crate::game::item_ways::hides([p.inv.selected, inventory::OFFHAND, inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD].map(|s| &p.inv.slots[s])),
    }
}

impl Sim {
    pub(super) fn mob_env(&self) -> Env {
        let now = self.now();
        Env {
            tick: self.world.game_time(),
            day_time: self.time.day_time_in(self.dim()),
            difficulty: match self.s.difficulty {
                0 => Difficulty::Peaceful,
                1 => Difficulty::Easy,
                2 => Difficulty::Normal,
                _ => Difficulty::Hard,
            },
            mob_griefing: self.rules.bool("mob_griefing"),
            raining: self.is_raining(),
            thundering: self.is_thundering(),
            skies: self.time.skies.of(self.dim()).filter(|_| self.dim().has_weather()).cloned(),
            sky_darken: self.sky_darken(),
            fast_lava: now.everywhere(Attr::FAST_LAVA).as_bool(),
            max_cramming: self.rules.int("max_entity_cramming"),
            mob_drops: self.rules.bool("mob_drops"),
            entity_drops: self.rules.bool("entity_drops"),
            tnt_explodes: self.rules.bool("tnt_explodes"),
            universal_anger: self.rules.bool("universal_anger"),
            forgive_dead_players: self.rules.bool("forgive_dead_players"),
            // ServerLevel.isSpawningMonsters.
            spawn_monsters: self.rules.bool("spawn_mobs") && self.rules.bool("spawn_monsters"),
            dim: Dim::of(self.dim()),
            sea_level: self.world.sea_level(),
            fight: self.fight_info(),
            // (What throws or kills it is no less for the simulation to ask about.)
            ask_damage: [Ev::EntityDamage, Ev::Dying, Ev::Knockback].iter().any(|e| self.plugins.wants(*e)),
            ask_dying: self.plugins.wants(Ev::Dying),
            ask_targets: self.plugins.wants(Ev::Target),
            ask_teleports: self.plugins.wants(Ev::MobTeleport),
            ask_barters: self.plugins.wants(Ev::Barter),
            ask_splits: self.plugins.wants(Ev::Split),
            ask_jobs: self.plugins.wants(Ev::VillagerJob),
            tell_paths: self.paths_are_watched(),
            tell_blocks: self.passes_are_watched(),
            now,
        }
    }

    /// An item that falls from a mob (`spawnAtLocation`).
    pub(super) fn mob_drops(&mut self, pos: [f64; 3], stack: ItemStack, vel: Option<[f64; 3]>) {
        if !stack.is_empty() && !self.mob_drop_waits(pos, &stack, false) {
            let vel = vel.unwrap_or_else(|| [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1]);
            self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
        }
    }

    /// Put a new mob into the world. Players in range see it at the end of the tick.
    pub(super) fn add_mob(&mut self, mut m: Mob) -> i32 {
        // A jockey chosen in finalizeSpawn: vanilla adds a new mount before its rider.
        let (mut rider, mut second) = (None, None);
        let mount = match m.rare_mut().and_then(|r| r.jockey.take()) {
            Some(mob::Jockey::Ride(v)) => Some(v),
            Some(mob::Jockey::RideNew(v)) => Some(self.add_mob(*v)),
            Some(mob::Jockey::Share(v, r)) => {
                second = Some(r);
                Some(self.add_mob(*v))
            }
            Some(mob::Jockey::Carry(r)) => {
                rider = Some(r);
                None
            }
            None => None,
        };
        if m.id == 0 || self.mobs.list.contains_key(&m.id) {
            m.id = self.alloc_id();
        }
        if m.ty == mob::types_gen::id::ENDER_DRAGON || mob::decor::moving::parts(&m) + mob::body::parts(&m) > 0 {
            // Clients know it by several numbers in a row.
            self.reach(None);
        }
        if m.ty == mob::types_gen::id::ENDER_DRAGON {
            // Clients number the dragon's eight body parts after its own id: keep those
            // ids free (ids only ever count up, so a fresh id has free ones after it).
            if m.id.wrapping_add(1) != self.next_id {
                m.id = self.alloc_id();
            }
            for _ in 0..mob::dragon::part::COUNT {
                self.alloc_id();
            }
        }
        let (blocks, bones) = (mob::decor::moving::parts(&m), mob::body::parts(&m));
        if blocks + bones > 0 {
            // A structure's blocks and a shape's bones are numbered after it on clients: the
            // same goes for them.
            if m.id.wrapping_add(1) != self.next_id {
                m.id = self.alloc_id();
            }
            for _ in 0..blocks + bones {
                self.alloc_id();
            }
            if blocks > 0 {
                self.mobs.moving.insert(m.id, (m.id + 1..m.id + 1 + blocks).collect());
            } else {
                self.mobs.bodies.insert(m.id, bones);
            }
        }
        mob::kinds::shulker::placed(&mut m);
        self.anger_is_back(&mut m);
        mob::decor::display::settle_look(&mut m);
        if mob::sleep::sleeping(&m) {
            mob::sleep::face(&mut m, &Region::new(&self.world));
        }
        mob::body::show_bedrock(&mut m);
        m.tracker = track::Tracker::start(&m);
        // Teams list entities by UUID (vanilla looks them up on the scoreboard), so a mob
        // loaded from disk or from data rejoins its team.
        let team: Option<Arc<str>> = if self.no_teams() { None } else { self.teams().team_with(&super::commands::Holder::Entity(m.uuid)).map(|t| Arc::from(t.name.as_str())) };
        if m.team != team {
            m.team = team;
        }
        m.shed();
        let id = m.id;
        if m.b.vibration_user().is_some() {
            self.register_listening_mob(id);
        }
        if mob::vehicle::minecart::is_minecart(m.ty) {
            self.mobs.carts.insert(id);
        }
        let frame = mob::decor::is_frame(m.ty);
        let text = m.ty == mob::types_gen::id::TEXT_DISPLAY;
        self.mobs.list.insert(id, Box::new(m));
        if frame {
            self.index_frame(id);
        }
        if text {
            self.resolve_display_text(id);
        }
        if let Some(v) = mount {
            // `setChickenJockey(true)` then `startRiding(chicken, false, false)`.
            if let Some(c) = self.mobs.list.get_mut(&v) {
                mob::kinds::animal::set_chicken_jockey(c, true);
            }
            self.start_riding(id, v, false);
            if let Some(r) = second {
                let r = self.add_mob(*r);
                self.start_riding(r, v, false);
            }
        }
        if let Some(r) = rider {
            // A rider chosen in finalizeSpawn (spider jockeys): `addFreshEntityWithPassengers`
            // adds it after its mount.
            let r = self.add_mob(*r);
            self.start_riding(r, id, false);
        }
        self.raider_entered(id);
        self.boss_entered(id);
        self.plugin_mob_spawn(id);
        self.plugin_launch(id);
        id
    }

    /// `InfestedBlock.spawnAfterBreak`: a silverfish crawls out of an infested block broken
    /// with drops (by a player, a mob or an explosion), unless the tool has Silk Touch.
    pub(super) fn infested_broken(&mut self, p: [i32; 3], state: u16, tool: Option<&ItemStack>) {
        if !mob::kinds::silverfish::is_infested(state) || !self.rules.bool("block_drops") {
            return;
        }
        if tool.is_some_and(|t| t.enchanted_with("prevents_infested_spawns")) {
            return;
        }
        let m = Mob::new(mob::types_gen::id::SILVERFISH, 0, [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], SpawnReason::Triggered);
        let id = self.add_mob(m);
        // `spawnAnim`: a puff of smoke, once players see it.
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.tracker.early.push(MobUpdate::Event { id, event: 20 });
        }
    }

    /// A new mob of a type at a position, set up as vanilla's `EntityType.spawn` does
    /// (random facing, `finalizeSpawn`). Returns its id.
    pub(crate) fn spawn_mob(&mut self, ty: u16, pos: [f64; 3], reason: SpawnReason, yaw: Option<f32>) -> i32 {
        self.spawn_mob_of(ty, None, pos, reason, yaw)
    }

    /// The same for a mob that may be one of a plugin's own.
    pub(crate) fn spawn_mob_of(&mut self, ty: u16, own: Option<&'static OwnMob>, pos: [f64; 3], reason: SpawnReason, yaw: Option<f32>) -> i32 {
        self.spawn_mob_with((ty, own), pos, reason, yaw, |m| m)
    }

    /// The same with a last step before the mob is in the world (`PostSpawnProcessor`: what
    /// the item it comes from gives it).
    pub(super) fn spawn_mob_with(&mut self, (ty, own): (u16, Option<&'static OwnMob>), pos: [f64; 3], reason: SpawnReason, yaw: Option<f32>, last: impl FnOnce(Mob) -> Mob) -> i32 {
        let id = self.alloc_id();
        let mut m = Mob::new_of(ty, own, id, pos, reason);
        if let Some(y) = yaw {
            m.yaw = mob::wrap_degrees(y);
            m.head_yaw = m.yaw;
            m.body_yaw = m.yaw;
        }
        self.finish_spawn(m, reason, last)
    }

    /// `finalizeSpawn` for a mob as it comes from its constructor, then `last`, then the world.
    fn finish_spawn(&mut self, mut m: Mob, reason: SpawnReason, last: impl FnOnce(Mob) -> Mob) -> i32 {
        // EntityType.spawn: only a Mob gets finalizeSpawn (markers, display entities and the
        // like have no mob data to set up, and look at nobody).
        if !m.t.is_a(mob::types_gen::base::MOB) {
            self.mobs.list.settle();
            return self.add_mob(last(m));
        }
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        mob::own::finalize_spawn(&mut m, &mut env.cx(&region, &scene, &mut out), &mut mob::spawn::Group::default());
        m = last(m);
        if matches!(reason, SpawnReason::SpawnItemUse | SpawnReason::Dispenser) {
            mob::tick::play_ambient_sound(&mut m, &mut env.cx(&region, &scene, &mut out));
        }
        let id = self.add_mob(m);
        drop(scene);
        self.run_mob_actions(&env, &region, out);
        id
    }

    /// An entity a structure or feature made comes into the world, a mob with what every new
    /// one gets if its maker said so (`FINALIZE`). Its riders are as they were saved.
    /// `dice`: the land's random as the mob before this one left it, and where it began.
    pub(crate) fn add_generated(&mut self, c: &crate::nbt::Compound, dice: &mut LandDice) -> Option<i32> {
        if c.get(FINALIZE).is_none() || super::entity_save::kind_of(c).is_some() {
            return self.load_tree(c, 0, None, &mut |m, _| m.spawn_reason = SpawnReason::Structure);
        }
        if let Some(Tag::LongArray(from)) = c.get(FINALIZE)
            && *from != dice.from
        {
            *dice = LandDice { from: from.clone(), now: Random::resumed(from).map(Box::new) };
        }
        let id = self.alloc_id();
        let mut m = mob::save::load(c, id)?;
        m.spawn_reason = SpawnReason::Structure;
        m.rng.land = dice.now.take();
        let id = self.finish_spawn(m, SpawnReason::Structure, |mut m| {
            dice.now = m.rng.land.take();
            m
        });
        self.load_riders(id, c, 0, None, &mut |m, _| m.spawn_reason = SpawnReason::Structure);
        Some(id)
    }

    /// The same for an entity that comes with new land (see `save::read_back`).
    pub(crate) fn add_with_land(&mut self, c: &crate::nbt::Compound, dice: &mut LandDice) -> Option<i32> {
        let id = self.add_generated(c, dice)?;
        if let Some(m) = self.mobs.list.get_mut(&id) {
            mob::save::read_back(m);
        }
        Some(id)
    }

    /// `/summon`: a mob of a type by name ("pig" or "minecraft:pig") or a plugin's own
    /// ("gems:ruby_knight") at a position.
    pub(crate) fn summon(&mut self, name: &str, pos: [f64; 3]) -> Option<i32> {
        let (ty, own) = mob::own::named(name)?;
        if !mob::types::get(ty).has(mob::MobType::SUMMON) {
            return None;
        }
        Some(self.spawn_mob_of(ty, own, pos, SpawnReason::Command, None))
    }

    pub(super) fn mob_store(&mut self) -> &mob::store::Store {
        self.mobs.store_of(&self.world)
    }

    /// Whether the entities of a chunk of the active level are in the world. They come a few ticks
    /// after its blocks.
    pub(super) fn entities_loaded(&self, chunk: (i32, i32)) -> bool {
        self.mobs.entities_loaded(chunk)
    }

    /// Bring saved entities in around players and put away those far from everyone
    /// (vanilla: entities are there in every full chunk, two further out than what ticks or is
    /// shown. Those out there stand still, but they are seen, and they count when new ones want
    /// to come. Past the furthest that animals and monsters are seen Flint leaves them on the disk).
    fn update_entity_chunks(&mut self, env: &Env) {
        self.take_in_entities(env);
        if self.tick % 5 == 0 || std::mem::take(&mut self.mobs.look_now) {
            self.ask_for_entities();
        }
    }

    /// Those of land that was there before the first tick come at its end, so that they have their first turn in the
    /// second one.
    pub(super) fn entities_of_the_start(&mut self) {
        self.ask_for_entities();
        self.mob_store().wait_read();
        let env = self.mob_env();
        self.take_in_entities(&env);
    }

    /// The entities that were read since the last time come into the world.
    fn take_in_entities(&mut self, env: &Env) {
        let loaded = self.mobs.store.as_ref().map_or_else(Vec::new, |s| s.take_loaded(|c| self.world.is_ours(ChunkPos { x: c.0, z: c.1 })));
        // For plugins (`on-chunk-load`, `on-chunk-unload`).
        let mut came: Vec<(i32, i32, bool)> = Vec::new();
        for l in loaded {
            if self.mobs.chunks.get(&(l.cx, l.cz)) != Some(&Saved::Loading) {
                continue; // let go of while it was being read
            }
            // Points of interest first, so the mobs coming in find their claims.
            let world = self.world.clone();
            let pos = ChunkPos { x: l.cx, z: l.cz };
            if world.with_loaded_chunk(pos, |c| self.mobs.poi.load_column(l.cx, l.cz, l.poi.as_ref(), Some(c))).is_none() {
                self.mobs.poi.load_column(l.cx, l.cz, l.poi.as_ref(), None);
            }
            let mut had = !l.entities.is_empty();
            let list = l.entities;
            // Entities world generation placed (end crystals, structure mobs), once; a fresh
            // chunk also gets vanilla's chunk generation animals.
            let generated = self.world.take_generated_entities(ChunkPos { x: l.cx, z: l.cz });
            let fresh = generated.is_some();
            let generated = generated.unwrap_or_default();
            had |= !generated.is_empty();
            self.mobs.chunks.insert((l.cx, l.cz), Saved::Loaded { had });
            if fresh {
                self.spawn_for_chunk_generation(env, l.cx, l.cz);
            }
            let (saved, mut dice) = (list.len(), LandDice::default());
            for (i, c) in list.into_iter().chain(generated).enumerate() {
                // With whatever rides it (`Passengers`).
                let new = if i < saved { self.load_with_passengers(&c) } else { self.add_with_land(&c, &mut dice) };
                if new.is_none()
                    && let Some(n) = c.str("id")
                {
                    log::debug!("not loading entity {n} in chunk {} {}", l.cx, l.cz);
                }
            }
            came.push((l.cx, l.cz, fresh));
        }
        if !came.is_empty() {
            // (The block entities there have their turns from now on.)
            self.tickers.more_there = true;
            self.plugin_chunks(came, Vec::new());
        }
    }

    /// Have those of chunks near players read, and put away those far from everyone.
    fn ask_for_entities(&mut self) {
        let mut gone: Vec<(i32, i32)> = Vec::new();
        const SEEN: i32 = 10;
        let reach = self.s.simulation_distance.max(self.view_in(&self.world).min(SEEN)) + 2;
        let centers: Vec<(i32, i32)> = self.players.values().map(|p| p.chunk()).collect();
        // Chunks tickets hold (/forceload, portals, ender pearls) keep their entities in the
        // world.
        let mut forced: Vec<(i32, i32)> = self.forced.held().collect();
        // The dragon fight's arena keeps its entities loaded like a forced area.
        let arena = super::dragon_fight::ARENA_RADIUS;
        if self.arena_active() {
            for z in -arena..=arena {
                for x in -arena..=arena {
                    if !self.mobs.chunks.contains_key(&(x, z)) {
                        forced.push((x, z));
                    }
                }
            }
        }
        let arena_on = self.arena_active();
        let held: HashSet<(i32, i32)> = forced.iter().copied().collect();
        let around = ChunkSet::around(centers.iter().copied(), reach + 1);
        let near = |c: (i32, i32)| around.contains(c) || held.contains(&c) || (arena_on && c.0.abs() <= arena && c.1.abs() <= arena);
        // Load.
        let mut want = Vec::new();
        for &c in &forced {
            if !self.mobs.chunks.contains_key(&c) && self.world.is_loaded(ChunkPos { x: c.0, z: c.1 }) {
                want.push(c);
            }
        }
        let new = ChunkSet::around(centers.iter().copied(), reach);
        want.extend(new.iter().filter(|&c| !self.mobs.chunks.contains_key(&c) && self.world.is_loaded(ChunkPos { x: c.0, z: c.1 })));
        // A mob that walked into a chunk whose entities are not in the world brings them in,
        // so the chunk is saved whole later.
        let mobs = &self.mobs.list;
        for c in mobs.busy().filter(|(_, m)| !m.removed).map(|(_, m)| chunk_at(m.pos)).chain(mobs.rest.chunks()) {
            if !self.mobs.chunks.contains_key(&c) && near(c) {
                want.push(c);
            }
        }
        for c in self.entities.busy().map(|(_, e)| e.chunk()).chain(self.entities.rest.chunks()) {
            if !self.mobs.chunks.contains_key(&c) && near(c) {
                want.push(c);
            }
        }
        for c in want {
            if self.mobs.chunks.contains_key(&c) {
                continue;
            }
            self.mobs.chunks.insert(c, Saved::Loading);
            self.mob_store().read(c.0, c.1);
        }
        // Unload.
        // (In order of place: everybody is told of it.)
        let mut far: Vec<((i32, i32), Saved)> = self.mobs.chunks.iter().filter(|(c, _)| !near(**c)).map(|(c, s)| (*c, *s)).collect();
        far.sort_unstable_by_key(|f| f.0);
        let mut by_chunk: BTreeMap<(i32, i32), Vec<i32>> = BTreeMap::new();
        let mobs = &self.mobs.list;
        for (id, c) in mobs.busy().filter(|(_, m)| !m.removed).map(|(id, m)| (id, chunk_at(m.pos))) {
            if !near(c) {
                by_chunk.entry(c).or_default().push(id);
            }
        }
        if mobs.rest.chunks().any(|c| !near(c)) {
            for m in mobs.rest.asleep().filter(|m| !near(m.chunk)) {
                by_chunk.entry(m.chunk).or_default().push(m.id);
            }
        }
        let lights = &self.entities;
        for (id, c) in lights.busy().map(|(id, e)| (id, e.chunk())) {
            if !near(c) {
                by_chunk.entry(c).or_default().push(id);
            }
        }
        if lights.rest.chunks().any(|c| !near(c)) {
            for m in lights.rest.asleep().filter(|m| !near(m.chunk)) {
                by_chunk.entry(m.chunk).or_default().push(m.id);
            }
        }
        by_chunk.values_mut().for_each(|ids| ids.sort_unstable());
        for (c, state) in far {
            self.mobs.chunks.remove(&c);
            if let Some(poi) = self.mobs.poi.unload_column(c.0, c.1) {
                self.mob_store().write_poi(c.0, c.1, poi);
            }
            if let Saved::Loaded { had } = state {
                gone.push(c);
                let ids = by_chunk.remove(&c).unwrap_or_default();
                if had || !ids.is_empty() {
                    let list = self.put_away(&ids);
                    self.mob_store().write(c.0, c.1, list);
                }
            }
        }
        // Mobs far away in chunks whose entities were never loaded.
        for (c, ids) in by_chunk {
            let list = self.put_away(&ids);
            if !list.is_empty() {
                self.mob_store().append(c.0, c.1, list);
            }
        }
        if !gone.is_empty() {
            self.plugin_chunks(Vec::new(), gone);
        }
    }

    /// `Entity.checkDespawn` for the mobs that do not tick: `ServerLevel.tick` asks everybody who is within the
    /// view of a player, however short the simulation distance is, and once more those a player has just gone
    /// away from (a chunk is let go of only after that). So monsters do not wait where somebody teleported away.
    fn idle_mobs_despawn(&mut self, env: &Env) {
        const EVERY: u64 = 5; // as often as chunks are let go of
        if self.tick % EVERY != 0 {
            return;
        }
        let now = self.kept_going();
        let spectators = self.rules.bool("spectators_generate_chunks");
        let there = self.players.iter().filter(|(_, p)| p.keeps_going(spectators)).map(|(id, p)| (*id, p.chunk())).collect();
        let before = std::mem::replace(&mut self.mobs.watched_from, there);
        // (Who went to another world was taken out at once, with the chunks.)
        let here = self.dim();
        let before: Vec<_> = before.into_iter().filter(|(id, _)| self.players.get_near(id).is_some_and(|p| p.snap.dim == here)).map(|(_, c)| c).collect();
        if self.players.is_empty() {
            return;
        }
        let (ticks, view) = (self.s.simulation_distance, self.view_in(&self.world).max(self.s.simulation_distance));
        let held: HashSet<(i32, i32)> = self.forced.held().collect();
        let arena = self.arena_active();
        let away = |from: &[(i32, i32)], c: (i32, i32)| from.iter().map(|p| (p.0 - c.0).abs().max((p.1 - c.1).abs())).min().unwrap_or(i32::MAX);
        // How often a mob in a chunk is asked now.
        let asked = |c: (i32, i32)| match away(&now, c) {
            d if d <= ticks || held.contains(&c) || arena && c.0.abs().max(c.1.abs()) <= super::dragon_fight::ARENA_RADIUS => 0,
            d if d <= view => EVERY,
            _ => (away(&before, c) <= view) as u64,
        };
        let mut known: rustc_hash::FxHashMap<(i32, i32), u64> = Default::default();
        let idle: Vec<(i32, u64)> = (self.mobs.list.busy())
            .filter(|(_, m)| !m.removed && (!m.persistent || env.difficulty == mob::Difficulty::Peaceful) && m.t.is_a(mob::types_gen::base::MOB))
            .map(|(id, m)| (id, *known.entry(chunk_at(m.pos)).or_insert_with_key(|c| asked(*c))))
            .filter(|(_, times)| *times > 0)
            .collect();
        if idle.is_empty() {
            return;
        }
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        for &(id, times) in &idle {
            let m = self.mobs.list.get_mut(&id).unwrap();
            for _ in 0..times {
                if !m.removed {
                    mob::tick::check_despawn(m, &mut env.cx(&region, &scene, &mut out));
                }
            }
        }
        drop(scene);
        for (id, _) in idle {
            self.riders_off_the_gone(id);
        }
        self.run_mob_actions(env, &region, out);
    }

    /// The chunks whose entities are here.
    pub(super) fn entity_chunks(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.mobs.chunks.keys().copied()
    }

    /// Another machine gets this land: its entities are written down and go, whoever is near.
    pub(super) fn entities_go(&mut self, of: impl Fn((i32, i32)) -> bool) {
        let mut by_chunk: BTreeMap<(i32, i32), Vec<i32>> = BTreeMap::new();
        for (id, c) in self.mobs.list.iter().filter(|(_, m)| !m.removed).map(|(id, m)| (*id, chunk_at(m.pos))).chain(self.entities.iter().map(|(id, e)| (*id, e.chunk()))) {
            if of(c) {
                by_chunk.entry(c).or_default().push(id);
            }
        }
        by_chunk.values_mut().for_each(|ids| ids.sort_unstable());
        let mut there: Vec<((i32, i32), Saved)> = self.mobs.chunks.iter().filter(|(c, _)| of(**c)).map(|(c, s)| (*c, *s)).collect();
        there.sort_unstable_by_key(|f| f.0);
        for (c, state) in there {
            self.mobs.chunks.remove(&c);
            if let Some(poi) = self.mobs.poi.unload_column(c.0, c.1) {
                self.mob_store().write_poi(c.0, c.1, poi);
            }
            if let Saved::Loaded { had } = state {
                let ids = by_chunk.remove(&c).unwrap_or_default();
                if had || !ids.is_empty() {
                    let list = self.put_away(&ids);
                    self.mob_store().write(c.0, c.1, list);
                }
            }
        }
        for (c, ids) in by_chunk {
            let list = self.put_away(&ids);
            if !list.is_empty() {
                self.mob_store().append(c.0, c.1, list);
            }
        }
        self.mob_store().flush();
    }

    /// Save entities and take them out of the world (players stop seeing them).
    /// A mob goes with its passengers (saved under it); a passenger goes with its vehicle, so
    /// it stays while the vehicle does.
    fn put_away(&mut self, ids: &[i32]) -> Vec<crate::nbt::Compound> {
        let mut out = Vec::new();
        for id in ids {
            let Some(m) = self.mobs.list.get(id) else { continue };
            if m.removed || !self.saves_as_root(*id) {
                continue;
            }
            if m.unsaved {
                // (What rides it is kept all the same.)
                out.extend(self.riders(*id).iter().filter_map(|&p| self.save_with_passengers(p)));
            } else if m.t.has(mob::MobType::SAVE)
                && let Some(c) = self.save_with_passengers(*id)
            {
                out.push(c);
            }
            self.remove_with_passengers(*id);
        }
        self.put_simple_away(ids, &mut out);
        out
    }

    /// Write the entities of every chunk whose entities are in the world (periodic saves and
    /// /save-all), then wait for the disk. `shutdown` also writes those standing in chunks
    /// still being read, adding them to what the file holds, and takes them out of the world
    /// so a second shutdown save does not write them twice.
    pub(super) fn save_mobs(&mut self, shutdown: bool) {
        let left = self.write_mobs(shutdown);
        if !left.is_empty() && !shutdown {
            // They stand in land that has only just come: its own are read first (vanilla's `saveAll` waits for
            // them as well).
            for (c, _) in left {
                if !self.mobs.chunks.contains_key(&c) {
                    self.mobs.chunks.insert(c, Saved::Loading);
                    self.mob_store().read(c.0, c.1);
                }
            }
            self.mob_store().wait_read();
            let env = self.mob_env();
            self.take_in_entities(&env);
            let _ = self.write_mobs(false);
        }
        if let Some(s) = &self.mobs.store {
            s.flush();
        }
    }

    /// `save_mobs` of the running game, which waits for no disk.
    pub(super) fn save_mobs_soon(&mut self) {
        let _ = self.write_mobs(false);
        if let Some(s) = &self.mobs.store {
            s.flush_soon();
        }
    }

    /// `save_mobs`, without waiting for the disk. Returns those that are not saved, since they
    /// stand in chunks still being read.
    pub(super) fn write_mobs(&mut self, shutdown: bool) -> Vec<((i32, i32), Vec<crate::nbt::Compound>)> {
        self.save_trader_data();
        self.save_raids();
        self.save_shades();
        if self.mobs.chunks.is_empty() && self.mobs.list.is_empty() && self.entities.is_empty() {
            return Vec::new();
        }
        let mut by_chunk: HashMap<(i32, i32), Vec<crate::nbt::Compound>> = HashMap::new();
        let mut roots: HashMap<(i32, i32), Vec<i32>> = HashMap::new();
        for m in self.mobs.list.values() {
            // Stacks are saved from the bottom mob, with their passengers. (Who is dying goes on dying when it is
            // read back.)
            if m.removed || m.unsaved || !m.t.has(mob::MobType::SAVE) || !self.saves_as_root(m.id) {
                continue;
            }
            let c = ((m.pos[0].floor() as i32) >> 4, (m.pos[2].floor() as i32) >> 4);
            if let Some(tag) = self.save_with_passengers(m.id) {
                by_chunk.entry(c).or_default().push(tag);
                roots.entry(c).or_default().push(m.id);
            }
        }
        let mut simple: Vec<(i32, (i32, i32))> = self.entities.iter().map(|(&id, e)| (id, e.chunk())).collect();
        simple.sort_unstable_by_key(|s| s.0);
        for (id, c) in simple {
            // (Saved with its mount.)
            if self.unsaved(id) || self.mobs.stacked.contains(&id) && !self.saves_as_root(id) {
                continue;
            }
            if let Some(tag) = self.simple_nbt(id) {
                by_chunk.entry(c).or_default().push(tag);
                roots.entry(c).or_default().push(id);
            }
        }
        let chunks: Vec<((i32, i32), Saved)> = self.mobs.chunks.iter().map(|(c, s)| (*c, *s)).collect();
        for (c, state) in chunks {
            if let Saved::Loaded { had } = state {
                let list = by_chunk.remove(&c).unwrap_or_default();
                if had || !list.is_empty() {
                    self.mobs.chunks.insert(c, Saved::Loaded { had: !list.is_empty() });
                    self.mob_store().write(c.0, c.1, list);
                }
            }
        }
        for (c, poi) in self.mobs.poi.take_dirty() {
            self.mob_store().write_poi(c.0, c.1, poi);
        }
        if shutdown && !by_chunk.is_empty() {
            let mut left: Vec<(i32, i32)> = by_chunk.keys().copied().collect();
            left.sort_unstable();
            for c in &left {
                for id in roots.remove(c).unwrap_or_default() {
                    self.remove_with_passengers(id);
                }
            }
            for (c, list) in by_chunk.drain() {
                self.mob_store().append(c.0, c.1, list);
            }
        }
        let mut rest: Vec<_> = by_chunk.into_iter().collect();
        rest.sort_unstable_by_key(|r| r.0);
        rest
    }

    /// Hurt a mob from outside a mob tick (/damage, /kill): vanilla `hurtServer` with its
    /// death, drops and sounds. Returns whether it took the damage.
    pub(super) fn hurt_mob(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>) -> bool {
        self.hurt_mob_with(id, amount, attacker.map_or(mob::Damage::of(kind), |a| mob::Damage::by(kind, a)))
    }

    /// The same, for damage that comes from somewhere else than the attacker's hand.
    pub(super) fn hurt_mob_with(&mut self, id: i32, amount: f32, d: mob::Damage) -> bool {
        let outer = self.harm_begins(id, &d);
        let hurt = self.hurt_mob_now(id, amount, d);
        self.blow_ends(outer);
        hurt
    }

    fn hurt_mob_now(&mut self, id: i32, amount: f32, d: mob::Damage) -> bool {
        let mob::Damage { kind, attacker, .. } = d;
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { return false };
        if m.ty == mob::types_gen::id::SHULKER_BULLET && kind != DamageKind::Kill {
            return self.bullet_hurt(id);
        }
        self.reach_doer(attacker);
        let Some(amount) = self.plugin_entity_damage(id, amount, kind, attacker) else { return false };
        if self.breaking_denied_at(id, attacker) {
            return false;
        }
        self.spines(id, &d);
        // `Entity.kill` of one that does nothing else then (markers, displays): packs do it all the time.
        if kind == DamageKind::Kill
            && let Some(m) = self.mobs.list.get_mut(&id).filter(|m| mob::decor::display::is_inert(m.ty, m.t.base))
        {
            m.removed = true;
            let at = m.pos;
            self.riders_off_the_gone(id);
            self.game_event(GameEvent::EntityDie, at, GameCtx::by(id));
            return true;
        }
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let guard = self.fx_guard(id, &d);
        let by = self.doer_from_afar(attacker);
        let d = mob::Damage { breach: d.breach.max(self.breach_of(d.direct)), ..d };
        let hurt = {
            let Some(m) = self.mobs.list.get_mut(&id) else { return false };
            let mut cx = env.cx(&region, &scene, &mut out);
            cx.ask_damage = false; // asked above
            (cx.guard, cx.by) = (guard, by);
            combat::hurt(m, &mut cx, d, amount)
        };
        drop(scene);
        self.riders_off_the_gone(id);
        self.run_mob_actions(&env, &region, out);
        hurt
    }

    /// A mob's full saved form (/data get entity, `nbt=` selectors).
    pub(crate) fn mob_nbt(&self, id: i32) -> Option<crate::nbt::Compound> {
        self.save_with_passengers(id)
    }

    /// `EntityReference.readWithOldOwnerConversion`: the owner of an animal may be given by name.
    /// Its data with the UUID instead, if it is.
    pub(super) fn with_owner(&mut self, c: &crate::nbt::Compound) -> Option<crate::nbt::Compound> {
        let name = c.str("Owner")?;
        let (ty, _) = mob::own::named(c.str("id")?)?;
        let t = mob::types::get(ty);
        if !t.is_a(mob::types_gen::base::TAMABLEANIMAL) && !t.is_a(mob::types_gen::base::ABSTRACTHORSE) {
            return None;
        }
        let owner = if (1..=16).contains(&name.encode_utf16().count()) { self.cmd.admin.profile_of(name)?.0 } else { crate::command::reader::java_uuid(name)? };
        let mut c = c.clone();
        c.insert("Owner", mob::save::uuid_tag(owner));
        Some(c)
    }

    /// Replace a mob's state with a saved form (/data merge entity: the caller merges into
    /// `mob_nbt` and hands the result back). The mob keeps its id and UUID (vanilla
    /// `EntityDataAccessor.setData`).
    pub(crate) fn load_mob_nbt(&mut self, id: i32, c: &crate::nbt::Compound) -> bool {
        self.mobs.list.wake(id);
        let Some(old) = self.mobs.list.get(&id) else { return false };
        let uuid = old.uuid;
        let mut c = c.clone();
        c.insert("id", crate::nbt::Tag::String(format!("minecraft:{}", old.t.name)));
        // Nor does it become another plugin's (`mob::own`).
        match old.own {
            Some(own) => c.insert(mob::own::KEY, crate::nbt::Tag::String(own.id.clone())),
            None if old.missing_own.is_none() => _ = c.remove(mob::own::KEY),
            None => {}
        }
        mob::save::keep_unread(old, &mut c);
        // `Entity.load` ignores Passengers: who rides what stays as it is.
        c.remove("Passengers");
        let c = self.with_owner(&c).unwrap_or(c);
        let Some(old) = self.mobs.list.get(&id) else { return false };
        let Some(mut m) = mob::save::load_over(&c, old) else { return false };
        m.uuid = uuid;
        (m.vehicle, m.passengers, m.controller, m.controlled_by_mob, m.boarding_cooldown) =
            (old.vehicle, old.passengers.clone(), old.controller, old.controlled_by_mob, old.boarding_cooldown);
        mob::decor::carry_over(old, &mut m);
        mob::kinds::carry_over(old, &mut m);
        // Whoever looks into it sees what is in it now.
        m.gear_version = m.gear_version.wrapping_add(mob::gear::version(old)).wrapping_add(1);
        if let (Some(was), Some(chest)) = (mob::vehicle::chest(old), mob::vehicle::chest_mut(&mut m)) {
            chest.version = chest.version.wrapping_add(was.version);
        }
        m.removed = old.removed;
        m.fitted = old.fitted;
        let held = old.leash.and_then(|l| l.holder());
        // Displays stay shown and hear only what changed (their changes are animated).
        let inert = mob::decor::display::is_inert(old.ty, old.t.base);
        if inert {
            mob::decor::display::carry_over(old, &mut m);
        } else if let Some(old) = self.mobs.list.remove(&id) {
            mob::save::carry_on(*old, &mut m);
        }
        if m.fitted != [0.0; 2] {
            m.refit(&Region::new(&self.world));
        }
        if m.t.is_a(mob::types_gen::base::NEUTRALMOB) {
            m.target = None;
            self.anger_is_back(&mut m);
        }
        let (ty, removed) = (m.ty, m.removed);
        let freed = held.filter(|_| m.leash.is_none());
        let sleeper = m.age > 0 && mob::sleep::sleeping(&m);
        self.mobs.list.insert(id, Box::new(m));
        if removed {
            // Killed just now: only the commands that go on as it still see it.
            return true;
        }
        if let Some(holder) = freed {
            self.leash_freed(holder);
        }
        if sleeper {
            self.sleeper_read(id);
        }
        self.boss_named(id);
        self.raider_entered(id);
        if inert {
            self.resolve_display_text(id);
        }
        if mob::decor::is_frame(ty) {
            self.with_mob(id, mob::decor::data_read);
        } else if ty == mob::types_gen::id::ZOMBIE_VILLAGER {
            self.with_mob(id, mob::kinds::zombie_villager::data_read);
        }
        self.offers_read(id);
        true
    }

    /// /summon with NBT: the type by name at a position, with the given saved data (vanilla
    /// summons with empty data run `finalizeSpawn`, those with data do not).
    pub(crate) fn summon_nbt(&mut self, name: &str, pos: [f64; 3], nbt: &crate::nbt::Compound) -> Option<i32> {
        let (ty, own) = mob::own::named(name)?;
        let t = mob::types::get(ty);
        if !t.has(mob::MobType::SUMMON) {
            return None;
        }
        if nbt.0.is_empty() {
            if own.is_some() {
                return self.summon(name, pos);
            }
            // This one is read from data as well, which says no more than its type: what is on by
            // itself is off (such a villager picks nothing up, an elder guardian may despawn, a
            // cart is not in its first tick, a cloud has the colour of no potion).
            let mut c = crate::nbt::Compound::new();
            c.insert("id", crate::nbt::Tag::String(format!("minecraft:{}", t.name)));
            let id = self.alloc_id();
            let mut m = mob::save::load(&c, id)?;
            summoned(&mut m, &c, pos);
            return Some(self.finish_spawn(m, SpawnReason::Command, |m| m));
        }
        // What a plugin gives every new one of its mobs, and over it what is asked for here.
        let mut c = own.map_or_else(Default::default, |o| o.data.clone());
        crate::game::spawner::merge(&mut c, nbt);
        c.insert("id", crate::nbt::Tag::String(own.map_or_else(|| format!("minecraft:{}", mob::types::get(ty).name), |o| o.id.clone())));
        // `loadEntityRecursive`: every mob of the stack is read where its data says (at the
        // origin if it says nothing, which is where such a turtle then has its home), and all of
        // it starts at the summon position. The passengers are then put on their seats.
        self.load_tree(&c, 0, Some(pos), &mut |m, saved| summoned(m, saved, pos))
    }

    /// Something from data at `pos`, with what rides it.
    pub(super) fn summon_with_riders(&mut self, c: &crate::nbt::Compound, pos: [f64; 3]) -> Option<i32> {
        self.load_tree(c, 0, Some(pos), &mut |m, saved| summoned(m, saved, pos))
    }

    /// The `Passengers` in the data of an item, orb, falling block or TNT that was summoned.
    pub(super) fn summon_riders(&mut self, id: i32, c: &crate::nbt::Compound, pos: [f64; 3]) {
        self.load_riders(id, c, 0, Some(pos), &mut |m, saved| summoned(m, saved, pos));
    }

    /// Run something against one mob with a mob context, then apply what it did (the
    /// projectile code hurts and nudges mobs this way). None if the mob is gone.
    pub(super) fn with_mob<R>(&mut self, id: i32, f: impl FnOnce(&mut Mob, &mut Cx) -> R) -> Option<R> {
        if !self.mobs.list.get(&id).is_some_and(|m| !m.removed) {
            return None;
        }
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let r = {
            let m = self.mobs.list.get_mut(&id).unwrap();
            let mut cx = env.cx(&region, &scene, &mut out);
            f(m, &mut cx)
        };
        drop(scene);
        self.riders_off_the_gone(id);
        self.run_mob_actions(&env, &region, out);
        Some(r)
    }

    /// The same for a blow of `attacker`, who may be in another dimension.
    pub(super) fn with_mob_by<R>(&mut self, id: i32, attacker: Option<i32>, f: impl FnOnce(&mut Mob, &mut Cx) -> R) -> Option<R> {
        self.reach_doer(attacker);
        let by = self.doer_from_afar(attacker);
        self.with_mob(id, |m, cx| {
            cx.by = by;
            f(m, cx)
        })
    }

    /// `NeutralMob.readPersistentAngerSaveData`, once the world is there: the mob goes for whom its data
    /// says it is angry at. (Vanilla's also walk towards where players in other dimensions are.)
    fn anger_is_back(&self, m: &mut Mob) {
        mob::save::anger_from_now(m, self.world.game_time() as i64);
        if let Some(u) = m.angry_at.filter(|_| m.target.is_none()) {
            let player = self.players.values().find(|p| p.snap.uuid == u && !p.body_gone()).map(|p| p.snap.id);
            m.target = player.or_else(|| self.mobs.list.by_uuid(u).filter(|o| self.mob(*o).is_some()));
        }
    }

    /// Whoever does something here from another dimension, for `Cx::by`.
    fn doer_from_afar(&self, id: Option<i32>) -> Option<Box<Ent>> {
        let p = self.players.get(&id?).filter(|p| p.snap.dim != self.players.dim)?;
        Some(Box::new(player_ent(p, self.world.game_time())))
    }

    /// See the active level as its mobs do, and change nothing of it.
    pub(super) fn looking_on<R>(&mut self, f: impl FnOnce(&Cx) -> R) -> R {
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        f(&env.cx(&region, &scene, &mut Vec::new()))
    }

    /// The part of `entities_come_and_go` for a level that has stopped ticking: mobs away from every
    /// player and ticket are saved with their chunks and leave the world.
    pub(super) fn put_mobs_away(&mut self) {
        let env = self.mob_env();
        self.update_entity_chunks(&env);
        self.track_mobs();
    }

    /// The level's entities tick (`ServerLevel.tick`): those whose chunks come and go, new ones,
    /// and then everybody's turn (`turns.rs`).
    pub(super) fn tick_level_entities(&mut self) {
        self.entities_come_and_go();
        self.entities_have_their_turns(super::turns::Who::All);
        self.after_the_turns();
    }

    fn entities_come_and_go(&mut self) {
        let env = self.mob_env();
        self.idle_mobs_despawn(&env);
        self.update_entity_chunks(&env);
        self.think_on();
        self.count_inhabited(env.tick);
        self.tick_spawning(&env);
        self.think_on();
        self.tick_phantom_spawner(&env);
        if !self.mobs.no_visitors {
            self.tick_patrol_spawner(&env);
            self.tick_cat_spawner(&env);
            self.tick_village_siege(&env);
            self.tick_trader_spawner();
        }
        self.eject_from_removed();
        self.steerers_look();
    }

    /// What of the entities goes on while the game is frozen: chunks bring theirs and take them
    /// along (`PersistentEntitySectionManager.tick`), and what carries a player moves.
    pub(super) fn tick_frozen_entities(&mut self) {
        let env = self.mob_env();
        self.update_entity_chunks(&env);
        self.eject_from_removed();
        self.steerers_look();
        self.entities_have_their_turns(super::turns::Who::Carrying);
    }

    fn steerers_look(&mut self) {
        // (Only who has to wait is touched: the picture of the others stays as it is.)
        let waiting: Vec<i32> = self.players.values().filter(|p| p.boarding_cooldown > 0).map(|p| p.snap.id).collect();
        for id in waiting {
            if let Some(p) = self.players.get_mut(&id) {
                p.boarding_cooldown -= 1;
            }
        }
        // A saddle put on or taken off, a stick in the hand: who steers may change any time.
        let ridden: Vec<i32> = self.players.values().filter_map(|p| p.vehicle).collect();
        for v in ridden {
            self.update_controller(v);
        }
    }

    fn after_the_turns(&mut self) {
        if self.tick % 10 == 0 {
            self.note_framed_maps();
        }
        self.structures_tick();
        self.seats_tick();
        self.gone_mobs_go();
    }

    /// (Tests may tick the mobs apart from dropped items and the like. Those that run only this
    /// get what comes after it, too.)
    #[cfg(test)]
    pub(super) fn tick_mobs(&mut self) {
        self.entities_come_and_go();
        self.entities_have_their_turns(super::turns::Who::Mobs);
        if !self.turns_due {
            self.projectile_pickups(None);
            self.players_meet_others();
        }
        self.after_the_turns();
        self.track_mobs();
    }

    /// Where entities tick now.
    pub(super) fn awake(&self) -> Awake {
        let rules = AwakeRules {
            world: (!self.land.all_wait()).then(|| self.world.clone()),
            dist: self.s.simulation_distance,
            near: self.kept_going(),
            held: self.forced.whose_entities_tick().collect(),
            arena: self.arena_active(),
        };
        Awake { rules, known: Default::default(), last: std::cell::Cell::new(((i32::MIN, i32::MIN), false)) }
    }

    /// `passenger.startRiding(vehicle, force)` for an `Action::Mount`.
    fn mount(&mut self, passenger: i32, vehicle: i32, force: bool) {
        // Two boats may both have seen it standing there: the first one has it.
        let boat = self.mobs.list.get(&vehicle).is_some_and(|v| mob::vehicle::boat::is_boat(v.ty));
        if !boat || self.players.contains_key(&passenger) || self.vehicle_of(passenger).is_none() {
            // `AbstractHorse.doPlayerRide`: who clicked it looks where it does, also if they may not get on.
            if let Some(v) = self.mobs.list.get(&vehicle).filter(|v| v.t.is_a(mob::types_gen::base::ABSTRACTHORSE))
                && let Some(p) = self.players.get_mut(&passenger).filter(|p| p.snap.edition == Edition::Java)
            {
                (p.snap.pos.yaw, p.snap.pos.pitch) = (v.yaw, v.pitch);
            }
            self.start_riding(passenger, vehicle, force);
        }
    }

    /// Apply what mobs did. Actions that hurt or change other mobs may lead to more.
    /// `Mob.pickUpItem` for an `Action::PickUp`: the mob is asked again (another mob may
    /// have taken the item first this tick), then takes what it wants from the stack.
    fn mob_pick_up(&mut self, id: i32, item: i32, env: &Env, region: &Region, more: &mut Vec<Action>) {
        self.mob_picks_up(id, item, env, region, more, false);
    }

    /// `asked`: plugins have nothing against it.
    fn mob_picks_up(&mut self, id: i32, item: i32, env: &Env, region: &Region, more: &mut Vec<Action>, asked: bool) {
        // `Raider.pickUpItem`: the banner a raid wave lost.
        if self.entities.get(&item).is_some_and(|e| matches!(&e.body, Body::Item { pickup_delay, .. } if *pickup_delay <= 0))
            && self.mobs.list.get(&id).is_some_and(|m| m.can_pick_up_loot)
            && self.take_raid_banner(id, item, env, region, more)
        {
            return;
        }
        let scene = self.scene_now();
        let Some(e) = self.entities.get_mut(&item) else { return };
        let Body::Item { stack, pickup_delay } = &mut e.body else { return };
        if *pickup_delay > 0 || stack.is_empty() {
            return;
        }
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        if m.removed || !m.alive() || !m.b.can_pick_up_loot(m) {
            return;
        }
        let mut cx = env.cx(region, &scene, more);
        let b = m.b;
        if !b.wants_to_pick_up(m, &cx, stack) {
            return;
        }
        if !asked && self.plugins.wants(Ev::MobPickup) {
            // (It is looked at anew: a plugin may have done something to either.)
            return if self.plugin_mob_pickup(id, item) { self.mob_picks_up(id, item, env, region, more, true) };
        }
        let before = stack.clone();
        // Those that take things in their own way tell of it before they hold them.
        let empty_handed = (e.more.as_ref().is_some_and(|m| m.thrower.is_some()) && takes_its_own_way(m.ty)).then(|| m.equipment.clone());
        b.pick_up_item(m, &mut cx, stack);
        let taken = before.count.saturating_sub(stack.count);
        if taken == 0 {
            return;
        }
        if let Some(t) = e.more.as_ref().and_then(|m| m.thrower) {
            let swap = |s: &mut Sim, gear| s.mobs.list.get_mut(&id).map(|m| std::mem::replace(&mut m.equipment, gear));
            let now = empty_handed.and_then(|gear| swap(self, gear));
            self.thrown_item_taken(id, t, &before);
            if let Some(gear) = now {
                swap(self, gear);
            }
        }
        // `LivingEntity.take`: the item flies to the mob on every client.
        self.broadcast(Event::TakeItem { collector: id, item, count: taken, orb: None });
        match self.entities.get_mut(&item) {
            Some(e) if matches!(&e.body, Body::Item { stack, .. } if !stack.is_empty()) => {
                let snap = e.changed(item);
                self.broadcast(Event::EntityChanged { now: snap, was: None });
            }
            _ => {
                self.remove_light(item);
                self.broadcast(Event::EntitiesRemoved(vec![item]));
            }
        }
    }

    /// `PiglinAi.angerNearbyPiglins`: a player who breaks a block piglins guard, or opens a
    /// chest, barrel, shulker box, ender chest or chest vehicle, angers the idle piglins
    /// within 16 blocks (when opening, only those that see the player).
    pub(super) fn anger_nearby_piglins(&mut self, player: i32, only_if_seen: bool) {
        let Some(p) = self.players.get(&player) else { return };
        let pe = player_ent(p, self.world.game_time());
        let area = pe.bb.inflate(16.0, 16.0, 16.0);
        if !self.mobs.list.any_near(&area, |m| m.ty == mob::types_gen::id::PIGLIN) {
            return;
        }
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        self.anger_piglins_around(&env, &scene, &region, &pe, only_if_seen, &mut out);
        drop(scene);
        self.run_mob_actions(&env, &region, out);
    }

    /// The piglins (not brutes) whose box meets the player's grown by 16 blocks, each through `piglin::angered_by`; what they tell others goes to `out`.
    fn anger_piglins_around(&mut self, env: &Env, scene: &Scene, region: &Region, pe: &Ent, only_if_seen: bool, out: &mut Vec<Action>) {
        let area = pe.bb.inflate(16.0, 16.0, 16.0);
        let piglins: Vec<i32> = self.mobs.list.near(&area).into_iter().filter(|m| m.ty == mob::types_gen::id::PIGLIN && m.alive()).map(|m| m.id).collect();
        for id in piglins {
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
            let mut cx = env.cx(region, scene, out);
            mob::kinds::piglin::angered_by(m, &mut cx, pe, only_if_seen);
        }
    }

    pub(super) fn run_mob_actions(&mut self, env: &Env, region: &Region, actions: Vec<Action>) {
        if actions.is_empty() {
            return;
        }
        let mut queue: VecDeque<Action> = actions.into();
        let mut updates: Vec<MobUpdate> = Vec::new();
        let mut budget = 10_000;
        while let Some(a) = queue.pop_front() {
            budget -= 1;
            if budget == 0 {
                break;
            }
            let mut more = Vec::new();
            match a {
                Action::Bite { fangs, pos, target, owner } => {
                    self.reach_player(owner);
                    let afar = self.doer_from_afar(self.body_by_uuid(owner));
                    let scene = self.scene_now();
                    let by = afar.as_deref().or_else(|| scene.by_uuid(owner)).filter(|by| by.living());
                    let bite = scene.get(target).and_then(|t| mob::fangs::bite(fangs, pos, t, by));
                    bite.into_iter().for_each(|a| queue.push_front(a));
                }
                Action::Hurt { target, amount, damage, knockback, event_only, on_hit } => {
                    let source = damage.attacker;
                    self.reach_doer(source);
                    let mut hit = false;
                    let outer = if event_only { None } else { Some(self.harm_begins(target, &damage)) };
                    let packs = crate::game::enchant_fx::any();
                    let (amount, knockback) = match source.filter(|_| packs && on_hit.weapon) {
                        Some(id) => self.fx_mob_blow(id, target, &damage, amount, knockback),
                        None => (amount, knockback),
                    };
                    // What plugins make of a mob's damage (None: cancelled); a player's is
                    // asked about in `hurt`.
                    let is_mob = !event_only && self.mobs.list.contains_key(&target);
                    let asked = if is_mob { self.plugin_entity_damage(target, amount, damage.kind, damage.attacker) } else { Some(amount) };
                    let guard = if is_mob { self.fx_guard(target, &damage) } else { None };
                    let by = if is_mob { self.doer_from_afar(damage.attacker) } else { None };
                    let damage = mob::Damage { breach: damage.breach.max(self.breach_of(damage.direct)), ..damage };
                    if is_mob && asked.is_some() {
                        self.spines(target, &damage);
                    }
                    if event_only {
                        let (at, deadly) = self.mobs.list.get(&target).map_or((None, false), |m| (Some(m.pos), m.t.is_a(mob::types_gen::base::LIVINGENTITY) && m.health <= 0.0 && (damage.kind.bypasses_invulnerability() || combat::totem(m).is_none())));
                        updates.push(MobUpdate::Damage { id: target, kind: damage.kind, attacker: super::shield::cause(damage.kind, damage.attacker, damage.direct), direct: damage.direct, pos: damage.pos, at, deadly });
                    } else if self.breaking_denied_at(target, damage.attacker) {
                        // A cushion its attacker may not break here.
                    } else if self.mobs.list.contains_key(&target) {
                        let scene = self.scene_now();
                        let m = self.mobs.list.get_mut(&target).expect("it is there");
                        let mut cx = env.cx(region, &scene, &mut more);
                        cx.ask_damage = false; // asked above
                        (cx.guard, cx.by) = (guard, by);
                        let hurt = if on_hit.late { combat::hurt_late } else { combat::hurt };
                        if let Some(amount) = asked && hurt(m, &mut cx, damage, amount) {
                            hit = true;
                            if let Some((s, x, z)) = knockback {
                                let blow = combat::Blow::of(&cx, source, amount, true);
                                combat::knockback(m, s, x, z, blow);
                            }
                        }
                        self.riders_off_the_gone(target);
                    } else if self.players.contains_key(&target) {
                        // (`DamageSource.getSourcePosition`: where whatever hit is.)
                        let by_hand = damage.direct == damage.attacker;
                        let pos = damage.pos.or_else(|| if by_hand { None } else { self.entity_pos(damage.direct?) });
                        self.eng.damage_from = pos.map(|pos| super::shield::DamageFrom { shot: damage.direct.filter(|_| !by_hand), ..super::shield::DamageFrom::at(pos, damage.attacker.filter(|_| by_hand)) });
                        if self.hurt(target, amount, damage.kind, damage.attacker, 0.0) {
                            hit = true;
                            if let Some((s, x, z)) = knockback {
                                self.knock_player(target, s, x, z);
                            }
                        }
                    }
                    // Post-attack effects of a landed hit (fire aspect, burning zombies, husks).
                    if hit {
                        if on_hit.ignite > 0 {
                            more.push(Action::Ignite { target, ticks: on_hit.ignite, lit: Some(Lit::by(FireCause::Blow, source)) });
                        }
                        if let Some(effect) = on_hit.effect {
                            more.push(Action::AddEffect { target, effect, source });
                        }
                        if let Some(h) = on_hit.sound {
                            more.push(Action::Sound { java: h.java, bedrock: h.bedrock, pos: h.pos, volume: h.volume, pitch: h.pitch, source: h.source, mob: h.mob, block: 0 });
                        }
                        if let Some((event, value)) = on_hit.tell {
                            more.push(Action::ToPlayer { player: target, event, value });
                        }
                        if on_hit.stinger {
                            self.add_stinger(target);
                        }
                        if let (Some(f), Some(id)) = (on_hit.attacker, source) {
                            more.push(Action::Tell { id, about: target, f });
                        }
                        if let Some(t) = on_hit.throw {
                            self.throw_target(target, t);
                        }
                        if let Some(v) = on_hit.push {
                            self.push_target(target, v);
                        }
                    }
                    if let Some(outer) = outer {
                        self.blow_ends(outer);
                    }
                    if packs {
                        if hit && (on_hit.weapon || matches!(damage.kind, DamageKind::MobAttack | DamageKind::MobAttackNoAggro | DamageKind::Sting | DamageKind::Spear)) {
                            self.post_attack(target, &damage, None);
                        }
                        if let Some(id) = source.filter(|_| on_hit.weapon) {
                            self.post_piercing(id);
                        }
                        region.forget();
                    }
                }
                Action::LastBreath { id, damage, full } => self.mob_is_dying(id, damage, full),
                Action::Arrived { id, place, there } => self.plugin_arrived(id, place, there),
                Action::Teleported(gone) => self.mob_teleported(*gone, &mut more),
                Action::TakesJob { id, job } => self.villager_job(id, job),
                Action::Barters { id, paid, items } => self.plugin_barter(id, &paid, items),
                Action::Splits { from, count, team, young } => self.plugin_split(from, count, team, young),
                Action::SpearCharge { id } => self.mob_spear_charge(id),
                Action::RamKnockback { id, target, amount, power, direction } => {
                    let blow = self.scene_now().get(id).map(|e| combat::Blow::by(e, amount, false));
                    self.ram_knockback(id, target, blow, amount, power, direction);
                }
                Action::AddEffect { target, effect, source } => {
                    if self.mobs.list.contains_key(&target) {
                        self.mob_takes_effect(target, effect, source);
                    } else if self.players.contains_key(&target) {
                        self.add_effect_from(target, effect, source);
                    }
                }
                Action::Spawn(s) => {
                    let id = self.add_mob(*s.0);
                    self.mob_shot_fx(id);
                }
                Action::SpawnInTeam { team, mob } => {
                    self.join_team(&mob.0.uuid.to_string(), &team);
                    self.add_mob(*mob.0);
                }
                Action::Wololo { id } => self.wololo(id),
                Action::Creaking { id, ask } => self.creaking_asks(id, ask),
                Action::Darkness { pos, radius, team } => self.darkness_around(pos, radius, team.as_deref()),
                Action::LidPush { by, area, step } => self.push_by_lid(by, &area, step),
                Action::ChargedKill { creeper, pos, items } => {
                    let fresh = self.mobs.list.get_mut(&creeper).and_then(|c| match &mut c.kind {
                        mob::kinds::Kind::Creeper { dropped_skulls, .. } if !*dropped_skulls => {
                            *dropped_skulls = true;
                            Some(())
                        }
                        _ => None,
                    });
                    if fresh.is_some() {
                        for stack in items {
                            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
                            self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
                        }
                    }
                }
                Action::Roll(r) => {
                    let got = self.mob_loot(&r);
                    let scene = self.scene_now();
                    if let Some(m) = self.mobs.list.get_mut(&r.id) {
                        (r.then.0)(m, &mut env.cx(region, &scene, &mut more), got);
                    }
                    if self.plugins.dying.is_some() {
                        // (It dies: this belongs to what it drops.)
                        more.retain(|a| !matches!(a, Action::DropItem { pos, stack, vel: None } if self.mob_drop_waits(*pos, stack, false)));
                    }
                }
                Action::DropItem { pos, stack, vel } => self.mob_drops(pos, stack, vel),
                Action::EffectsEnd(who, effects) => self.effects_end(who, &effects),
                Action::Infested(l) => self.infested_out(l.into_iter().map(|m| *m.0).collect()),
                Action::DropLasting { pos, stack } => {
                    if !self.mob_drop_waits(pos, &stack, true) {
                        self.drop_from_mob(pos, stack, true);
                    }
                }
                Action::Dying { id } => self.mob_dying(id),
                Action::PopResource { pos: [x, y, z], stack } => self.pop_resource(x, y, z, stack),
                Action::AllayDrop { player, pos, stack } => self.adv_block_used(player, super::commands::triggers::kind::ALLAY_DROP_ITEM_ON_BLOCK, pos, &stack),
                Action::EnterHive { bee, pos } => self.bee_enters_hive(bee, pos),
                Action::BeeGrow { bee, pos } => self.bee_grows(bee, pos),
                Action::PickBerries { pos, by } => self.pick_glow_berries(pos, by),
                Action::TossItem { pos, stack, vel, delay, by } => {
                    let item = self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: delay as i16 });
                    if let Some(e) = self.entities.get_mut(&item) {
                        e.more_mut().thrower = Some(by);
                    }
                }
                Action::Harmed { id, damage, dealt, taken } => self.adv_mob_hurt(id, &damage, dealt, taken),
                Action::Struck { id, damage } => {
                    self.struck(id, &damage);
                    if crate::game::enchant_fx::any() {
                        region.forget();
                    }
                }
                Action::Xp { pos, amount } => self.award_xp(pos, amount),
                // Game events (gameevent.rs): what sculk and wardens hear.
                Action::GameEvent { event, pos, by, state } => self.game_event(event, pos, super::gameevent::GameCtx { source: by, state }),
                Action::StepOn { pos, by } => {
                    let state = self.world.get_block(pos[0], pos[1], pos[2]);
                    self.sculk_step_on(pos, state, by);
                    self.brittle_ice_step(pos, by);
                }
                Action::Died { id, pos, xp, drop } => {
                    let killer = self.mobs.list.get(&id).and_then(|m| m.last_damage).and_then(|d| d.attacker);
                    let xp = killer.map_or(xp, |k| self.fx_mob_xp(k, id, xp));
                    let (xp, drop) = self.mob_died_dropping(id, pos, xp, drop);
                    self.entity_died(id, pos, xp, drop)
                }
                Action::Damaged { id, damage, amount, fall, in_water } => self.record_mob_damage(id, damage, amount, fall, in_water),
                Action::Stat { player, stat, n } => self.award_stat(player, stat, n),
                Action::SetBlock { pos: [x, y, z], state } => {
                    self.set_block(x, y, z, state, true);
                    region.invalidate(x, z);
                }
                Action::DestroyBlock { pos: [x, y, z], drop, by } => {
                    let noted = self.noted_as_mob(by);
                    self.destroy_block_world([x, y, z], drop, 512);
                    self.noted_back(noted);
                    region.invalidate(x, z);
                }
                Action::Sound { java, bedrock, pos, volume, pitch, source, mob, block } => match mob {
                    Some((ty, baby)) => {
                        self.broadcast(Event::MobSound { java, bedrock, pos, volume, pitch, source, entity: mob::types::get(ty).bedrock, baby, block })
                    }
                    // (A data pack's own sound, by its full name.)
                    None if java.contains(':') => {
                        let sound = crate::game::enchant_fx::Heard { id: java.to_string(), range: crate::game::enchant_fx::sound_range(java) };
                        self.fx_sound(&sound, source, pos, volume, pitch)
                    }
                    // (Java players have a volume slider for each source; by its name alone this
                    // one would be another's, such as a pillager's crossbow a player's.)
                    None if !java.is_empty() && crate::java::conn::sound_source(java) != source as i32 => {
                        self.broadcast_only(Some(Edition::Java), Event::MobSound { java, bedrock: "", pos, volume, pitch, source, entity: "", baby: false, block: 0 });
                        if !bedrock.is_empty() {
                            self.broadcast_only(Some(Edition::Bedrock), Event::Sound { java, bedrock, pos, volume, pitch });
                        }
                    }
                    None => self.broadcast(Event::Sound { java, bedrock, pos, volume, pitch }),
                },
                Action::Decor(note) => self.decor_note(note),
                Action::Leash(note) => self.leash_note(note),
                Action::LevelEvent { pos: [x, y, z], java, bedrock, data } => self.broadcast(Event::LevelEvent { x, y, z, java, bedrock, data }),
                Action::GlobalEvent { pos, java, bedrock } => self.global_level_event(java, pos, 0, bedrock),
                Action::Remove(id) => {
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        m.removed = true;
                    } else if self.remove_light(id).is_some() {
                        self.broadcast(Event::EntitiesRemoved(vec![id]));
                    }
                }
                Action::Drank { id, milk } => updates.push(MobUpdate::Drank { id, milk }),
                Action::BedrockAttack { id } => updates.push(MobUpdate::BedrockAttack { id }),
                Action::Fed { id, item, grows } => updates.push(MobUpdate::Fed { id, item, grows }),
                Action::TeleportTrail { from, to } => self.teleport_trail(from, to),
                Action::ActorEvent { id, event, data } => updates.push(MobUpdate::BedrockEvent { id, event, data }),
                Action::Hearts { id } => updates.push(MobUpdate::Hearts { id }),
                Action::GoesOut { pos, width, height } => self.goes_out(pos, width, height),
                Action::BedrockEvent { pos, id, data } => self.broadcast_near(pos, 64.0, Event::BedrockLevelEvent { pos: pos.map(|c| c as f32), id, data }),
                Action::Shrugged { id, kind } => updates.push(MobUpdate::Shrugged { id, kind }),
                Action::ActorSound { id, name } => {
                    if let Some(m) = self.mobs.list.get(&id) {
                        self.broadcast(Event::ActorSound { id, pos: m.pos, name, entity: m.t.bedrock });
                    }
                }
                Action::Overlay { player, text } => {
                    if let Some(p) = self.players.get(&player) {
                        p.send(Event::Message { text: Arc::new(crate::text::Text::tr(text, vec![])), overlay: true });
                    }
                }
                Action::PrimeIfPowered { id } => self.prime_cube_if_powered(id),
                Action::ExplodeTnt { pos, power, fire, griefing, by } => {
                    let how = if griefing { super::explosion::Interaction::Tnt } else { super::explosion::Interaction::None };
                    self.explode(pos, power, fire, how, Some(by), Some(by));
                }
                Action::EntityEvent { id, event } => {
                    if event == 4
                        && let Some(m) = self.mobs.list.get_mut(&id)
                    {
                        // (Golems, ravagers, hoglins... strike by this one.)
                        mob::body::swung(m);
                    }
                    if event == 3 {
                        // The death animation: plugins hear of a mob's death here.
                        self.plugin_entity_death(id);
                    }
                    let crumbles = event == 3 && self.mobs.list.get(&id).is_some_and(|m| m.b.crumbles(m));
                    updates.push(if crumbles { MobUpdate::JavaEvent { id, event } } else { MobUpdate::Event { id, event } })
                }
                Action::Swing { id, offhand, motion } => {
                    if let Some(m) = self.mobs.list.get_mut(&id)
                        && m.swings(motion)
                    {
                        mob::body::swung(m);
                        updates.push(MobUpdate::Swing { id, offhand, motion });
                    }
                }
                Action::Alert { id, target } => {
                    let scene = self.scene_now();
                    if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| m.target.is_none()) {
                        let fit = scene.get(target).is_some_and(|t| mob::goals::may_attack(m, env.difficulty, t));
                        m.set_target(fit.then_some(target));
                    }
                }
                Action::SetTarget { id, target } => {
                    let scene = self.scene_now();
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        let fit = target.filter(|&t| scene.get(t).is_some_and(|t| mob::goals::may_attack(m, env.difficulty, t)));
                        m.set_target(fit);
                    }
                }
                Action::Aggressive { id } => {
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        m.set_aggressive(true);
                    }
                }
                Action::PatrolTarget { id, pos } => {
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        mob::kinds::raider::set_patrol_target(m, pos);
                    }
                }
                Action::RefreshUniversalAnger { id } => {
                    let scene = self.scene_now();
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        if m.t.is_a(mob::types_gen::base::NEUTRALMOB) {
                            let mut cx = env.cx(region, &scene, &mut more);
                            mob::kinds::tame::forget_target_and_refresh_anger(m, &mut cx);
                        }
                    }
                }
                Action::Remember { id, mem, val, ttl } => {
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        match (val, ttl) {
                            (Some(v), Some(ttl)) => m.ai.mind.set_for(mem, v, ttl),
                            (Some(v), None) => m.ai.mind.set(mem, v),
                            (None, _) => m.ai.mind.erase(mem),
                        }
                    }
                }
                Action::TakePoi { id, pos, test, arg, mem, event } => {
                    if self.mobs.poi.kind_at(pos).is_some_and(|k| test(k, arg)) && self.mobs.poi.acquire(pos) {
                        let dim: std::sync::Arc<str> = self.dim().key().into();
                        if let Some(m) = self.mobs.list.get_mut(&id) {
                            m.ai.mind.set(mem, mob::brain::Val::Global(dim, pos));
                        }
                        if let Some(event) = event {
                            more.push(Action::EntityEvent { id, event });
                        }
                    }
                }
                Action::ReleasePoi { dim, pos, test, arg } => {
                    let poi = crate::world::dim::Dim::from_key(&dim).and_then(|d| self.poi_of(d));
                    if let Some(poi) = poi.filter(|p| p.kind_at(pos).is_some_and(|k| test(k, arg))) {
                        poi.release(pos);
                    }
                }
                Action::Tell { id, about, f } => {
                    let scene = self.scene_now();
                    if let Some(m) = self.mobs.list.get_mut(&id) {
                        let mut cx = env.cx(region, &scene, &mut more);
                        f(m, &mut cx, about);
                    }
                }
                Action::PickUp { id, item } => self.mob_pick_up(id, item, env, region, &mut more),
                // `ObtainRaidLeaderBannerGoal` calls `pickUpItem` itself: no loot rule.
                Action::TakeRaidBanner { id, item } => {
                    self.take_raid_banner(id, item, env, region, &mut more);
                }
                a @ (Action::JoinRaid { .. } | Action::RaiderDied { .. } | Action::RaiderHurt { .. }) => self.raid_action(a),
                Action::RingBell { pos, by } => self.mob_ring_bell(pos, by),
                Action::Door { id, pos, open, unless_used } => {
                    // `areOtherMobsComingThroughDoor`: one of its own type within two blocks
                    // of the door whose path leads through it.
                    let used = unless_used && {
                        let ty = self.mobs.list.get(&id).map(|m| m.ty);
                        let centre = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
                        let area = Aabb { min: [centre[0] - 2.0, centre[1] - 2.0, centre[2] - 2.0], max: [centre[0] + 2.0, centre[1] + 2.0, centre[2] + 2.0] };
                        self.mobs.list.near(&area).into_iter().any(|e| {
                            let d: f64 = (0..3).map(|i| (e.pos[i] - centre[i]).powi(2)).sum();
                            e.id != id && Some(e.ty) == ty && d < 4.0 && mob::brain::tasks::coming_through_door(e, pos)
                        })
                    };
                    if !used && self.mob_door(id, pos, open) {
                        region.invalidate(pos[0], pos[2]);
                    }
                }
                Action::SetBlockClients { pos: [x, y, z], state } => {
                    self.set_block(x, y, z, state, false);
                    region.invalidate(x, z);
                }
                Action::PlaceSnow { pos, by } => {
                    use crate::data::blocks::{flag, registry};
                    let Some(snow) = registry().block("snow").map(|b| b.default) else { continue };
                    if registry().info(self.bs(pos)).has(flag::AIR) && self.snow_survives(pos) {
                        self.set_block(pos[0], pos[1], pos[2], snow, true);
                        region.invalidate(pos[0], pos[2]);
                        let ctx = super::gameevent::GameCtx { source: Some(by), state: Some(snow) };
                        self.game_event_at(crate::game::gameevent::GameEvent::BlockPlace, pos, ctx);
                    }
                }
                Action::BreakEffect { pos: [x, y, z], state } => self.broadcast(Event::BlockBroken { by: 0, x, y, z, state }),
                Action::Gossip { id, with } => {
                    let scene = self.scene_now();
                    if let Some(mut a) = self.mobs.list.remove(&id) {
                        let mut told = false;
                        if let Some(b) = self.mobs.list.get_mut(&with) {
                            let mut cx = env.cx(region, &scene, &mut more);
                            told = mob::kinds::villager::gossip(&mut a, b, &mut cx);
                        }
                        self.mobs.list.insert(id, a);
                        if told {
                            self.spawn_golem_if_needed(id, 5);
                        }
                    }
                }
                Action::SummonGolem { villager, needed } => self.spawn_golem_if_needed(villager, needed),
                Action::VillagerBirth { id, partner, bed, ty, pos } => self.villager_birth(id, partner, bed, ty, pos, &mut more),
                Action::Breed { id, partner } => {
                    for u in [id, partner].into_iter().filter_map(|i| self.mobs.list.get(&i)?.love_cause).collect::<Vec<_>>() {
                        self.reach_player(u);
                    }
                    let scene = self.scene_now();
                    if let Some(mut a) = self.mobs.list.remove(&id) {
                        let (mut causes, mut bred, before) = ([None; 2], false, more.len());
                        // (What the advancement trigger sees: them as they were just before.)
                        let mut were = [(a.baby_age, a.in_love), (0, 0)];
                        if let Some(b) = self.mobs.list.get_mut(&partner) {
                            were[1] = (b.baby_age, b.in_love);
                            let mut cx = env.cx(region, &scene, &mut more);
                            bred = mob::kinds::animal::spawn_child_from_breeding(&mut a, b, &mut cx);
                            // `finalizeSpawnChildFromBreeding`: whoever fed them bred an animal.
                            causes = [a.love_cause, b.love_cause];
                        }
                        if bred {
                            a.rests_on();
                        }
                        self.mobs.list.insert(id, a);
                        drop(scene);
                        // The young one gets its number here already: what is told of it below
                        // names it.
                        let child = more[before..].iter_mut().find_map(|a| if let Action::Spawn(s) = a { Some(&mut s.0) } else { None }).map(|young| {
                            if young.id == 0 {
                                young.id = self.alloc_id();
                            }
                            young.id
                        });
                        // (In any dimension.)
                        let by = causes.into_iter().flatten().find_map(|u| self.body_by_uuid(u)).filter(|_| bred);
                        if bred {
                            self.plugin_breed(by, id, partner, child);
                        }
                        if let Some(by) = by {
                            self.award_custom(by, crate::game::stats::custom::ANIMALS_BRED, 1);
                            let mut turn = |s: &mut Sim| {
                                for (i, w) in [id, partner].into_iter().zip(&mut were) {
                                    if let Some(m) = s.mobs.list.get_mut(&i) {
                                        *w = (std::mem::replace(&mut m.baby_age, w.0), std::mem::replace(&mut m.in_love, w.1));
                                    }
                                }
                            };
                            let mut young = more[before..].iter_mut().find_map(|a| if let Action::Spawn(s) = a { Some(&mut *s.0) } else { None });
                            turn(self);
                            match &mut young {
                                Some(y) => self.lend(y, |s| s.adv_bred(by, id, partner, child)),
                                None => self.adv_bred(by, id, partner, None),
                            }
                            turn(self);
                        }
                    }
                }
                Action::SoundFrom { id, java, bedrock, pos, volume, pitch, source, mob, except } => {
                    self.sound_from(except, id, pos, java, volume, pitch, source);
                    if !bedrock.is_empty() {
                        self.broadcast(match mob {
                            Some((ty, baby)) => Event::MobSound { java: "", bedrock, pos, volume, pitch, source, entity: mob::types::get(ty).bedrock, baby, block: 0 },
                            None => Event::Sound { java: "", bedrock, pos, volume, pitch },
                        });
                    }
                }
                Action::SoundExcept { except, java, bedrock, pos, volume, pitch, source } => {
                    let on_java = Arc::new(Event::MobSound { java, bedrock: "", pos, volume, pitch, source, entity: "", baby: false, block: 0 });
                    let on_bedrock = Arc::new(Event::Sound { java: "", bedrock, pos, volume, pitch });
                    self.players.overhear(&on_java);
                    self.players.overhear(&on_bedrock);
                    for (pid, p) in &self.players {
                        let ev = if p.snap.edition == Edition::Java { &on_java } else { &on_bedrock };
                        if (*pid != except || p.snap.edition != Edition::Java) && super::in_earshot(p, ev) {
                            let _ = p.tx.send(ev.clone());
                        }
                    }
                }
                Action::Particle { name, pos } => self.java_speck(name, pos),
                Action::LandingDust { id, state, pos, count } => {
                    self.landing_dust(state, pos, count);
                    updates.push(MobUpdate::LandingDust { id });
                }
                Action::MooshroomPuff { name, pos, count } => self.mooshroom_puff(name, pos, count),
                Action::Snowflake { pos } => self.snowflake(pos),
                Action::Passed { blocks } => blocks.into_iter().for_each(|(p, how)| self.passed(p, how)),
                Action::BubbleBurst { pos } => self.bubble_burst(pos),
                Action::Particles { name, item, pos, spread, speed, count } => self.mob_particles(name, item, pos, spread, speed, count),
                Action::CrackBlock { by, pos: [x, y, z], stage, ticks } => {
                    let at = [x as f64, y as f64, z as f64];
                    self.broadcast_near(at, 32.0, Event::BreakProgress { by, x, y, z, stage, ticks });
                }
                Action::ToPlayer { player, event, value } => {
                    if let Some(p) = self.players.get(&player) {
                        p.send(Event::GameEvent { event, value });
                    }
                }
                Action::ElderCurse { pos, silent } => self.elder_curse(pos, silent),
                Action::AxolotlSupport { id, target } => self.axolotl_support(id, target),
                Action::FindTreasure { id } => self.dolphin_treasure(id),
                Action::SitOnShoulder { parrot, player } => self.land_on_shoulder(player, parrot),
                Action::Ignite { target, ticks, lit } => {
                    if let Some(m) = self.mobs.list.get_mut(&target) {
                        mob::motion::ignite_for_ticks(m, ticks, lit);
                    } else if let Some(p) = self.players.get_mut(&target) {
                        super::environment::ignite_for(p, ticks, lit);
                    }
                    self.plugins_mind_fire(target);
                }
                // Not wired yet: explosions, conversions, item pickup, portals, block
                // reactions to mobs (milestone 6 work in progress).
                // `by` is the exploding mob: kept out of the blast, and the damage is its.
                Action::Explode { pos, power, fire, griefing, by } => {
                    let how = if griefing { super::explosion::Interaction::Mob } else { super::explosion::Interaction::None };
                    self.explode(pos, power, fire, how, by, by);
                }
                Action::Converted { from, rider, mount, team, mut mob } => {
                    if !self.plugin_transform(from, &mut mob.0) {
                        self.take_seats(from, rider, mount);
                        continue;
                    }
                    // (Tied in this very tick, the old one has got off already: the new one stands there.)
                    let mut mount = mount;
                    if mount.is_some_and(|v| !self.riders(v).contains(&from))
                        && let Some(old) = self.mobs.list.get(&from)
                    {
                        mount = None;
                        mob.0.pos = old.pos;
                        mob.0.old_pos = old.pos;
                    }
                    self.turned_villager_offers(from, &mut mob.0);
                    let curer = self.adv_curer(from, &mob.0);
                    if let Some(t) = team {
                        self.join_team(&mob.0.uuid.to_string(), &t);
                    }
                    if let Some(player) = curer {
                        mob.0 = self.adv_cured(player, from, mob.0);
                    }
                    let id = self.add_mob(*mob.0);
                    if mount.is_some() {
                        self.stop_riding(from);
                    }
                    self.take_seats(id, rider, mount);
                }
                // `entityInside` of pressure plates, tripwires and big dripleaves.
                Action::VehicleBlast(id) => self.cart_blasts(id),
                Action::Touch { pos, by } => {
                    let state = self.world.get_block(pos[0], pos[1], pos[2]);
                    if Self::reacts_to_entities(state) {
                        let presses = self.mobs.list.get(&by).is_none_or(|m| !mob::decor::presses_nothing(m));
                        self.entity_inside_block(pos, state, presses, super::redstone::By::Entity(by));
                    } else if super::redstone_ore::is_redstone_ore(state) {
                        // `RedStoneOreBlock.stepOn` (mob/motion.rs `step_on`).
                        self.redstone_ore_interact(pos);
                    } else if let Some(m) = self.mobs.list.get(&by).filter(|_| super::flora::is_big_dripleaf(state)) {
                        let (y, ground) = (m.pos[1], m.on_ground);
                        self.dripleaf_stood_on(pos, y, ground);
                    }
                }
                Action::ExplodeBlocks { pos, power, source, by } => {
                    self.explode(pos, power, false, super::explosion::Interaction::Block, source, by);
                }
                Action::Push { target, vel } => self.push_entity(target, vel, false),
                Action::PushBedrock { player, vel } => {
                    if self.players.get(&player).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
                        self.push_player(player, vel, true);
                    }
                }
                Action::Shove { player, vel } => {
                    // Its game moves it aside by itself: this is only what a hurt that may
                    // follow starts from.
                    if let Some(p) = self.players.get_mut(&player) {
                        p.pushed(vel);
                    }
                }
                Action::Nudge { target, vel } => {
                    if let Some(m) = self.mobs.list.get_mut(&target) {
                        mob::motion::nudge(m, vel);
                    }
                }
                Action::PushCart { cart, by } => self.push_cart_from(cart, by),
                Action::RemoveBlock { pos } => {
                    self.remove_block(pos, false);
                    region.invalidate(pos[0], pos[2]);
                }
                Action::TakeBlock { by, pos, state } => {
                    if self.world.get_block(pos[0], pos[1], pos[2]) == state && self.mobs.list.get(&by).is_some_and(|m| m.alive()) {
                        let noted = self.noted_as_mob(by);
                        self.remove_block(pos, false);
                        self.noted_back(noted);
                        region.invalidate(pos[0], pos[2]);
                        let held = crate::data::blocks::registry().block_of(state).default;
                        // Only a block that is gone is carried off (a plugin may have kept it).
                        if let Some(m) = self.mobs.list.get_mut(&by).filter(|_| self.world.get_block(pos[0], pos[1], pos[2]) != state) {
                            mob::kinds::enderman::set_carried(m, held);
                            self.game_event_at(GameEvent::BlockDestroy, pos, GameCtx::by_block(Some(by), state));
                        }
                    }
                }
                Action::PlaceCarried { by, pos, state } => {
                    let noted = self.noted_as_mob(by);
                    self.place_carried(by, pos, state, &region);
                    self.noted_back(noted);
                }
                Action::Fight(ev) => self.fight_event(ev),
                Action::Mount { passenger, vehicle, force } => self.mount(passenger, vehicle, force),
                Action::Dismount { id } => self.stop_riding(id),
                Action::Unseat { id } => self.remove_vehicle(id),
                Action::Tamed { id, player } => {
                    self.adv_entity(player, super::commands::triggers::kind::TAME_ANIMAL, id);
                    self.plugin_tame(player, id);
                }
                Action::PassengersFall { riders, distance, modifier, kind } => {
                    for r in riders {
                        let scene = self.scene_now();
                        if let Some(at) = self.players.get(&r).map(|p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]) {
                            // (A rider's own fall distance is 0, so it "hit the ground too hard".)
                            self.player_fell(r, distance, modifier as f64, 0.0, kind, at);
                        } else if let Some(m) = self.mobs.list.get_mut(&r).filter(|m| !m.removed) {
                            let mut cx = env.cx(region, &scene, &mut more);
                            mob::motion::fall_with_mount(m, &mut cx, distance, modifier, kind);
                        } else {
                            self.light_fall_harm(r, distance, modifier, kind);
                        }
                    }
                }
                Action::Eject { vehicle, .. } if self.floats_on_shown(vehicle) => {
                    // It counts anew, for the moments when the two are the same.
                    if let Some(b) = self.mobs.list.get_mut(&vehicle).and_then(|m| mob::vehicle::boat::boat_mut(m)) {
                        b.out_of_control = 0.0;
                    }
                }
                Action::Eject { vehicle, at } => self.eject_at(vehicle, at),
                Action::Spill { pos, mut items, loot } => {
                    if let Some((table, seed)) = loot {
                        self.fill_loot(&mut items, &table, seed, pos, None);
                    }
                    self.drop_contents(pos.map(|v| v.floor() as i32), items)
                }
                Action::OpenVehicle { player, vehicle } => self.open_vehicle(player, vehicle),
                Action::AngerPiglins { player, only_if_seen } => {
                    let scene = self.scene_now();
                    if let Some(pe) = scene.get(player) {
                        self.anger_piglins_around(env, &scene, region, pe, only_if_seen, &mut more);
                    }
                }
                Action::VehiclePos { player, vehicle } => self.send_vehicle_pos(player, vehicle),
                Action::StartSleeping { id, bed } => {
                    self.mob_start_sleeping(id, bed);
                }
                Action::StopSleeping { id } => self.mob_stop_sleeping(id),
                Action::Plant { by, pos, state } => {
                    self.mob_plant(by, pos, state);
                    region.invalidate(pos[0], pos[2]);
                }
                Action::GolemSeeksChest { id } => self.golem_seeks_chest(id),
                Action::GolemAtChest { id, pos, tick } => self.golem_at_chest(id, pos, tick),
                Action::GolemGift { to } => {
                    if let Some(m) = self.mobs.list.get_mut(&to).filter(|m| !m.removed) {
                        mob::kinds::copper_golem::take_flower(m);
                    }
                }
                Action::GolemBecomesStatue { id } => {
                    if let Some([x, _, z]) = self.golem_becomes_statue(id) {
                        region.invalidate(x, z);
                    }
                }
                Action::GrowCrop { pos } => {
                    if self.grow_crop(pos) {
                        self.bonemeal_particles(pos);
                    }
                    region.invalidate(pos[0], pos[2]);
                }
                Action::Compost { id, pos } => {
                    self.villager_compost(id, pos);
                    region.invalidate(pos[0], pos[2]);
                }
                Action::Gateway { id, pos } => self.mob_in_gateway(id, pos),
                Action::UsePortal { id, kind, pos } => {
                    let gone = self.mob_use_portal(id, kind, pos);
                    let scene = self.scene_now();
                    // Still here (out of a gateway, or it could not go): its tick goes on.
                    if !gone
                        && let Some(m) = self.mobs.list.get_mut(&id)
                        && !m.removed
                        && !mob::vehicle::minecart::is_minecart(m.ty)
                    {
                        let mut cx = env.cx(region, &scene, &mut more);
                        cx.poi = &self.mobs.poi;
                        mob::tick::finish(m, &mut cx);
                    }
                }
                Action::Trample { pos, by } => {
                    self.mob_tramples(pos, by);
                    region.invalidate(pos[0], pos[2]);
                }
                Action::LowerCauldron { pos } => {
                    self.doused_in_cauldron(pos);
                    region.invalidate(pos[0], pos[2]);
                }
                Action::StartTrading { villager, player, main_hand } => self.villager_trade_click(villager, player, main_hand),
                Action::StopTrading { villager } => self.stop_trading(villager),
                Action::TradesChanged { id } => self.trades_changed(id),
                Action::DrawOffers { id } => self.ensure_offers(id),
                Action::Pickup { .. } => {}
                Action::WitherRose { pos, .. } => {
                    self.wither_rose(pos);
                    region.invalidate(pos[0].floor() as i32, pos[2].floor() as i32);
                }
            }
            queue.extend(more);
        }
        // Whoever just came to life is not known to clients yet: they are told right after they
        // meet it (summoned and struck down by the same command block, say).
        updates.retain(|u| {
            if !matches!(u, MobUpdate::Event { .. } | MobUpdate::JavaEvent { .. } | MobUpdate::Damage { .. }) {
                return true;
            }
            let Some(m) = self.mobs.list.get_mut(&u.id()).filter(|m| m.tracker.ticks == 0) else { return true };
            m.tracker.early.push(u.clone());
            false
        });
        if !updates.is_empty() {
            match &mut self.mobs.updates {
                Some(all) => all.append(&mut updates),
                None => self.broadcast(Event::MobUpdates(updates.into())),
            }
        }
    }

    /// A player's right click on a mob (vanilla `ServerGamePacketListenerImpl.handleInteract`
    /// and `Player.interactOn`).
    #[cfg(test)]
    pub(super) fn interact_mob(&mut self, id: i32, target: i32, hand: u8) {
        self.interact_mob_at(id, target, hand, [0.0; 3])
    }

    /// A player's right click on a mob, `at` a point relative to the mob's feet (vanilla
    /// `ServerGamePacketListenerImpl.handleInteract`).
    pub(super) fn interact_mob_at(&mut self, id: i32, target: i32, hand: u8, at: [f32; 3]) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || p.gamemode == 3 {
            return;
        }
        let Some(m) = self.mobs.list.get(&target) else {
            // Another player (sim/leash.rs: shears cut the leads it holds).
            return self.interact_player(id, target, hand);
        };
        if m.removed {
            return;
        }
        if !p.reaches_entity(&m.bb(), 3.0) {
            return;
        }
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let item = p.inv.slots[slot].clone();
        let creative = p.gamemode == 1;
        if self.frame_refuses_map(target, &item) {
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let pe = player_ent(p, self.world.game_time());
        let java = p.snap.edition == Edition::Java;
        let owner_before = self.mobs.list.get(&target).and_then(|m| m.owner);
        let before = self.mobs.list.get(&target).map_or((false, 0), |m| (m.tame(), m.in_love));
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let r = {
            let m = self.mobs.list.get_mut(&target).unwrap();
            let mut cx = env.cx(&region, &scene, &mut out);
            mob::interact::important(m, &mut cx, &pe, &item)
        };
        drop(scene);
        self.run_mob_actions(&env, &region, out);
        // `Entity.interact`: leads come before what the type does with the click. What a
        // lead does is not an interaction "the mob took" (it has its own game events).
        let mut by_lead = false;
        let led = |t: &Sim| t.mobs.list.get(&target).and_then(|m| m.leash).and_then(|l| l.holder()) == Some(id);
        let was_led = led(self);
        let r = if !matches!(r, Interact::Pass) {
            r
        } else if let Some(r) = self.leash_click(id, target, &item) {
            by_lead = true;
            r
        } else if let Some(gear) = self.shear_gear(id, target, &item, (&env, &region)) {
            // `Mob.attemptToShearEquipment` (part of `Entity.interact` as leads are).
            by_lead = true;
            self.adv_item_entity(id, super::commands::triggers::kind::PLAYER_SHEARED_EQUIPMENT, &gear, Some(target));
            Interact::Damage(1)
        } else if self.mobs.list.get(&target).is_some_and(|m| !m.removed) {
            let mut out = Vec::new();
            let shears = mob::kinds::animal::is_shears(item.id);
            let scene = self.scene_now();
            let (r, cut) = {
                let m = self.mobs.list.get_mut(&target).unwrap();
                let cut = (shears && m.ty == mob::types_gen::id::SULFUR_CUBE).then(|| m.equipment[mob::slot::BODY].clone());
                let locks = mob::kinds::animal::golden_dandelion_works(m, &item);
                let meal = !item.is_empty() && (locks || m.b.eats(m, &item));
                let grows = !locks && (m.is_baby() || m.ty == mob::types_gen::id::TADPOLE);
                let mut cx = env.cx(&region, &scene, &mut out);
                let r = mob::interact::mob_interact(m, &mut cx, &pe, hand, &item, at);
                if meal && matches!(r, Interact::Consume(_)) {
                    mob::interact::meal(target, &item, grows, &mut out);
                }
                (r, cut)
            };
            drop(scene);
            self.run_mob_actions(&env, &region, out);
            if let Some(block) = cut.filter(|_| matches!(r, Interact::Damage(_))) {
                self.adv_item_entity(id, super::commands::triggers::kind::PLAYER_SHEARED_EQUIPMENT, &block, Some(target));
            }
            r
        } else {
            Interact::Pass
        };
        // `Mob.interact`: an interaction the mob took is heard (mobs only: not boats, carts
        // or item frames).
        if !by_lead && !matches!(r, Interact::Pass) && self.mobs.list.get(&target).is_some_and(|m| m.t.is_a(mob::types_gen::base::MOB)) {
            self.entity_game_event_by(GameEvent::EntityInteract, target, Some(id));
        }
        // `ItemStack.interactLivingEntity`: what goes on with a click goes on anybody it fits,
        // whatever the type itself does (a wild skeleton horse takes a saddle).
        let r = if matches!(r, Interact::Pass) && mob::gear::equips_on_interact(&item) {
            let mut out = Vec::new();
            let scene = self.scene_now();
            let r = match self.mobs.list.get_mut(&target).filter(|m| !m.removed && m.t.is_a(mob::types_gen::base::LIVINGENTITY)) {
                Some(m) => mob::gear::equip_on_target(m, &mut env.cx(&region, &scene, &mut out), &item),
                None => Interact::Pass,
            };
            drop(scene);
            self.run_mob_actions(&env, &region, out);
            if !matches!(r, Interact::Pass) {
                self.entity_game_event_by(GameEvent::EntityInteract, target, Some(id));
            }
            r
        } else {
            r
        };
        // (Who has nothing to trade shakes their head: `CONSUME`.)
        let no_trades = |m: &mob::Mob| matches!(m.ty, mob::types_gen::id::VILLAGER | mob::types_gen::id::WANDERING_TRADER) && !m.is_baby() && mob::kinds::villager::offers(m).is_empty();
        let r = if java && !by_lead && matches!(r, Interact::Success) && self.mobs.list.get(&target).is_some_and(|m| no_trades(m)) { Interact::Silent } else { r };
        // `withoutItem`: leads that are tied or untied and wolves told to sit are no work of the
        // item in the hand.
        let bare = matches!(r, Interact::Success) && (by_lead || self.mobs.list.get(&target).is_some_and(|m| m.ty == mob::types_gen::id::WOLF));
        // (Its client knows that the lead it holds comes off.)
        let unforeseen = !(was_led && !led(self)) && self.click_unforeseen(id, target, &item, &r, by_lead, before);
        let Some(p) = self.players.get_mut(&id) else { return };
        let mut extra = ItemStack::EMPTY;
        let caught = if let Interact::Catch(bucket) = &r { Some(bucket.clone()) } else { None };
        let every_time = matches!(r, Interact::Catch(_) | Interact::Refill(_));
        match r {
            Interact::Pass => return,
            Interact::Silent => {
                self.click.done = true;
                self.adv_interacted(id, target, owner_before, pe.uuid, &item);
                self.interaction_clicked(id, target);
                return;
            }
            Interact::Success => {}
            Interact::Consume(left) => {
                // Creative players keep what they used (`interactOn` puts the count back).
                if !creative {
                    p.inv.set(slot, left);
                }
            }
            Interact::Fill(result) | Interact::Refill(result) | Interact::Catch(result) => {
                // ItemUtils.createFilledResult
                if creative {
                    let has = !every_time && (0..p.inv.slots.len()).any(|i| p.inv.slots[i].id == result.id && p.inv.slots[i].components == result.components);
                    if !has {
                        let _ = p.inv.add(result);
                    }
                } else {
                    let mut held = item.clone();
                    held.shrink(1);
                    if held.is_empty() {
                        p.inv.set(slot, result);
                    } else {
                        p.inv.set(slot, held);
                        extra = p.inv.add(result);
                    }
                }
            }
            Interact::Damage(n) => {
                if !creative {
                    super::damage_item(p, slot, n);
                }
            }
            Interact::Swap(now) => p.inv.set(slot, now),
            // `Player.addItem`.
            Interact::Give(stack) => {
                let _ = p.inv.add(stack);
            }
        }
        if !extra.is_empty() {
            self.lets_go(id, extra, false);
        }
        // Advancements (commands/triggers.rs), with the hand as it is now: a mob in a bucket, one the click tamed,
        // then the interaction.
        if let Some(bucket) = caught {
            self.adv_item(id, super::commands::triggers::kind::FILLED_BUCKET, &bucket);
            let scene = self.scene_now();
            let mut out = Vec::new();
            if let Some(m) = self.mobs.list.get_mut(&target) {
                mob::leash::drop(m, &mut env.cx(&region, &scene, &mut out), true);
                m.removed = true;
            }
            drop(scene);
            self.run_mob_actions(&env, &region, out);
        }
        self.adv_interacted(id, target, owner_before, pe.uuid, if bare { &ItemStack::EMPTY } else { &item });
        self.click.done = true;
        if java {
            if unforeseen {
                self.swing_server(id);
            } else {
                self.swing(id);
            }
        } else if self.mobs.list.get(&target).is_none_or(|m| !matches!(m.ty, mob::types_gen::id::ITEM_FRAME | mob::types_gen::id::GLOW_ITEM_FRAME)) {
            // (Frames are blocks to a Bedrock client, which swings at blocks by itself.)
            self.broadcast(Event::SwingFor { id, source: "interact", own: true });
            self.swing_lowers_shield(id);
            self.disguise_swings(id, false, None);
        }
    }

    /// `Entity.interact` with shears on a mob nobody rides (`canShearEquipment`): what came
    /// off it.
    fn shear_gear(&mut self, player: i32, target: i32, item: &ItemStack, (env, region): (&Env, &Region)) -> Option<ItemStack> {
        let p = self.players.get(&player)?;
        if item.info().name != "shears" || item.is_empty() || p.env.sneaking {
            return None;
        }
        let (creative, uuid) = (p.gamemode == 1, p.snap.uuid);
        let scene = self.scene_now();
        let m = self.mobs.list.get_mut(&target).filter(|m| !m.removed && mob::gear::can_shear(m, uuid))?;
        let mut out = Vec::new();
        let gear = mob::gear::shear(m, &mut env.cx(region, &scene, &mut out), player, creative);
        drop(scene);
        self.run_mob_actions(env, region, out);
        gear
    }

    /// `HoglinBase.throwTarget`: toss a mob or a player a hoglin or zoglin hit, as far as its
    /// knockback resistance lets it go.
    pub(super) fn throw_target(&mut self, target: i32, t: mob::Throw) {
        let at = if let Some(m) = self.mobs.list.get(&target) {
            Some((m.pos, m.attr(mob::types_gen::attr::KNOCKBACK_RESISTANCE)))
        } else {
            self.players.get(&target).map(|p| ([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], p.attr(super::attribute::KNOCKBACK_RESISTANCE)))
        };
        if let Some(vel) = at.and_then(|(pos, resistance)| t.push(pos, resistance)) {
            self.push_entity(target, vel, true);
        }
    }

    /// The knockback of `RamTarget.tick`.
    fn ram_knockback(&mut self, id: i32, target: i32, blow: Option<mob::combat::Blow>, amount: f32, power: f64, [x, z]: [f64; 2]) {
        let outer = self.blow_begins(target, Some(id), KnockbackCause::Blow);
        if let Some(m) = self.mobs.list.get_mut(&target) {
            mob::combat::knockback(m, power, x, z, blow);
        } else if self.players.contains_key(&target) {
            let blocked = self.apply_item_blocking(target, amount, DamageKind::MobAttack, Some(id), None).is_some();
            self.knock_player(target, if blocked { power * 0.5 } else { power }, x, z);
        }
        self.blow_ends(outer);
    }

    /// `IronGolem.doHurtTarget`'s toss and `SonicBoom`'s push: `v` times what the target's
    /// knockback resistance lets through.
    pub(super) fn push_target(&mut self, target: i32, v: [f64; 3]) {
        let resistance = if let Some(m) = self.mobs.list.get(&target) {
            m.attr(mob::types_gen::attr::KNOCKBACK_RESISTANCE)
        } else if let Some(p) = self.players.get(&target) {
            p.attr(super::attribute::KNOCKBACK_RESISTANCE)
        } else {
            return;
        };
        let v = v.map(|v| v * (1.0 - resistance).max(0.0));
        self.push_entity(target, v, false);
    }

    /// A player hits a mob (vanilla `Player.attack` against a living entity).
    pub(super) fn attack_mob(&mut self, id: i32, target: i32) {
        // Fireballs and wind charges are batted back (`Player.deflectProjectile`).
        if self.deflect_by_attack(id, target) {
            return;
        }
        // One of the dragon's body parts: the dragon, hit there.
        let (target, part) = if self.mobs.list.contains_key(&target) {
            (target, None)
        } else {
            match self.dragon_part(target) {
                Some((d, i)) => (d, Some(i)),
                None => return,
            }
        };
        let rules = self.s.combat;
        // An interaction entity notes who hit it; the hit goes on only if it responds.
        if self.interaction_hit(id, target) || self.attached_hit(id, target) {
            return;
        }
        // (A blow at a mob that lies dying lands on nothing, but is heard.)
        let Some(m) = self.mobs.list.get(&target) else { return };
        if m.removed {
            return;
        }
        let tid = m.ty;
        // The dragon is far bigger than reach: measure to the part's box (or the dragon's).
        let dragon_box = mob::dragon::dragon(m).map(|d| part.map_or_else(|| m.bb(), |i| d.part_box(i)));
        // Parts are not living entities: no knockback or fire from the hit (vanilla
        // `Player.attack` only does those to living targets).
        let part_hit = dragon_box.is_some();
        let bb = dragon_box.unwrap_or_else(|| m.bb());
        let living = !part_hit && m.t.has(mob::types::MobType::LIVING);
        let before = living.then_some(m.health);
        // The swing by the server's combat rules (sim/melee.rs), shared with player targets.
        let Some(h) = self.melee_begin(id, target, &bb, Some(tid), living) else { return self.post_piercing(id) };
        let fire = if part_hit { 0 } else { h.fire };
        let blow = mob::Damage { breach: h.weapon.enchantment("breach"), ..mob::Damage::by(h.kind, id) };
        let push = |m: &mut Mob, hurt: bool, by: Option<combat::Blow>| {
            if hurt && !part_hit {
                Self::melee_knock_mob(m, &h, &rules, by);
            }
        };
        let outer = self.blow_begins(target, Some(id), KnockbackCause::Blow);
        let struck = self.strike_mob(id, target, part, blow, h.sw.total, fire, push);
        self.blow_ends(outer);
        let Some(hurt) = struck else { return };
        self.melee_end(id, &h, hurt, target, &bb, before);
        self.post_piercing(id);
    }

    /// Hurt a mob by the blow of a player, or of a mob's spear: `push` moves it afterwards
    /// (told whether it was hurt), `fire` is the level of Fire Aspect. Whether it was hurt;
    /// `None` when a plugin forbade it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn strike_mob(
        &mut self,
        id: i32,
        target: i32,
        part: Option<usize>,
        blow: mob::Damage,
        amount: f32,
        fire: u8,
        push: impl FnOnce(&mut Mob, bool, Option<combat::Blow>),
    ) -> Option<bool> {
        let dying = !self.mobs.list.get(&target)?.alive();
        let amount = if dying { amount } else { self.plugin_entity_damage(target, amount, blow.kind, Some(id))? };
        let denied = self.breaking_denied_at(target, Some(id));
        let weapon = self.players.get(&id).map(|p| p.inv.held()).or_else(|| Some(&self.mobs.list.get(&id)?.equipment[mob::slot::MAINHAND]));
        let bane = weapon.map_or(0, |w| w.enchantment("bane_of_arthropods"));
        if !denied {
            self.spines(target, &blow);
        }
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let guard = self.fx_guard(target, &blow);
        let m = self.mobs.list.get_mut(&target)?;
        if let (Some(i), Some(d)) = (part, mob::dragon::dragon_mut(m)) {
            d.hit_part = i;
        }
        let mut cx = env.cx(&region, &scene, &mut out);
        cx.ask_damage = false; // asked above
        cx.guard = guard;
        let hurt = !denied && combat::hurt(m, &mut cx, blow, amount);
        let by = combat::Blow::of(&cx, Some(id), amount, true);
        drop(scene);
        self.riders_off_the_gone(target);
        // (What came of the harm first: advancements hear of it before the push.)
        self.run_mob_actions(&env, &region, out);
        let Some(m) = self.mobs.list.get_mut(&target) else { return Some(hurt) };
        push(m, hurt, by);
        if hurt && fire > 0 {
            mob::motion::ignite_for_ticks(m, fire as i32 * 80, Some(Lit::by(FireCause::Blow, Some(id))));
        }
        if hurt && bane > 0 && m.tagged("sensitive_to_bane_of_arthropods") {
            // Slowness IV for one and a half seconds, up to half a second more a level.
            let seconds = 1.5 + m.rng.float() * 0.5 * (bane as f32 - 1.0);
            let slow = crate::game::effect::Effect::new(crate::game::effect::SLOWNESS, (seconds * 20.0).round() as i32, 3);
            combat::add_effect(m, slow);
        }
        Some(hurt)
    }

    /// Mobs that died, burst or left in the turns of the entities: the block entities do not
    /// meet them any more.
    fn gone_mobs_go(&mut self) {
        let gone = self.removed_mobs();
        self.mobs_go(&gone);
    }

    /// The mobs that are to go, lowest id first. Once there was none, only those that were lent out since
    /// are asked.
    pub(super) fn removed_mobs(&mut self) -> Vec<i32> {
        let list = &mut self.mobs.list;
        let all = |list: &MobList| {
            list.seen_of_busy(|id, m, out: &mut Vec<_>| {
                if m.removed {
                    out.push(id);
                }
            })
        };
        let gone = match self.mobs.none_gone.and_then(|mark| list.touched.since(mark)) {
            Some(touched) => {
                let mut gone: Vec<i32> = touched.iter().copied().filter(|id| list.get(id).is_some_and(|m| m.removed)).collect();
                gone.sort_unstable();
                gone.dedup();
                #[cfg(test)]
                assert_eq!(gone, all(list), "a mob has gone and nobody noticed");
                gone
            }
            None => all(list),
        };
        if gone.is_empty() {
            self.mobs.none_gone = Some(list.touched.mark());
        }
        gone
    }

    fn mobs_go(&mut self, gone: &[i32]) {
        if gone.is_empty() {
            return;
        }
        self.eject_from(gone);
        for id in gone {
            if let Some(m) = self.mobs.list.remove(id) {
                // A destroyed mob's scores and team place go with it (commands/scores.rs).
                let away = self.mobs.saved_away.contains(id);
                // (Who looks through its eyes is not to go along with another.)
                if self.cmd.cameras.values().all(|t| t != id) {
                    self.mobs.stand_ins.leaves(&m, self.tick);
                }
                self.scores_mob_gone(*id, m.uuid, m.team.is_some());
                if !away {
                    self.mobs.shades.gone(m.uuid);
                }
            }
        }
    }

    /// Show and hide mobs as they and the players move, drop removed mobs, and send what
    /// changed (vanilla `ChunkMap.tick`: `updatePlayers`, then `sendChanges`).
    pub(super) fn track_mobs(&mut self) {
        let due = self.mobs.list.rest.round_begins();
        due.into_iter().for_each(|id| self.mobs.list.wake(id));
        let refused = std::mem::take(&mut self.mobs.list.rest.refused);
        // One look at them all, on every core: most of them only move.
        let looks = self.mobs.list.of_busy(|id, m, out: &mut Vec<_>| {
            let stirs = m.tracker.stands_in && mob::decor::stand_in::wants_its_own(m) || m.removed || m.effects_dirty || !m.passengers.is_empty() || m.vehicle.is_some() || m.unheard;
            let odd = stirs || m.seen_by.is_some();
            out.push((Mark::new(id, m.pos, m.t.tracking as i32), odd, m.removed, m.effects_dirty, !stirs && mob::at_rest::may_rest(m) && !refused.has(id)));
        });
        self.mobs.list.rest.refused = refused;
        let may_rest: Vec<i32> = looks.iter().filter(|l| l.4).map(|l| l.0.id).collect();
        let at_rest: Vec<Mark> = if self.players.is_empty() { Vec::new() } else { self.mobs.list.rest.asleep().copied().collect() };
        let private_at_rest: Vec<(i32, Arc<[Uuid]>)> = if at_rest.is_empty() { Vec::new() } else { self.mobs.list.rest.private().map(|(id, by)| (id, by.clone())).collect() };
        let odd: Vec<i32> = looks.iter().filter(|l| l.1).map(|l| l.0.id).collect();
        let gone: Vec<i32> = looks.iter().filter(|l| l.2).map(|l| l.0.id).collect();
        let mut dirty: Vec<i32> = looks.iter().filter(|l| l.3).map(|l| l.0.id).collect();
        self.mobs_go(&gone);
        if !gone.is_empty() {
            // (Who rode them may look another way now.)
            dirty = odd.iter().copied().filter(|id| self.mobs.list.get(id).is_some_and(|m| m.effects_dirty)).collect();
        }
        self.track_mount_effects();
        // `ServerEntity.sendChanges` calls `updateDataBeforeSync`: only now is a mob seen to be
        // invisible or to glow.
        for id in dirty {
            if let Some(m) = self.mobs.list.get_mut(&id) {
                m.effects_dirty = false;
                m.refresh_look();
            }
        }
        odd.iter().for_each(|id| self.stand_for_itself(*id));
        let players = self.watchers();
        self.mobs.seen.retain(|id, _| players.iter().any(|p| p.id == *id));
        let still = self.mobs.moving.is_empty();
        self.settle_structures();
        // One look at the odd ones for all that is asked of them from here on.
        let (mut here, mut carriers, mut private, mut unheard) = (Vec::with_capacity(odd.len()), Vec::new(), Vec::new(), Vec::new());
        for (id, m) in odd.iter().filter_map(|id| Some((*id, self.mobs.list.get(id)?))) {
            here.push(Mark::new(id, m.pos, m.t.tracking as i32));
            if !m.passengers.is_empty() {
                carriers.push((id, self.farthest_rider(m)));
            }
            // What a plugin lets only some players see.
            if let Some(by) = &m.seen_by {
                private.push((id, by.clone()));
            }
            if m.unheard {
                unheard.push(id);
            }
        }
        // What the test below needs of each mob, in one flat list (in id order, as the lists of
        // who sees which are, so that one walk through both finds what changed).
        let mut marks: Vec<Mark> = match still {
            // (Some went, and those who rode them were put down somewhere.)
            true if !odd.is_empty() => {
                let mut here = here.into_iter().peekable();
                looks.into_iter().filter_map(|(k, odd, ..)| if odd { here.next_if(|h| h.id == k.id) } else { Some(k) }).collect()
            }
            true => looks.into_iter().map(|l| l.0).collect(),
            // (Moved with the structure they stand on.)
            false => self.mobs.list.iter().map(|(&id, m)| Mark::new(id, m.pos, m.t.tracking as i32)).collect(),
        };
        if still && !at_rest.is_empty() {
            // (Both are in order: that takes next to no time.)
            marks.extend(at_rest);
            marks.sort_by_key(|m| m.id);
        }
        if !private_at_rest.is_empty() {
            private.extend(private_at_rest);
            private.sort_by_key(|p| p.0);
        }
        only_marked(&mut private, &marks);
        // `TrackedEntity.getEffectiveRange`: what carries someone is seen as far as they are.
        for (id, far) in carriers {
            if let Ok(i) = marks.binary_search_by_key(&id, |m| m.id) {
                marks[i].tracking = marks[i].tracking.max(far);
            }
        }
        // What is shown: to whom, and are they on Java. Who stands together sees the same at once.
        let mut shown: Vec<(Vec<i32>, bool, Vec<i32>)> = Vec::new();
        let mut hidden: Vec<(i32, Vec<i32>)> = Vec::new();
        let (mut now, mut ranges, mut rows) = (Vec::new(), Ranges::default(), Rows::default());
        let far_out: Vec<i32> = self.shown_on_bedrock(&players).map_or_else(Vec::new, |on| marks.iter().filter(|m| !on.contains(m.chunk)).map(|m| m.id).collect());
        for w in &players {
            let seen = self.mobs.seen.entry(w.id).or_default();
            let (mut new, mut lost) = (Vec::new(), Vec::new());
            let mut kept = unheard.clone();
            if !w.java && !(self.mobs.moving.is_empty() && far_out.is_empty()) {
                kept.extend(self.mobs.shades.beyond(w, seen));
                kept.extend(&far_out);
                kept.sort_unstable();
                kept.dedup();
            }
            if rows.look(&marks, &private, w, &mut ranges, seen, &kept, &mut now) {
                continue;
            }
            who_changed(seen, &now, &mut new, &mut lost);
            std::mem::swap(seen, &mut now);
            if !new.is_empty() {
                match shown.iter_mut().find(|(ids, java, _)| *java == w.java && *ids == new) {
                    Some(same) => same.2.push(w.id),
                    None => shown.push((new, w.java, vec![w.id])),
                }
            }
            if !lost.is_empty() {
                hidden.push((w.id, lost));
            }
        }
        let pairs = if players.iter().any(|w| w.java) {
            let came = shown.iter().filter(|s| s.1).flat_map(|s| &s.0).filter_map(|id| self.mobs.list.get(id));
            self.mobs.stand_ins.pairs(self.tick, came.map(|m| &**m))
        } else {
            self.mobs.stand_ins.forget();
            Default::default()
        };
        // (Who has lost one that another takes over from hears of that first.)
        let mut later = Vec::new();
        for (pid, mut list) in hidden {
            if !pairs.freed.is_empty() && self.players.get(&pid).is_some_and(|p| p.snap.edition == Edition::Java) {
                let late: Vec<i32> = list.extract_if(.., |id| pairs.freed.contains(id)).collect();
                later.push((pid, late));
            }
            if !list.is_empty() {
                self.hide_mobs(pid, list);
            }
        }
        self.watch_bodies(&players);
        let mut mounts = Default::default();
        for (ids, java, to) in shown {
            let mut list: Vec<MobSpawn> = ids.iter().filter_map(|id| self.mobs.list.get(id)).map(|m| track::spawn(m)).collect();
            if java && !pairs.by.is_empty() {
                list.iter_mut().for_each(|s| s.instead = pairs.by.get(&s.id).copied());
            }
            self.fill_riding(&mut list, &mut mounts);
            if !self.mobs.moving.is_empty() {
                let mut parts = Vec::new();
                for m in list.iter().filter_map(|s| self.mobs.list.get(&s.id)) {
                    mob::decor::moving::show_parts(m, &mut parts);
                }
                list.append(&mut parts);
            }
            if java && !self.mobs.bodies.is_empty() {
                let mut bones = Vec::new();
                for m in list.iter().filter_map(|s| self.mobs.list.get(&s.id)) {
                    mob::body::show(m, m.pos, &mut bones);
                }
                list.append(&mut bones);
            }
            let ev = Arc::new(Event::MobsShown(list));
            for p in to.iter().filter_map(|id| self.players.get(id)) {
                p.send_shared(ev.clone());
            }
        }
        for (pid, list) in later {
            if let Some(p) = self.players.get(&pid).filter(|_| !list.is_empty()) {
                let waiting: Vec<i32> = list.iter().copied().filter(|id| pairs.waiting.contains(id)).collect();
                if !waiting.is_empty() {
                    p.send(Event::MobsWait(waiting));
                }
                p.send(Event::MobsHidden(list));
            }
        }
        for id in pairs.by.keys() {
            if let Some(m) = self.mobs.list.get_mut(id) {
                m.tracker.stands_in = true;
            }
        }
        for ev in std::mem::take(&mut self.mobs.at_sight) {
            match ev {
                Event::SoundFrom { id, pos, java, volume, pitch, source } => self.sound_from(None, id, pos, java, volume, pitch, source),
                ev => self.broadcast(ev),
            }
        }
        self.cameras_at_sight();
        let list = &self.mobs.list;
        self.mobs.moving.retain(|id, _| list.contains_key(id));
        self.mobs.bodies.retain(|id, _| list.contains_key(id));
        let bedrock = players.iter().any(|w| !w.java);
        // (Who can take it hears of the mobs near them in every tick.)
        let close = ChunkSet::around(self.players.values().filter(|p| p.plenty && !p.unseeing()).map(|p| ((p.snap.pos.x.floor() as i32) >> 4, (p.snap.pos.z.floor() as i32) >> 4)), mob::near_by::CHUNKS);
        let now = self.tick;
        let caps = !self.players.is_empty();
        let (mut updates, capped) = self.mobs.list.of_busy(|id, m, (out, capped): &mut (Vec<MobUpdate>, Vec<spawner::Capped>)| {
            // (Each is looked at here anyhow, so the next tick's spawning need not do it again.)
            if caps {
                capped.extend(spawner::Capped::of(id, m));
            }
            if m.unheard {
                return;
            }
            let first = out.len();
            track::told_at_birth(m);
            track::changes(m, out);
            if bedrock {
                mob::far::tick(m, out, first);
                if close.contains(((m.pos[0].floor() as i32) >> 4, (m.pos[2].floor() as i32) >> 4)) {
                    mob::near_by::tick(m, out, first);
                }
            }
            track::Tracker::keep_time(m, now);
        });
        self.mobs.for_caps = caps.then(|| (self.mobs.list.touched.mark(), capped));
        self.mobs.list.rest.round_ends();
        for u in &mut updates {
            if let MobUpdate::Passengers { id, seats, .. } = u {
                *seats = self.seat_offsets(*id);
            }
        }
        if !updates.is_empty() {
            self.broadcast(Event::MobUpdates(crate::game::MobUpdates { far: bedrock, ..updates.into() }));
        }
        if !self.mobs.bodies.is_empty() {
            self.tell_cues();
        }
        self.track_grips();
        self.track_solids();
        self.keep_flat();
        if !self.apart.as_ref().is_some_and(|a| a.in_areas()) {
            self.shade_structures(&players);
        }
        self.tell_minds();
        self.track_boss_bars();
        self.some_lie_down(&may_rest);
    }

    /// Those of them to whom nothing happens for a while are left out until then (`at_rest.rs`).
    fn some_lie_down(&mut self, may_rest: &[i32]) {
        let list = &self.mobs.list;
        if list.rest.never || may_rest.is_empty() {
            return;
        }
        let mut can: Vec<_> = may_rest.iter().filter_map(|id| list.get(id)).filter_map(|m| Some((m, mob::at_rest::may_miss(m)?))).collect();
        if can.is_empty() {
            return;
        }
        let (world, awake) = (self.world.clone(), self.awake());
        let region = Region::new(&world);
        let (mut beside, mut kept_up) = (Vec::new(), Vec::new());
        if can.iter().any(|(m, _)| mob::at_rest::by_blocks(m)) {
            let calm = self.nothing_stirs();
            let mut carts: FxHashMap<(i32, i32), Vec<[[i32; 3]; 2]>> = FxHashMap::default();
            for c in self.near_carts() {
                for x in c[0][0] >> 4..=c[1][0] >> 4 {
                    for z in c[0][2] >> 4..=c[1][2] >> 4 {
                        carts.entry((x, z)).or_default().push(c);
                    }
                }
            }
            let marked = self.knows().map_or_else(|| self.cmd.waypoints.by_hand(), |s| &s.by_hand);
            can.retain(|(m, _)| {
                if !mob::at_rest::by_blocks(m) {
                    return true;
                }
                let cells = mob::at_rest::cells(m);
                // (The space around a cart reaches further than a stand sticks out of its chunk.)
                let near = carts.get(&(cells[0][0] >> 4, cells[0][2] >> 4)).into_iter().flatten();
                let met = near.into_iter().any(|c| (0..3).all(|k| c[0][k] <= cells[1][k] && cells[0][k] <= c[1][k]));
                let rests = calm && !met && !marked.contains(&m.id) && mob::at_rest::blocks_let_rest(m, &region);
                if rests {
                    beside.push((m.id, cells));
                } else {
                    kept_up.push(m.id);
                }
                rests
            });
        }
        let lies = |(m, can): (&Box<Mob>, _)| Lying { mark: Mark::new(m.id, m.pos, m.t.tracking as i32), only: m.seen_by.clone(), can, ticks: awake.at(&region, m.pos) };
        let who = can.into_iter().map(lies).collect();
        self.mobs.list.lie_down(who);
        kept_up.into_iter().for_each(|id| self.mobs.list.rest.refused.add(id));
        for (id, cells) in beside {
            let [lo, hi] = cells;
            let mut new = 0;
            for x in lo[0]..=hi[0] {
                for z in lo[2]..=hi[2] {
                    new += (lo[1]..=hi[1]).filter(|&y| world.watch_block([x, y, z])).count();
                }
            }
            self.mobs.list.rest.rests_beside(id, cells, new);
        }
    }

    /// Whether what rests by the blocks around it can: no ship of a plugin is about, which moves by
    /// itself, and nobody looks at which blocks things are in.
    pub(super) fn nothing_stirs(&self) -> bool {
        self.mobs.moving.is_empty() && !self.passes_are_watched()
    }

    /// The blocks round each cart that armor stands push away, as far as it may get in a tick.
    fn near_carts(&self) -> Vec<[[i32; 3]; 2]> {
        let near = |m: &Box<Mob>| {
            let far = 4.0 + m.vel.iter().fold(0.0f64, |a, v| a.max(v.abs()));
            let bb = m.bb().inflate(far, far, far);
            [bb.min, bb.max].map(|p| p.map(|v| v.floor() as i32))
        };
        self.mobs.list.of_kind(mob::types_gen::id::MINECART).map(near).collect()
    }

    /// The turns of the mobs begin: whoever rests by what is around him has one if that is not as it was.
    pub(super) fn wake_by_surroundings(&mut self) {
        if self.mobs.list.rest.watched_too_many() || self.entities.rest.watched_too_many() {
            return self.watch_anew();
        }
        if !self.mobs.list.rest.any_beside() {
            return;
        }
        if !self.nothing_stirs() {
            return self.wake_all_beside();
        }
        for [lo, hi] in self.near_carts() {
            for id in self.mobs.list.rest.beside(lo, hi) {
                self.mobs.list.wake(id);
                // (Where one passes, more may come, or the same again.)
                self.mobs.list.rest.refused.add(id);
            }
        }
    }

    pub(super) fn wake_all_beside(&mut self) {
        for id in self.entities.rest.all_beside() {
            self.entities.wake(id);
        }
        for id in self.mobs.list.rest.all_beside() {
            self.mobs.list.wake(id);
        }
    }

    /// Those that rest beside a block that has changed have a turn again, machines and mobs.
    pub(super) fn wake_by_blocks(&mut self) {
        if !self.world.watched_blocks_changed() {
            return;
        }
        for p in self.world.watched_changes() {
            self.tickers.changed(&p);
            for id in self.mobs.list.rest.beside(p, p) {
                self.mobs.list.wake(id);
            }
            for id in self.entities.rest.beside(p, p) {
                self.entities.wake(id);
            }
        }
    }
}

impl Sim {
    /// From how far away the farthest seen of those who ride `v`, and of who rides them, is seen.
    fn farthest_rider(&self, v: &Mob) -> i32 {
        let mut far = i32::MIN;
        for p in &v.passengers {
            let Some(m) = self.mobs.list.get(p) else {
                far = far.max(PLAYER_TRACKING);
                continue;
            };
            far = far.max(m.t.tracking as i32);
            if !m.passengers.is_empty() {
                let all = self.indirect_passengers(*p).into_iter();
                far = all.map(|p| self.mobs.list.get(&p).map_or(PLAYER_TRACKING, |m| m.t.tracking as i32)).fold(far, i32::max);
            }
        }
        far
    }

    /// The mobs with a shape of their own that Java players see now: their bones are worked
    /// out, and lit as the mob is where the place clients look at is inside a block.
    fn watch_bodies(&mut self, players: &[Watcher]) {
        if self.mobs.bodies.is_empty() {
            return;
        }
        let ids: Vec<i32> = self.mobs.bodies.keys().copied().collect();
        let seen: Vec<&Vec<i32>> = players.iter().filter(|w| w.java).filter_map(|w| self.mobs.seen.get(&w.id)).collect();
        for id in ids {
            let Some(m) = self.mobs.list.get_mut(&id) else { continue };
            mob::body::watch(m, seen.iter().any(|s| s.binary_search(&id).is_ok()));
            let Some([there, eye]) = mob::body::wants_light(m) else { continue };
            let light = bones_light(&self.world, [there, eye]);
            mob::body::set_light(m, light);
        }
    }

    /// `bones_light` in the active level.
    pub(super) fn light_for_bones(&self, places: [[i32; 3]; 2]) -> i32 {
        bones_light(&self.world, places)
    }

    /// Java clients that have the body of another one for this display (`mob::decor::stand_in`) get its
    /// own, with its own number and uuid.
    pub(super) fn stand_for_itself(&mut self, id: i32) {
        if !self.mobs.list.get(&id).is_some_and(|m| m.tracker.stands_in) {
            return;
        }
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        m.tracker.stands_in = false;
        let (gone, new) = (Arc::new(Event::MobsHidden(vec![id])), Arc::new(Event::MobsShown(vec![track::spawn(m)])));
        for (pid, seen) in &self.mobs.seen {
            if seen.binary_search(&id).is_ok()
                && let Some(p) = self.players.get(pid).filter(|p| p.snap.edition == Edition::Java)
            {
                p.send_shared(gone.clone());
                p.send_shared(new.clone());
            }
        }
    }

    /// Take mobs off a player's client.
    pub(super) fn hide_mobs(&self, player: i32, mut list: Vec<i32>) {
        // A moving structure goes with the blocks clients have of it, a shape with its bones.
        let blocks = list.iter().filter_map(|id| self.mobs.moving.get(id).cloned());
        let bones = list.iter().filter_map(|id| Some((id + 1..id + 1 + self.mobs.bodies.get(id)?).collect()));
        let parts: Vec<i32> = blocks.chain(bones).flatten().collect();
        list.extend(parts);
        if let Some(p) = self.players.get(&player) {
            p.send(Event::MobsHidden(list));
        }
    }
}

/// The light to show the bones of a mob in (`mob::body::set_light`): its eyes' if the place clients
/// look at is dark, as inside a block.
fn bones_light(world: &World, [there, eye]: [[i32; 3]; 2]) -> i32 {
    let light = |[x, y, z]: [i32; 3]| match world.is_loaded(ChunkPos::of_block(x, z)) {
        true => (world.block_light(x, y, z) as i32) << 4 | (world.sky_light(x, y, z) as i32) << 20,
        false => 0,
    };
    let own = if light(there) == 0 { light(eye) } else { 0 };
    if own == 0 { -1 } else { own }
}

/// `EntityType.PLAYER.clientTrackingRange`, in chunks.
pub(super) const PLAYER_TRACKING: i32 = 32;

/// A player as entity tracking sees it (`Sim::watchers`).
pub(super) struct Watcher {
    pub id: i32,
    pub java: bool,
    pub pos: [f64; 3],
    /// The chunk the player is in.
    pub chunk: (i32, i32),
    /// How far the player sees, in chunks.
    pub view: i32,
    /// Vanilla `entity-broadcast-range-percentage`: each type's range scaled by this.
    pub range_pct: i32,
    pub uuid: Uuid,
}

impl Watcher {
    /// How many blocks away this player sees entities that track `tracking` chunks far.
    pub fn reach(&self, tracking: i32) -> f64 {
        (tracking * 16 * self.range_pct / 100).min(self.view * 16) as f64
    }

    /// Whether an entity at `pos` whose type tracks `tracking` chunks far is shown to this
    /// player (vanilla `ChunkMap.TrackedEntity.updatePlayer`: within the type's range, never
    /// past the player's view, and in a chunk the player has).
    pub fn sees(&self, tracking: i32, pos: [f64; 3]) -> bool {
        // Markers are for the server alone (a tracking range of nothing).
        if tracking <= 0 {
            return false;
        }
        let range = self.reach(tracking);
        let m = Mark::new(0, pos, tracking);
        self.in_chunks(&m) && self.dist_sqr(&m) <= range * range
    }

    #[inline]
    fn in_chunks(&self, m: &Mark) -> bool {
        (m.chunk.0 - self.chunk.0).abs() <= self.view && (m.chunk.1 - self.chunk.1).abs() <= self.view
    }

    #[inline]
    fn dist_sqr(&self, m: &Mark) -> f64 {
        let (dx, dz) = (m.x - self.pos[0], m.z - self.pos[2]);
        dx * dx + dz * dz
    }
}

/// Who is `new` in what a player sees `now`, and who is `lost` of what they saw before (all lowest id first).
fn who_changed(before: &[i32], now: &[i32], new: &mut Vec<i32>, lost: &mut Vec<i32>) {
    let mut old = before.iter().copied().peekable();
    for &id in now {
        while let Some(o) = old.next_if(|&o| o < id) {
            lost.push(o);
        }
        if old.next_if_eq(&id).is_none() {
            new.push(id);
        }
    }
    lost.extend(old);
}

/// How far (squared) one player sees what is tracked so many chunks far. Kept from one player to the
/// next: most have the same settings.
struct Ranges {
    /// The view and the percentage these are of.
    of: Option<(i32, i32)>,
    sqr: [f64; 33],
}

impl Default for Ranges {
    fn default() -> Ranges {
        Ranges { of: None, sqr: [-1.0; 33] }
    }
}

impl Ranges {
    fn are_of(&mut self, w: &Watcher) {
        let of = Some((w.view, w.range_pct));
        if self.of != of {
            self.of = of;
            self.sqr = std::array::from_fn(|t| Self::work_out(w, t as i32));
        }
    }
    fn work_out(w: &Watcher, tracking: i32) -> f64 {
        // Markers are for the server alone (a tracking range of nothing).
        if tracking <= 0 { -1.0 } else { w.reach(tracking).powi(2) }
    }
    #[inline]
    fn sqr(&self, w: &Watcher, tracking: i32) -> f64 {
        self.sqr.get(tracking as usize).copied().unwrap_or_else(|| Self::work_out(w, tracking))
    }
}

/// The same marks eight by eight, for a quick look at whether a player still sees the same.
#[derive(Default)]
struct Rows {
    /// The view and the percentage `rows` are of.
    of: Option<(i32, i32)>,
    rows: Vec<Row>,
}

/// Eight mobs: their ids, where they are, and how far (squared) they are seen.
struct Row {
    ids: [i32; 8],
    x: [f64; 8],
    z: [f64; 8],
    sqr: [f64; 8],
    /// Which of them are shown to some players only, and where in the list of those the first one is.
    private: u8,
    first: u32,
}

/// Those shown to some players only, and to whom, lowest id first.
type Private = [(i32, Arc<[Uuid]>)];

/// `Rows::look` counts on a mark for each that is shown to some players only: one without, which nobody sees,
/// would let others be seen by everybody. (Both lowest id first.)
fn only_marked(private: &mut Vec<(i32, Arc<[Uuid]>)>, marks: &[Mark]) {
    let mut marks = marks.iter().peekable();
    private.retain(|(id, _)| {
        while marks.next_if(|m| m.id < *id).is_some() {}
        marks.peek().is_some_and(|m| m.id == *id)
    });
}

impl Row {
    /// Which of them a player sees who is at `pos` and has the chunks between `lo` and `hi` (in blocks): a bit each.
    #[inline(always)]
    fn in_sight(&self, pos: [f64; 2], lo: [f64; 2], hi: [f64; 2]) -> u8 {
        let mut seen = [0u64; 8];
        for (i, s) in seen.iter_mut().enumerate() {
            let (x, z) = (self.x[i], self.z[i]);
            let (dx, dz) = (x - pos[0], z - pos[1]);
            *s = ((dx * dx + dz * dz <= self.sqr[i]) & (x >= lo[0]) & (x < hi[0]) & (z >= lo[1]) & (z < hi[1])) as u64;
        }
        seen.iter().enumerate().fold(0, |all, (i, s)| all | s << i) as u8
    }
}

impl Rows {
    /// Which of `marks` (always the same ones, and `private` too) `w` sees but for those in `kept`: true if they are
    /// just those in `seen`, or else they are put into `now`. (All lowest id first.)
    #[allow(clippy::too_many_arguments)]
    fn look(&mut self, marks: &[Mark], private: &Private, w: &Watcher, ranges: &mut Ranges, seen: &[i32], kept: &[i32], now: &mut Vec<i32>) -> bool {
        ranges.are_of(w);
        if self.of != ranges.of {
            self.of = ranges.of;
            self.rows.clear();
            let mut next = 0;
            self.rows.extend(marks.chunks(8).map(|m| {
                // (Nobody sees who is not there.)
                let at = |i: usize| m.get(i);
                let first = next;
                let some_only = m.iter().enumerate().fold(0, |all, (i, m)| {
                    let one = private.get(next).is_some_and(|p| p.0 == m.id);
                    next += one as usize;
                    all | (one as u8) << i
                });
                Row {
                    private: some_only,
                    first: first as u32,
                    ids: std::array::from_fn(|i| at(i).map_or(0, |m| m.id)),
                    x: std::array::from_fn(|i| at(i).map_or(0.0, |m| m.x)),
                    z: std::array::from_fn(|i| at(i).map_or(0.0, |m| m.z)),
                    sqr: std::array::from_fn(|i| at(i).map_or(-1.0, |m| ranges.sqr(w, m.tracking))),
                }
            }));
            debug_assert_eq!(next, private.len(), "somebody private has no mark");
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("popcnt") {
            #[target_feature(enable = "avx2,bmi1,popcnt")]
            fn wide(rows: &[Row], private: &Private, w: &Watcher, seen: &[i32], kept: &[i32], now: &mut Vec<i32>) -> bool {
                look_through(rows, private, w, seen, kept, now)
            }
            // SAFETY: the processor can do it.
            return unsafe { wide(&self.rows, private, w, seen, kept, now) };
        }
        look_through(&self.rows, private, w, seen, kept, now)
    }
}

/// `Rows::look`.
#[inline(always)]
fn look_through(rows: &[Row], private: &Private, w: &Watcher, seen: &[i32], kept: &[i32], now: &mut Vec<i32>) -> bool {
    let edge = |c: i32| (c as i64 * 16) as f64;
    let pos = [w.pos[0], w.pos[2]];
    let own = w.uuid.as_u128();
    let (lo, hi) = ([edge(w.chunk.0 - w.view), edge(w.chunk.1 - w.view)], [edge(w.chunk.0 + w.view + 1), edge(w.chunk.1 + w.view + 1)]);
    // In most ticks nothing comes or goes: how many are the same as before, as long as all are.
    let (mut same, mut all_same) = (0, true);
    now.clear();
    for r in rows {
        let mut bits = r.in_sight(pos, lo, hi);
        // (Only those near enough are asked about.)
        let mut asked = bits & r.private;
        while asked != 0 {
            let one = asked & asked.wrapping_neg();
            let (_, by) = &private[r.first as usize + (r.private & (one - 1)).count_ones() as usize];
            if !by.iter().any(|u| u.as_u128() == own) {
                bits &= !one;
            }
            asked &= asked - 1;
        }
        if !kept.is_empty() {
            for (i, id) in r.ids.iter().enumerate() {
                bits &= !((kept.binary_search(id).is_ok() as u8) << i);
            }
        }
        if all_same {
            let before = same;
            if bits == u8::MAX && seen[same..].first_chunk() == Some(&r.ids) {
                same += 8;
                continue;
            }
            let mut left = bits;
            while left != 0 && seen.get(same) == Some(&r.ids[left.trailing_zeros() as usize]) {
                same += 1;
                left &= left - 1;
            }
            if left == 0 {
                continue;
            }
            all_same = false;
            now.extend_from_slice(&seen[..before]);
        }
        while bits != 0 {
            now.push(r.ids[bits.trailing_zeros() as usize]);
            bits &= bits - 1;
        }
    }
    if all_same && same < seen.len() {
        now.extend_from_slice(&seen[..same]);
        return false;
    }
    all_same
}

/// Who sees which, of the same ones for several players.
#[derive(Default)]
pub(super) struct Look {
    ranges: Ranges,
    rows: Rows,
}

impl Look {
    /// Whom of `marks` `w` sees now but for those in `kept`: who is new to them and who is out of their sight, if anything has
    /// changed since `seen`, which is what they see after that. (As `Rows::look`.)
    pub(super) fn at(&mut self, marks: &[Mark], private: &Private, w: &Watcher, seen: &mut Vec<i32>, kept: &[i32]) -> Option<(Vec<i32>, Vec<i32>)> {
        let (mut now, mut new, mut lost) = (Vec::new(), Vec::new(), Vec::new());
        if self.rows.look(marks, private, w, &mut self.ranges, seen, kept, &mut now) {
            return None;
        }
        who_changed(seen, &now, &mut new, &mut lost);
        *seen = now;
        Some((new, lost))
    }
}

/// What deciding who sees a mob needs of it.
#[derive(Clone, Copy)]
pub(super) struct Mark {
    pub id: i32,
    tracking: i32,
    pub chunk: (i32, i32),
    x: f64,
    z: f64,
}

impl Mark {
    pub(super) fn new(id: i32, pos: [f64; 3], tracking: i32) -> Mark {
        Mark { id, tracking, chunk: ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4), x: pos[0], z: pos[2] }
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    /// One walk through both lists finds the same as asking about every mob on its own.
    #[test]
    fn a_look_finds_what_changed() {
        let (mut r, mut ranges) = (fastrand::Rng::with_seed(5), Ranges::default());
        for _ in 0..300 {
            let at = |r: &mut fastrand::Rng| [(r.f64() - 0.5) * 300.0, 64.0, (r.f64() - 0.5) * 300.0];
            let pos = at(&mut r);
            let w = Watcher { id: 1, java: true, pos, chunk: ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4), view: r.i32(2..12), range_pct: [100, 50, 250][r.usize(..3)], uuid: Uuid::nil() };
            let ids: Vec<i32> = (0..60).filter(|_| r.bool()).collect();
            let mobs: Vec<(i32, [f64; 3], i32)> = ids.into_iter().map(|id| (id, at(&mut r), [0, 4, 5, 8, 10, 32, 40][r.usize(..7)])).collect();
            let seen: Vec<i32> = (0..70).filter(|_| r.bool()).collect();
            let marks: Vec<Mark> = mobs.iter().map(|&(id, p, t)| Mark::new(id, p, t)).collect();
            let (mut now, mut new, mut lost) = (vec![9], Vec::new(), Vec::new());
            let kept: Vec<i32> = (0..60).filter(|_| r.u8(..8) == 0).collect();
            // (Each shown to one or two, this player among them or not.)
            let (own, other) = (Uuid::nil(), Uuid::from_u128(7));
            let private: Vec<(i32, Arc<[Uuid]>)> =
                mobs.iter().filter(|_| r.u8(..4) == 0).map(|m| (m.0, [vec![own], vec![other], vec![other, own]][m.0 as usize % 3].clone().into())).collect();
            // (Some are not there any more.)
            let mut private: Vec<_> = private.into_iter().chain((0..70).filter(|id| id % 9 == 0 && mobs.iter().all(|m| m.0 != *id)).map(|id| (id, vec![own].into()))).collect();
            private.sort_by_key(|p| p.0);
            only_marked(&mut private, &marks);
            let hidden = |id: i32| private.iter().any(|(i, by)| *i == id && !by.contains(&own));
            let mut rows = Rows::default();
            assert!(!rows.look(&marks, &private, &w, &mut ranges, &seen, &kept, &mut now));
            who_changed(&seen, &now, &mut new, &mut lost);
            let want: Vec<i32> = mobs.iter().filter(|m| w.sees(m.2, m.1) && !kept.contains(&m.0) && !hidden(m.0)).map(|m| m.0).collect();
            assert_eq!(now, want);
            // And the next look finds that they are the same, but for one that comes or goes.
            assert!(rows.look(&marks, &private, &w, &mut ranges, &want, &kept, &mut now));
            let mut other = want.clone();
            if r.bool() && !other.is_empty() { let _ = other.remove(r.usize(..other.len())); } else { other.push(99) }
            assert!(!rows.look(&marks, &private, &w, &mut ranges, &other, &kept, &mut now));
            assert_eq!(now, want);
            assert_eq!(new, want.iter().copied().filter(|i| !seen.contains(i)).collect::<Vec<_>>());
            assert_eq!(lost, seen.iter().copied().filter(|i| !want.contains(i)).collect::<Vec<_>>());
        }
    }
}

impl Sim {
    /// The players of this level and how far each sees: their own view distance (vanilla's
    /// `getPlayerViewDistance`; here the distance their connection is tuned to), never past
    /// the server's.
    pub(super) fn watchers(&self) -> Vec<Watcher> {
        let view = self.view_in(&self.world);
        let range_pct = self.knows().map_or_else(|| self.cmd.admin.settings.entity_broadcast_range_percentage, |s| s.range_pct);
        self.players
            .values()
            .filter(|p| !p.unseeing())
            .map(|p| {
                let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
                let view = if p.chunk_radius > 0 { p.chunk_radius.min(view) } else { view };
                Watcher { id: p.snap.id, java: p.snap.edition == Edition::Java, pos, chunk: ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4), view, range_pct, uuid: p.snap.uuid }
            })
            .collect()
    }

    /// The chunks whose entities Bedrock players are shown: as from Mojang's Bedrock server, not
    /// those that stand still far out. (None: nobody sees that far.)
    pub(super) fn shown_on_bedrock(&self, watchers: &[Watcher]) -> Option<ChunkSet> {
        let far = self.s.simulation_distance + 1;
        if !watchers.iter().any(|w| !w.java && w.view > far) {
            return None;
        }
        let mut on = ChunkSet::around(self.players.values().map(|p| p.chunk()), far);
        self.forced.held().for_each(|c| on.insert(c));
        Some(on)
    }
}

/// Moving entities for pistons, slime and honey blocks (called by `pistons`). Players are not
/// included: clients move their own player when a piston pushes it, as vanilla clients do.
impl Sim {
    /// `EndermanLeaveBlockGoal`'s placing: the carried block, shaped by its neighbours, if it
    /// can stay there and no entity but the enderman is in the block.
    fn place_carried(&mut self, by: i32, pos: [i32; 3], state: u16, region: &Region) {
        let [x, y, z] = pos;
        if !self.mobs.list.get(&by).is_some_and(|m| m.alive()) || !crate::data::blocks::registry().info(self.world.get_block(x, y, z)).has(crate::data::blocks::flag::AIR) {
            return;
        }
        let state = self.update_from_neighbour_shapes(state, pos);
        if !crate::game::place::can_survive(&self.world, x, y, z, state) {
            return;
        }
        let cell = Aabb { min: [x as f64, y as f64, z as f64], max: [x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0] };
        if self.entities_in_box(&cell).iter().any(|&(id, _)| id != by) {
            return;
        }
        let player_in = self.players.values().any(|p| {
            p.gamemode != 3 && p.alive() && p.bb().intersects(&cell)
        });
        if player_in {
            return;
        }
        self.set_block(x, y, z, state, true);
        region.invalidate(x, z);
        self.game_event_at(GameEvent::BlockPlace, pos, GameCtx::by_block(Some(by), state));
        if let Some(m) = self.mobs.list.get_mut(&by) {
            mob::kinds::enderman::set_carried(m, 0);
        }
    }

    /// `PistonMovingBlockEntity.moveEntityByPiston`: a move by `d`, then what the blocks there do.
    pub(super) fn piston_move_entity(&mut self, id: i32, d: [f64; 3]) {
        // `BlockAttachedEntity.move`: any move at all takes a frame or painting off its wall.
        if d != [0.0; 3] && self.knock_off_hanging(id) {
            return;
        }
        if self.experimental_carts() && self.mobs.list.get(&id).is_some_and(|m| mob::vehicle::minecart::is_minecart(m.ty)) {
            return self.piston_moves_cart(id, d);
        }
        let free = self.entities.get(&id).map_or_else(|| self.mobs.list.get(&id).is_some_and(|m| m.no_physics), |e| e.no_physics);
        let d = if free { Some(d) } else { self.limit_piston_movement(id, d) };
        if self.entities.contains_key(&id) {
            self.push_light(id, d);
        } else {
            let world = self.world.clone();
            let arrow = self.mobs.list.get(&id).filter(|m| mob::projectile::proj(m).is_some());
            let solids = arrow.map_or_else(Vec::new, |m| self.solids_in_box(&super::projectile::arrow_tip(m).inflate(0.6, 0.6, 0.6)));
            self.with_mob_cx(id, d.unwrap_or_default(), |m, cx| mob::motion::piston_move(m, cx, d, |m| super::projectile::arrow_moved(&world, &solids, m)));
        }
    }

    /// `Entity.limitPistonMovement`: at most 0.51 blocks along each axis in a game tick. (Each
    /// move goes along one.) None: no further.
    pub(super) fn limit_piston_movement(&mut self, id: i32, d: [f64; 3]) -> Option<[f64; 3]> {
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= 1.0e-7 {
            return Some(d);
        }
        let now = self.world.game_time();
        if now != self.mobs.piston_tick {
            self.mobs.piston.clear();
            self.mobs.piston_tick = now;
        }
        let axis = (0..3).find(|&a| d[a] != 0.0)?;
        let gone = &mut self.mobs.piston.entry(id).or_default()[axis];
        let to = (d[axis] + *gone).clamp(-0.51, 0.51);
        let step = to - *gone;
        *gone = to;
        let mut mv = [0.0; 3];
        mv[axis] = step;
        (step.abs() > 1.0e-5_f32 as f64).then_some(mv)
    }

    /// Vanilla `Entity.move` from outside: as far as blocks let it.
    pub(super) fn nudge_entity(&mut self, id: i32, mv: [f64; 3]) {
        if self.entities.contains_key(&id) {
            self.nudge_light(id, mv);
        } else {
            self.with_mob_cx(id, mv, |m, cx| mob::motion::do_move(m, cx, mv));
        }
    }

    /// Runs `f`, which moves a mob by `d`, and what comes of it.
    pub(super) fn with_mob_cx<R>(&mut self, id: i32, d: [f64; 3], f: impl FnOnce(&mut Mob, &mut Cx) -> R) -> Option<R> {
        let m = self.mobs.list.get(&id)?;
        let scene = self.scene_in_box(id, &super::around::around_move(&m.bb(), d));
        let env = self.mob_env();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let r = {
            let m = self.mobs.list.get_mut(&id)?;
            f(m, &mut env.cx(&region, &scene, &mut out))
        };
        drop(scene);
        self.run_mob_actions(&env, &region, out);
        Some(r)
    }

    /// An entity's velocity (items, experience orbs and mobs).
    pub(super) fn entity_velocity(&self, id: i32) -> Option<[f64; 3]> {
        self.entities.as_now(id).map(|e| e.vel).or_else(|| self.mobs.list.get(&id).map(|m| m.vel))
    }

    /// Set an entity's velocity, also that of a boat or a mount a player's own client moves:
    /// the server's copy of it stands still between that client's moves, so only the client can
    /// take the speed.
    pub(super) fn throw_entity(&mut self, id: i32, vel: [f64; 3]) {
        match self.moved_by(id) {
            Some(p) => p.send(Event::MountVelocity { id, vel }),
            None => self.set_entity_velocity(id, vel),
        }
    }

    /// Add to an entity's velocity, also to that of what a player's own client moves.
    pub(super) fn add_entity_velocity(&mut self, id: i32, by: [f64; 3]) {
        let Some(v) = self.entity_velocity(id) else { return };
        let vel = std::array::from_fn(|i| v[i] + by[i]);
        match self.moved_by(id) {
            Some(p) => p.send(Event::MountImpulse { id, push: by, vel }),
            None => self.set_entity_velocity(id, vel),
        }
    }

    /// The player whose own client moves a boat or a mount, if one does.
    fn moved_by(&self, id: i32) -> Option<&Player> {
        let driver = self.mobs.list.get(&id).filter(|m| !m.controlled_by_mob)?.controller?;
        self.players.get(&driver).filter(|p| !p.server_steers)
    }

    /// Set an entity's velocity (a slime block launching it); viewers are told.
    pub(super) fn set_entity_velocity(&mut self, id: i32, vel: [f64; 3]) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.vel = vel;
            e.told.due = true;
        } else if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| m.ty != mob::types_gen::id::SHULKER) {
            // (`Shulker.setDeltaMovement` does nothing.)
            m.vel = vel;
            m.tracker.sync_velocity = true;
        }
    }
}

/// The mobs with a `pickUpItem` that calls `onItemPickup` first (others put the item on first).
fn takes_its_own_way(ty: u16) -> bool {
    use mob::types_gen::id::*;
    matches!(ty, PIGLIN | FOX | DOLPHIN | PANDA | SULFUR_CUBE)
}
