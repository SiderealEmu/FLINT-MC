//! Mobs: every vanilla entity that is not a player, item or experience orb, simulated by the
//! game task. Ports of vanilla's `Entity`/`LivingEntity`/`Mob` logic live here; per-type
//! behaviour is in `kinds`, AI goals in `goals`, and the sim integration (tracking,
//! saving, damage from players) in `game::sim::mobs`.
//!
//! A tick reads the world through chunk snapshots (`view::Region`) and other entities
//! through a snapshot taken at the start of the tick (`scene::Scene`); what a mob does to
//! anything but itself is queued as an `Action` and applied after every mob has ticked.

pub mod at_rest;
pub mod attrs;
pub mod blocks;
pub mod body;
mod boxes;
pub mod brain;
pub mod combat;
pub mod consume;
pub mod convert;
pub mod crossbow;
pub mod difficulty;
pub mod free_spot;
pub mod ride;
pub mod data;
pub mod fluid;
pub mod from_item;
pub mod gear;
pub mod goal;
pub mod goals;
pub mod interact;
pub mod kinds;
pub mod leash;
pub mod motion;
pub mod nav;
pub mod notes;
pub mod path;
pub mod pickup;
pub mod poi;
pub mod portal;
pub mod raid;
pub mod projectile;
pub mod cloud;
pub mod lightning;
pub mod crystal;
pub mod fangs;
pub mod far;
pub mod near_by;
mod felt;
pub mod decor;
mod defaults;
pub mod ominous;
pub mod own;
pub mod duty;
pub mod errand;
pub mod dragon;
pub mod drops;
pub mod save;
pub mod scene;
pub mod sleep;
pub mod spawn;
pub mod steer;
pub mod suspects;
pub mod store;
pub mod teleport;
pub mod tick;
pub mod track;
pub mod types;
#[rustfmt::skip]
pub mod types_gen;
pub mod vehicle;
pub mod view;
pub mod ways;
pub mod way;

use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::game::envattr::{Attr, Now, Val};
use crate::game::physics::Aabb;
use crate::game::sim::arm::Motion;
use crate::nbt::Tag;
use crate::world::worldgen::rand::Random;
use attrs::Attrs;
use data::Data;
use std::sync::Arc;
pub use types::MobType;
use types_gen::{attr, base, meta};
use uuid::Uuid;

pub use scene::Scene;
pub use view::BlockView;

/// Equipment slots in vanilla `EquipmentSlot` order (also Java `SET_EQUIPMENT` ids).
pub mod slot {
    pub const MAINHAND: usize = 0;
    pub const OFFHAND: usize = 1;
    pub const FEET: usize = 2;
    pub const LEGS: usize = 3;
    pub const CHEST: usize = 4;
    pub const HEAD: usize = 5;
    pub const BODY: usize = 6;
    pub const SADDLE: usize = 7;
    pub const COUNT: usize = 8;
    /// Names as entities save them in `equipment`.
    pub const NAMES: [&str; COUNT] = ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"];
}

/// `java.util.Random`-like helpers over a fast generator (entities in vanilla each have
/// their own unseeded random, so only the distributions matter).
#[derive(Clone, Debug)]
pub struct Rng {
    own: fastrand::Rng,
    /// The random of the land being made, while a mob that comes with it gets its looks and gear:
    /// the same seed makes the same animals as in vanilla. `None` at all other times.
    pub land: Option<Box<Random>>,
}

/// A throw of the land's random, if a mob has it now.
macro_rules! land {
    ($rng:expr, $r:ident => $e:expr) => {
        if let Some($r) = &mut $rng.land {
            return $e;
        }
    };
}

impl Rng {
    pub fn new() -> Rng {
        Rng { own: fastrand::Rng::new(), land: None }
    }
    pub fn seeded(seed: u64) -> Rng {
        Rng { own: fastrand::Rng::with_seed(seed), land: None }
    }

