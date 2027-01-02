//! Vanilla's block update engine: `Level.setBlock` with its update flags, neighbour updates
//! in `CollectingNeighborUpdater` order, shape updates, scheduled block and fluid ticks, and
//! block events. Block behaviour (redstone, fluids, plants...) plugs in through the dispatch
//! functions at the bottom.

use super::near::ChunkSet;
use super::*;
use crate::data::behavior::{self, Support};
use crate::game::{Fall, Landing};
use crate::game::kind::{self, Kind};
use crate::world::ticks;

pub type P = [i32; 3];

/// `Block.UPDATE_*` flags.
pub mod fl {
    pub const NEIGHBORS: u32 = 1;
    pub const CLIENTS: u32 = 2;
    pub const INVISIBLE: u32 = 4;
    pub const IMMEDIATE: u32 = 8;
    pub const KNOWN_SHAPE: u32 = 16;
    pub const SUPPRESS_DROPS: u32 = 32;
    pub const MOVE_BY_PISTON: u32 = 64;
    pub const SKIP_SHAPE_ON_WIRE: u32 = 128;
    pub const SKIP_BE_SIDE_EFFECTS: u32 = 256;
    pub const SKIP_ON_PLACE: u32 = 512;
    /// (Not vanilla's.) Whoever changes the block sees to what it held by themselves.
    pub const HELD_IS_OUT: u32 = 1 << 16;
    pub const ALL: u32 = NEIGHBORS | CLIENTS;
    pub const ALL_IMMEDIATE: u32 = ALL | IMMEDIATE;
}

/// Vanilla `UPDATE_LIMIT`: how deep shape updates may recurse.
pub const UPDATE_LIMIT: i32 = 512;

// Directions in vanilla ordinal order.
pub const DOWN: u8 = 0;
pub const UP: u8 = 1;
pub const NORTH: u8 = 2;
pub const SOUTH: u8 = 3;
pub const WEST: u8 = 4;
pub const EAST: u8 = 5;
/// `NeighborUpdater.UPDATE_ORDER`.
pub const UPDATE_ORDER: [u8; 6] = [WEST, EAST, DOWN, UP, NORTH, SOUTH];
/// `BlockBehaviour.UPDATE_SHAPE_ORDER`.
pub const SHAPE_ORDER: [u8; 6] = [WEST, EAST, NORTH, SOUTH, DOWN, UP];
/// `Direction.values()`.
pub const ALL_DIRS: [u8; 6] = [DOWN, UP, NORTH, SOUTH, WEST, EAST];
/// `Direction.Plane.HORIZONTAL`.
pub const HORIZONTAL: [u8; 4] = [NORTH, EAST, SOUTH, WEST];
/// `Direction.Plane.VERTICAL`.
pub const VERTICAL: [u8; 2] = [UP, DOWN];

#[inline]
pub fn rel(p: P, d: u8) -> P {
    let (dx, dy, dz) = place::DIRS[d as usize];
    [p[0] + dx, p[1] + dy, p[2] + dz]
}

#[inline]
pub fn opposite(d: u8) -> u8 {
    d ^ 1
}

/// Clockwise seen from above (north -> east -> south -> west).
#[inline]
pub fn clockwise(d: u8) -> u8 {
    match d {
        NORTH => EAST,
        EAST => SOUTH,
        SOUTH => WEST,
        WEST => NORTH,
        x => x,
    }
}

#[inline]
pub fn counter_clockwise(d: u8) -> u8 {
    match d {
        NORTH => WEST,
        WEST => SOUTH,
        SOUTH => EAST,
        EAST => NORTH,
        x => x,
    }
}

#[inline]
pub fn axis(d: u8) -> u8 {
    d >> 1
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Upd {
    Shape { dir: u8, nstate: u16, pos: P, npos: P, flags: u32, limit: i32 },
    Simple { pos: P, block: u16, way: Way },
    Full { state: u16, pos: P, block: u16, way: Way, moved: bool },
    /// Neighbours of `src` in update order, skipping `skip` (6 = none); `idx` is the next one.
    Multi { src: P, block: u16, way: Way, skip: u8, idx: u8 },
    /// Wires that go on telling of their changes (`dust.rs`), those from `base` on.
    Dust { base: u32, moved: u32 },
}

/// Which way an update travels, where the world has `redstone_experiments`.
pub(super) type Way = Option<super::wire_experiment::Orientation>;

/// Vanilla `CollectingNeighborUpdater` state.
#[derive(Default)]
pub struct Updater {
    stack: Vec<Upd>,
    added: Vec<Upd>,
    /// How long the longest chain was.
    #[cfg(test)]
    pub longest: u32,
    count: u32,
}

impl Updater {
    /// No chain of updates is under way.
    #[inline]
    pub(super) fn idle(&self) -> bool {
        self.count == 0
    }

    pub(super) fn nothing_added(&self) -> bool {
        self.added.is_empty()
    }

    /// Something that was counted already is to be done after what was added so far.
    pub(super) fn go_on(&mut self, u: Upd) {
        self.added.push(u);
    }

    /// Count so many updates more, if the chain may still get as long as that (`most` below 0: it
    /// always may).
    pub(super) fn takes(&mut self, more: u32, most: i64) -> bool {
        let fits = most < 0 || self.count as i64 + more as i64 <= most;
        self.count += if fits { more } else { 0 };
        fits
    }
}

/// The block held water in itself (waterlogged, kelp, seagrass, a bubble column): on Bedrock
/// that water is a block in the spot's second layer.
const WAS_WET: u8 = 1;
/// The block was water. A Bedrock client that puts a block into water keeps the water in
/// the second layer on its own, also where Java's rules leave the block dry.
const WAS_WATER: u8 = 2;

fn water_before(prev: u16) -> u8 {
    if crate::world::encode::bedrock_water_layer(prev) {
        WAS_WET
    } else if behavior::fluid(prev).0 == behavior::WATER {
        WAS_WATER
    } else {
        0
    }
}

/// Does a Bedrock client need its second block layer sent for this change? Yes when the new
/// block holds water, when the old one did, and when a block other than water took the
/// place of water. Water that only flows or changes level never does.
fn water_layer_changes(was: u8, state: u16) -> bool {
    crate::world::encode::bedrock_water_layer(state) || was & WAS_WET != 0 || (was & WAS_WATER != 0 && behavior::fluid(state).0 != behavior::WATER)
}

/// When redstone torches went on or off lately (vanilla `RedstoneTorchBlock.RECENT_TOGGLES`).
#[derive(Default)]
pub struct Toggles {
    of: rustc_hash::FxHashMap<P, Vec<u64>>,
    /// When those long past were last cleared away.
    tidied: u64,
}

impl Toggles {
    fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        deal.map(&mut self.of, to, |l| &mut l.eng.torches.of);
    }

    /// For so many ticks a toggle counts.
    const COUNTS: u64 = 60;

    pub fn add(&mut self, p: P, now: u64) {
        if now.abs_diff(self.tidied) > 600 {
            self.tidied = now;
            self.of.retain(|_, t| t.last().is_some_and(|&t| now.saturating_sub(t) <= Self::COUNTS));
        }
        let t = self.of.entry(p).or_default();
        t.retain(|&t| now.saturating_sub(t) <= Self::COUNTS);
        t.push(now);
    }

    /// How often it has in the last 60 ticks.
    pub fn lately(&self, p: P, now: u64) -> usize {
        self.of.get(&p).map_or(0, |t| t.iter().filter(|&&t| now.saturating_sub(t) <= Self::COUNTS).count())
    }

    pub fn clear(&mut self) {
        self.of.clear();
    }
}