    /// Where they stand.
    pub fn stand(&self) -> u64 {
        self.own.get_seed()
    }
    /// One that only throws the land's.
    pub fn of_land(r: Random) -> Rng {
        Rng { own: fastrand::Rng::with_seed(0), land: Some(Box::new(r)) }
    }
    /// Dice of one's own for a thing at a place, made of a tick's: whoever throws them, and
    /// when, they fall the same.
    pub fn of(dice: u64, key: [i32; 3]) -> Rng {
        Rng::seeded(key.iter().fold(dice, |h, &k| {
            // (The end of SplitMix64: every bit of what goes in changes half of what comes out.)
            let h = (h ^ k as u32 as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
            let h = (h ^ h >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let h = (h ^ h >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
            h ^ h >> 31
        }))
    }
    /// 0..n (n > 0; 0 for n <= 0).
    #[inline]
    pub fn int(&mut self, n: i32) -> i32 {
        if n <= 0 {
            return 0;
        }
        land!(self, r => r.next_int_bound(n));
        self.own.i32(0..n)
    }
    /// lo..=hi.
    #[inline]
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        land!(self, r => lo + r.next_int_bound(hi - lo + 1));
        self.own.i32(lo..=hi)
    }
    #[inline]
    pub fn float(&mut self) -> f32 {
        land!(self, r => r.next_float());
        self.own.f32()
    }
    #[inline]
    pub fn double(&mut self) -> f64 {
        land!(self, r => r.next_double());
        self.own.f64()
    }
    #[inline]
    pub fn bool(&mut self) -> bool {
        land!(self, r => r.next_bool());
        self.own.bool()
    }
    /// Vanilla `RandomSource.triangle`: mode ± deviation, peaked at the mode.
    pub fn triangle(&mut self, mode: f64, deviation: f64) -> f64 {
        mode + deviation * (self.double() - self.double())
    }
    pub fn gaussian(&mut self) -> f64 {
        land!(self, r => r.next_gaussian());
        // Box-Muller (vanilla uses Marsaglia's polar method; only the distribution matters).
        let u1 = self.double().max(1e-12);
        let u2 = self.double();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
    /// Random float in [lo, hi) (vanilla `Mth.randomBetween`).
    pub fn between(&mut self, lo: f32, hi: f32) -> f32 {
        self.float() * (hi - lo) + lo
    }
    pub fn u64(&mut self) -> u64 {
        self.own.u64(..)
    }
}

impl Default for Rng {
    fn default() -> Self {
        Rng::new()
    }
}

/// Why something took damage: a vanilla damage type and who caused it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damage {
    pub kind: crate::game::DamageKind,
    /// The entity responsible (the shooter of an arrow).
    pub attacker: Option<i32>,
    /// The entity that hit (the arrow itself); the attacker for melee.
    pub direct: Option<i32>,
    /// Where the damage came from (explosions, for knockback and armor).
    pub pos: Option<[f64; 3]>,
    /// The weapon's Breach level: armour counts for 15% less per level.
    pub breach: u8,
}

impl Damage {
    pub fn of(kind: crate::game::DamageKind) -> Damage {
        Damage { kind, attacker: None, direct: None, pos: None, breach: 0 }
    }
    pub fn by(kind: crate::game::DamageKind, attacker: i32) -> Damage {
        Damage { kind, attacker: Some(attacker), direct: Some(attacker), pos: None, breach: 0 }
    }
}

/// `DEFAULT_EQUIPMENT_DROP_CHANCE`: how often a dead mob drops a piece of gear it was born with.
pub const DROP_CHANCE: f32 = 0.085;

/// What a melee hit does once it lands (vanilla runs these only when the hurt succeeds).
#[derive(Clone, Debug, Default)]
pub struct OnHit {
    /// Set the target on fire for this many ticks (fire aspect, burning zombies).
    pub ignite: i32,
    /// The blow of a weapon (`Mob.doHurtTarget`): what data packs' enchantments on it make of
    /// the blow is found out when it lands.
    pub weapon: bool,
    /// What the target's own base tick does to it (fire, drowning), which had to wait for the
    /// simulation: what counts down in that tick has done so already (`combat::hurt_late`).
    pub late: bool,
    /// Give the target an effect (husks: hunger).
    pub effect: Option<Effect>,
    /// Play a sound (a slime's attack).
    pub sound: Option<HitSound>,
    /// Toss the target (hoglins and zoglins).
    pub throw: Option<Throw>,
    /// Push the target this way, less its knockback resistance (iron golems: 0.4 up, a
    /// warden's sonic boom).
    pub push: Option<[f64; 3]>,
    /// Send the player that was hit a game event (`ClientboundGameEventPacket`): a
    /// pufferfish's sting, which only its victim hears.
    pub tell: Option<(u8, f32)>,
    /// A bee's stinger stays in the target (`setStingerCount`).
    pub stinger: bool,
    /// What the hit does to the attacker, told whom it hit (a bee loses its stinger).
    pub attacker: Option<fn(&mut Mob, &mut Cx, i32)>,
}

/// `HoglinBase.throwTarget`: a hoglin's or zoglin's hit tosses its target. The attacker
/// rolls the numbers; how far the target goes depends on its knockback resistance, which
/// the simulation has when the hit lands.
#[derive(Clone, Copy, Debug)]
pub struct Throw {
    /// The attacker's attack knockback.
    pub power: f64,
    /// The attacker's x and z.
    pub from: [f64; 2],
    /// `nextInt(21) - 10`: vanilla turns the push by this many radians.
    pub angle: f32,
    /// The random parts of the push along the ground and upwards (0 to 1).
    pub h: f32,
    pub v: f32,
}

impl Throw {
    pub fn roll(m: &mut Mob) -> Throw {
        let angle = (m.rng.int(21) - 10) as f32;
        let (h, v) = (m.rng.float(), m.rng.float());
        Throw { power: m.attr(attr::ATTACK_KNOCKBACK), from: [m.pos[0], m.pos[2]], angle, h, v }
    }

    /// What to add to the motion of a target at `pos` with this knockback resistance
    /// (None when it resists the whole throw).
    pub fn push(&self, pos: [f64; 3], resistance: f64) -> Option<[f64; 3]> {
        let power = self.power - resistance;
        if power <= 0.0 {
            return None;
        }
        let (xd, zd) = (pos[0] - self.from[0], pos[2] - self.from[1]);
        let len = (xd * xd + zd * zd).sqrt();
        let scale = power * (self.h * 0.5 + 0.2) as f64;
        let (x, z) = if len < 1.0e-5 { (0.0, 0.0) } else { (xd / len * scale, zd / len * scale) };
        let (c, s) = (cos(self.angle) as f64, sin(self.angle) as f64);
        Some([x * c + z * s, power * self.v as f64 * 0.5, z * c - x * s])
    }
}

/// A sound a landed hit plays (`OnHit::sound`).
#[derive(Clone, Copy, Debug)]
pub struct HitSound {
    pub java: &'static str,
    pub bedrock: &'static str,
    pub pos: [f64; 3],
    pub volume: f32,
    pub pitch: f32,
    pub source: u8,
    pub mob: Option<(u16, bool)>,
}

/// Something a mob does to the world or to other entities, applied after the mob ticks.
#[derive(Debug)]
pub enum Action {
    /// A living mob lost health (`CombatTracker.recordDamage`, for its death message;
    /// sim/commands/deaths.rs): the damage after absorption, its fall distance, in water.
    Damaged { id: i32, damage: Damage, amount: f32, fall: f32, in_water: bool },
    /// A player hurt a mob (`player_hurt_entity`): the damage before a freezing kind counted five
    /// times or a helmet took a share, and after it.
    Harmed { id: i32, damage: Damage, dealt: f32, taken: f32 },
    /// A mob that wears Thorns or an enchantment of a data pack was struck
    /// (sim/enchant_effects.rs).
    Struck { id: i32, damage: Damage },
    /// A dead mob's body is gone: what its effects leave behind (sim/effect_ends.rs).
    EffectsEnd(crate::game::sim::effect_ends::Fallen, Vec<u8>),
    /// Silverfish out of an infested mob.
    Infested(Vec<Spawned>),
    /// Hurt another entity (player or mob); knockback is applied as vanilla does for a
    /// melee hit when `knockback` is set: (strength, x, z).
    Hurt {
        target: i32,
        amount: f32,
        damage: Damage,
        knockback: Option<(f64, f64, f64)>,
        event_only: bool,
        on_hit: OnHit,
    },
    /// Evoker fangs (`fangs`, at `pos`) close on it for an owner who is not to be seen here: a player in
    /// another dimension or area, or nobody by now.
    Bite { fangs: i32, pos: [f64; 3], target: i32, owner: Uuid },
    /// It has no health left, of harm that counted in full (`full`) or not: plugins have a say
    /// before it dies (sim/plugin_fights.rs).
    LastBreath { id: i32, damage: Damage, full: bool },
    /// It teleported, and plugins have yet to be asked (sim/plugin_potions.rs).
    Teleported(Box<teleport::Gone>),
    /// A villager takes up this job, or loses the one it has (`villager::NONE`), if plugins have
    /// nothing against it.
    TakesJob { id: i32, job: i32 },
    /// A piglin gives this for the gold it was `paid`, if plugins have nothing against it
    /// (sim/plugin_yields.rs).
    Barters { id: i32, paid: ItemStack, items: Vec<ItemStack> },
    /// A cube fell apart into the first `count` of these, or as many as plugins say.
    Splits { from: i32, count: usize, team: Option<Arc<str>>, young: Vec<Spawned> },
    /// It is where a plugin sent it, or on its rounds for one (`there`), or gave up on the way.
    Arrived { id: i32, place: [f64; 3], there: bool },
    /// The mob holds its spear lowered: whatever it runs into is stabbed (sim/spear.rs).
    SpearCharge { id: i32 },
    /// The push of a ram (`RamTarget`), after its `Hurt`: a target that holds a shield against
    /// the goat is flung half as far, and the shield wears a second time.
    RamKnockback { id: i32, target: i32, amount: f32, power: f64, direction: [f64; 2] },
    /// A copper golem looks for the next chest to visit (sim/copper_golem.rs).
    GolemSeeksChest { id: i32 },
    /// A copper golem at a chest: the lid goes up, it looks, and a second later the lid
    /// comes down and items change hands (`tick`: how long it has been there).
    GolemAtChest { id: i32, pos: [i32; 3], tick: i32 },
    /// An iron golem's poppy goes on a copper golem's antenna, if that is bare.
    GolemGift { to: i32 },
    /// `CopperGolem.turnToStatue`.
    GolemBecomesStatue { id: i32 },
    /// `propagateFallToPassengers`: what carried these riders landed after a fall, and they
    /// take it like a fall of their own.
    PassengersFall {
        riders: Vec<i32>,
        distance: f64,
        modifier: f32,
        kind: crate::game::DamageKind,
    },
    /// `AbstractHorse.tameWithName`: a horse gave in to its rider (for the advancement).
    Tamed {
        id: i32,
        player: i32,
    },
    /// Set an effect on another entity.
    AddEffect {
        target: i32,
        effect: Effect,
        source: Option<i32>,
    },
    /// Spawn a new entity (a baby, a projectile...).
    Spawn(Spawned),
    /// Spawn a new mob on a scoreboard team (an evoker's vexes join its team).
    SpawnInTeam {
        team: Arc<str>,
        mob: Spawned,
    },
    /// A blow Bedrock shows as an attack event while Java clients see nothing (a vex's
    /// charge landing).
    BedrockAttack {
        id: i32,
    },
    /// Fed by a player (Bedrock only: its clients play the chewing and the crumbs, and the
    /// sparkles of a young one that grows by it).
    Fed {
        id: i32,
        item: ItemStack,
        grows: bool,
    },
    /// Hearts over a mob in love (Bedrock only: Java clients got entity event 18 once).
    Hearts {
        id: i32,
    },
    /// The sparks an enderman leaves on its way when it teleports (Bedrock only: Java clients
    /// draw them for a level event).
    TeleportTrail {
        from: [f64; 3],
        to: [f64; 3],
    },
    /// An actor event only Bedrock players are sent.
    ActorEvent {
        id: i32,
        event: u8,
        data: i32,
    },
    /// Something of this width and height that burned goes out in water or rain (Bedrock players only).
    GoesOut {
        pos: [f64; 3],
        width: f64,
        height: f64,
    },
    /// A level event only Bedrock players are sent.
    BedrockEvent {
        pos: [f64; 3],
        id: i32,
        data: i32,
    },
    /// A sound of the mob's own only Bedrock players get by name, for a sound the client
    /// picks by how the mob looks (what a sulfur cube swallowed); Java's goes in a `Sound`.
    ActorSound {
        id: i32,
        name: &'static str,
    },
    /// A hit that did a sulfur cube no harm. Java clients only hear it; Bedrock's own server
    /// sends an actor event with the kind of damage, which its client plays.
    Shrugged {
        id: i32,
        kind: crate::game::DamageKind,
    },
    /// `ServerPlayer.sendOverlayMessage`: a translated line above the player's hotbar.
    Overlay {
        player: i32,
        text: &'static str,
    },
    /// A sulfur cube that can blow up asks whether redstone powers its block
    /// (`SulfurCube.primeWhenOnPoweredPosition`); then its fuse is lit.
    PrimeIfPowered {
        id: i32,
    },
    /// `Level.explode` as TNT does it: `by` blew up, blocks break (dropping all but the ones
    /// `tnt_explosion_drop_decay` eats) when `griefing`.
    ExplodeTnt {
        pos: [f64; 3],
        power: f32,
        fire: bool,
        griefing: bool,
        by: i32,
    },
    /// `Entity.move(MoverType.SHULKER, step)` on whatever is in `area`: a shulker's shell
    /// opening pushes it.
    LidPush {
        by: i32,
        area: Aabb,
        step: [f64; 3],
    },
    /// `Warden.applyDarknessAround`: the players within so many blocks, not on its team,
    /// see less for a while.
    Darkness {
        pos: [f64; 3],
        radius: f64,
        team: Option<Arc<str>>,
    },
    /// What a creaking needs of its heart (sim/creaking_heart.rs).
    Creaking {
        id: i32,
        ask: kinds::creaking::Ask,
    },
    /// `EvokerWololoSpellGoal.performSpellCasting`: a blue sheep turns red.
    Wololo {
        id: i32,
    },
    DropItem {
        pos: [f64; 3],
        stack: ItemStack,
        vel: Option<[f64; 3]>,
    },
    Xp {
        pos: [f64; 3],
        amount: i32,
    },
    SetBlock {
        pos: [i32; 3],
        state: u16,
    },
    /// Set a block without updating neighbours (vanilla flag `UPDATE_CLIENTS`).
    SetBlockClients {
        pos: [i32; 3],
        state: u16,
    },
    /// A snow golem's trail: a snow layer at `pos` if that is still air and snow can
    /// stay there (checked when applied, like vanilla checks it at once).
    PlaceSnow {
        pos: [i32; 3],
        by: i32,
    },
    /// One particle seen by players nearby (`ServerLevel.sendParticles`, count 1, no spread).
    Particle {
        name: &'static str,
        pos: [f64; 3],
    },
    /// `ServerLevel.sendParticles`: `count` particles spread by `spread`, or with `count` 0
    /// one that flies off along `spread` at `speed`; `item` is the item an `item` particle
    /// shows ("" for others).
    Particles {
        name: &'static str,
        item: &'static str,
        pos: [f64; 3],
        spread: [f32; 3],
        speed: f32,
        count: i32,
    },
    /// The puff over a brown mooshroom that is given a flower.
    MooshroomPuff {
        name: &'static str,
        pos: [f64; 3],
        count: i32,
    },
    /// A snowflake that drifts off whoever moves in powder snow.
    Snowflake {
        pos: [f64; 3],
    },
    /// The blocks it went through, for operators who look at them (`Cx::tell_blocks`).
    Passed {
        blocks: Vec<([i32; 3], way::Passed)>,
    },
    /// What rises from the top of a bubble column where something is (`sendBubbleColumnParticles`).
    BubbleBurst {
        pos: [i32; 3],
    },
    /// The dust of a hard landing on the block `state` (`LivingEntity.checkFallDamage`).
    LandingDust {
        id: i32,
        state: u16,
        pos: [f64; 3],
        count: i32,
    },
    /// `Level.destroyBlockProgress`: cracks in a block a mob beats on (stage 0 to 10, -1
    /// for none; breaking it takes `ticks` in all).
    CrackBlock {
        by: i32,
        pos: [i32; 3],
        stage: i8,
        ticks: u16,
    },
    /// `Block.popResource`: an item pops out of a block (unless blocks drop nothing).
    PopResource {
        pos: [i32; 3],
        stack: ItemStack,
    },
    /// An allay threw an item to the player it likes, above this block (the
    /// `allay_drop_item_on_block` advancement trigger).
    AllayDrop {
        player: i32,
        pos: [i32; 3],
        stack: ItemStack,
    },
    /// `BeeEnterHiveGoal`: a bee goes into its hive (`sim/hives.rs`).
    EnterHive {
        bee: i32,
        pos: [i32; 3],
    },
    /// `BeeGrowCropGoal`: pollen falls on a crop, which may grow (`sim/hives.rs`).
    BeeGrow {
        bee: i32,
        pos: [i32; 3],
    },
    /// `CaveVines.use`: a fox picks the glow berries of a cave vine.
    PickBerries {
        pos: [i32; 3],
        by: i32,
    },
    /// An item a mob throws from its mouth or hand, which nobody can pick up for `delay` ticks.
    TossItem {
        pos: [f64; 3],
        stack: ItemStack,
        vel: [f64; 3],
        delay: i32,
        /// Who threw it (`ItemEntity.setThrower`).
        by: Uuid,
    },
    /// A `ClientboundGameEventPacket` for one player (an elder guardian's face).
    ToPlayer {
        player: i32,
        event: u8,
        value: f32,
    },
    /// An elder guardian curses the players around it (`ElderGuardian.customServerAiStep`,
    /// `sim/water_mobs.rs`).
    ElderCurse {
        pos: [f64; 3],
        silent: bool,
    },
    /// `Axolotl.onStopAttacking`: a player who killed the mob an axolotl was fighting, and is
    /// near, gets Regeneration and loses Mining Fatigue.
    AxolotlSupport {
        id: i32,
        target: i32,
    },
    /// `DolphinSwimToTreasureGoal`: look for a shipwreck or an ocean ruin for this dolphin
    /// (`sim/water_mobs.rs`), which hears of it through `dolphin::treasure_found`.
    FindTreasure {
        id: i32,
    },
    /// Block break particles and sound (vanilla level event 2001) without breaking it.
    BreakEffect {
        pos: [i32; 3],
        state: u16,
    },
    /// Two animals in love made a baby (`Animal.spawnChildFromBreeding`); the sim does it
    /// with both at hand, once.
    Breed {
        id: i32,
        partner: i32,
    },
    /// A sound that goes along with the mob on Java (vanilla's `playSound` with an entity);
    /// Bedrock hears it where the mob is, as `Sound`. `except` made it on its own already.
    SoundFrom {
        id: i32,
        java: &'static str,
        bedrock: &'static str,
        pos: [f64; 3],
        volume: f32,
        pitch: f32,
        source: u8,
        mob: Option<(u16, bool)>,
        except: Option<i32>,
    },
    /// A sound for everyone but the player who caused it, who played it already (vanilla
    /// `Player.playSound` on the server; Java clients predict these, Bedrock ones do not).
    SoundExcept {
        except: i32,
        java: &'static str,
        bedrock: &'static str,
        pos: [f64; 3],
        volume: f32,
        pitch: f32,
        /// Whose sound it is (`SoundSource`).
        source: u8,
    },
    /// Break a block as a mob would (dropping it if `drop`).
    DestroyBlock {
        pos: [i32; 3],
        drop: bool,
        by: i32,
    },
    /// A sound heard near a position (Java sound event name, Bedrock sound name).
    /// `mob` is set for a mob's own sounds: (type, baby), which Bedrock plays by entity.
    Sound {
        java: &'static str,
        bedrock: &'static str,
        pos: [f64; 3],
        volume: f32,
        pitch: f32,
        source: u8,
        mob: Option<(u16, bool)>,
        /// The block state a step sound is for (Bedrock plays it by block), 0 otherwise.
        block: u16,
    },
    /// A level event (sounds and particles clients work out).
    LevelEvent {
        pos: [i32; 3],
        java: i32,
        bedrock: i32,
        data: i32,
    },
    /// `ServerLevel.globalLevelEvent`: every player hears it, however far away.
    GlobalEvent {
        pos: [i32; 3],
        java: i32,
        bedrock: &'static str,
    },
    Explode {
        pos: [f64; 3],
        power: f32,
        fire: bool,
        griefing: bool,
        by: Option<i32>,
    },
    /// Remove an entity (it was picked up, merged...).
    Remove(i32),
    /// A TNT minecart asked for a blast outside its own tick (a burning arrow hit it):
    /// the simulation sets off what waits in the cart's `explosions`.
    VehicleBlast(i32),
    /// A charged creeper killed something: drop its head at `pos` unless the creeper already
    /// dropped one (`Creeper.killedEntity`).
    ChargedKill {
        creeper: i32,
        pos: [f64; 3],
        items: Vec<ItemStack>,
    },
    /// Roll a loot table that asks for more than the mob knows (drops.rs).
    Roll(Box<drops::Roll>),
    /// A mob turned into another type (convert.rs): add the new one, on the old one's team, with
    /// who sat on the old one (`rider`) on what that sat on (`mount`).
    Converted {
        from: i32,
        rider: Option<i32>,
        mount: Option<i32>,
        team: Option<Arc<str>>,
        mob: Spawned,
    },
    /// Pick up an item entity.
    Pickup {
        by: i32,
        item: i32,
    },
    /// A mob put out its fire in a water cauldron (lower its level).
    LowerCauldron {
        pos: [i32; 3],
    },
    /// A mob is inside an end gateway.
    Gateway {
        id: i32,
        pos: [i32; 3],
    },
    /// A mob goes through the portal it stood in (sim/travel.rs).
    UsePortal {
        id: i32,
        kind: crate::game::player::PortalKind,
        pos: [i32; 3],
    },
    /// A parrot touching its owner asks to land on a shoulder.
    SitOnShoulder {
        parrot: i32,
        player: i32,
    },
    /// A mob touches a block that reacts (pressure plates, tripwires, redstone ore...).
    Touch {
        pos: [i32; 3],
        by: i32,
    },
    /// A mob tramples farmland or a turtle egg (it has rolled the dice).
    Trample {
        pos: [i32; 3],
        by: i32,
    },
    /// Make another mob target something.
    SetTarget {
        id: i32,
        target: Option<i32>,
    },
    /// Tell another mob whom to go after, unless it is after somebody by then
    /// (`HurtByTargetGoal.alertOthers`).
    Alert {
        id: i32,
        target: i32,
    },
    /// `forgetCurrentTargetAndRefreshUniversalAnger` on another mob.
    RefreshUniversalAnger {
        id: i32,
    },
    /// Change one memory of another mob's brain (vanilla code that writes into another
    /// mob's brain: a breeding partner's targets): set it (for `ttl` ticks if given) or,
    /// with no value, erase it.
    Remember {
        id: i32,
        mem: brain::Mem,
        val: Option<brain::Val>,
        ttl: Option<i64>,
    },
    /// Villager `id` hears villager `with`'s gossip (`Villager.gossip`, from
    /// `TradeWithVillager`): both mobs change, so the sim applies it.
    Gossip {
        id: i32,
        with: i32,
    },
    /// The end of `VillagerMakeLove` for villager `id` and `partner`: both eat, then with
    /// `bed` (a free bed `id` can walk to) still free they claim it and have a baby of
    /// villager type `ty` at `pos` that will sleep there; with no bed both look angry.
    /// Nothing happens when either can no longer breed (it had a baby with another
    /// villager earlier in the tick).
    VillagerBirth {
        id: i32,
        partner: i32,
        bed: Option<[i32; 3]>,
        ty: i32,
        pos: [f64; 3],
    },
    /// Have another mob run `f` about entity `about` (a hoglin telling the hoglins it sees
    /// what to attack or flee): the other mob decides with its own memories.
    Tell {
        id: i32,
        about: i32,
        f: fn(&mut Mob, &mut Cx, i32),
    },
    /// Open or shut a door the mob walks through (vanilla `InteractWithDoor`). With
    /// `unless_used` a door stays open while another mob of the same type is on its way
    /// through it.
    Door {
        id: i32,
        pos: [i32; 3],
        open: bool,
        unless_used: bool,
    },
    /// Take a dropped item the mob wants (vanilla `Mob.pickUpItem`). The sim asks the mob
    /// again once every mob has ticked, so an item another mob took first is not taken
    /// twice.
    PickUp {
        id: i32,
        item: i32,
    },
    /// Swing an arm (`Mob::blow`: melee attacks), unless it is in the first half of a swing.
    Swing {
        id: i32,
        offhand: bool,
        motion: Motion,
    },
    /// An entity event (Java `ENTITY_EVENT` id; Bedrock translates).
    EntityEvent {
        id: i32,
        event: u8,
    },
    /// `setAggressive(true)` on another mob (a patrol told to attack: `HoldGroundAttackGoal`).
    Aggressive {
        id: i32,
    },
    /// A patrol leader sends a companion towards its next stop (`setPatrolTarget`).
    PatrolTarget {
        id: i32,
        pos: [i32; 3],
    },
    /// A raider joins a raid going on nearby with its current wave (`Raid.joinRaid`, as an
    /// entity already in the world).
    JoinRaid {
        id: i32,
        raid: i32,
    },
    /// A raider in a raid dies (`Raider.die`): it leaves the raid, its wave loses its
    /// leader if it led, and the player who killed it is a hero of the village.
    RaiderDied {
        id: i32,
        raid: i32,
        wave: i32,
        leader: bool,
        /// Who dealt the killing blow (a player is a hero of the village).
        killer: Option<i32>,
    },
    /// A raider in a raid is hurt: the boss bar shows the raiders' health as it was just
    /// before (`Raider.hurtServer` updates it first).
    RaiderHurt {
        id: i32,
        raid: i32,
        health: f32,
    },
    /// A raider reaches the ominous banner its wave's leader dropped and takes it up
    /// (`ObtainRaidLeaderBannerGoal`, `Raider.pickUpItem`).
    TakeRaidBanner {
        id: i32,
        item: i32,
    },
    /// A villager rings the bell of its meeting point before a raid (`RingBell`).
    RingBell {
        pos: [i32; 3],
        by: i32,
    },
    /// `spawnGolemIfNeeded` from a panicking villager (`VillagerPanicTrigger`, every 100
    /// ticks): `needed` villagers nearby must want a golem.
    SummonGolem {
        villager: i32,
        needed: usize,
    },
    /// A mob finished drinking a potion or milk. Java clients get nothing; Bedrock's own
    /// server sends an actor event (drink potion, drink milk) at that moment.
    Drank {
        id: i32,
        milk: bool,
    },
    /// `AcquirePoi`'s `poiManager.take`: claim the point of interest at `pos` when it is
    /// still of a kind `test` accepts and has room, then remember it in `mem` (as a
    /// `GlobalPos`) and play `event`. Applied in order, so of two mobs going for the same
    /// spot in one tick only the first gets it, as when vanilla ticks them one by one.
    TakePoi {
        id: i32,
        pos: [i32; 3],
        /// The kinds it takes (`test(kind, arg)`).
        test: fn(poi::Kind, i32) -> bool,
        arg: i32,
        mem: brain::Mem,
        event: Option<u8>,
    },
    /// `PoiManager.release` of the claim a `GlobalPos` memory names, when the place there
    /// is of a kind `test(kind, arg)` accepts (`Villager.releasePoi`). The claim may be in
    /// another dimension.
    ReleasePoi {
        dim: std::sync::Arc<str>,
        pos: [i32; 3],
        test: fn(poi::Kind, i32) -> bool,
        arg: i32,
    },
    /// `LivingEntity.startSleeping`: lie down in the bed at `bed`, which becomes occupied,
    /// and remember the time in `LAST_SLEPT` (a villager's `SleepInBed`). Nothing happens
    /// when the bed is gone or already taken by then.
    StartSleeping {
        id: i32,
        bed: [i32; 3],
    },
    /// `LivingEntity.stopSleeping`: get up beside the bed, which is free again, and
    /// remember the time in `LAST_WOKEN` (`Villager.stopSleeping`).
    StopSleeping {
        id: i32,
    },
    /// A farmer planted `state` (a crop) at `pos` with seeds from its inventory: the block,
    /// the place game event and the planting sound.
    Plant {
        by: i32,
        pos: [i32; 3],
        state: u16,
    },
    /// `BoneMealItem.growCrop` with bone meal a mob used (it took the item already): the
    /// block grows when it can, with the bone meal particles.
    GrowCrop {
        pos: [i32; 3],
    },
    /// `WorkAtComposter.compostItems`: villager `id` empties the ripe composter at `pos` and
    /// puts seeds from its inventory in.
    Compost {
        id: i32,
        pos: [i32; 3],
    },
    /// `Villager.mobInteract` past the villager's own checks: `player` clicked `villager`
    /// (with the main hand or not); open its trades, drawing them first if it has none yet.
    StartTrading {
        villager: i32,
        player: i32,
        main_hand: bool,
    },
    /// `stopTrading`: the villager has nothing left to sell (its trading screen closes).
    StopTrading {
        villager: i32,
    },
    /// The villager's offers changed (restocked, a new day): the trading player gets new
    /// prices (`updateSpecialPrices`).
    TradesChanged {
        id: i32,
    },
    /// The villager's offers are wanted before anyone looked at them (`getOffers()` on a
    /// restock check): draw them from its trade set.
    DrawOffers {
        id: i32,
    },
    /// `spawnAtLocation` and `ItemEntity.setExtendedLifetime`: an item that lies there for
    /// ten minutes rather than five.
    DropLasting {
        pos: [f64; 3],
        stack: ItemStack,
    },
    /// A wither killed something: plant a wither rose (or drop one) where it died.
    WitherRose {
        pos: [f64; 3],
        by: i32,
    },
    /// Set another entity on fire.
    Ignite {
        target: i32,
        ticks: i32,
        lit: Option<crate::game::sim::plugin_fights::Lit>,
    },
    /// `Entity.push`: add to another entity's motion (dragon wings).
    Push {
        target: i32,
        vel: [f64; 3],
    },
    /// A push Java's game gives its player by itself (a ravager's roar) and Bedrock's does
    /// not: for a Bedrock player only.
    PushBedrock {
        player: i32,
        vel: [f64; 3],
    },
    /// A mob brushed against a player: what that adds to the server's copy of its motion.
    Shove {
        player: i32,
        vel: [f64; 3],
    },
    /// `Level.removeBlock`: the block becomes its fluid (or air), with updates (dragons
    /// flying through blocks).
    RemoveBlock {
        pos: [i32; 3],
    },
    /// An enderman picks up a block (`EndermanTakeBlockGoal`): if it is still `state`, it
    /// goes (as `Level.removeBlock`) and the enderman carries its default state.
    TakeBlock {
        by: i32,
        pos: [i32; 3],
        state: u16,
    },
    /// An enderman puts its block down (`EndermanLeaveBlockGoal`): the block takes its shape
    /// from its neighbours, and goes down if it can stay there and no entity is in the way.
    PlaceCarried {
        by: i32,
        pos: [i32; 3],
        state: u16,
    },
    /// `Level.explode` with `ExplosionInteraction.BLOCK` (blocks break whatever mob
    /// griefing says): `source` blew up, `by` is to blame (end crystals).
    ExplodeBlocks {
        pos: [f64; 3],
        power: f32,
        source: Option<i32>,
        by: Option<i32>,
    },
    /// `Level.gameEvent`: something sculk sensors, shriekers and wardens can hear, at `pos`,
    /// caused by entity `by`, about block state `state` (see `game::gameevent`).
    GameEvent {
        event: crate::game::gameevent::GameEvent,
        pos: [f64; 3],
        by: Option<i32>,
        state: Option<u16>,
    },
    /// `Block.stepOn` for blocks the simulation handles: a mob stands on a sculk sensor or
    /// shrieker.
    StepOn {
        pos: [i32; 3],
        by: i32,
    },
    /// A mob dies: what it drops from here to its `Died` belongs together (plugins are asked).
    Dying {
        id: i32,
    },
    /// `LivingEntity.die`: the death is heard (`GameEvent.ENTITY_DIE`), and its experience
    /// (`xp`, 0 when the mob gives none) drops as orbs if `drop`, unless a sculk catalyst
    /// that heard it takes it.
    Died {
        id: i32,
        pos: [f64; 3],
        xp: i32,
        drop: bool,
    },
    /// A statistic for a player (`ServerPlayer.awardStat`), counted by mob code: the damage
    /// a mob resisted or absorbed, say.
    Stat {
        player: i32,
        stat: crate::game::stats::Stat,
        n: i32,
    },
    /// Something for the End's dragon fight (`sim::dragon_fight`).
    Fight(dragon::FightEvent),
    /// `passenger.startRiding(vehicle, force)`: a mob pulled into a boat or a minecart, a
    /// player getting in.
    Mount {
        passenger: i32,
        vehicle: i32,
        force: bool,
    },
    /// `stopRiding`: a rider gets off and steps down beside its vehicle.
    Dismount {
        id: i32,
    },
    /// The same for one that has moved itself away already: it stays where it is now.
    Unseat {
        id: i32,
    },
    /// A mob or boat shoves one it touches (`Entity.push`). One whose turn is still to come
    /// moves on with it in this tick (`sim/shoves.rs`).
    Nudge {
        target: i32,
        vel: [f64; 2],
    },
    /// A mob shoves a minecart it touches, and is shoved back.
    PushCart {
        cart: i32,
        by: i32,
    },
    /// `ejectPassengers`: everyone gets off a vehicle, beside where it was when it threw them.
    Eject {
        vehicle: i32,
        at: [f64; 3],
    },
    /// `Containers.dropContents`: what is in a container's slots scatters around the block it
    /// stands in.
    Spill {
        pos: [f64; 3],
        items: Vec<ItemStack>,
        /// A loot table that was never opened, and its seed: its roll scatters with the items.
        loot: Option<(String, i64)>,
    },
    /// `PiglinAi.angerNearbyPiglins`: the piglins around a player turn on them (a chest
    /// vehicle broken by hand; blocks and screens call `Sim::anger_nearby_piglins` at once).
    AngerPiglins {
        player: i32,
        only_if_seen: bool,
    },
    /// A player opens the chest of a vehicle (chest boats, chest and hopper minecarts).
    OpenVehicle {
        player: i32,
        vehicle: i32,
    },
    /// Tell the player steering a vehicle where the server has it (Java `MOVE_VEHICLE`):
    /// its client moved it somewhere it cannot be.
    VehiclePos {
        player: i32,
        vehicle: i32,
    },
    /// Something an item frame or painting needs from the simulation (`mob::decor`).
    Decor(decor::Note),
    /// Something a lead needs from the simulation (`mob::leash`).
    Leash(leash::Note),
}

/// A mob made during a tick, waiting to join the world.
pub struct Spawned(pub Box<Mob>);

impl std::fmt::Debug for Spawned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Spawned({} #{})", self.0.t.name, self.0.id)
    }
}

/// What falls from the sky at a block (vanilla `Biome.Precipitation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precipitation {
    None,
    Rain,
    Snow,
}