/// A place for each field of 4 by 4 blocks.
pub struct FieldWater([std::cell::Cell<P>; 64]);

impl Default for FieldWater {
    fn default() -> Self {
        FieldWater([const { std::cell::Cell::new([0; 3]) }; 64])
    }
}

impl std::ops::Deref for FieldWater {
    type Target = [std::cell::Cell<P>; 64];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Engine state the simulation carries.
#[derive(Default)]
pub struct Engine {
    pub upd: Updater,
    /// What wires know of their neighbours.
    pub dust: super::dust::Dust,
    /// What diodes know of theirs.
    pub ties: super::ties::Ties,
    /// Water that farmland found lately (only a hint where to look first).
    pub field_water: FieldWater,
    /// Positions whose blocks changed and are not sent yet (vanilla sends each changed block
    /// once, with its state at that moment, after the tick's block work).
    pub pending: Vec<P>,
    /// For so many ticks nobody looks who has a quiet turn: hardly anybody had one (`quiet_turns`).
    pub none_quiet: u32,
    /// In which tick `quiet_turns` looked last, and whose turn had ended then.
    pub ended: (u64, Vec<i32>),
    /// The blasts of this tick, whose rays others may walk.
    pub(super) blasts: super::blast::Blasts,
    /// What changed lately, for the anti-cheat.
    pub recent: crate::game::guard::Recent,
    pub pending_set: super::marked::Marked,
    /// Positions of block entities whose data changed and is not sent yet.
    pub pending_data: Vec<P>,
    /// Falling blocks that became blocks: the clients hear of it with the blocks.
    pub landed: Vec<Landing>,
    /// Where blocks began to fall and where they landed, for Bedrock clients.
    pub falls: Vec<Fall>,
    /// Of those, the ones that held water before the change (`WAS_*` bits, looked up only):
    /// Bedrock clients keep water in a second block layer that has to be sent as well.
    pub pending_water: rustc_hash::FxHashMap<P, u8>,
    /// Blocks that pistons put where they belong at the end of the last tick, and that Java
    /// players hear of in this one (`arrivals_told`), with the block entities that changed.
    pub arrived: Vec<P>,
    pub arrived_data: Vec<P>,
    pub arrived_water: rustc_hash::FxHashMap<P, u8>,
    /// Queued block events (vanilla `blockEvent`): position, block, two parameters.
    pub block_events: super::block_events::BlockEvents,
    /// The last place of the `/fill` that is putting blocks down. Vanilla walks through the box with one
    /// `MutableBlockPos` and hands that to the pistons it puts down: by the time they get their turn
    /// it says this place, so whatever stands there takes all those turns, before anybody else.
    /// (Told of their neighbours afterwards, the pistons get turns of their own.)
    pub fill_ends: Option<P>,
    /// The block ticks of this tick, while they run: a command block's `/clone` copies them too.
    pub due: std::sync::Arc<Vec<ticks::Scheduled>>,
    /// Shulker boxes that are open or moving: how many tenths open, and whether opening.
    pub box_lids: std::collections::BTreeMap<P, (u8, bool)>,
    /// Redstone torches toggled in the last 60 ticks (burnout).
    pub torches: Toggles,
    /// Comparator output signals (their block entity's `OutputSignal`).
    pub comparators: rustc_hash::FxHashMap<P, i32>,
    /// Vanilla `RedstoneWireBlock.shouldSignal` turned off: wires give no power while a wire
    /// works out its own.
    pub no_wire_signal: bool,
    /// The chunks whose blocks tick at random.
    pub living: super::plants::Living,
    /// Tests: every loaded chunk ticks, players or not.
    pub tick_all: bool,
    /// Moving piston block entities.
    pub pistons: super::pistons::Pistons,
    /// Vanilla `Level.randValue`: the random tick position generator.
    pub rand_value: i32,
    /// An entity that is out of its list while it moves (a flying projectile): its box, and
    /// whether it is an arrow. Pressure plates, tripwires and buttons count it too.
    pub mover: Option<(physics::Aabb, bool)>,
    /// The player whose shield last took a hit, and the tick (sim/melee.rs: under Bedrock's
    /// knockback rule the attacker is thrown back).
    pub last_block: Option<(i32, u64)>,
    /// Where the next damage to a player comes from, when it isn't the attacker's position
    /// (projectiles, blasts): read and cleared by `Sim::hurt` for shields.
    pub damage_from: Option<super::shield::DamageFrom>,
    /// Written to in place of an entity that is gone (sim/enchant_fx.rs).
    pub fx_gone: crate::game::enchant_fx::Worn,
    /// Players in a riptide spin attack (`autoSpinAttackTicks`), by id.
    pub spins: HashMap<i32, super::projectile::Spin>,
    /// The base damage and weapon of the attack being made, when a spin attack makes it
    /// (`autoSpinAttackDmg`, `autoSpinAttackItemStack`): read and cleared by the attack.
    pub spin_attack: Option<(f32, crate::game::ItemStack)>,
    /// Game event listeners: sculk sensors, shriekers, catalysts and listening mobs
    /// (gameevent.rs).
    pub listeners: super::gameevent::Listeners,
    /// Working mob spawners, trial spawners and vaults (spawners.rs).
    pub spawners: super::spawners::Spawners,
    /// The entity whose death is being heard, and the experience a sculk catalyst may take
    /// from it.
    pub dying: Option<(i32, i32)>,
    /// The player whose click is being handled: the cause of the game events it leads to.
    pub actor: Option<i32>,
    /// What stands at the seats of plugin blocks that somebody sits on (sim/whole.rs), with the
    /// first place of the block and which of its seats it is.
    pub seats: std::collections::BTreeMap<i32, super::whole::Seat>,
}

impl Engine {
    /// What is on land that others have now goes to them.
    pub(super) fn hand_over(&mut self, deal: &Deal, to: &mut Levels) {
        deal.list(&mut self.pending, |p| *p, to, |l| &mut l.eng.pending);
        self.pending_set.retain(|p| deal.at(*p).map(|a| to[a].as_mut().expect("it is here").eng.pending_set.insert(*p)).is_none());
        deal.list(&mut self.pending_data, |p| *p, to, |l| &mut l.eng.pending_data);
        deal.map(&mut self.pending_water, to, |l| &mut l.eng.pending_water);
        deal.list(&mut self.falls, |f| f.at, to, |l| &mut l.eng.falls);
        deal.list(&mut self.arrived, |p| *p, to, |l| &mut l.eng.arrived);
        deal.list(&mut self.arrived_data, |p| *p, to, |l| &mut l.eng.arrived_data);
        deal.map(&mut self.arrived_water, to, |l| &mut l.eng.arrived_water);
        self.block_events.retain(|e| deal.at(e.0).map(|a| to[a].as_mut().expect("it is here").eng.block_events.add(*e)).is_none());
        deal.tree(&mut self.box_lids, to, |l| &mut l.eng.box_lids);
        self.torches.hand_over(deal, to);
        deal.map(&mut self.comparators, to, |l| &mut l.eng.comparators);
        self.pistons.hand_over(deal, to);
        self.listeners.hand_over(deal, to);
        self.spawners.hand_over(deal, to);
        self.spins.retain(|id, spin| {
            let Some(a) = deal.one(*id) else { return true };
            to[a].as_mut().expect("it is here").eng.spins.insert(*id, spin.clone());
            false
        });
    }
}

/// Whether a block without a behaviour of its own in redstone does something all the same when a
/// neighbour changes: a table, because stone and the like are told far more often than anything
/// else.
pub(super) fn hears(state: u16) -> bool {
    static T: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let of = |b: &crate::data::blocks::BlockDef| {
            use super::interact::Ib;
            matches!(super::interact::ib(b.default), Ib::Sponge | Ib::FrostedIce | Ib::Skull)
                || matches!(b.name, "big_dripleaf" | "test_block" | "command_block" | "chain_command_block" | "repeating_command_block" | "structure_block")
        };
        registry().blocks.iter().map(of).collect()
    })[kind::block(state) as usize]
}