/// Vanilla difficulty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

/// What a mob tick gets to look at and where it writes its actions.
pub struct Cx<'a> {
    pub view: &'a dyn BlockView,
    pub scene: &'a Scene,
    /// Server tick count (game time).
    pub tick: u64,
    /// The overworld clock (0..24000 is its first day).
    pub day_time: i64,
    /// What the environment attributes go by: `Cx::env`.
    pub now: &'a Now,
    pub difficulty: Difficulty,
    pub mob_griefing: bool,
    pub raining: bool,
    pub thundering: bool,
    /// The dimension's `has_skylight`, `has_ceiling`...
    pub dim: &'a Dim,
    /// The `fast_lava` environment attribute (the Nether).
    pub fast_lava: bool,
    /// The level's sea level (its generator's).
    pub sea_level: i32,
    /// `Level.skyDarken` (0 at noon, 11 at midnight, more in storms).
    pub sky_darken: i32,
    /// Game rules mobs read.
    pub max_cramming: i32,
    pub mob_drops: bool,
    /// The `entity_drops` rule: broken boats, minecarts and the like drop their items.
    pub entity_drops: bool,
    /// The `tnt_explodes` rule (TNT minecarts light their fuse only when it is on).
    pub tnt_explodes: bool,
    pub universal_anger: bool,
    pub forgive_dead_players: bool,
    /// `ServerLevel.isSpawningMonsters`: the spawn_mobs and spawn_monsters rules.
    pub spawn_monsters: bool,
    /// The End's dragon fight, when the mob is in the End.
    pub fight: Option<dragon::FightInfo>,
    /// The level's points of interest (job blocks, beds, bells...): read here, changed
    /// through `Action::TakePoi` and `Action::ReleasePoi`. Empty outside the mob tick.
    pub poi: &'a poi::Poi,
    /// Whether a beehive or bee nest has no room left. (Never, outside the mob tick.)
    pub hive_full: &'a dyn Fn([i32; 3]) -> bool,
    pub out: &'a mut Vec<Action>,
    /// A plugin wants to hear of (and may cancel) mobs being hurt: `combat::hurt` then
    /// hands damage to the simulation as an `Action::Hurt`, which asks first. False where
    /// the simulation already asked.
    pub ask_damage: bool,
    /// Plugins may save whoever dies: `Action::LastBreath`.
    pub ask_dying: bool,
    /// A plugin wants to hear of (and may call off) whom mobs go after: that is asked after
    /// their turn, and until then nobody new is gone at (`errand::waits`).
    pub ask_targets: bool,
    /// The same of mobs that teleport (`teleport::ask`)...
    pub ask_teleports: bool,
    /// ...of villagers' jobs (`Action::TakesJob`)...
    pub ask_jobs: bool,
    /// ...of what piglins give for gold (`Action::Barters`)...
    pub ask_barters: bool,
    /// ...and of cubes that fall apart (`Action::Splits`).
    pub ask_splits: bool,
    /// An operator's client wants to see how mobs look for their ways (sim/debug_views.rs).
    pub tell_paths: bool,
    /// The same, and which blocks everything goes through.
    pub tell_blocks: bool,
    /// What data packs' enchantments make of the damage being dealt; without it `combat::hurt`
    /// hands damage to a mob that wears any to the simulation (`Sim::fx_guard`).
    pub guard: Option<crate::game::enchant_fx::Guard>,
    /// Whoever strikes this blow from another dimension (the owner of an arrow, say), whom `scene`
    /// does not have: `Cx::doer`.
    pub by: Option<Box<scene::Ent>>,
}