/// Whether nothing happens to a block when one beside it changes its shape (`Block.updateShape`
/// as it is): air, stone and their like, slime, honey, pistons. Most blocks beside a change are.
#[inline]
fn stays_as_it_is(state: u16) -> bool {
    static T: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    let of = |b: &crate::data::blocks::BlockDef| {
        let class = crate::data::items::block_extra(kind::block(b.default)).class;
        matches!(class, "Block" | "AirBlock" | "SlimeBlock" | "HoneyBlock" | "PistonBaseBlock" | "MovingPistonBlock") && !b.name.contains(':')
    };
    T.get_or_init(|| registry().blocks.iter().map(of).collect())[kind::block(state) as usize]
}

impl Sim {
    // ---------- reading ----------

    #[inline]
    pub(super) fn bs(&self, p: P) -> u16 {
        self.world.block_near(&self.near, p[0], p[1], p[2])
    }

    /// What power goes through there (`World::unlidded`).
    #[inline]
    pub(super) fn carrier(&self, p: P) -> u16 {
        self.world.unlidded(&self.near, p[0], p[1], p[2])
    }

    /// What things lean on there (`World::support`).
    #[inline]
    pub(super) fn sup(&self, p: P) -> u16 {
        self.world.support_near(&self.near, p[0], p[1], p[2])
    }

    /// Game time (ticks).
    #[inline]
    pub(super) fn game_time(&self) -> u64 {
        self.world.game_time()
    }

    // ---------- writing (vanilla Level.setBlock) ----------

    pub(super) fn set_block_flags(&mut self, p: P, state: u16, flags: u32) -> bool {
        self.set_block_limit(p, state, flags, UPDATE_LIMIT)
    }

    /// The data of a block that holds something and that `new` is about to take the place of
    /// (whoever looks into it sees it close); None if there is no such, or it stays with `new`.
    #[inline]
    fn held_before(&mut self, p: P, new: u16) -> Option<crate::nbt::Compound> {
        let (old, r) = (self.bs(p), registry());
        if !r.info(old).has(flag::BLOCK_ENTITY) || kind::block(old) == kind::block(new) || self.helper.is_some() {
            return None;
        }
        if crate::game::container::keeps_block_entity(r.block_of(old).name, r.block_of(new).name) {
            return None;
        }
        if kind::of(old) == Kind::MovingPiston {
            // (A block on its way holds nothing, and what is known of it need not be spelled out.)
            self.leave_block_entity(p);
            return None;
        }
        self.take_block_entity(p)
    }

    pub(super) fn set_block_limit(&mut self, p: P, state: u16, flags: u32, limit: i32) -> bool {
        if self.plugins.wants(crate::plugin::Ev::BlockChange) && !self.plugin_block_change(p, state) {
            return false;
        }
        let [x, y, z] = p;
        let noted = self.before_change(p, state);
        let held = if flags & (fl::SKIP_BE_SIDE_EFFECTS | fl::HELD_IS_OUT) == 0 { self.held_before(p, state) } else { None };
        // LevelChunk.setBlockState.
        let Some(prev) = self.world.set_block(x, y, z, state) else { return false };
        self.world.wrote_near(&self.near, p, state);
        if self.replaces_beyond_thought(prev, state) {
            return false;
        }
        if let Some(held) = noted {
            self.changed(p, prev, state, held);
        }
        if flags & fl::CLIENTS != 0 {
            // Noted here, before the block's own placing logic can change it again: what
            // counts is the water the clients last saw in this spot.
            let was = water_before(prev);
            if was != 0 {
                *self.eng.pending_water.entry(p).or_default() |= was;
            }
        }
        let r = registry();
        if let Some(mut held) = held {
            // `preRemoveSideEffects`: whatever takes a chest's place, what it held falls out.
            self.spill_block_entity(p, prev, &mut held);
        }
        if super::interact::ib(prev) != super::interact::Ib::None {
            // A jukebox's music stops, a lectern's book closes (interact.rs).
            self.block_replaced(p, prev, state, flags);
        }
        if self.containers.contains_key(&p) && !crate::game::container::keeps_block_entity(r.block_of(prev).name, r.block_of(state).name) {
            // Nobody was to hear of it: the inventory goes with the block.
            self.containers.remove(&p);
        }
        let block_changed = kind::block(prev) != kind::block(state);
        if block_changed {
            self.eng.comparators.remove(&p);
            if r.is_custom(prev) {
                // A plugin block's redstone goes with it (sim/plugins.rs).
                self.plugin_redstone_replaced(p);
            }
            if !self.eng.listeners.blocks.is_empty() {
                self.listener_replaced(p, prev, flags);
            }
            if !self.eng.spawners.is_empty() {
                self.spawner_replaced(p);
            }
        }
        if block_changed && kind::of(prev) == Kind::MovingPiston {
            // The moving block's entity finishes its move (`preRemoveSideEffects`).
            self.moving_removed(p, flags);
        }
        let moved = flags & fl::MOVE_BY_PISTON != 0;
        if (block_changed || matches!(kind::of(state), Kind::Rail | Kind::PoweredRail | Kind::DetectorRail)) && (flags & fl::NEIGHBORS != 0 || moved) {
            self.affect_neighbors_after_removal(prev, p, moved);
        }
        if kind::block(self.bs(p)) != kind::block(state) {
            return false;
        }
        if flags & fl::SKIP_ON_PLACE == 0 {
            self.on_place(state, p, prev, moved);
        }
        if block_changed && registry().info(state).has(flag::BLOCK_ENTITY) && kind::block(self.bs(p)) == kind::block(state) {
            // Sculk hears from the moment it stands there, not from its first tick.
            self.listeners_arrived(vec![p]);
            if let Some(l) = self.eng.listeners.blocks.get_mut(&p) {
                l.placed = true;
            }
        }
        // Level.setBlock.
        if self.bs(p) == state {
            if flags & fl::CLIENTS != 0 {
                self.mark_changed(p);
            }
            // `updatePOIOnBlockStateChange` (job blocks, beds, bells: mob/poi.rs).
            let task = self.knows().is_none() && self.cmd.task;
            if crate::game::mob::poi::kind_of(prev) != crate::game::mob::poi::kind_of(state) {
                self.mobs.poi.block_changed(p, prev, state, task);
            }
            if flags & fl::NEIGHBORS != 0 {
                self.update_neighbors_at(p, kind::block(prev));
                if behavior::analog_output(state) {
                    self.update_neighbour_for_output_signal(p, kind::block(state));
                }
            }
            if flags & fl::KNOWN_SHAPE == 0 && limit > 0 {
                if registry().info(prev).has(flag::WHOLE) {
                    self.whole_changed(p, prev, state, flags, limit - 1);
                }
                let nf = flags & !(fl::NEIGHBORS | fl::SUPPRESS_DROPS);
                if matches!(kind::of(state), Kind::Repeater | Kind::Comparator | Kind::Observer) && kind::only_power(prev, state) && self.tied_shapes(state, p, nf, limit - 1) {
                    return true;
                }
                self.update_indirect_neighbour_shapes(prev, p, nf, limit - 1);
                self.update_neighbour_shapes(state, p, nf, limit - 1);
                self.update_indirect_neighbour_shapes(state, p, nf, limit - 1);
            }
        }
        true
    }