impl Cx<'_> {
    /// The blocks as who looks for a way sees them, with those of moving structures.
    pub fn ways(&self) -> ways::Ways<'_> {
        ways::Ways::new(self.view, self.scene.ships())
    }
    /// Whose doing some harm is (`DamageSource.getEntity`), in whatever dimension they are.
    pub fn doer(&self, d: &Damage) -> Option<&scene::Ent> {
        let id = d.attacker?;
        self.scene.get(id).or_else(|| self.by.as_deref().filter(|e| e.id == id))
    }
    #[inline]
    pub fn push(&mut self, a: Action) {
        self.out.push(a);
    }
    /// An environment attribute at a place.
    pub fn env(&self, a: Attr, pos: [f64; 3]) -> Val {
        self.now.at(a, || self.view.biome(pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32))
    }
    /// An environment attribute at a block.
    pub fn env_block(&self, a: Attr, p: [i32; 3]) -> Val {
        self.now.at(a, || self.view.biome(p[0], p[1], p[2]))
    }
    /// `ServerLevel.getMoonBrightness`.
    pub fn moon_brightness(&self, p: [i32; 3]) -> f32 {
        self.env_block(Attr::MOON_PHASE, p).moon_brightness()
    }
    pub fn sound(&mut self, java: &'static str, bedrock: &'static str, pos: [f64; 3], volume: f32, pitch: f32) {
        self.out.push(Action::Sound { java, bedrock, pos, volume, pitch, source: 5, mob: None, block: 0 });
    }
    /// Vanilla `isBrightOutside`: the dimension has a sky and it is not darkened much.
    pub fn is_day(&self) -> bool {
        self.dim.has_skylight && self.sky_darken < 4
    }
    /// `Level.isBrightOutside` as it reads in 26.4: a dimension whose time moves (not the
    /// Nether or the End) whose sky is darkened by less than 4.
    pub fn is_bright_outside(&self) -> bool {
        !self.dim.fixed_time && self.sky_darken < 4
    }
    /// `Level.isDarkOutside`: a dimension whose time moves, its sky darkened by 4 or more.
    pub fn is_dark_outside(&self) -> bool {
        !self.dim.fixed_time && self.sky_darken >= 4
    }
    /// `getMaxLocalRawBrightness`: sky light less the darkening, or block light.
    pub fn raw_brightness(&self, p: [i32; 3]) -> i32 {
        let (sky, block) = self.view.light(p[0], p[1], p[2]);
        (sky as i32 - self.sky_darken).max(block as i32)
    }
    /// `getLightLevelDependentMagicValue`.
    pub fn brightness(&self, p: [i32; 3]) -> f32 {
        let v = self.raw_brightness(p) as f32 / 15.0;
        let curved = v / (4.0 - 3.0 * v);
        self.dim.ambient_light + (1.0 - self.dim.ambient_light) * curved
    }
    /// `getPathfindingCostFromLightLevels`.
    pub fn light_cost(&self, p: [i32; 3]) -> f32 {
        self.brightness(p) - 0.5
    }
    /// `Biome.getPrecipitationAt`.
    pub fn precipitation(&self, x: i32, y: i32, z: i32) -> Precipitation {
        use crate::world::worldgen::biome;
        let b = self.view.biome(x, y, z);
        if !biome::climate_now(b).precipitation {
            Precipitation::None
        } else if biome::cold_enough_now(b, x, y, z, self.sea_level) {
            Precipitation::Snow
        } else {
            Precipitation::Rain
        }
    }
}

/// (There is one for each dimension.)
impl PartialEq for Dim {
    fn eq(&self, other: &Dim) -> bool {
        self.name == other.name
    }
}

/// Facts about the dimension a mob is in.
#[derive(Clone, Debug)]
pub struct Dim {
    pub name: &'static str,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub min_y: i32,
    pub height: i32,
    pub ambient_light: f32,
    /// `has_fixed_time`: neither day nor night, whatever the sky light.
    pub fixed_time: bool,
    /// Rain and thunder happen here.
    pub weather: bool,
    /// `monster_spawn_block_light_limit`.
    pub monster_block_light_limit: i32,
    /// `monster_spawn_light_level`.
    pub monster_light: crate::world::worldgen::providers::IntP,
}

impl Dim {
    /// A dimension's facts, with what its type says instead of vanilla's.
    pub fn of(d: crate::world::dim::Dim) -> &'static Dim {
        static ALL: crate::world::dim::PerDim<Dim> = crate::world::dim::PerDim::new();
        ALL.get(d, |d| {
            let t = crate::world::dimtype::get(d);
            Dim {
                name: d.key(),
                has_skylight: d.has_skylight(),
                min_y: d.min_y(),
                height: d.height(),
                fixed_time: t.fixed_time,
                weather: d.has_weather(),
                has_ceiling: t.has_ceiling,
                ambient_light: t.ambient_light,
                monster_block_light_limit: t.monster_block_light_limit,
                monster_light: t.monster_light.clone(),
            }
        })
    }
}

/// A fluid a mob touches: how deep it is in it and whether its eyes are under it.
#[derive(Clone, Copy, Debug, Default)]
pub struct FluidContact {
    pub height: f64,
    pub eyes: bool,
    pub was_in: bool,
    pub touched: bool,
    /// At its edge, inside or out (water only; `felt::by_the_edge`).
    pub near: bool,
    /// A block of this fluid the mob touches.
    pub pos: Option<[i32; 3]>,
}

/// What holds a leashed mob or boat (vanilla `Leashable.LeashData`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leash {
    /// A player or another mob holds it: the holder's id, and its UUID for the save.
    Entity(i32, Uuid),
    /// Tied to the knot entity on the fence at this block.
    Tied(i32, [i32; 3]),
    /// A holder from a save that has not been found yet (`delayedLeashInfo`).
    Uuid(Uuid),
    /// A fence from a save whose knot has not been found or made yet.
    Knot([i32; 3]),
}

impl Leash {
    /// The holder's entity id, once it is known (`leashHolder`).
    pub fn holder(&self) -> Option<i32> {
        match self {
            Leash::Entity(id, _) | Leash::Tied(id, _) => Some(*id),
            Leash::Uuid(_) | Leash::Knot(_) => None,
        }
    }
}

/// `Clone` for a struct with everything in it copied field by field, also into another one
/// (`clone_from`), whose vectors and boxes are used again. A mob that is thought ahead is copied
/// every tick (`sim/ahead.rs`): allocating it all anew would take longer than its turn.
#[macro_export]
macro_rules! clone_fields {
    ($t:ident { $($f:ident),* $(,)? }) => {
        impl Clone for $t {
            fn clone(&self) -> Self {
                $t { $($f: self.$f.clone()),* }
            }
            #[inline]
            fn clone_from(&mut self, from: &Self) {
                $(self.$f.clone_from(&from.$f);)*
            }
        }
    };
}

/// One mob.
pub struct Mob {
    pub id: i32,
    pub uuid: Uuid,
    pub ty: u16,
    pub t: &'static MobType,
    /// What a plugin declared of it, if it is a mob of a plugin's own.
    pub own: Option<&'static own::OwnMob>,
    pub rng: Rng,

    // ----- position and motion (Entity) -----
    pub pos: [f64; 3],
    /// Where the level's list has it (`sim/sections.rs`).
    pub listed: super::sim::sections::Listed,
    pub old_pos: [f64; 3],
    /// Where it was when its last tick began, and how far it had come since the one before
    /// (`lastKnownPosition`, `getKnownSpeed`).
    pub last_known_pos: Option<[f64; 3]>,
    pub known_speed: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub old_yaw: f32,
    /// The head's yaw and the pitch before this tick (`yHeadRotO`, `xRotO`); no head's before the first one.
    pub old_look: [f32; 2],
    pub head_yaw: f32,
    pub body_yaw: f32,
    pub on_ground: bool,
    pub h_collision: bool,
    pub v_collision: bool,
    pub v_collision_below: bool,
    pub minor_h_collision: bool,
    pub fall_distance: f64,
    /// The block the mob stands on (vanilla `mainSupportingBlockPos`).
    pub support: Option<[i32; 3]>,
    pub on_ground_no_blocks: bool,
    /// Cobwebs, berry bushes, powder snow: movement is scaled by this for one move.
    pub stuck: [f64; 3],
    pub water: FluidContact,
    pub lava: FluidContact,
    pub in_powder_snow: bool,
    /// `moveDist`, `flyDist`, `nextStep`: distance walked and flown, for step sounds and
    /// wing flaps.
    pub move_dist: f32,
    pub fly_dist: f32,
    pub next_step: f32,
    /// `crystalSoundIntensity`, `lastCrystalSoundPlayTick`: the amethyst chime of walking mobs.
    pub crystal_intensity: f32,
    pub last_crystal_tick: i32,
    pub was_in_powder_snow: bool,
    pub swimming: bool,
    pub sprinting: bool,
    pub crouching: bool,
    /// Moves of this tick, for the blocks the mob passed through.
    pub moves: Vec<way::Move>,
    pub no_physics: bool,
    /// The width and height it last found room for (`refit`), 0 before its first tick.
    pub fitted: [f32; 2],
    /// Entities whose boxes others collide with (boats, shulkers).
    pub solid: bool,