    /// `setBlockAndUpdate`.
    #[inline]
    pub(super) fn set_and_update(&mut self, p: P, state: u16) -> bool {
        self.set_block_flags(p, state, fl::ALL)
    }

    /// Vanilla `removeBlock`: what is left is the block's fluid (or air).
    pub(super) fn remove_block(&mut self, p: P, moved: bool) -> bool {
        let state = self.bs(p);
        self.block_leaving(state, p);
        let rest = super::super::fluid::legacy_block(state);
        self.set_block_flags(p, rest, fl::ALL | if moved { fl::MOVE_BY_PISTON } else { 0 })
    }

    /// Vanilla `destroyBlock`: break particles, drops (no tool), then the fluid or air left.
    pub(super) fn destroy_block_world(&mut self, p: P, drop: bool, limit: i32) -> bool {
        self.destroy_block_by(p, drop, limit, None)
    }

    /// `destroyBlock` with the entity that broke the block (the loot's "this").
    pub(super) fn destroy_block_by(&mut self, p: P, drop: bool, limit: i32, by: Option<i32>) -> bool {
        self.destroy_block_told(p, drop, limit, by, 0)
    }

    /// The same, `told` as broken by whom (`Event::BlockBroken`).
    pub(super) fn destroy_block_told(&mut self, p: P, drop: bool, limit: i32, by: Option<i32>, told: i32) -> bool {
        let p = self.first_place(p);
        let state = self.bs(p);
        if registry().info(state).has(flag::AIR) || self.beyond_thought() {
            return false;
        }
        // Plugins are asked before the drops, so a block they keep drops nothing.
        if self.plugins.wants(crate::plugin::Ev::BlockChange) && !self.plugin_block_destroy(p, state) {
            return false;
        }
        self.broadcast(Event::BlockBroken { by: told, x: p[0], y: p[1], z: p[2], state });
        if drop {
            self.drop_block_resources_by(state, p, by);
        }
        self.block_leaving(state, p);
        // (What a container holds falls out, whatever `drop` says.)
        let rest = super::super::fluid::legacy_block(state);
        let done = self.set_block_limit(p, rest, fl::ALL, limit);
        if done {
            self.game_event_at(GameEvent::BlockDestroy, p, GameCtx::by_block(by, state));
        }
        done
    }

    /// Vanilla `Block.dropResources` without a tool: the loot table, plus a container's items.
    pub(super) fn drop_block_resources(&mut self, state: u16, p: P) {
        self.drop_block_resources_by(state, p, None);
    }

    fn drop_block_resources_by(&mut self, state: u16, p: P, by: Option<i32>) {
        if self.beyond_thought() {
            return;
        }
        self.drop_loot_of(state, p, by);
        // `spawnAfterBreak`.
        self.infested_broken(p, state, None);
    }

    /// Queue a block for sending to clients (once, at its state when sent).
    pub(super) fn mark_changed(&mut self, p: P) {
        if self.eng.pending_set.insert(p) {
            self.eng.pending.push(p);
        }
    }

    /// A block that was `old` is another now, without anybody having heard of it: only the
    /// clients are to be told.
    pub(super) fn changed_quietly(&mut self, p: P, old: u16) {
        let was = water_before(old);
        if was != 0 {
            *self.eng.pending_water.entry(p).or_default() |= was;
        }
        self.mark_changed(p);
    }

    /// Queue a block entity's data for sending, after the block changes: once, as it is by then.
    pub(super) fn mark_data(&mut self, p: P) {
        self.eng.pending_data.push(p);
    }

    /// Send the blocks changed since the last call, and the block entities whose data did.
    pub(super) fn send_block_changes(&mut self) {
        if !self.eng.falls.is_empty() {
            let mut falls = std::mem::take(&mut self.eng.falls);
            // (Something else may be there by now.)
            falls.retain(|f| self.bs(f.at) == f.state);
            self.broadcast(Event::BedrockFalls(falls));
        }
        self.tell_block_changes();
        if !self.eng.landed.is_empty() {
            let landed = std::mem::take(&mut self.eng.landed);
            let gone = landed.iter().map(|l| l.id).collect();
            self.broadcast(Event::FallsLanded(landed));
            self.broadcast(Event::EntitiesRemoved(gone));
        }
    }

    fn tell_block_changes(&mut self) {
        self.tell_blocks(None);
    }

    /// `PistonMovingBlockEntity.tick` for all, and what it does to blocks. Vanilla tells of
    /// block changes before that part of a tick, so clients hear that a push is over one tick
    /// after it is. A Java client moves its own player along, in two ticks of its own from when
    /// it heard of the piston; told of the end two ticks later, one whose ticks come unevenly
    /// (a slow computer) misses a step, and falls through the block that should have lifted it.
    /// Bedrock players hear of it at once: their piston is another (`Event::PistonArm`).
    pub(super) fn pistons_turn(&mut self) {
        if self.eng.pistons.none() {
            return;
        }
        // What changed before is told by itself.
        self.send_block_changes();
        self.tick_pistons();
        if self.eng.pending.is_empty() && self.eng.pending_data.is_empty() {
            return;
        }
        self.eng.arrived.extend_from_slice(&self.eng.pending);
        self.eng.arrived_data.extend_from_slice(&self.eng.pending_data);
        self.eng.arrived_water.extend(self.eng.pending_water.iter());
        if self.players.values().any(|p| p.snap.edition == Edition::Bedrock) {
            self.tell_blocks(Some(Edition::Bedrock));
        } else {
            // (The world is another from here on, also for those who have yet to hear of it.)
            if self.s.guard.any() {
                self.eng.recent.note(self.tick, &self.eng.pending);
            }
            self.eng.pending.clear();
            self.eng.pending_set.clear();
            self.eng.pending_data.clear();
            self.eng.pending_water.clear();
        }
    }

    /// Java players hear of what `pistons_turn` kept for them.
    pub(super) fn arrivals_told(&mut self) {
        if self.eng.arrived.is_empty() && self.eng.arrived_data.is_empty() {
            return;
        }
        let (arrived, data) = (std::mem::take(&mut self.eng.arrived), std::mem::take(&mut self.eng.arrived_data));
        // (What changed since goes to everybody, as it is now.)
        self.send_block_changes();
        self.eng.pending_set.extend(arrived.iter().copied());
        self.eng.pending = arrived;
        self.eng.pending_data = data;
        self.eng.pending_water = std::mem::take(&mut self.eng.arrived_water);
        self.tell_blocks(Some(Edition::Java));
    }

    /// Tell everybody what is really in rock that was left out of their chunks and does not lie
    /// hidden any more, before they hear of what laid it open.
    pub(super) fn tell_bared(&mut self) {
        let bared = self.world.bared();
        self.tell_these(None, bared);
    }