    // ----- LivingEntity -----
    pub jumping: bool,
    pub no_jump_delay: u8,
    pub xxa: f32,
    pub yya: f32,
    pub zza: f32,
    pub speed: f32,
    pub health: f32,
    pub absorption: f32,
    pub dead: bool,
    pub death_time: i32,
    pub hurt_time: i32,
    pub hurt_duration: u16,
    pub invulnerable_time: i32,
    pub last_hurt: f32,
    pub last_hurt_by_mob: Option<i32>,
    pub last_hurt_by_mob_time: u32,
    pub fire_ticks: i32,
    /// Ticks before the next extinguish sound may play.
    pub extinguish_cooldown: i32,
    pub air: i32,
    pub frozen_ticks: i32,
    /// `tickCount`.
    pub age: u32,
    pub no_action_time: i32,
    pub attrs: Attrs,
    pub effects: Vec<Effect>,
    pub effects_dirty: bool,
    pub equipment_dirty: bool,
    /// Bumped whenever something worn or held changes, so an open mount's screen knows to
    /// look again.
    pub gear_version: u32,

    // ----- Mob -----
    pub persistent: bool,
    /// `HasVisualFire`: looks as if it burned.
    pub visual_fire: bool,
    pub no_ai: bool,
    pub left_handed: bool,
    pub can_pick_up_loot: bool,
    pub silent: bool,
    pub no_gravity: bool,
    pub glowing: bool,
    pub invulnerable: bool,
    pub custom_name: Option<Arc<Tag>>,
    pub tags: crate::game::sim::tagged::Tags,
    /// `getTarget`: what it goes for, as long as that may be attacked. Changed by `set_target`.
    pub target: Option<i32>,
    /// Passengers, first is the one that steers (if it can).
    pub passengers: Vec<i32>,
    /// The passenger steering this mob.
    pub controller: Option<i32>,
    /// What this mob rides.
    pub vehicle: Option<i32>,
    /// The controller is a mob (a jockey's rider steers), so goals leave moving to it.
    pub controlled_by_mob: bool,
    /// The portal it stands in and the wait after a trip.
    pub portal: portal::Portal,
    pub ambient_sound_time: i32,
    pub xp_reward: i32,
    pub spawn_reason: SpawnReason,
    /// Plugins have still to hear of it, at the end of this tick: until then nobody is shown it.
    pub unheard: bool,
    /// A plugin made it for as long as it is in play: it is not kept with its chunk.
    pub unsaved: bool,

    // ----- AgeableMob / Animal / TamableAnimal -----
    /// Negative while a baby (vanilla `age`).
    pub baby_age: i32,
    /// The next arrow and the next stinger to fall out of it.
    pub stuck_things: [crate::game::effect::Stuck; 2],
    /// `orderedToSit` (the sitting pose is a data flag).
    pub sitting: bool,

    // ----- NeutralMob -----
    /// Game time the anger ends (`-1`: not angry); wolves sync it as data. Below that, just
    /// read from data that says how long it lasts (`save::anger_from_now`).
    pub anger_end: i64,

    // ----- client state -----
    pub data: Data,
    /// What viewers were last told (positions, rotations, motion).
    pub tracker: track::Tracker,
    /// Players this mob is shown to.
    pub viewers: Vec<i32>,
    pub removed: bool,
    /// Picked up from a saved chunk this tick: not yet shown.
    pub fresh: bool,

    pub ai: goal::Ai,
    pub kind: kinds::Kind,
    /// Patrols and raids (`PatrollingMonster`, `Raider`): illagers, ravagers and witches.
    pub raider: Option<Box<kinds::raider::Raider>>,
    pub b: &'static dyn kinds::Behavior,
    /// The block its boots' enchantments last ran in (sim/enchant_effects.rs).
    pub boots_at: Option<[i32; 3]>,
    /// What most mobs never have (see `Rare`).
    rare: Option<Box<Rare>>,
}

// (Every field: a new one goes in here too.)
crate::clone_fields!(Mob {
    id, uuid, ty, t, own, rng, pos, listed, old_pos, last_known_pos, known_speed, vel, yaw, pitch, old_yaw, old_look, head_yaw, body_yaw, on_ground,
    h_collision, v_collision, v_collision_below, minor_h_collision, fall_distance, support, on_ground_no_blocks, stuck, water, lava, in_powder_snow,
    move_dist, fly_dist, next_step, crystal_intensity, last_crystal_tick, was_in_powder_snow, swimming, sprinting, crouching, moves, no_physics, fitted,
    solid, jumping, no_jump_delay, xxa, yya, zza, speed, health, absorption, dead, death_time, hurt_time, hurt_duration, invulnerable_time, last_hurt,
    last_hurt_by_mob, last_hurt_by_mob_time, fire_ticks, extinguish_cooldown, air, frozen_ticks, age, no_action_time, attrs, effects, effects_dirty,
    equipment_dirty, gear_version, persistent, visual_fire, no_ai, left_handed, can_pick_up_loot, silent, no_gravity, glowing, invulnerable,
    custom_name, tags, target, passengers, controller, vehicle, controlled_by_mob, portal, ambient_sound_time, xp_reward, spawn_reason, unheard, unsaved,
    baby_age, stuck_things, sitting, anger_end, data, tracker, viewers, removed, fresh, ai, kind, raider, b, boots_at, rare,
});

/// The part of a mob that most mobs never have: they share `Rare::NONE`. It is read and written
/// like the other fields (`m.leash`): a `Mob` is a `Rare`, too, by `Deref`. The first write makes
/// the mob its own, so what is done every tick to every mob must look before it writes; a
/// test (`most_mobs_have_nothing_rare`) says which write it was that did not.
pub struct Rare {
    /// What it does with the shape its plugin gave it, if it has one of its own.
    pub body: Option<Box<body::Body>>,
    /// The id of a mob of a plugin's own that no plugin declares now (saved again as it was).
    pub missing_own: Option<Box<str>>,
    /// Where a plugin sent it.
    pub errand: Option<Box<errand::Errand>>,
    /// What it does for a plugin until it is told otherwise.
    pub duty: Option<Box<duty::Duty>>,
    /// Whom it was after when plugins last heard, while one listens (`Cx::ask_targets`).
    pub hunt: Option<errand::Hunt>,
    /// Until when (in game time) it turns into nothing else, as a plugin wants it (`convert::may`).
    pub stays_until: u64,
    /// The same of teleports (`teleport::held`)...
    pub no_jumps_until: u64,
    /// ...and of a villager without its block, which would lose its job.
    pub keeps_job_until: u64,
    /// Its UUID: what is saved. Known without the id when it was read from data.
    pub last_hurt_by_uuid: Option<Uuid>,
    /// (Id 0: read from data, and that player has not been seen since.)
    pub last_hurt_by_player: Option<(i32, Uuid)>,
    pub last_hurt_by_player_time: i32,
    pub last_hurt_mob: Option<i32>,
    pub last_hurt_mob_time: u32,
    pub last_damage: Option<Damage>,
    pub last_damage_tick: u64,
    /// What the data packs' enchantments on it are at (sim/enchant_fx.rs).
    pub fx: Option<Box<crate::game::enchant_fx::Worn>>,
    /// What set it alight, until plugins are asked about it (sim/plugin_fights.rs).
    pub lit: Option<crate::game::sim::plugin_fights::Lit>,
    pub equipment: [ItemStack; slot::COUNT],
    pub drop_chances: [f32; slot::COUNT],
    /// The arm swing under way (`SwingState`): its ticks so far, and how many it takes.
    pub swing: Option<(i32, i32)>,
    /// "DeathLootTable" and its seed (kept, not used yet): what it drops in place of its
    /// type's table. `/summon` and map makers set it.
    pub death_loot: Option<Box<(Option<String>, i64)>>,
    /// `invulnerable_time`: nothing hurts it for so long.
    pub spared: i32,
    /// `current_impulse_context_reset_grace_time` and `current_explosion_impact_pos`: counted down and
    /// saved, nothing more (they are for players).
    pub impulse: (i32, Option<Box<[f64; 3]>>),
    /// `locator_bar_icon`: what `/waypoint modify` made of its mark (sim/commands/waypoint.rs).
    pub locator_icon: Option<Box<crate::nbt::Compound>>,
    /// The entity's `data` (`Entity.customData`): anything commands and data packs keep
    /// on it; the game itself never reads it. Markers exist to carry it.
    pub custom_data: Option<Box<crate::nbt::Compound>>,
    /// Scoreboard team name.
    pub team: Option<Arc<str>>,
    /// `getTargetUnchecked`: the target while it may not be attacked. It counts again when it
    /// may be (an axolotl that no longer plays dead).
    pub unfit_target: Option<i32>,
    /// Where the mob is told to stay (`restrictCenter`) and how far it may go.
    pub home: Option<([i32; 3], i32)>,
    pub leash: Option<Leash>,
    /// How fast the lead is turning it (`LeashData.angularMomentum`), in degrees a tick.
    pub leash_spin: f64,
    /// For how many ticks it has been gliding (`fallFlyTicks`).
    pub glided: i32,
    /// Set while a player steers this living mount (`mob::steer`).
    pub steer: Option<Box<steer::Steer>>,
    /// `boardingCooldown`: ticks before it may get on something again after getting off.
    pub boarding_cooldown: i32,
    /// The vehicle this mob steers, lent to it while it ticks (vanilla `getControlledVehicle`:
    /// its goals then use the vehicle's navigation and move control). None otherwise.
    pub controlled: Option<Box<Mob>>,
    /// A mount picked in `finalizeSpawn` (a baby zombie's chicken), ridden once the mob joins
    /// the world.
    pub jockey: Option<Jockey>,
    /// The item being used (`useItem`: a skeleton drawing its bow), if any.
    pub using: Option<Using>,
    /// What a lowered spear touched in this charge, and when (`recentKineticEnemies`).
    pub stabbed: Vec<(i32, u64)>,
    pub in_boat: bool,
    /// Sitting in a boat that is not under water: how high the boat goes. Fluids touch only
    /// what is above that (`AbstractBoat.modifyPassengerFluidInteractionBox`).
    pub dry_below: Option<f64>,
    /// Why it was in the world at first, for one that was saved or changed worlds since
    /// (see `first_reason`).
    pub came_as: Option<SpawnReason>,
    /// The only players who are shown it, if a plugin said so.
    pub seen_by: Option<std::sync::Arc<[uuid::Uuid]>>,
    pub forced_age: i32,
    /// Ticks of happy villager particles after a baby is fed (`forcedAgeTimer`).
    pub forced_age_timer: i32,
    /// Ticks of growth particles after a golden dandelion, and its cooldown.
    pub age_lock_timer: i32,
    pub in_love: i32,
    pub love_cause: Option<Uuid>,
    pub owner: Option<Uuid>,
    /// The vibration this mob picked or is waiting for (`VibrationSystem.Data`), for types
    /// with a `Behavior::vibration_user`.
    pub vibration: Option<Box<crate::game::vibration::Data>>,
    pub angry_at: Option<Uuid>,
}

crate::clone_fields!(Rare {
    body, missing_own, errand, duty, hunt, stays_until, no_jumps_until, keeps_job_until, last_hurt_by_uuid, last_hurt_by_player, last_hurt_by_player_time, last_hurt_mob,
    last_hurt_mob_time, last_damage, last_damage_tick, fx, lit, equipment, drop_chances, swing, death_loot, spared, impulse, locator_icon,
    custom_data, team, unfit_target, home, leash, leash_spin, glided, steer, boarding_cooldown, controlled, jockey, using, stabbed, in_boat, dry_below, came_as,
    seen_by, forced_age, forced_age_timer, age_lock_timer, in_love, love_cause, owner, vibration, angry_at,
});

/// Tests: where the mobs of each kind were last given a part of their own.
#[cfg(test)]
pub mod rare_made {
    use std::collections::BTreeMap;
    use std::panic::Location;
    use std::sync::Mutex;

    static LAST: Mutex<BTreeMap<u16, &'static Location<'static>>> = Mutex::new(BTreeMap::new());