    /// Tell of these blocks as they are given.
    pub(super) fn tell_these(&mut self, only: Option<Edition>, sections: Vec<SectionChange>) {
        if sections.iter().map(|s| s.blocks.len()).sum::<usize>() >= ManyBlocks::FROM {
            return self.broadcast_only(only, Event::ManyBlocks(ManyBlocks { sections, bedrock: Default::default() }));
        }
        for s in sections {
            match s.blocks[..] {
                [(at, state, layer)] => {
                    let [x, y, z] = s.pos(at);
                    self.broadcast_only(only, Event::BlockChanged { x, y, z, state, layer });
                }
                _ => self.broadcast_only(only, Event::BlocksChanged(s)),
            }
        }
    }

    /// Tell everybody of the queued changes, or only the players of one edition.
    fn tell_blocks(&mut self, only: Option<Edition>) {
        self.tell_bared();
        if self.eng.pending.is_empty() {
            if !self.eng.pending_data.is_empty() {
                self.send_data(&[], only);
            }
            return;
        }
        let list = std::mem::take(&mut self.eng.pending);
        self.eng.pending_set.clear();
        if self.s.guard.any() {
            self.eng.recent.note(self.tick, &list);
        }
        let water = std::mem::take(&mut self.eng.pending_water);
        // By chunk section, in the order they changed (`ChunkHolder.broadcastChanges`).
        let mut sections: Vec<SectionChange> = Vec::new();
        let mut index: HashMap<P, usize> = HashMap::new();
        for &p in &list {
            let section = SectionChange::section_of(p);
            // (Mostly the section of the block before.)
            let i = match sections.last() {
                Some(s) if s.section == section => sections.len() - 1,
                _ => *index.entry(section).or_insert_with(|| {
                    sections.push(SectionChange::new(section, Vec::new()));
                    sections.len() - 1
                }),
            };
            sections[i].blocks.push((SectionChange::pack(p), 0, false));
        }
        // Whether more is to be told of one of them than what it is.
        let mut more = false;
        for s in &mut sections {
            self.world.read_places(s.section, s.blocks.iter_mut().map(|b| (b.0, &mut b.1)));
            let of = s.section;
            for (at, state, layer) in &mut s.blocks {
                let was = if water.is_empty() { 0 } else { water.get(&SectionChange::place(of, *at)).copied().unwrap_or(0) };
                *layer = water_layer_changes(was, *state);
                more |= super::interact::ib(*state) != super::interact::Ib::None;
            }
        }
        self.tell_these(only, sections);
        if more {
            for &p in &list {
                self.block_sent(p, self.world.get_block(p[0], p[1], p[2]));
            }
        }
        if !self.eng.pending_data.is_empty() {
            self.send_data(&list, only);
        }
        self.plugin_glow_keep(&list);
    }

    /// The data queued by `mark_data`. The blocks of `sent` have just gone out, those that show
    /// something of their data with it.
    fn send_data(&mut self, sent: &[P], only: Option<Edition>) {
        let sent: rustc_hash::FxHashSet<P> = sent.iter().copied().collect();
        let mut done = rustc_hash::FxHashSet::default();
        for p in std::mem::take(&mut self.eng.pending_data) {
            if !done.insert(p) {
                continue;
            }
            let [x, y, z] = p;
            let state = self.world.get_block(x, y, z);
            let Some(ty) = crate::data::block_entities::of(registry().block_index(state)) else { continue };
            if sent.contains(&p) && self.block_entity_event(p, state).is_some() {
                continue;
            }
            let mut data = self.world.block_entity(x, y, z).unwrap_or_default();
            if let Some(crate::game::machine::Machine::Beacon(b)) = self.containers.get(&p).and_then(|c| c.machine.as_ref())
                && b.levels > 0
            {
                data.insert("Levels", crate::nbt::Tag::Int(b.levels));
            }
            self.broadcast_only(only, Event::BlockEntityData { x, y, z, state, ty, data: Arc::new(data) });
        }
    }

    // ---------- neighbour updates (vanilla CollectingNeighborUpdater) ----------

    fn add_and_run(&mut self, u: Upd) {
        let running = self.eng.upd.count > 0;
        // Vanilla `maxChainedNeighborUpdates` (server.properties, below 0: no limit).
        let max = self.knows().map_or_else(|| self.cmd.admin.settings.max_chained_neighbor_updates, |s| s.chain_limit) as i64;
        let too_many = max >= 0 && self.eng.upd.count as i64 >= max;
        self.eng.upd.count += 1;
        if !too_many {
            if running {
                self.eng.upd.added.push(u);
            } else {
                self.eng.upd.stack.push(u);
            }
        } else if self.eng.upd.count as i64 - 1 == max {
            log::error!("Too many chained neighbor updates. Skipping the rest.");
        }
        if !running {
            self.run_updates();
        }
    }

    fn run_updates(&mut self) {
        while !self.eng.upd.stack.is_empty() || !self.eng.upd.added.is_empty() {
            if self.helper.is_some() && crate::world::over::spoiled() {
                break;
            }
            while let Some(u) = self.eng.upd.added.pop() {
                self.eng.upd.stack.push(u);
            }
            if self.debug.wants(debug_views::UPDATES) {
                self.tell_updates();
            }
            loop {
                let top = self.eng.upd.stack.len() - 1;
                let more = self.run_next(top);
                if !more {
                    self.eng.upd.stack.pop();
                    break;
                }
                if !self.eng.upd.added.is_empty() {
                    break;
                }
            }
        }
        self.eng.upd.stack.clear();
        self.eng.upd.added.clear();
        #[cfg(test)]
        {
            self.eng.upd.longest = self.eng.upd.longest.max(self.eng.upd.count);
        }
        self.eng.upd.count = 0;
        self.eng.dust.stop();
    }

    /// The blocks the update on top is about to reach, for operators who look at them
    /// (`NeighborUpdates.forEachUpdatedPos`).
    fn tell_updates(&self) {
        let Some(&top) = self.eng.upd.stack.last() else { return };
        match top {
            Upd::Shape { pos, .. } | Upd::Simple { pos, .. } | Upd::Full { pos, .. } => self.tell_update(pos),
            Upd::Dust { .. } => {}
            Upd::Multi { src, skip, .. } => UPDATE_ORDER.iter().filter(|&&d| d != skip).for_each(|&d| self.tell_update(rel(src, d))),
        }
    }

    /// Run the next step of the update at stack index `i`; whether it has more steps.
    fn run_next(&mut self, i: usize) -> bool {
        match self.eng.upd.stack[i] {
            Upd::Shape { dir, nstate, pos, npos, flags, limit } => {
                self.exec_shape_update(dir, pos, npos, nstate, flags, limit);
                false
            }
            Upd::Simple { pos, block, way } => {
                let state = self.bs(pos);
                self.exec_neighbor_changed(state, pos, block, way, false);
                false
            }
            Upd::Full { state, pos, block, way, moved } => {
                self.exec_neighbor_changed(state, pos, block, way, moved);
                false
            }
            Upd::Dust { base, mut moved } => {
                let more = self.dust_goes_on(base as usize, &mut moved);
                if let Upd::Dust { moved: known, .. } = &mut self.eng.upd.stack[i] {
                    *known = moved;
                }
                more
            }
            Upd::Multi { src, block, way, skip, idx } => {
                let dir = UPDATE_ORDER[idx as usize];
                let mut next = idx + 1;
                if (next as usize) < 6 && UPDATE_ORDER[next as usize] == skip {
                    next += 1;
                }
                // An update that has no way of its own sets out in any, the same for all six.
                let out = way.or_else(|| self.set_out((skip < 6).then(|| opposite(skip)), None));
                if let Upd::Multi { idx, way, .. } = &mut self.eng.upd.stack[i] {
                    (*idx, *way) = (next, out);
                }
                let npos = rel(src, dir);
                let state = self.bs(npos);
                self.exec_neighbor_changed(state, npos, block, out.map(|o| o.with_front(dir)), false);
                (next as usize) < 6
            }
        }
    }