    pub fn note(ty: u16, at: &'static Location<'static>) {
        LAST.lock().unwrap_or_else(|e| e.into_inner()).insert(ty, at);
    }
    pub fn last(ty: u16) -> String {
        LAST.lock().unwrap_or_else(|e| e.into_inner()).get(&ty).map_or("nowhere".into(), |l| l.to_string())
    }
}

/// Whether a rare thing is what most mobs have.
trait Usual {
    fn usual(&self) -> bool;
}
impl<T> Usual for Option<T> {
    fn usual(&self) -> bool {
        self.is_none()
    }
}
impl<T> Usual for Vec<T> {
    fn usual(&self) -> bool {
        self.is_empty()
    }
}
macro_rules! usual_zero {
    ($($t:ty),*) => {
        $(impl Usual for $t {
            fn usual(&self) -> bool {
                *self == <$t>::default()
            }
        })*
    };
}
usual_zero!(i32, u32, u64, f64, bool);
impl Usual for [ItemStack; slot::COUNT] {
    fn usual(&self) -> bool {
        self.iter().all(|i| *i == ItemStack::EMPTY)
    }
}
impl Usual for [f32; slot::COUNT] {
    fn usual(&self) -> bool {
        self.iter().all(|c| *c == DROP_CHANCE)
    }
}
impl<T> Usual for (i32, Option<T>) {
    fn usual(&self) -> bool {
        self.0 == 0 && self.1.is_none()
    }
}

macro_rules! usual_fields {
    ($t:ident { $($f:ident),* $(,)? }) => {
        impl $t {
            /// Whether nothing of it is of the mob's own.
            fn is_none(&self) -> bool {
                $(self.$f.usual())&&*
            }
            /// Those that are.
            #[cfg(test)]
            fn names(&self) -> Vec<&'static str> {
                [$((stringify!($f), self.$f.usual())),*].into_iter().filter(|f| !f.1).map(|f| f.0).collect()
            }
        }
    };
}
usual_fields!(Rare {
    body, missing_own, errand, duty, hunt, stays_until, no_jumps_until, keeps_job_until, last_hurt_by_uuid, last_hurt_by_player, last_hurt_by_player_time, last_hurt_mob,
    last_hurt_mob_time, last_damage, last_damage_tick, fx, lit, equipment, drop_chances, swing, death_loot, spared, impulse, locator_icon,
    custom_data, team, unfit_target, home, leash, leash_spin, glided, steer, boarding_cooldown, controlled, jockey, using, stabbed, in_boat, dry_below, came_as,
    seen_by, forced_age, forced_age_timer, age_lock_timer, in_love, love_cause, owner, vibration, angry_at,
});

impl Rare {
    const NONE: Rare = Rare {
        body: None,
        missing_own: None,
        errand: None,
        duty: None,
        hunt: None,
        stays_until: 0,
        no_jumps_until: 0,
        keeps_job_until: 0,
        last_hurt_by_uuid: None,
        last_hurt_by_player: None,
        last_hurt_by_player_time: 0,
        last_hurt_mob: None,
        last_hurt_mob_time: 0,
        last_damage: None,
        last_damage_tick: 0,
        fx: None,
        lit: None,
        equipment: [ItemStack::EMPTY; slot::COUNT],
        drop_chances: [DROP_CHANCE; slot::COUNT],
        swing: None,
        death_loot: None,
        spared: 0,
        impulse: (0, None),
        locator_icon: None,
        custom_data: None,
        team: None,
        unfit_target: None,
        home: None,
        leash: None,
        leash_spin: 0.0,
        glided: 0,
        steer: None,
        boarding_cooldown: 0,
        controlled: None,
        jockey: None,
        using: None,
        stabbed: Vec::new(),
        in_boat: false,
        dry_below: None,
        came_as: None,
        seen_by: None,
        forced_age: 0,
        forced_age_timer: 0,
        age_lock_timer: 0,
        in_love: 0,
        love_cause: None,
        owner: None,
        vibration: None,
        angry_at: None,
    };
}

impl std::ops::Deref for Mob {
    type Target = Rare;
    #[inline]
    fn deref(&self) -> &Rare {
        static NONE: Rare = Rare::NONE;
        self.rare.as_deref().unwrap_or(&NONE)
    }
}

impl std::ops::DerefMut for Mob {
    #[inline]
    #[cfg_attr(test, track_caller)]
    fn deref_mut(&mut self) -> &mut Rare {
        #[cfg(test)]
        if self.rare.is_none() {
            rare_made::note(self.ty, std::panic::Location::caller());
        }
        self.rare.get_or_insert_with(|| Box::new(Rare::NONE))
    }
}

/// An item in use (`LivingEntity.useItem`, `useItemRemaining`).
#[derive(Clone, Copy, Debug)]
pub struct Using {
    /// The equipment slot of the hand (`slot::MAINHAND` or `slot::OFFHAND`).
    pub slot: usize,
    pub item: u16,
    pub duration: i32,
    pub remaining: i32,
}

/// `ItemStack.getUseDuration` for the items mobs use: what drinking or eating takes (a
/// potion, milk: 32 ticks), else 72000 (bows and other held weapons).
pub fn use_duration(item: &ItemStack) -> i32 {
    item.consume_ticks().map_or(72000, |t| t as i32)
}

/// The mount a new mob takes when it joins the world, or the rider it brings (see
/// `Mob::jockey`).
#[derive(Clone)]
pub enum Jockey {
    /// A mob already in the world.
    Ride(i32),
    /// A new mob, added just before its rider.
    RideNew(Box<Mob>),
    /// A new rider, added just after the mob (a spider's skeleton).
    Carry(Box<Mob>),
    /// A new mount the mob steers, and a second rider behind it (a husk's camel husk and
    /// parched).
    Share(Box<Mob>, Box<Mob>),
}

/// Why a mob appeared (vanilla `EntitySpawnReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnReason {
    Natural,
    ChunkGeneration,
    Spawner,
    Structure,
    Breeding,
    MobSummoned,
    Jockey,
    Event,
    Conversion,
    Reinforcement,
    Triggered,
    Bucket,
    SpawnItemUse,
    Command,
    Dispenser,
    Patrol,
    TrialSpawner,
    Load,
    Dimension,
}

impl SpawnReason {
    pub const ALL: [SpawnReason; 19] = [
        SpawnReason::Natural,
        SpawnReason::ChunkGeneration,
        SpawnReason::Spawner,
        SpawnReason::Structure,
        SpawnReason::Breeding,
        SpawnReason::MobSummoned,
        SpawnReason::Jockey,
        SpawnReason::Event,
        SpawnReason::Conversion,
        SpawnReason::Reinforcement,
        SpawnReason::Triggered,
        SpawnReason::Bucket,
        SpawnReason::SpawnItemUse,
        SpawnReason::Command,
        SpawnReason::Dispenser,
        SpawnReason::Patrol,
        SpawnReason::TrialSpawner,
        SpawnReason::Load,
        SpawnReason::Dimension,
    ];

    pub fn named(name: &str) -> Option<SpawnReason> {
        SpawnReason::ALL.into_iter().find(|r| r.name() == name)
    }

    /// It is here because it was here before.
    fn returns(self) -> bool {
        matches!(self, SpawnReason::Load | SpawnReason::Dimension)
    }

    /// Its name in vanilla's `EntitySpawnReason`, in lowercase (the plugin API's names).
    pub fn name(self) -> &'static str {
        match self {
            SpawnReason::Natural => "natural",
            SpawnReason::ChunkGeneration => "chunk_generation",
            SpawnReason::Spawner => "spawner",
            SpawnReason::Structure => "structure",
            SpawnReason::Breeding => "breeding",
            SpawnReason::MobSummoned => "mob_summoned",
            SpawnReason::Jockey => "jockey",
            SpawnReason::Event => "event",
            SpawnReason::Conversion => "conversion",
            SpawnReason::Reinforcement => "reinforcement",
            SpawnReason::Triggered => "triggered",
            SpawnReason::Bucket => "bucket",
            SpawnReason::SpawnItemUse => "spawn_item_use",
            SpawnReason::Command => "command",
            SpawnReason::Dispenser => "dispenser",
            SpawnReason::Patrol => "patrol",
            SpawnReason::TrialSpawner => "trial_spawner",
            SpawnReason::Load => "load",
            SpawnReason::Dimension => "dimension_travel",
        }
    }
}

impl Mob {
    /// Whether it has rare things of its own.
    pub fn has_rare(&self) -> bool {
        self.rare.is_some()
    }