    /// `updateNeighborsAt`: every neighbour in update order.
    pub(super) fn update_neighbors_at(&mut self, p: P, block: u16) {
        self.update_neighbors_except(p, block, 6);
    }

    /// `updateNeighborsAtExceptFromFacing` (`skip` 6 = none).
    pub(super) fn update_neighbors_except(&mut self, p: P, block: u16, skip: u8) {
        self.update_neighbors_way(p, block, skip, None);
    }

    /// The same, for an update that travels a certain way.
    pub(super) fn update_neighbors_way(&mut self, p: P, block: u16, skip: u8, way: Way) {
        let idx = if UPDATE_ORDER[0] == skip { 1 } else { 0 };
        self.add_and_run(Upd::Multi { src: p, block, way, skip, idx });
    }

    /// `neighborChanged(pos, block)`: the block at `p` hears that `block` next to it changed.
    pub(super) fn neighbor_changed(&mut self, p: P, block: u16) {
        self.neighbor_changed_way(p, block, None);
    }

    /// `neighborChanged(pos, block, orientation)`.
    pub(super) fn neighbor_changed_way(&mut self, p: P, block: u16, way: Way) {
        self.add_and_run(Upd::Simple { pos: p, block, way });
    }

    /// `neighborChanged(state, pos, block, movedByPiston)`.
    pub(super) fn neighbor_changed_state(&mut self, state: u16, p: P, block: u16, moved: bool) {
        self.neighbor_changed_full(state, p, block, None, moved);
    }

    /// `neighborChanged(state, pos, block, orientation, movedByPiston)`.
    pub(super) fn neighbor_changed_full(&mut self, state: u16, p: P, block: u16, way: Way, moved: bool) {
        self.add_and_run(Upd::Full { state, pos: p, block, way, moved });
    }

    /// `neighborShapeChanged`: the block at `p` re-checks its shape against `npos`.
    pub(super) fn neighbor_shape_changed(&mut self, dir: u8, p: P, npos: P, nstate: u16, flags: u32, limit: i32) {
        self.add_and_run(Upd::Shape { dir, nstate, pos: p, npos, flags, limit });
    }

    /// `BlockState.updateNeighbourShapes`.
    pub(super) fn update_neighbour_shapes(&mut self, state: u16, p: P, flags: u32, limit: i32) {
        for d in SHAPE_ORDER {
            self.neighbor_shape_changed(opposite(d), rel(p, d), p, state, flags, limit);
        }
    }

    pub(super) fn exec_shape_update(&mut self, dir: u8, p: P, npos: P, nstate: u16, flags: u32, limit: i32) {
        let cur = self.bs(p);
        if flags & fl::SKIP_SHAPE_ON_WIRE == 0 || kind::of(cur) != Kind::Wire {
            let new = self.update_shape(cur, p, dir, npos, nstate);
            self.update_or_destroy(cur, new, p, flags, limit);
        }
    }

    /// `Block.updateOrDestroy`.
    pub(super) fn update_or_destroy(&mut self, old: u16, new: u16, p: P, flags: u32, limit: i32) {
        if new != old {
            if registry().info(new).has(flag::AIR) {
                self.destroy_block_world(p, flags & fl::SUPPRESS_DROPS == 0, limit);
            } else {
                self.set_block_limit(p, new, flags & !fl::SUPPRESS_DROPS, limit);
            }
        }
    }

    /// A step of `StructureTemplate.updateShapeAtEdge`: a block and the one on a side of it take the shape
    /// they give each other.
    pub(super) fn shape_face(&mut self, p: P, dir: u8, flags: u32) {
        let np = rel(p, dir);
        let (s, ns) = (self.bs(p), self.bs(np));
        let new = self.update_shape(s, p, dir, np, ns);
        if new != s {
            self.set_block_flags(p, new, flags);
        }
        let there = self.update_shape(ns, np, opposite(dir), p, new);
        if there != ns {
            self.set_block_flags(np, there, flags);
        }
    }

    /// `Block.updateFromNeighbourShapes`.
    pub(super) fn update_from_neighbour_shapes(&mut self, state: u16, p: P) -> u16 {
        if stays_as_it_is(state) {
            return state;
        }
        let mut s = state;
        for d in SHAPE_ORDER {
            let np = rel(p, d);
            let ns = self.bs(np);
            s = self.update_shape(s, p, d, np, ns);
        }
        s
    }

    /// Whether there is a comparator that `update_neighbour_for_output_signal` would tell.
    pub(super) fn comparator_beside(&self, p: P) -> bool {
        HORIZONTAL.into_iter().any(|d| {
            let np = rel(p, d);
            self.world.loaded_block_near(&self.near, np[0], np[1], np[2]).is_some_and(|s| {
                kind::of(s) == Kind::Comparator || conductor(self.carrier(np)) && kind::of(self.bs(rel(np, d))) == Kind::Comparator
            })
        })
    }

    /// `Level.updateNeighbourForOutputSignal`: comparators next to (or behind a conductor
    /// next to) a block whose analog output may have changed.
    pub(super) fn update_neighbour_for_output_signal(&mut self, p: P, block: u16) {
        for d in HORIZONTAL {
            let mut np = rel(p, d);
            let Some(s) = self.world.loaded_block_near(&self.near, np[0], np[1], np[2]) else { continue };
            if kind::of(s) == Kind::Comparator {
                self.neighbor_changed_state(s, np, block, false);
            } else if conductor(self.carrier(np)) {
                np = rel(np, d);
                let s = self.bs(np);
                if kind::of(s) == Kind::Comparator {
                    self.neighbor_changed_state(s, np, block, false);
                }
            }
        }
    }

    // ---------- scheduled ticks and block events ----------

    pub(super) fn schedule_block(&self, p: P, block: u16, delay: u32, priority: i8) {
        self.world.schedule_tick(ticks::Kind::Block, p, block, delay, priority);
    }

    pub(super) fn schedule_fluid(&self, p: P, fluid: u8, delay: u32) {
        self.world.schedule_tick(ticks::Kind::Fluid, p, fluid as u16, delay, 0);
    }

    pub(super) fn has_block_tick(&self, p: P, block: u16) -> bool {
        self.world.has_tick(ticks::Kind::Block, p, block)
    }

    pub(super) fn will_tick_this_tick(&self, p: P, block: u16) -> bool {
        self.world.will_tick(ticks::Kind::Block, p, block)
    }

    /// Queue a block event (vanilla `blockEvent`), run after this tick's block ticks.
    pub(super) fn block_event(&mut self, p: P, block: u16, a: i32, b: i32) {
        self.eng.block_events.add((p, block, a, b));
    }

    /// The chunks of the players around whom this level goes on.
    pub(super) fn kept_going(&self) -> Vec<(i32, i32)> {
        let spectators = self.rules.bool("spectators_generate_chunks");
        self.players.values().filter(|p| p.keeps_going(spectators)).map(|p| p.chunk()).collect()
    }

    /// Whether scheduled ticks, block events and block entities of a chunk go on (`shouldTickBlocksAt`):
    /// loaded with its neighbours, and up to one chunk further from a player than entities tick.
    pub(super) fn chunk_ticks(&self, cp: ChunkPos) -> bool {
        self.goes_on(cp, 1, self.forced.blocks_tick((cp.x, cp.z)))
    }

    /// Whether scheduled ticks and block entities of a chunk that goes on have their turns: not before its entities are
    /// there (`isPositionTickingWithEntitiesLoaded`, `LevelChunk.isTicking`), so that a pressure plate stays down
    /// under what stood on it when the world was saved.
    pub(super) fn all_there(&self, cp: ChunkPos) -> bool {
        self.eng.tick_all || self.entities_loaded((cp.x, cp.z))
    }

    /// Whether entities tick in a chunk, plants grow and storms strike (`inEntityTickingRange`).
    pub(super) fn chunk_lives(&self, cp: ChunkPos) -> bool {
        self.goes_on(cp, 0, self.forced.entities_tick((cp.x, cp.z)))
    }

    fn goes_on(&self, cp: ChunkPos, more: i32, forced: bool) -> bool {
        if self.eng.tick_all {
            return self.world.is_loaded(cp);
        }
        let d = self.s.simulation_distance + more;
        let spectators = self.rules.bool("spectators_generate_chunks");
        let near = forced
            || self.players.values().filter(|p| p.keeps_going(spectators)).any(|p| {
                let (px, pz) = p.chunk();
                (cp.x - px).abs() <= d && (cp.z - pz).abs() <= d
            });
        near && self.world.is_loaded(cp) && self.surrounded(cp)
    }

    /// The other levels have no time of their own (`DerivedLevelData`): what the functions of the
    /// overworld's tick do in them counts from the new one, and it goes on where nobody is.
    pub(super) fn others_follow(&self, now: u64) {
        use crate::world::dim::Dim;
        Dim::all().filter(|&d| d != Dim::Overworld).filter_map(|d| self.worlds.opened(d)).for_each(|w| w.set_game_time(now));
    }

    /// One game tick of scheduled block ticks, fluid ticks and block events (vanilla
    /// `ServerLevel.tick`, the parts before entities).
    pub(super) fn tick_level(&mut self) {
        // The game time is the overworld's: it moves on there, the other levels follow.
        let own = self.dim() == crate::world::dim::Dim::Overworld;
        let now = if let Some(s) = self.knows() { s.now } else if own { self.world.game_time() + 1 } else { self.worlds.overworld.game_time() };
        self.world.set_game_time(now);
        if own && self.knows().is_none() {
            self.others_follow(now);
        }
        // `ServerLevel.tickTime`: scheduled functions run once the game time has moved on, so
        // that what they do to blocks has its tick in the next tick, not in this one.
        // (With levels side by side there is none to run.)
        if own && self.knows().is_none() {
            self.tick_schedule();
            self.tick_rising();
            self.enter(crate::world::dim::Dim::Overworld);
        }
        // The debug world stands still.
        if self.world.is_debug() {
            return;
        }
        self.post_process_chunks();
        self.dust_rests();
        self.ties_rest();
        self.think_meanwhile();
        self.eng.pistons.handling_tick = true;
        let near = ChunkSet::around(self.kept_going(), self.s.simulation_distance + 1);
        for k in [ticks::Kind::Block, ticks::Kind::Fluid] {
            self.changes_by(Some(if matches!(k, ticks::Kind::Block) { crate::plugin::BlockCause::BlockTick } else { crate::plugin::BlockCause::Fluid }));
            let due = {
                let me = &*self;
                // Never ask the world (chunk locks) while holding the ticks lock: see due_chunks.
                let candidates = me.world.here().ticks.lock().due_chunks(k, now, &|cp| me.eng.tick_all || near.contains((cp.x, cp.z)) || me.forced.blocks_tick((cp.x, cp.z)));
                let (ticking, early): (HashSet<ChunkPos>, HashSet<ChunkPos>) = candidates.into_iter().filter(|&cp| me.chunk_ticks(cp)).partition(|&cp| me.all_there(cp));
                let mut ticks = me.world.here().ticks.lock();
                early.into_iter().for_each(|cp| ticks.start(k, cp, now));
                ticks.collect(k, now, 65536, &mut |cp| ticking.contains(&cp))
            };
            let due = std::sync::Arc::new(due);
            if k == ticks::Kind::Block {
                self.eng.due = due.clone();
            }
            self.plugins_may_look(|s| s.run_due(k, &due));
            self.eng.due = Default::default();
            self.world.here().ticks.lock().end_tick();
            self.think_on();
        }
        self.eng.pistons.handling_tick = false;
        self.changes_by(Some(crate::plugin::BlockCause::RandomTick));
        self.random_ticks();
        self.think_on();
        self.arrivals_told();
        self.send_block_changes();
        self.changes_by(Some(crate::plugin::BlockCause::Piston));
        self.plugins_may_look(|s| s.run_block_events());
        self.changes_by(None);
        self.think_on();
    }

    /// `ServerLevel.runBlockEvents`. What is to happen where blocks don't tick waits till they do.
    pub(super) fn run_block_events(&mut self) {
        let mut later = super::block_events::BlockEvents::default();
        while let Some((p, block, a, b)) = self.eng.block_events.first() {
            if !self.chunk_ticks(ChunkPos::of_block(p[0], p[2])) {
                later.add((p, block, a, b));
                continue;
            }
            let state = self.bs(p);
            self.turn_of_block(p);
            if kind::block(state) == block && self.trigger_event(state, p, a, b) {
                self.broadcast_near(pos_f(p), 64.0, Event::BlockAction { x: p[0], y: p[1], z: p[2], action: a as u8, param: b as u8, block });
            }
        }
        self.eng.block_events = later;
    }

    // ---------- behaviour dispatch ----------

    /// Vanilla `neighborChanged`.
    pub(super) fn exec_neighbor_changed(&mut self, state: u16, p: P, block: u16, way: Way, moved: bool) {
        if self.hears_beyond_thought(state) {
            return;
        }
        if registry().is_custom(state) {
            // Plugin blocks hear redstone through their plugin (sim/plugins.rs).
            self.plugin_block_neighbor_changed(state, p);
        }
        match kind::of(state) {
            Kind::Air => {}
            Kind::Other if !hears(state) => {}
            Kind::Other => {
                self.flora_neighbor_changed(state, p);
                self.block_neighbor_changed(state, p, block);
                self.test_block_neighbor_changed(state, p);
                self.command_block_neighbor_changed(state, p);
                self.structure_block_neighbor_changed(state, p);
            }
            Kind::Liquid => self.liquid_neighbor_changed(state, p),
            k => self.redstone_neighbor_changed(k, state, p, block, way, moved),
        }
        if behavior::fluid(state).0 != 0 && kind::of(state) != Kind::Liquid {
            // Waterlogged blocks keep their fluid moving (vanilla does it from updateShape;
            // nothing to do here).
        }
    }