    #[cfg(test)]
    pub fn rare_names(&self) -> Vec<&'static str> {
        self.rare.as_ref().map_or(Vec::new(), |r| r.names())
    }

    /// Its own rare things, if it has any. (To write one that is nothing for the others anyway.)
    #[inline]
    pub fn rare_mut(&mut self) -> Option<&mut Rare> {
        self.rare.as_deref_mut()
    }

    /// Give back the memory of its rare things if none is left.
    pub fn shed(&mut self) {
        if self.rare.as_ref().is_some_and(|r| r.is_none()) {
            self.rare = None;
        }
    }

    /// What it wears and holds, and its dice.
    pub fn gear_and_rng(&mut self) -> (&mut [ItemStack; slot::COUNT], &mut Rng) {
        (&mut self.rare.get_or_insert_with(|| Box::new(Rare::NONE)).equipment, &mut self.rng)
    }

    /// Something Flint keeps with a mob for plugins, among its custom data; None: no more.
    pub fn keep_for_plugins(&mut self, key: &str, what: Option<crate::nbt::Tag>) {
        match what {
            Some(t) => _ = self.custom_data.get_or_insert_default().insert(key, t),
            None => {
                if let Some(data) = &mut self.custom_data {
                    data.remove(key);
                }
                if self.custom_data.as_ref().is_some_and(|d| d.0.is_empty()) {
                    self.custom_data = None;
                }
            }
        }
    }

    /// `finalizeSpawn` for the one that comes riding or ridden by this one, thrown with the same
    /// dice where they are the land's.
    pub fn finalize_other(&mut self, other: &mut Mob, cx: &mut Cx, group: &mut spawn::Group) {
        std::mem::swap(&mut self.rng.land, &mut other.rng.land);
        let b = other.b;
        b.finalize_spawn(other, cx, group);
        std::mem::swap(&mut self.rng.land, &mut other.rng.land);
    }

    /// Why it came into the world in the first place, as far as that is known: being saved with
    /// its chunk or going through a portal is no news about it.
    pub fn first_reason(&self) -> SpawnReason {
        if self.spawn_reason.returns() { self.came_as.unwrap_or(self.spawn_reason) } else { self.spawn_reason }
    }

    /// `Entity.isInvulnerable`.
    pub fn is_invulnerable(&self) -> bool {
        self.invulnerable || self.spared > 0
    }

    /// `getLootTable`: its own, or what its kind drops; none for a type without one.
    pub fn loot_table(&self) -> Option<&str> {
        let own = || self.own.filter(|o| o.drops.is_some());
        match self.death_loot.as_ref().and_then(|l| l.0.as_deref()) {
            Some(l) => Some(l),
            None if own().is_some() => own().map(|o| o.loot.as_str()),
            None if self.t.loot.is_empty() => None,
            None => Some(self.b.loot_table(self).unwrap_or(self.t.loot)),
        }
    }
    /// A new mob of a type at a position, with its default attributes and full health.
    /// Its behaviour sets up goals and type state; `finalize_spawn` does the rest of a new
    /// mob (equipment, variants).
    pub fn new(ty: u16, id: i32, pos: [f64; 3], reason: SpawnReason) -> Mob {
        let t = types::get(ty);
        let attrs = Attrs::new(ty);
        let health = attrs.get(attr::MAX_HEALTH) as f32;
        let b = kinds::behavior(ty);
        let mut m = Mob {
            id,
            uuid: crate::game::ids::new_uuid(),
            ty,
            t,
            own: None,
            rng: Rng::new(),
            pos,
            listed: Default::default(),
            old_pos: pos,
            last_known_pos: None,
            known_speed: [0.0; 3],
            vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            old_yaw: 0.0,
            old_look: [0.0; 2],
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: false,
            h_collision: false,
            v_collision: false,
            v_collision_below: false,
            minor_h_collision: false,
            fall_distance: 0.0,
            support: None,
            on_ground_no_blocks: false,
            stuck: [0.0; 3],
            water: FluidContact::default(),
            lava: FluidContact::default(),
            in_powder_snow: false,
            move_dist: 0.0,
            fly_dist: 0.0,
            next_step: 1.0,
            crystal_intensity: 0.0,
            last_crystal_tick: 0,
            was_in_powder_snow: false,
            swimming: false,
            sprinting: false,
            crouching: false,
            moves: Vec::new(),
            no_physics: false,
            fitted: [0.0; 2],
            solid: false,
            jumping: false,
            no_jump_delay: 0,
            xxa: 0.0,
            yya: 0.0,
            zza: 0.0,
            speed: 0.0,
            health,
            absorption: 0.0,
            dead: false,
            death_time: 0,
            hurt_time: 0,
            hurt_duration: 10,
            invulnerable_time: 0,
            last_hurt: 0.0,
            last_hurt_by_mob: None,
            last_hurt_by_mob_time: 0,
            fire_ticks: 0,
            extinguish_cooldown: 0,
            air: 300,
            frozen_ticks: 0,
            age: 0,
            no_action_time: 0,
            attrs,
            effects: Vec::new(),
            effects_dirty: false,
            gear_version: 0,
            equipment_dirty: false,
            persistent: false,
            visual_fire: false,
            no_ai: false,
            left_handed: false,
            can_pick_up_loot: false,
            silent: false,
            no_gravity: false,
            glowing: false,
            invulnerable: false,
            custom_name: None,
            tags: Default::default(),
            target: None,
            passengers: Vec::new(),
            controller: None,
            vehicle: None,
            controlled_by_mob: false,
            portal: Default::default(),
            ambient_sound_time: 0,
            // `Monster` sets 5; other types set their own in `create`.
            xp_reward: if t.is_a(base::MONSTER) { 5 } else { 0 },
            spawn_reason: reason,
            unheard: false,
            unsaved: false,
            baby_age: 0,
            stuck_things: Default::default(),
            sitting: false,
            // (Wolves and bees tell clients, and begin with "never".)
            anger_end: if matches!(ty, types_gen::id::WOLF | types_gen::id::BEE) { -1 } else { 0 },
            data: Data::new(ty),
            tracker: track::Tracker::default(),
            viewers: Vec::new(),
            removed: false,
            fresh: true,
            ai: goal::Ai::default(),
            kind: kinds::Kind::None,
            raider: t.is_a(base::PATROLLINGMONSTER).then(Box::default),
            b,
            boots_at: None,
            rare: None,
        };
        // Mobs start out facing a random way; an armor stand faces where it is put (a leash
        // knot faces nowhere), and so
        // does anything that is summoned or loaded (its data says where it looks, south
        // when it says nothing) and what does not live, clouds for example.
        if !matches!(ty, types_gen::id::ARMOR_STAND | types_gen::id::LEASH_KNOT) {
            let yaw = m.rng.float() * 360.0;
            if t.has(MobType::LIVING) && !matches!(reason, SpawnReason::Command | SpawnReason::Load) {
                m.yaw = yaw;
            }
        }
        m.head_yaw = m.yaw;
        m.body_yaw = m.yaw;
        m.data.define(meta::ENTITY_AIR_SUPPLY, data::Value::Int(b.max_air(&m)));
        defaults::define(&mut m.data, t, ty);
        if t.has(MobType::LIVING) {
            m.data.set_float(meta::LIVING_ENTITY_HEALTH, health);
        }
        if t.is_a(base::ANIMAL) {
            m.ai.set_malus(blocks::PathType::FireInNeighbor, 16.0);
            m.ai.set_malus(blocks::PathType::Fire, -1.0);
        }
        b.create(&mut m);
        let mut nav = std::mem::take(&mut m.ai.nav);
        nav.configure(&m);
        m.ai.nav = nav;
        b.goals(&mut m);
        m.data.all_defined();
        m
    }

    /// `Mob.setSpeed`: also sets the forward input (`zza`), which is what makes the mob walk.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.zza = speed;
    }

    // ----- geometry -----

    /// Scale from the `scale` attribute and babies (vanilla `getScale` × age scale).
    pub fn scale(&self) -> f64 {
        let s = if self.t.has(MobType::LIVING) { self.attrs.get(attr::SCALE) as f32 as f64 } else { 1.0 };
        // HappyGhast.sanitizeScale
        let s = if self.ty == types_gen::id::HAPPY_GHAST { s.min(1.0) } else { s };
        s * self.b.age_scale(self)
    }
    /// `getDimensions(pose)`: (width, height, eye height). A sleeper is a small cube
    /// (`SLEEPING_DIMENSIONS`, not scaled).
    fn dims(&self) -> (f64, f64, f64) {
        if self.pose() == data::pose::SLEEPING && self.t.has(MobType::LIVING) {
            return (0.2, 0.2, 0.2);
        }
        let (w, h, e) = self.b.dimensions(self);
        let s = self.scale();
        let scaled = |v: f32| (v as f64 * s) as f32 as f64;
        (scaled(w), scaled(h), scaled(e))
    }
    /// It has the size it has now where it stands, and does not look for room (`refit`).
    pub fn fits(&mut self) {
        let (w, h, _) = self.dims();
        self.fitted = [w as f32, h as f32];
    }
    /// `Entity.refreshDimensions`: one that has grown moves to where it has room, if there is any.
    pub fn refit(&mut self, v: &dyn BlockView) {
        let (w, h, _) = self.dims();
        let now = [w as f32, h as f32];
        if self.fitted == [0.0; 2] {
            // It comes without its scale, which only its first tick gives it. (But what makes it another size than
            // its kind, such as being young, has it measured anew with its scale before that.)
            let (w, h, _) = self.b.dimensions(self);
            let small = if self.ty == types_gen::id::PUFFERFISH { 0.5 } else { 1.0 };
            let usual = !self.is_baby() && [w, h] == [self.t.width * small, self.t.height * small];
            self.fitted = if usual && self.pose() != data::pose::SLEEPING { [w, h] } else { now };
        }
        let was = std::mem::replace(&mut self.fitted, now);
        let grown = now[0] > was[0] || now[1] > was[1];
        if !grown || self.no_physics || now[0] > 4.0 || now[1] > 4.0 {
            return;
        }
        // Slimes, armour stands and what hangs on a wall stay where they are.
        let ty = self.ty;
        if self.t.is_a(types_gen::base::ABSTRACTCUBEMOB) || ty == types_gen::id::ARMOR_STAND || ty == types_gen::id::SHULKER || self.t.is_a(types_gen::base::BLOCKATTACHEDENTITY) {
            return;
        }
        if let Some(to) = free_spot::after_growth(v, &crate::game::collide::Who::mob(self), self.pos, was, now) {
            self.pos = to;
        }
    }
    pub fn width(&self) -> f64 {
        self.dims().0
    }
    pub fn height(&self) -> f64 {
        self.dims().1
    }
    pub fn eye_height(&self) -> f64 {
        self.dims().2
    }
    pub fn bb(&self) -> Aabb {
        // Item frames and paintings: a thin box against their wall, around the position.
        if self.t.is_a(types_gen::base::HANGINGENTITY) {
            return decor::bb(self);
        }
        self.bb_at(self.pos)
    }
    /// Vanilla `isPickable` for entities that are not living: the ones a projectile or a
    /// player's aim can hit (vehicles, end crystals, things hanging on walls).
    pub fn pickable_object(&self) -> bool {
        use types_gen::base;
        self.t.is_a(base::VEHICLEENTITY) || self.t.is_a(base::BLOCKATTACHEDENTITY) || self.ty == types_gen::id::END_CRYSTAL
    }
    /// How far its box reaches below where it is (`AbstractWindCharge.makeBoundingBox`).
    pub fn sunk(&self) -> f64 {
        if matches!(self.ty, types_gen::id::WIND_CHARGE | types_gen::id::BREEZE_WIND_CHARGE) { 0.15_f32 as f64 } else { 0.0 }
    }
    pub fn bb_at(&self, pos: [f64; 3]) -> Aabb {
        if self.ty == types_gen::id::SHULKER {
            return kinds::shulker::bb(self, pos);
        }
        let (w, h, _) = self.dims();
        Aabb::at([pos[0], pos[1] - self.sunk(), pos[2]], w, h)
    }
    pub fn eye(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + self.eye_height(), self.pos[2]]
    }
    pub fn block_pos(&self) -> [i32; 3] {
        [self.pos[0].floor() as i32, self.pos[1].floor() as i32, self.pos[2].floor() as i32]
    }
    pub fn dist_sqr(&self, p: [f64; 3]) -> f64 {
        let d = [self.pos[0] - p[0], self.pos[1] - p[1], self.pos[2] - p[2]];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    }
    /// `setYHeadRot`: a goat's head goes no further than 15 degrees from where its body points.
    pub fn turn_head(&mut self, yaw: f32) {
        self.head_yaw = if self.ty == types_gen::id::GOAT { self.body_yaw + wrap_degrees(yaw - self.body_yaw).clamp(-15.0, 15.0) } else { yaw };
    }

    // ----- state -----

    /// (`dead` says nothing here: who died and has health again by data is found until it is gone.)
    pub fn alive(&self) -> bool {
        !self.removed && self.health > 0.0
    }
    pub fn is_baby(&self) -> bool {
        self.baby_age < 0
    }
    pub fn attr(&self, a: u8) -> f64 {
        self.attrs.get(a)
    }
    pub fn max_health(&self) -> f32 {
        self.attrs.get(attr::MAX_HEALTH) as f32
    }
    pub fn set_health(&mut self, h: f32) {
        self.health = h.clamp(0.0, self.max_health());
        if self.t.has(MobType::LIVING) {
            self.data.set_float(meta::LIVING_ENTITY_HEALTH, self.health);
        }
    }
    pub fn effect(&self, id: u8) -> Option<&Effect> {
        self.effects.iter().find(|e| e.id == id)
    }
    pub fn has_effect(&self, id: u8) -> bool {
        self.effect(id).is_some()
    }
    /// Amplifier + 1 of an effect, 0 without it.
    pub fn effect_level(&self, id: u8) -> i32 {
        self.effect(id).map_or(0, |e| e.amplifier as i32 + 1)
    }
    /// `LivingEntity.swing`: false during the first half of a swing under way, which goes on.
    pub fn swings(&mut self, motion: Motion) -> bool {
        if self.swing.is_some_and(|(t, of)| t > 0 && t <= of / 2) {
            return false;
        }
        let dig = self.effect_level(effect::HASTE).max(self.effect_level(effect::CONDUIT_POWER));
        self.swing = Some((0, motion.lasting(dig, self.effect_level(effect::MINING_FATIGUE))));
        true
    }
    /// `Mob.swingForAttack`: the hand moves as what it holds does.
    pub fn blow(&self, offhand: bool) -> Action {
        let held = &self.equipment[if offhand { slot::OFFHAND } else { slot::MAINHAND }];
        Action::Swing { id: self.id, offhand, motion: Motion::attack(held) }
    }
    /// `Entity.isOnFire`, and who sees it otherwise: a blaze about to shoot burns, a wither
    /// skull and a shulker bullet never do.
    pub fn on_fire(&self) -> bool {
        match self.ty {
            types_gen::id::WITHER_SKULL | types_gen::id::SHULKER_BULLET => false,
            types_gen::id::BLAZE => kinds::blaze::is_charged(self),
            _ => self.fire_ticks > 0 && !self.fire_immune(),
        }
    }
    pub fn fire_immune(&self) -> bool {
        self.told_fireproof().unwrap_or_else(|| self.b.fire_immune(self))
    }
    pub fn in_water(&self) -> bool {
        self.water.height > 0.0
    }
    pub fn in_lava(&self) -> bool {
        self.lava.height > 0.0
    }
    pub fn in_liquid(&self) -> bool {
        self.in_water() || self.in_lava()
    }
    pub fn under_water(&self) -> bool {
        self.water.eyes
    }
    /// `isInFluid` for a tag of fluids.
    pub fn in_fluid(&self, tag: &crate::data::reloaded::FluidTag) -> bool {
        (self.in_water() && tag.has(crate::data::behavior::WATER)) || (self.in_lava() && tag.has(crate::data::behavior::LAVA))
    }
    /// `isFluidDeepEnoughToSwim(#entity_floatable)`: deep enough in what it keeps its head above.
    pub fn floats(&self) -> bool {
        let deep = |f: &FluidContact, kind: u8| f.height > 0.0 && fluid::FLOATABLE.has(kind) && f.height > self.fluid_jump_threshold();
        deep(&self.water, crate::data::behavior::WATER) || deep(&self.lava, crate::data::behavior::LAVA)
    }
    /// Vanilla `getFluidJumpThreshold`.
    pub fn fluid_jump_threshold(&self) -> f64 {
        if self.ty == types_gen::id::SULFUR_CUBE {
            return self.height() * 0.2;
        }
        // (Only over its eyes.)
        if self.ty == types_gen::id::BREEZE {
            return self.eye_height();
        }
        if self.eye_height() < 0.4 { 0.0 } else { 0.4 }
    }
    pub fn tagged(&self, tag: &str) -> bool {
        types::is(self.ty, tag)
    }
    /// `setTarget`.
    pub fn set_target(&mut self, target: Option<i32>) {
        self.target = target;
        if self.unfit_target.is_some() {
            self.unfit_target = None;
        }
    }
    /// Tamed (has an owner, or is a tamed horse).
    pub fn tame(&self) -> bool {
        // A horse can be tame without an owner (`AbstractHorse.isTamed` is a flag of its own).
        if self.t.is_a(types_gen::base::ABSTRACTHORSE) {
            return kinds::horse::is_tamed(self);
        }
        self.owner.is_some()
    }
    /// `TamableAnimal.setOwner` with `setTame` (without its side effects): the tame flag
    /// and owner data follow.
    /// The tamable data values exist only on `TamableAnimal` types.
    pub fn set_owner(&mut self, owner: Option<Uuid>) {
        self.owner = owner;
        if self.t.is_a(types_gen::base::TAMABLEANIMAL) {
            self.data.set_flag(meta::TAMABLE_ANIMAL_FLAGS, 4, owner.is_some());
            self.data.set(meta::TAMABLE_ANIMAL_OWNERUUID, data::Value::Uuid(owner));
        }
    }
    pub fn in_sitting_pose(&self) -> bool {
        self.t.is_a(types_gen::base::TAMABLEANIMAL) && self.data.flag(meta::TAMABLE_ANIMAL_FLAGS, 1)
    }
    pub fn set_in_sitting_pose(&mut self, on: bool) {
        if self.t.is_a(types_gen::base::TAMABLEANIMAL) {
            self.data.set_flag(meta::TAMABLE_ANIMAL_FLAGS, 1, on);
        }
    }
    /// Ridden by something that steers it (a jockey's rider, players on saddled mounts).
    pub fn has_controlling_passenger(&self) -> bool {
        self.controller.is_some()
    }
    /// `Mob.getAttackBoundingBox`: a rider reaches from its own box stretched over its
    /// vehicle's (down to the vehicle's feet).
    pub fn attack_box(&self) -> crate::game::physics::Aabb {
        let own = self.bb();
        match self.controlled.as_deref() {
            Some(v) => {
                let vb = v.bb();
                crate::game::physics::Aabb {
                    min: [own.min[0].min(vb.min[0]), vb.min[1], own.min[2].min(vb.min[2])],
                    max: [own.max[0].max(vb.max[0]), own.max[1], own.max[2].max(vb.max[2])],
                }
            }
            // `Ravager.getAttackBoundingBox`: a little narrower.
            None if self.ty == types_gen::id::RAVAGER => own.inflate(-0.05, 0.0, -0.05),
            None => own,
        }
    }
    pub fn holding(&self, item: u16) -> bool {
        self.equipment[slot::MAINHAND].id == item || self.equipment[slot::OFFHAND].id == item
    }

    pub fn set_item(&mut self, s: usize, stack: ItemStack) {
        if self.equipment[s] != stack {
            self.equipment[s] = stack;
            self.equipment_dirty = true;
            self.gear_version = self.gear_version.wrapping_add(1);
        }
    }

    // ----- synched data helpers -----

    pub fn set_shared_flag(&mut self, bit: u8, on: bool) {
        self.data.set_flag(meta::ENTITY_SHARED_FLAGS, bit, on);
    }
    /// `isInvisible` (the shared flag Invisibility sets).
    pub fn invisible(&self) -> bool {
        self.data.flag(meta::ENTITY_SHARED_FLAGS, data::flag::INVISIBLE)
    }
    pub fn set_pose(&mut self, pose: i32) {
        self.data.set_int(meta::ENTITY_POSE, pose);
    }
    /// `LivingEntity.setSprinting`: the shared flag and the +30% speed modifier.
    pub fn set_sprinting(&mut self, on: bool) {
        self.sprinting = on;
        self.set_shared_flag(data::flag::SPRINTING, on);
        self.attrs.remove_modifier(attr::MOVEMENT_SPEED, "minecraft:sprinting");
        if on {
            self.attrs.set_transient(attr::MOVEMENT_SPEED, "minecraft:sprinting", 0.3f32 as f64, 2);
        }
    }
    pub fn pose(&self) -> i32 {
        self.data.int(meta::ENTITY_POSE)
    }
    /// `LivingEntity.startUsingItem` with the item in a hand slot.
    pub fn start_using_item(&mut self, slot: usize) {
        let item = &self.equipment[slot];
        if item.is_empty() || self.using.is_some() {
            return;
        }
        let duration = use_duration(item);
        self.using = Some(Using { slot, item: item.id, duration, remaining: duration });
        self.stabbed.clear();
        self.data.set_flag(meta::LIVING_ENTITY_LIVING_ENTITY_FLAGS, 1, true);
        self.data.set_flag(meta::LIVING_ENTITY_LIVING_ENTITY_FLAGS, 2, slot == slot::OFFHAND);
    }
    /// `LivingEntity.stopUsingItem`.
    pub fn stop_using_item(&mut self) {
        self.data.set_flag(meta::LIVING_ENTITY_LIVING_ENTITY_FLAGS, 1, false);
        if self.using.is_some() {
            self.using = None;
        }
    }
    pub fn is_using_item(&self) -> bool {
        self.using.is_some()
    }
    /// `getTicksUsingItem`.
    pub fn ticks_using_item(&self) -> i32 {
        self.using.map_or(0, |u| u.duration - u.remaining)
    }
    /// `LivingEntity.updatingUsingItem`: count down while the same item stays in the hand.
    pub fn update_using_item(&mut self) {
        let Some(u) = self.using else { return };
        if self.equipment[u.slot].id == u.item && !self.equipment[u.slot].is_empty() {
            self.using = Some(Using { remaining: u.remaining - 1, ..u });
        } else {
            self.stop_using_item();
        }
    }
    /// `Entity.getLightLevelDependentMagicValue`: the brightness at the mob's eyes.
    pub fn light_value(&self, cx: &Cx) -> f32 {
        use types_gen::id::*;
        if matches!(self.ty, BLAZE | VEX | MAGMA_CUBE | SULFUR_CUBE) {
            // They shine themselves.
            return 1.0;
        }
        cx.brightness([self.pos[0].floor() as i32, self.eye()[1].floor() as i32, self.pos[2].floor() as i32])
    }
    /// `Mob.lookAt(entity, yMax, xMax)`: turn the body (yaw and pitch) towards an entity at
    /// most so far a tick.
    pub fn look_at_entity(&mut self, t: &scene::Ent, y_max: f32, x_max: f32) {
        let y = if t.living() { t.eye()[1] } else { (t.bb.min[1] + t.bb.max[1]) / 2.0 };
        self.look_at_point([t.pos[0], y, t.pos[2]], y_max, x_max);
    }
    /// The same for a point (the middle of a dropped item).
    pub fn look_at_point(&mut self, at: [f64; 3], y_max: f32, x_max: f32) {
        let (xd, yd, zd) = (at[0] - self.pos[0], at[1] - self.eye()[1], at[2] - self.pos[2]);
        let sd = (xd * xd + zd * zd).sqrt();
        let y_rot = angle_of(zd, xd) - 90.0;
        let x_rot = -angle_of(yd, sd);
        let lerp = |a: f32, b: f32, max: f32| a + wrap_degrees(b - a).clamp(-max, max);
        self.pitch = lerp(self.pitch, x_rot, x_max);
        self.yaw = lerp(self.yaw, y_rot, y_max);
    }
    pub fn set_aggressive(&mut self, on: bool) {
        self.data.set_flag(meta::MOB_MOB_FLAGS, data::mob_flag::AGGRESSIVE, on);
    }
    pub fn aggressive(&self) -> bool {
        self.data.flag(meta::MOB_MOB_FLAGS, data::mob_flag::AGGRESSIVE)
    }
    pub fn set_baby_age(&mut self, age: i32) {
        let was = self.is_baby();
        self.baby_age = if self.b.can_be_a_baby(self) { age } else { age.max(0) };
        if was != self.is_baby() {
            self.data.set_bool(meta::AGEABLE_MOB_BABY, self.is_baby());
            self.attrs.recompute_all();
            let b = self.b;
            b.age_boundary_reached(self);
        }
    }
    /// The end of `AgeableMob.aiStep` for one that bred in its turn: it has rested for a tick.
    pub fn rests_on(&mut self) {
        self.baby_age -= (self.baby_age > 0) as i32;
    }
    pub fn set_custom_name(&mut self, name: Option<Arc<Tag>>) {
        self.custom_name = name.clone();
        self.data.set(meta::ENTITY_CUSTOM_NAME, data::Value::Text(name));
        let b = self.b;
        b.custom_name_set(self);
    }
    pub fn set_silent(&mut self, on: bool) {
        self.silent = on;
        self.data.set_bool(meta::ENTITY_SILENT, on);
    }
    pub fn set_no_gravity(&mut self, on: bool) {
        self.no_gravity = on;
        self.data.set_bool(meta::ENTITY_NO_GRAVITY, on);
    }
    pub fn set_no_ai(&mut self, on: bool) {
        self.no_ai = on;
        self.data.set_flag(meta::MOB_MOB_FLAGS, data::mob_flag::NO_AI, on);
    }
    pub fn set_left_handed(&mut self, on: bool) {
        self.left_handed = on;
        self.data.set_flag(meta::MOB_MOB_FLAGS, data::mob_flag::LEFT_HANDED, on);
    }

    /// Effects as viewers see them (particles, invisibility, glowing).
    pub fn refresh_look(&mut self) {
        let look = effect::look(&self.effects);
        // An armor stand is hidden by its own switch only, and shows no swirls
        // (`updateInvisibilityStatus`).
        let stand = if let kinds::Kind::ArmorStand(s) = &self.kind { Some(s.invisible) } else { None };
        let invisible = stand.unwrap_or(look.invisible);
        self.set_shared_flag(data::flag::INVISIBLE, invisible);
        self.set_shared_flag(data::flag::GLOWING, look.glowing || self.glowing);
        if self.t.has(MobType::LIVING) && stand.is_none() {
            let parts: Vec<data::Particle> = look.particles.iter().map(|&(ty, c)| data::Particle { ty: ty as i32, color: c as i32 }).collect();
            self.data.set(meta::LIVING_ENTITY_EFFECT_PARTICLES, data::Value::Particles(parts.into()));
            self.data.set_swirls(look.bedrock, look.fireproof);
            // (Whether the last ones were a beacon's stays as it was.)
            if !self.effects.is_empty() {
                self.data.set_bool(meta::LIVING_ENTITY_EFFECT_AMBIENCE, look.ambient);
            }
        }
    }

    /// Distance at which the mob notices players (`follow_range`).
    pub fn follow_range(&self) -> f64 {
        self.attrs.get(attr::FOLLOW_RANGE)
    }

    /// Vanilla `Mob.isWithinHome` (`isWithinRestriction`).
    pub fn within_home(&self, p: [i32; 3]) -> bool {
        match self.home {
            None => true,
            Some((c, r)) => {
                let d = [(p[0] - c[0]) as f64, (p[1] - c[1]) as f64, (p[2] - c[2]) as f64];
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < (r as f64) * (r as f64)
            }
        }
    }

    /// `Mob.isWithinHome(Vec3)`: measured to the middle of the home block.
    pub fn within_home_exact(&self, p: [f64; 3]) -> bool {
        self.home.is_none_or(|(c, r)| {
            let d = [p[0] - c[0] as f64 - 0.5, p[1] - c[1] as f64 - 0.5, p[2] - c[2] as f64 - 0.5];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < (r as f64) * (r as f64)
        })
    }

    /// Mark the next position update as a must (knockback, teleport).
    pub fn mark_moved(&mut self) {
        self.tracker.force = true;
    }
}