    /// Vanilla `updateShape`: the block's new state after its neighbour in `dir` changed.
    pub(super) fn update_shape(&mut self, state: u16, p: P, dir: u8, npos: P, nstate: u16) -> u16 {
        if stays_as_it_is(state) {
            return state;
        }
        if self.helper.is_some() && super::interact::ib(state) != super::interact::Ib::None && self.beyond_thought() {
            return state;
        }
        // (A piece of a plugin block next to which another piece of it is gone.)
        if !self.whole_holds(state, p, npos, nstate) {
            return super::super::fluid::legacy_block(state);
        }
        // Plants handle their own fluids (kelp, waterlogged leaves).
        if let Some(s) = self.plant_update_shape(state, p, dir, nstate) {
            return s;
        }
        if let Some(s) = self.flora_update_shape(state, p, dir, nstate) {
            return s;
        }
        if let Some(s) = self.fire_update_shape(state, p, dir, nstate) {
            return s;
        }
        if let Some(s) = self.speleothem_update_shape(state, p, dir, nstate) {
            return s;
        }
        if let Some(s) = self.falling_update_shape(state, p) {
            return s;
        }
        if let Some(s) = self.multiface_update_shape(state, p, dir) {
            return s;
        }
        self.hive_neighbour_changed(state, p, nstate);
        self.scaffolding_update_shape(state, p);
        if super::interact::ib(state) == super::interact::Ib::CreakingHeart {
            self.schedule_block(p, kind::block(state), 1, 0);
        }
        // Fluids inside the block flow again (waterlogged blocks, liquids).
        let (fk, _, _) = behavior::fluid(state);
        if fk != 0 {
            // Some look first whether they can stay, and leave their water alone if not.
            if matches!(crate::data::items::block_extra(kind::block(state)).class, "SeagrassBlock" | "SeaPickleBlock" | "LadderBlock" | crate::data::items::PANEL | "HangingRootsBlock" | "CoralPlantBlock" | "CoralFanBlock" | "CoralWallFanBlock" | "WallSignBlock" | "StandingSignBlock" | "CeilingHangingSignBlock")
                && place::shape_from(&self.world, p, state, dir, nstate) == crate::data::generated::AIR
            {
                return crate::data::generated::AIR;
            }
            self.fluid_shape_update(state, p, fk, dir, nstate);
        }
        match kind::of(state) {
            Kind::Air => state,
            Kind::Liquid => if dir == UP { super::fluids::covered(state, nstate) } else { state },
            Kind::BubbleColumn => self.bubble_column_shape(state, p, dir, nstate),
            Kind::Other => {
                let s = place::shape_from(&self.world, p, state, dir, nstate);
                self.block_shape(s, p)
            }
            k => self.redstone_update_shape(k, state, p, dir, npos, nstate),
        }
    }

    /// Vanilla `updateIndirectNeighbourShapes` (redstone wire diagonals).
    pub(super) fn update_indirect_neighbour_shapes(&mut self, state: u16, p: P, flags: u32, limit: i32) {
        if kind::of(state) == Kind::Wire {
            self.wire_indirect_shapes(state, p, flags, limit);
        }
    }

    /// Vanilla `onPlace` (also for state changes of the same block).
    fn on_place(&mut self, state: u16, p: P, old: u16, moved: bool) {
        if self.beyond_thought_of(state) {
            return;
        }
        match kind::of(state) {
            Kind::Air => {}
            Kind::Other => {
                self.fire_on_place(state, p, old);
                self.falling_on_place(state, p);
                self.scaffolding_on_place(state, p);
                self.turtle_egg_on_place(state, p, old);
                self.frogspawn_on_place(state, p);
                self.pumpkin_on_place(state, p, old);
                self.block_on_place(state, p, old);
            }
            Kind::Liquid => self.liquid_on_place(state, p, old),
            Kind::SculkSensor => self.sensor_on_place(state, p, old),
            k => self.redstone_on_place(k, state, p, old, moved),
        }
    }

    /// Vanilla `affectNeighborsAfterRemoval`: the old block was replaced by another.
    pub(super) fn affect_neighbors_after_removal(&mut self, old: u16, p: P, moved: bool) {
        if kind::of(old) != Kind::Other && self.beyond_thought_of(old) {
            return;
        }
        match kind::of(old) {
            Kind::Air | Kind::Other | Kind::Liquid => {}
            Kind::SculkSensor => self.sensor_after_removal(old, p),
            k => self.redstone_after_removal(k, old, p, moved),
        }
    }

    /// A scheduled block tick.
    pub(super) fn tick_block(&mut self, state: u16, p: P) {
        match kind::of(state) {
            Kind::Air => {}
            Kind::Other => {
                if !self.command_block_tick(state, p) && !self.fire_tick(state, p) && !self.speleothem_tick(state, p) && !self.cauldron_tick(state, p) && !self.falling_tick(state, p) && !self.scaffolding_tick(state, p) && !self.dried_ghast_tick(state, p) && !self.frogspawn_tick(state, p) && !self.sculk_tick(state, p) && !self.block_tick(state, p) {
                    self.plant_tick(state, p);
                }
            }
            Kind::Liquid => self.liquid_block_tick(state, p),
            Kind::BubbleColumn => self.bubble_column_tick(state, p),
            Kind::SculkSensor => self.sensor_tick(state, p),
            k => self.redstone_tick(k, state, p),
        }
    }

    /// Vanilla `triggerEvent` for a queued block event; true to tell clients.
    fn trigger_event(&mut self, state: u16, p: P, a: i32, b: i32) -> bool {
        match kind::of(state) {
            Kind::Piston => self.piston_trigger_event(state, p, a, b),
            Kind::NoteBlock => self.note_trigger_event(state, p, a, b),
            // `BellBlockEntity.triggerEvent`: the swing clients show.
            Kind::Bell => a == 1,
            _ if registry().block_of(state).name == "end_gateway" => self.gateway_trigger_event(p, a),
            // `BaseSpawner.onEventTriggered`: clients restart their countdown.
            _ if registry().block_of(state).name == "spawner" => a == 1,
            // An eruption: clients time the plume from here.
            _ if registry().block_of(state).name == "potent_sulfur" => true,
            _ => false,
        }
    }

    /// Random ticks for the chunks around players (vanilla `tickChunk`).
    fn random_ticks(&mut self) {
        self.tick_random_blocks();
    }
}

/// Vanilla `isRedstoneConductor` (full solid blocks, a few exceptions).
#[inline]
pub fn conductor(state: u16) -> bool {
    registry().info(state).has(flag::CONDUCTOR)
}

/// Vanilla `isFaceSturdy` (full support).
#[inline]
pub fn sturdy(state: u16, face: u8) -> bool {
    behavior::sturdy(state, face, Support::Full)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `update_shape` leaves out for these blocks would not have done anything to them.
    #[test]
    fn blocks_that_stay_as_they_are_ask_for_nothing() {
        use super::super::{falling, hives, interact, plants, scaffolding, sculk, speleothem};
        let mut known = 0;
        for s in (0..registry().state_count() as u16).filter(|&s| stays_as_it_is(s)) {
            let name = registry().block_of(s).name;
            known += 1;
            assert!(matches!(kind::of(s), Kind::Air | Kind::Other | Kind::Piston | Kind::MovingPiston), "{name}");
            assert!(matches!(plants::plant(s), plants::Plant::None), "{name}");
            // (A moving piston only hears clicks.)
            assert!(matches!(interact::ib(s), interact::Ib::None | interact::Ib::MovingPiston) && sculk::role(s) == sculk::Role::None, "{name}");
            assert!(falling::fallable(s).is_none() && speleothem::kind_of(s).is_none(), "{name}");
            assert!(!hives::is_hive(s) && !scaffolding::is_scaffolding(s) && !registry().info(s).has(flag::WHOLE), "{name}");
            assert_eq!(behavior::fluid(s).0, 0, "{name}");
        }
        assert!(known > 100, "{known}");
    }
}