/// `Mth.wrapDegrees` (floats).
pub fn wrap_degrees(a: f32) -> f32 {
    let mut f = a % 360.0;
    if f >= 180.0 {
        f -= 360.0;
    }
    if f < -180.0 {
        f += 360.0;
    }
    f
}

/// `Mth.rotLerp`-style step: turn `from` towards `to` by at most `max` degrees.
pub fn rotlerp(from: f32, to: f32, max: f32) -> f32 {
    let d = wrap_degrees(to - from).clamp(-max, max);
    let mut r = from + d;
    if r < 0.0 {
        r += 360.0;
    } else if r > 360.0 {
        r -= 360.0;
    }
    r
}

/// Table-based sine and cosine (`Mth.sin`, `Mth.cos`), so motion matches vanilla.
#[inline]
pub fn sin(x: f32) -> f32 {
    crate::world::worldgen::mth::sin(x as f64)
}
#[inline]
pub fn cos(x: f32) -> f32 {
    crate::world::worldgen::mth::cos(x as f64)
}

pub use crate::world::worldgen::mth::atan2;

/// `(float) (Mth.atan2(y, x) * (180.0F / (float) Math.PI))`: the angle of a direction in
/// degrees. (The factor is a float: straight along an axis can come out a hair off.)
pub fn angle_of(y: f64, x: f64) -> f32 {
    (atan2(y, x) * (180.0 / std::f32::consts::PI) as f64) as f32
}

pub const DEG: f32 = std::f32::consts::PI / 180.0;
