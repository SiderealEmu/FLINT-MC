//! Per-type mob behaviour: one `Behavior` per vanilla entity class (its overrides of
//! `Entity`, `LivingEntity` and `Mob`), and `Kind`, the per-type state a mob carries
//! (wool colour, swell timer, trades...).

use super::fluid::Fluid;
use super::nav::NavKind;
use super::scene::Ent;
use super::steer::Rider;
use super::types_gen::{SOUNDS, base};
use super::{Action, Cx, Damage, Mob, slot};
use crate::game::DamageKind;
use crate::game::ItemStack;
use crate::game::effect::Effect;
use crate::game::loot::This;
use crate::nbt::Compound;

pub mod animal;
pub mod bat;
pub mod blaze;
pub mod camel;
pub mod bucket;
pub mod cat;
pub mod ocelot;
pub mod parrot;
pub mod phantom;
pub mod polar_bear;
pub mod mooshroom;
pub mod allay;
pub mod axolotl;
pub mod frog;
pub mod armadillo;
pub mod goat;
pub mod tadpole;
pub mod bee;
pub mod turtle;
pub mod rabbit;
pub mod panda;
pub mod piglin;
pub mod piglin_base;
pub mod piglin_brute;
pub mod copper_golem;
pub mod creeper;
pub mod cube;
pub mod enderman;
pub mod fish;
pub mod fox;
pub mod ghast;
pub mod happy_ghast;
pub mod guardian;
pub mod hoglin;
pub mod horse;
pub mod llama;
pub mod nautilus;
pub mod hoglin_base;
pub mod illusioner;
pub mod sniffer;
pub mod shulker;
pub mod silverfish;
pub mod skeleton;
pub mod spider;
pub mod sulfur_cube;
pub mod squid;
pub mod steps;
pub mod strider;
pub mod tame;
pub mod water;
pub mod wolf;
pub mod villager;
pub mod iron_golem;
pub mod snow_golem;
pub mod spellcaster;
pub mod wandering_trader;
pub mod witch;
pub mod pillager;
pub mod raider;
pub mod ravager;
pub mod vex;
pub mod vindicator;
pub mod dolphin;
pub mod drowned;
pub mod frostbite;
pub mod evoker;
pub mod breeze;
pub mod creaking;
pub mod warden;
pub mod wither;
pub mod zoglin;
pub mod zombie;
pub mod zombie_villager;
pub mod zombified_piglin;

/// What a player's right click on a mob did (vanilla `InteractionResult`).
#[derive(Clone, Debug, PartialEq)]
pub enum Interact {
    /// Nothing: let the item do its own thing.
    Pass,
    /// Handled; swing the arm.
    Success,
    /// Handled, and the held item changes (used up...).
    Consume(ItemStack),
    /// Handled: one of the held item turns into this (`ItemUtils.createFilledResult`:
    /// buckets of milk, bowls of stew).
    Fill(ItemStack),
    /// `Fill` for a mob caught in a bucket (`Bucketable.bucketMobPickup`): creative players
    /// get the full bucket every time, not only when they have none like it.
    Catch(ItemStack),
    /// Handled: the held tool takes this much damage (shears).
    Damage(u16),
    /// Handled: the hand now holds this instead, in creative mode too (an armor stand
    /// hands over what it wore).
    Swap(ItemStack),
    /// Handled, and nobody is shown an arm swing for it (`InteractionResult.CONSUME` with
    /// nothing used up: an interaction entity).
    Silent,
    /// Handled with an empty hand: the player's inventory takes this (an allay's item).
    Give(ItemStack),
}

/// Per-type state.
#[derive(Clone, Debug, Default)]
pub enum Kind {
    #[default]
    None,
    Chicken {
        egg_time: i32,
        jockey: bool,
        flap_speed: f32,
        next_flap: f32,
    },
    Parrot {
        flap_speed: f32,
        flapping: f32,
        next_flap: f32,
        ride_cooldown: i32,
    },
    Wolf {
        wet: bool,
        shaking: bool,
        shake_anim: f32,
        angry: bool,
    },
    Zombie {
        doors: bool,
        drown: zombie::Affliction,
        freeze: zombie::Affliction,
        /// The subclass's own state (zombie villagers, zombified piglins, drowned).
        x: zombie::Extra,
    },
    /// Villagers: experience, food, what they carry and the parts of their save nothing
    /// reads yet (trades, gossip...).
    Villager(Box<villager::State>),
    /// Horses, donkeys, mules, skeleton and zombie horses (`horse`), llamas (`llama`), camels (`camel`).
    Horse(Box<horse::State>),
    HappyGhast(happy_ghast::State),
    Nautilus(nautilus::State),
    /// Pigs and striders: the spurt their rider's stick gives them.
    Boost(super::steer::Boost),
    Creeper {
        swell: i32,
        old_swell: i32,
        /// `maxSwell` ("Fuse"): ticks from the first hiss to the blast.
        max_swell: i32,
        /// "ExplosionRadius" (doubled when charged).
        radius: i32,
        /// A charged creeper drops one head per life (`droppedSkulls`).
        dropped_skulls: bool,
    },
    Enderman {
        /// `lastStareSound` (age), for the stare sound Bedrock gets from the server.
        last_stare: i32,
        /// `targetChangeTime` (age).
        target_change: i32,
        /// The target last seen, to run `setTarget`'s side effects when it changes.
        last_target: Option<i32>,
    },
    Endermite {
        /// "Lifetime": ticks lived; at 2400 it is gone.
        life: i32,
    },
    Silverfish {
        /// `lookForFriends`: ticks until it wakes the silverfish in the blocks around it.
        friends: i32,
    },
    Witch {
        /// `usingTime`: ticks left of the potion it drinks.
        using_time: i32,
        /// The healing goal's cooldown (`NearestHealableRaiderTargetGoal.cooldown`).
        heal_cooldown: i32,
    },
    Phantom(phantom::State),
    Hoglin(hoglin::State),
    PiglinBrute(piglin_base::Base),
    Piglin(Box<piglin::State>),
    Rabbit(rabbit::State),
    Mooshroom(mooshroom::State),
    Panda(panda::State),
    Turtle(turtle::State),
    Bee(Box<bee::State>),
    PolarBear {
        /// `warningSoundTicks`: until it may roar again.
        warning_ticks: i32,
    },
    Fox(fox::State),
    Blaze(blaze::State),
    Shulker(shulker::State),
    Ghast(ghast::State),
    /// Slimes and magma cubes: `CubeMobMoveControl` and the landing squish.
    Cube(cube::State),
    /// Sulfur cubes: that, the block they swallowed and their fuse.
    SulfurCube(Box<sulfur_cube::State>),
    Skeleton {
        /// The stray conversion (skeletons in powder snow).
        freeze: zombie::Affliction,
        /// The weapon goal set up: bow (true) or melee (false); None until assessed.
        bow: Option<bool>,
    },
    /// Arrows, tridents and thrown items (`mob::projectile`).
    Projectile(Box<super::projectile::Proj>),
    /// Area effect clouds (`mob::cloud`).
    Cloud(Box<super::cloud::Cloud>),
    /// Ominous item spawners (`mob::ominous`): the tick of their life at which the item goes.
    ItemSpawner {
        after: i64,
    },
    /// Lightning bolts (`mob::lightning`).
    Lightning(Box<super::lightning::Bolt>),
    /// The ender dragon's phases, body parts and flight history (`mob::dragon`).
    Dragon(Box<super::dragon::Dragon>),
    /// Boats, chest boats and rafts (`mob::vehicle::boat`).
    Boat(Box<super::vehicle::boat::Boat>),
    Minecart(Box<super::vehicle::minecart::Cart>),
    /// Item frames and paintings: the block they hang in (`mob::decor`).
    Hanging(super::decor::Hang),
    /// Armor stands (`mob::decor::stand`).
    ArmorStand(Box<super::decor::stand::Stand>),
    /// Mannequins: their description line (`mob::decor::mannequin`).
    Mannequin(Box<super::decor::mannequin::Mannequin>),
    /// Interaction entities: the last hit and the last click (`mob::decor::display`).
    Interaction(Box<super::decor::display::Clicks>),
    /// A block display that is a moving structure.
    Moving(Box<super::decor::moving::Moving>),
    /// Pillagers: the loot they carry (`Pillager.inventory`, five slots).
    Pillager {
        inventory: Vec<crate::game::ItemStack>,
    },
    /// Vindicators: "Johnny".
    Vindicator {
        johnny: bool,
    },
    /// Ravagers: the bite, the stun after a shield block, and the roar that follows.
    Ravager(ravager::State),
    /// Evokers and illusioners: the spell being cast and its countdown.
    Spellcaster(Box<spellcaster::Caster>),
    /// Vexes: the spot they keep to and how long they have left.
    Vex(Box<vex::State>),
    /// Evoker fangs (`mob::fangs`).
    Fangs(Box<super::fangs::Fangs>),
    /// Schools of fish, and a pufferfish's puffing.
    Fish(fish::State),
    Squid(squid::State),
    Dolphin(dolphin::State),
    Bat(bat::State),
    /// Its age in ticks.
    Tadpole(i32),
    Guardian(guardian::State),
    Allay(allay::State),
    Armadillo(armadillo::State),
    CopperGolem(Box<copper_golem::State>),
    /// The wither's heads, its next bout of block breaking and its boss bar.
    Wither(wither::State),
    /// A breeze: whether it is in a leap (`shouldDiscardFriction`).
    Breeze(bool),
    Creaking(creaking::State),
    Warden(crate::game::mob::suspects::Suspects),
}

/// A mob's own sound: at the mob, in its sound source, played by entity on Bedrock. Whoever sends
/// it asks whether the mob is silent (`combat::mob_sound` does both).
pub fn own_sound(m: &Mob, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) -> Action {
    Action::Sound { java, bedrock, pos: m.pos, volume, pitch, source: m.b.sound_source(m), mob: Some((m.ty, m.is_baby())), block: 0 }
}

/// `WaterAnimal` and `AgeableWaterCreature`, which share their rules (`water`).
const WATER: u64 = base::WATERANIMAL | base::AGEABLEWATERCREATURE;

/// A vanilla entity class's overrides. Every method has vanilla's base behaviour as its
/// default, so a type implements only what its class changes.
#[allow(unused_variables)]
pub trait Behavior: Sync + Send {
    // ----- setup -----
    /// Type state and attributes for a new mob (constructor).
    fn create(&self, m: &mut Mob) {}
    /// Goals and target goals (`registerGoals`).
    fn goals(&self, m: &mut Mob) {}
    /// A freshly spawned mob picks its looks and gear (`finalizeSpawn`). Overrides call
    /// `spawn::finalize_base` where vanilla calls `super.finalizeSpawn`.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut super::spawn::Group) {
        super::spawn::finalize_base(m, cx, group);
    }
    /// `isMaxGroupSizeReached`: natural spawning stops adding to this mob's group.
    fn spawn_group_full(&self, m: &Mob, size: i32) -> bool {
        false
    }

    // ----- size -----
    fn age_scale(&self, m: &Mob) -> f64 {
        if m.is_baby() { 0.5 } else { 1.0 }
    }
    /// `canBeABaby`: false for the types whose age never goes below zero.
    fn can_be_a_baby(&self, m: &Mob) -> bool {
        true
    }
    /// (width, height, eye height) before scaling.
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        (m.t.width, m.t.height, m.t.eye)
    }

    /// What only this type tells the others about itself (`Ent` flags): a sleeping fox, an
    /// aggressive panda.
    fn scene_flags(&self, m: &Mob) -> u64 {
        0
    }

    // ----- riding -----
    /// `getPassengerAttachmentPoint`: where passenger `index` sits, relative to the mob and
    /// turned with it.
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        super::ride::default_seat(m, index)
    }
    /// `seat` for vehicles whose seats depend on who sits there, by its type (boats seat
    /// animals a little further forward, carts have villagers on their floor).
    fn seat_for(&self, m: &Mob, index: usize, who: u16) -> [f64; 3] {
        self.seat(m, index)
    }
    /// A player in the first seat steers (`getControllingPassenger` returns a player): the
    /// player's client moves the vehicle and the server follows (boats).
    /// `hands`: the items that player holds (a pig goes where the carrot on a stick does).
    fn player_controlled(&self, m: &Mob, hands: [u16; 2]) -> bool {
        false
    }
    /// `getRiddenInput`: where a steered living mount goes (sideways, up, ahead). Only what
    /// the server moves itself uses the result (`mob::steer`).
    fn ridden_input(&self, m: &Mob, r: &Rider) -> [f64; 3] {
        [0.0; 3]
    }
    /// `getRiddenRotation`: the yaw and pitch a steered mount takes from its rider.
    fn ridden_rotation(&self, m: &Mob, r: &Rider) -> (f32, f32) {
        (r.ent.yaw, r.ent.pitch * 0.5)
    }
    /// `getRiddenSpeed`.
    fn ridden_speed(&self, m: &mut Mob, r: &Rider) -> f32 {
        m.attr(super::types_gen::attr::MOVEMENT_SPEED) as f32
    }
    /// `tickRidden`, after the mount turned with its rider.
    fn tick_ridden(&self, m: &mut Mob, cx: &mut Cx, r: &Rider, input: [f64; 3]) {}
    /// `PlayerRideableJumping.canJump`: the rider's jump key means something.
    fn can_ride_jump(&self, m: &Mob) -> bool {
        false
    }
    /// `getJumpCooldown`.
    fn jump_cooldown(&self, m: &Mob) -> i32 {
        0
    }
    /// `handleStartJump`: the rider let go of the jump key with this charge (0 to 100); what
    /// everyone sees and hears of it.
    fn ride_jump(&self, m: &mut Mob, cx: &mut Cx, scale: i32) {}
    /// `onPlayerJump`: the same moment for who moves the mount (the jump itself follows in
    /// `tick_ridden`).
    fn rider_jumps(&self, m: &mut Mob, scale: i32) {}
    /// `positionRider` turning a living rider's body with the mount (horses, chickens).
    fn turns_rider_body(&self, m: &Mob) -> bool {
        m.ty == super::types_gen::id::CHICKEN || m.t.is_a(base::ABSTRACTHORSE)
    }
    /// `positionRider`'s turn: the way a mob riding this faces (boats turn their riders).
    fn rider_yaw(&self, m: &Mob, rider: &Mob) -> Option<f32> {
        None
    }
    /// `doPlayerRide` lets the player on (a trader keeps riders off its llamas).
    fn takes_riders(&self, m: &Mob, cx: &Cx) -> bool {
        true
    }
    /// `getDismountLocationForPassenger` of vehicles with their own rule (boats): where a
    /// passenger facing `yaw` and `width` wide steps off, trying its poses (width, height,
    /// pose id). None: the usual places (beside an animal, else on top).
    fn dismount_to(&self, m: &Mob, v: &dyn super::BlockView, yaw: f32, width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        None
    }
    /// `getVehicleAttachmentPoint`: the point of the mob that sits on a seat of a vehicle
    /// this wide.
    fn vehicle_point(&self, m: &Mob, vehicle_width: f64) -> [f64; 3] {
        super::ride::default_vehicle_point(m)
    }
    /// `canRide`: false for what gets on nothing (only `/ride` and `/summon` seat it).
    fn can_ride(&self, m: &Mob) -> bool {
        true
    }
    /// `makeStuckInBlock`: false for what no cobweb, berry bush or powder snow slows down.
    fn gets_stuck(&self, m: &Mob) -> bool {
        true
    }
    /// `canAddPassenger` (one passenger by default).
    fn can_add_passenger(&self, m: &Mob) -> bool {
        m.passengers.is_empty()
    }
    /// `shouldPassengersInheritMalus`: a mob steering this one judges places by this one's
    /// path costs (a strider's rider may pick lava).
    fn passengers_inherit_malus(&self, m: &Mob) -> bool {
        false
    }
    /// `couldAcceptPassenger` (markers and ominous item spawners carry nobody).
    fn could_accept_passenger(&self, m: &Mob) -> bool {
        !matches!(m.ty, super::types_gen::id::MARKER | super::types_gen::id::OMINOUS_ITEM_SPAWNER)
    }
    /// `getDismountLocationForPassenger` looks for a free cell beside the mob (Animal) rather
    /// than putting the passenger on top.
    fn dismount_beside(&self, m: &Mob) -> bool {
        m.t.is_a(base::ANIMAL)
    }

    // ----- movement -----
    fn nav_kind(&self, m: &Mob) -> NavKind {
        NavKind::Ground
    }
    /// An `onClimbable` override: spiders climb while they bump into walls, and nothing
    /// else (ladders and vines included).
    fn climbing(&self, m: &Mob) -> Option<bool> {
        None
    }
    fn stands_on_lava(&self, m: &Mob) -> bool {
        false
    }
    /// `canStandOnFluid` (striders on lava).
    fn stands_on_fluid(&self, m: &Mob, f: Fluid) -> bool {
        false
    }
    fn affected_by_fluids(&self, m: &Mob) -> bool {
        true
    }
    fn pushed_by_fluid(&self, m: &Mob) -> bool {
        !m.t.is_a(WATER)
    }
    /// An `updateSwimming` override; true when the type set the swimming state itself.
    fn update_swimming(&self, m: &mut Mob, cx: &Cx) -> bool {
        false
    }
    /// `isPushable`: the living are, arrows, clouds and the like are not.
    fn pushable(&self, m: &Mob) -> bool {
        m.t.has(super::MobType::LIVING)
    }
    fn omnidirectional_air_mover(&self, m: &Mob) -> bool {
        false
    }
    /// `shouldDiscardFriction`.
    fn discard_friction(&self, m: &Mob) -> bool {
        false
    }
    /// `getFlyingSpeed`: acceleration in the air.
    fn flying_speed(&self, m: &Mob) -> f32 {
        0.02
    }
    fn water_slow_down(&self, m: &Mob) -> f32 {
        0.8
    }
    /// Replace `travel` (flying mobs, fish). Return true when handled.
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        false
    }
    /// `maxUpStep`: how high the mob steps up without jumping.
    fn max_up_step(&self, m: &Mob) -> f32 {
        m.attr(super::types_gen::attr::STEP_HEIGHT) as f32
    }
    /// The part of a `travelInFluid` override after the usual one (sulfur cubes that swim
    /// up).
    fn travelled_in_fluid(&self, m: &mut Mob) {}
    /// `MoveKind::Custom` move control.
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `LookKind::Custom` look control.
    fn look_tick(&self, m: &mut Mob, cx: &mut Cx) {}
    /// A creaking somebody looks at: it finds no way, does not walk, look or jump, and no
    /// blast pushes it.
    fn frozen(&self, m: &Mob) -> bool {
        false
    }
    /// The block the mob's paths stay around (a creaking's heart).
    fn path_home(&self, m: &Mob) -> Option<[i32; 3]> {
        None
    }
    /// `PathFinder.distance` by x and z only (wardens).
    fn path_is_flat(&self) -> bool {
        false
    }
    /// `getSecondsToDisableBlocking` without a weapon that says otherwise (wardens: 5).
    fn disables_blocking(&self) -> f32 {
        0.0
    }
    /// `ignoreExplosion`: a blast neither hurts nor pushes it.
    fn ignores_explosions(&self, m: &Mob) -> bool {
        false
    }
    /// Whether the body turns after the head and the walk (`createBodyControl`).
    fn turns_body(&self, m: &Mob) -> bool {
        true
    }
    fn head_rot_speed(&self, m: &Mob) -> i32 {
        10
    }
    fn max_head_x_rot(&self, m: &Mob) -> i32 {
        40
    }
    fn max_head_y_rot(&self, m: &Mob) -> i32 {
        75
    }
    /// A `JumpControl` of its own (rabbits); true when it did the tick.
    fn jump_tick(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// A `jumpFromGround` override (slimes, magma cubes, rabbits); true when handled.
    fn jump_from_ground(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// `jumpInLiquid` (`lava` when only lava is deep enough). Those whose way never leads
    /// through water leap out of it.
    fn jump_in_liquid(&self, m: &mut Mob, lava: bool) {
        m.vel[1] += if m.ai.nav.can_float { 0.04_f32 as f64 } else { 0.3 };
    }
    /// Replace `LivingEntity.aiStep` (and `Mob.aiStep`) entirely: the ender dragon flies by
    /// its own rules. Return true when handled.
    fn living_ai_step(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// `isImmobile`.
    fn immobile(&self, m: &Mob) -> bool {
        m.health <= 0.0
    }
    /// `hasLineOfSight` overrides: false while the mob cannot see at all (a stunned ravager).
    fn can_see(&self, m: &Mob) -> bool {
        true
    }
    /// Keeps moving with `NoAI` (vanilla runs no travel for a mob without AI: it hangs where
    /// it is).
    fn moves_without_ai(&self, m: &Mob) -> bool {
        false
    }

    // ----- breathing, burning, falling -----
    fn max_air(&self, m: &Mob) -> i32 {
        300
    }
    fn can_breathe_underwater(&self, m: &Mob) -> bool {
        m.tagged("can_breathe_under_water")
    }
    /// `increaseAirSupply`: the air after a tick of breathing (dolphins fill up at once).
    fn increase_air(&self, m: &Mob, air: i32) -> i32 {
        (air + 4).min(self.max_air(m))
    }
    /// `handleAirSupply`, the end of `WaterAnimal.baseTick` and `AgeableWaterCreature.baseTick`
    /// (`before`: the air before the tick): water animals choke out of water.
    fn handle_air_supply(&self, m: &mut Mob, cx: &mut Cx, before: i32) {
        if m.t.is_a(WATER) {
            water::choke_on_land(m, cx, before);
        }
    }
    /// Hurt by water and rain (endermen, blazes, snow golems).
    fn sensitive_to_water(&self, m: &Mob) -> bool {
        false
    }
    /// False for types whose `checkFallDamage` does nothing: landing means nothing to them.
    fn causes_fall_damage(&self, m: &Mob) -> bool {
        true
    }
    /// The slot whose item shields a burning undead mob from the sun.
    fn sun_protection_slot(&self, m: &Mob) -> usize {
        slot::HEAD
    }
    fn burns_in_daylight(&self, m: &Mob) -> bool {
        m.tagged("burn_in_daylight")
    }

    // ----- sounds -----
    /// `SoundSource` for the mob's sounds (5 hostile, 6 neutral, 8 ambient).
    fn sound_source(&self, m: &Mob) -> u8 {
        if m.t.is_a(base::MONSTER) { 5 } else { 6 }
    }
    fn sound_volume(&self, m: &Mob) -> f32 {
        1.0
    }
    /// `getVoicePitch`: the pitch of the mob's own sounds.
    fn voice_pitch(&self, m: &mut Mob) -> f32 {
        super::combat::default_voice_pitch(m)
    }
    /// (Java sound event, Bedrock level sound event).
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        (SOUNDS[m.ty as usize][0], "ambient")
    }
    fn hurt_sound(&self, m: &Mob, d: &Damage) -> (&'static str, &'static str) {
        let s = SOUNDS[m.ty as usize][1];
        (
            if !s.is_empty() {
                s
            } else if m.t.is_a(base::MONSTER) {
                "entity.hostile.hurt"
            } else {
                "entity.generic.hurt"
            },
            "hurt",
        )
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        let s = SOUNDS[m.ty as usize][2];
        (
            if !s.is_empty() {
                s
            } else if m.t.is_a(base::MONSTER) {
                "entity.hostile.death"
            } else {
                "entity.generic.death"
            },
            "death",
        )
    }
    /// `getConsumeSoundOverride`: the sound of drinking or eating this item instead of the
    /// item's own (a wandering trader drinks with its own voice). Java id, Bedrock name.
    fn consume_sound(&self, m: &Mob, item: &ItemStack) -> Option<(&'static str, &'static str)> {
        None
    }
    /// Play the ambient sound itself (true) when it needs more than `ambient_sound` gives
    /// (a parrot's imitations depend on the difficulty and sound like another mob).
    fn play_ambient(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// Ticks between ambient sounds (`getAmbientSoundInterval`).
    fn ambient_sound_interval(&self, m: &Mob) -> i32 {
        match m.t {
            t if t.is_a(base::ABSTRACTHORSE) => 400,
            t if t.is_a(WATER | base::ANIMAL | base::ABSTRACTGOLEM) => 120,
            _ => 80,
        }
    }
    /// `isFlapping`: whether the mob flaps its wings now (`flyDist` past its next flap).
    fn is_flapping(&self, m: &Mob) -> bool {
        false
    }
    /// `onFlap`: the wing sound of a flapping mob.
    fn on_flap(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `playStepSound` for the block stepped on: the block's own step sound, or the type's
    /// (see `steps::type_step_sound`, which covers the classes without a Behavior yet).
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, pos: [i32; 3], state: u16) {
        steps::type_step_sound(m, cx, pos, state);
    }
    fn splash_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (if m.t.is_a(base::MONSTER) { "entity.hostile.splash" } else { "entity.generic.splash" }, "splash")
    }
    fn splash_sound_fast(&self, m: &Mob) -> (&'static str, &'static str) {
        (if m.t.is_a(base::MONSTER) { "entity.hostile.splash" } else { "entity.generic.splash" }, "splash")
    }
    fn fall_sound_small(&self, m: &Mob) -> (&'static str, &'static str) {
        (if m.t.is_a(base::MONSTER) { "entity.hostile.small_fall" } else { "entity.generic.small_fall" }, "fall.small")
    }
    fn fall_sound_big(&self, m: &Mob) -> (&'static str, &'static str) {
        (if m.t.is_a(base::MONSTER) { "entity.hostile.big_fall" } else { "entity.generic.big_fall" }, "fall.big")
    }

    // ----- damage and death -----
    /// `dropEquipment` overrides: what falls out besides gear when it dies, whatever the
    /// game rules say about loot (a horse's chest).
    fn drop_belongings(&self, m: &mut Mob, cx: &mut Cx) {}
    fn immune_to(&self, m: &Mob, kind: DamageKind) -> bool {
        false
    }
    /// `fireImmune`.
    fn fire_immune(&self, m: &Mob) -> bool {
        m.t.has(super::MobType::FIRE_IMMUNE)
    }
    /// An `isInvulnerableTo` override that needs the whole damage source: `Some(answer)`
    /// replaces the usual checks (a ghast's own fireball, batted back, gets past its fire
    /// immunity).
    fn invulnerable_to(&self, m: &Mob, cx: &Cx, d: &Damage) -> Option<bool> {
        None
    }
    /// Before damage applies: change the amount, or cancel with `None` (endermen dodge
    /// arrows, shields...).
    fn on_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, amount: f32) -> Option<f32> {
        Some(amount)
    }
    /// The end of `actuallyHurt` (an override that goes on after `super.actuallyHurt`): the
    /// health is off, but nothing was heard and nobody flung yet.
    fn took_damage(&self, m: &mut Mob, cx: &mut Cx, d: &Damage) {}
    fn after_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, amount: f32) {}
    /// `setLastHurtByMob`: a living attacker hurt it (villagers gossip about it).
    fn hurt_by(&self, m: &mut Mob, cx: &mut Cx, attacker: i32, uuid: uuid::Uuid, player: bool) {}
    /// A `hurtServer` override wrapped around the living one (`combat::living_hurt`):
    /// `Some(hurt)` when the type handled it (endermen dodge projectiles and teleport).
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        None
    }
    /// Hurt by a thrown potion's splash (`water`: a water bottle's); endermen check what is
    /// in the bottle.
    fn potion_hurt(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32, water: bool) -> bool {
        super::combat::hurt(m, cx, d, amount)
    }
    /// `projectileReceivesSideEffectsOnHit`: whether an arrow or trident that hit (or failed
    /// to hurt) this mob bounces off and keeps its fire.
    fn projectile_side_effects(&self, m: &Mob, hurt: bool) -> bool {
        true
    }
    /// A `getDamageAfterMagicAbsorb` override: the damage left after resistance and
    /// protection enchantments (witches resist magic).
    fn magic_absorb(&self, m: &Mob, d: &Damage, dmg: f32) -> f32 {
        dmg
    }
    /// An `actuallyHurt` override that takes the damage some other way (wolf armor);
    /// true when it did.
    fn absorb_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, amount: f32) -> bool {
        false
    }
    /// Damage to entities that are not living (boats, minecarts, end crystals).
    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> bool {
        false
    }
    fn on_death(&self, m: &mut Mob, cx: &mut Cx, d: &Damage) {}
    /// An `Entity.kill` override (/kill): true when the mob handled it itself (the ender
    /// dragon is removed at once and the fight told). Others take `genericKill` damage.
    fn kill(&self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    /// `handleKillingBlow`: a killing blow marks the mob dead (the ender dragon goes on to
    /// its dying phase instead).
    fn handle_killing_blow(&self, m: &mut Mob, cx: &mut Cx) {
        m.dead = true;
    }
    /// What `remove` does for a mob that died, as its body vanishes (slimes split).
    fn removed_dead(&self, m: &mut Mob, cx: &mut Cx) {}
    /// Whether it falls apart into smaller ones when it dies: who sits on it gets off first.
    fn splits(&self, m: &Mob) -> bool {
        false
    }
    /// Whether `player_touch` matters for the type (players touch only these).
    fn touched_by_players(&self) -> bool {
        false
    }
    /// `doPush`, for each entity it shoves (iron golems pick fights with monsters).
    fn do_push(&self, m: &mut Mob, cx: &mut Cx, other: &Ent) {}
    /// `playerTouch`: a player's box, grown by 1, 0.5 and 1 blocks, overlaps the mob.
    fn player_touch(&self, m: &mut Mob, cx: &mut Cx, player: &Ent) {}
    /// A `tickDeath` override (the ender dragon rises and drops experience); true when handled.
    fn tick_death(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// A heart-bound creaking whose heart broke twitches and crumbles: Bedrock clients are
    /// not told that it died, or it would fall over.
    fn crumbles(&self, m: &Mob) -> bool {
        false
    }
    /// Whether `knockback` moves the mob (a perched ender dragon does not budge).
    fn takes_knockback(&self, m: &Mob) -> bool {
        true
    }
    /// A `knockback` override for blows someone dealt: true when it did it all (a sulfur
    /// cube with a block inside flies by where it was hit).
    fn knocked(&self, m: &mut Mob, power: f64, xd: f64, zd: f64, by: &super::combat::Blow) -> bool {
        false
    }
    /// `shouldDropLoot`.
    fn drops_loot(&self, m: &Mob) -> bool {
        m.t.is_a(base::MONSTER) || !m.is_baby()
    }
    /// A loot table other than the type's (sheep colours, frog variants).
    fn loot_table(&self, m: &Mob) -> Option<&'static str> {
        None
    }
    /// `dropCustomDeathLoot` beyond equipment (creeper discs, wither stars).
    fn drop_custom_loot(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, by_player: bool, looting: u8) {}
    /// `shouldDropExperience`.
    fn drops_experience(&self, m: &Mob) -> bool {
        m.t.is_a(base::MONSTER) || !m.is_baby()
    }
    /// `getBaseExperienceReward`.
    fn xp_reward(&self, m: &mut Mob, cx: &mut Cx) -> i32 {
        if m.t.is_a(base::ANIMAL | WATER) {
            return 1 + m.rng.int(3);
        }
        equipment_xp(m)
    }
    fn can_be_affected(&self, m: &Mob, e: &Effect) -> bool {
        true
    }
    /// Melee hits use `mob_attack` (true) or `mob_attack_no_aggro`.
    /// Type-specific `canAttack` checks (on top of the common ones).
    fn can_attack(&self, m: &Mob, target: &Ent) -> bool {
        true
    }
    fn aggro_attack(&self, m: &Mob) -> bool {
        true
    }
    /// `Mob.canUseNonMeleeWeapon`: a held weapon this type shoots with (a piglin's crossbow).
    fn can_use_non_melee_weapon(&self, m: &Mob, item: &ItemStack) -> bool {
        false
    }
    /// `onEquipItem`: something in an equipment slot changed (skeletons pick their weapon goal).
    fn equipment_changed(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `setCustomName` overrides: the name just changed (a vindicator named Johnny).
    fn custom_name_set(&self, m: &mut Mob) {}
    /// `Mob.canPickUpLoot`.
    fn can_pick_up_loot(&self, m: &Mob) -> bool {
        m.can_pick_up_loot
    }
    /// `Mob.getPickupReach`: how far around its box a mob picks dropped items up.
    fn pickup_reach(&self, m: &Mob) -> [f64; 3] {
        [1.0, 0.0, 1.0]
    }
    /// `Mob.wantsToPickUp`: whether the mob takes this dropped item (it must also be able
    /// to pick up loot, and mobs must be allowed to change the world).
    fn wants_to_pick_up(&self, m: &Mob, cx: &Cx, item: &ItemStack) -> bool {
        self.can_hold_item(m, item)
    }
    /// `Mob.canHoldItem`.
    fn can_hold_item(&self, m: &Mob, item: &ItemStack) -> bool {
        true
    }
    /// `Mob.pickUpItem`: take from a dropped item's stack (the stack shrinks by what the
    /// mob took). Called by the sim for an `Action::PickUp`.
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        super::pickup::pick_up_item(m, cx, stack);
    }
    /// `Mob.canReplaceCurrentItem`: whether a new item is better than the one in a slot.
    fn can_replace_current_item(&self, m: &Mob, new: &ItemStack, current: &ItemStack, s: usize) -> bool {
        super::pickup::can_replace_current_item(m, new, current, s)
    }
    /// `Mob.getPreferredWeaponType`: the item tag of the weapons this mob likes best.
    fn preferred_weapon_type(&self, m: &Mob) -> Option<&'static animal::ItemTag> {
        None
    }
    /// `CrossbowAttackMob.setChargingCrossbow`.
    fn set_charging_crossbow(&self, m: &mut Mob, on: bool) {}
    /// `LivingEntity.canUseSlot`.
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        true
    }
    /// `RangedAttackMob.performRangedAttack`: shoot at the target (bow power 0 to 1).
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, power: f32) {}
    /// Whether the type can freeze at all (`canFreeze` overrides; armour and fire are
    /// checked as well).
    fn freezes(&self, m: &Mob) -> bool {
        true
    }
    /// `Mob.doHurtTarget` (melee goals call it once in reach).
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        super::combat::do_hurt_target(m, cx, target);
    }
    /// `TamableAnimal.wantsToAttack`: whether to go for something the owner fought.
    fn wants_to_attack(&self, m: &Mob, target: &Ent, owner: &Ent) -> bool {
        true
    }
    /// `NeutralMob` anger time in ticks, inclusive range (`PERSISTENT_ANGER_TIME`).
    fn anger_time(&self, m: &Mob) -> (i32, i32) {
        (400, 780)
    }

    // ----- ticking -----
    /// Extra work each tick after movement and AI (`tick` overrides).
    /// `PathfinderMob.getWalkTargetValue`: how much the mob likes a spot (random strolls
    /// pick the best of ten).
    fn walk_target_value(&self, m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if m.t.is_a(base::ANIMAL) {
            if crate::data::blocks::registry().block_of(cx.view.block(p[0], p[1] - 1, p[2])).name == "grass_block" { 10.0 } else { cx.light_cost(p) }
        } else if m.ty == super::types_gen::id::GIANT {
            cx.light_cost(p) // (Giants alone among monsters like it bright.)
        } else if m.t.is_a(base::MONSTER) {
            -cx.light_cost(p)
        } else {
            0.0
        }
    }
    /// The part of a type's `tick` override that runs before `super.tick()` (creepers
    /// swell and explode here, before they move).
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `Monster.updateNoActionTime`: monsters in bright light grow idle three times as fast
    /// (they stop strolling and may despawn sooner). Called for monsters only.
    fn update_no_action_time(&self, m: &mut Mob, cx: &Cx) {
        if m.light_value(cx) > 0.5 {
            m.no_action_time += 2;
        }
    }
    /// The part of an `aiStep` override that runs before `super.aiStep()` (witches drink).
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {}
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `checkFallDamage` overrides (boats): true when the type did it all itself.
    fn check_fall_damage(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// `onAboveBubbleColumn` overrides (boats wobble instead of being thrown): true when
    /// the type handled it.
    fn above_bubble_column(&self, m: &mut Mob, cx: &mut Cx, down: bool) -> bool {
        false
    }
    // ----- vibrations (wardens, allays): see `sim/gameevent.rs` -----
    /// The mob's vibration system (`VibrationSystem.User`), when it listens for game events.
    /// The simulation then hears for it, flies the particle and calls the two hooks below;
    /// what it picked is in `Mob::vibration` (save it as vanilla's `listener` with
    /// `vibration::Data::save` and `load`).
    fn vibration_user(&self) -> Option<crate::game::vibration::User> {
        None
    }
    /// `User.canReceiveVibration`, asked for every event in range while no vibration is on
    /// its way (cheap: no scene is built for it).
    fn can_receive_vibration(&self, m: &Mob, heard: &crate::game::vibration::Heard) -> bool {
        false
    }
    /// `User.onReceiveVibration`: the vibration arrived. `distance` is in blocks, from the
    /// event's block to the mob's ears.
    fn on_vibration(&self, m: &mut Mob, cx: &mut Cx, pos: [i32; 3], event: crate::game::gameevent::GameEvent, source: Option<i32>, projectile_owner: Option<i32>, distance: f32) {}
    /// A jukebox near enough to hear plays or has just stopped (an allay's `JukeboxListener`).
    fn on_jukebox(&self, m: &mut Mob, pos: [i32; 3], playing: bool) {}
    /// `thunderHit` overrides. Return true when the type handled the strike itself (no fire,
    /// no lightning damage); creepers get charged and still burn (false).
    fn thunder_hit(&self, m: &mut Mob, cx: &mut Cx, bolt: i32) -> bool {
        false
    }
    /// `getMaxFallDistance`: how far a path may drop the mob.
    fn max_fall_distance(&self, m: &Mob, difficulty: super::Difficulty) -> i32 {
        if m.target.is_none() {
            3
        } else {
            let mut s = (m.health - m.max_health() * 0.33) as i32;
            s -= (3 - difficulty as i32) * 4;
            s.max(0) + 3
        }
    }
    /// Damage a fall does less (`calculateFallDamage` overrides: frogs 5, goats 10).
    fn fall_damage_relief(&self, m: &Mob) -> i32 {
        0
    }
    /// A `causeFallDamage` override that does not call the usual one: true when it did it all.
    fn cause_fall_damage(&self, m: &mut Mob, cx: &mut Cx, fall_distance: f64, modifier: f32, kind: DamageKind) -> bool {
        false
    }
    /// After `causeFallDamage` (creepers swell from a fall).
    fn fell(&self, m: &mut Mob, fall_distance: f64) {}
    /// `customServerAiStep`: AI that is not goals.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `aiStep` additions (eggs laid, items picked up...).
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `removeWhenFarAway`.
    fn remove_when_far_away(&self, m: &Mob, dist_sqr: f64) -> bool {
        !(m.t.is_a(base::ANIMAL) || m.t.is_a(base::ABSTRACTGOLEM))
    }
    /// `requiresCustomPersistence`.
    fn requires_persistence(&self, m: &Mob) -> bool {
        m.leash.is_some()
    }
    /// `onElasticLeashPull`: its stretched lead just pulled it (a sitting camel stands up,
    /// a grazing horse looks up).
    fn leash_pulled(&self, m: &mut Mob, cx: &mut Cx) {}

    // ----- players -----
    /// A player's right click on the mob (`mobInteract`).
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, hand: u8, item: &ItemStack) -> Interact {
        Interact::Pass
    }
    /// The same with the point clicked, relative to the mob's feet (`interact`'s
    /// `location`): armor stands tell their parts apart by it.
    fn interact_at(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, hand: u8, item: &ItemStack, at: [f32; 3]) -> Interact {
        self.interact(m, cx, player, hand, item)
    }

    // ----- animals -----
    /// `Shearable.shear` (with `readyForShearing`): true when shears took something off it.
    /// `source` is the sound source: players 7, a dispenser's blocks 4.
    fn shear(&self, m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) -> bool {
        false
    }
    /// `AgeableMob.ageBoundaryReached`: the mob just grew up or became a baby.
    fn age_boundary_reached(&self, m: &mut Mob) {}
    /// `setYHeadRot` overrides: the head never turns further from the body than
    /// `max_head_y_rot`, not only on a walk.
    fn stiff_neck(&self, m: &Mob) -> bool {
        false
    }
    /// `getBabyStartAge`: how long a baby takes to grow up.
    fn baby_start_age(&self) -> i32 {
        animal::BABY_START_AGE
    }
    /// `onPathfindingStart`: what the mob minds less (or more) while a path is worked out.
    fn path_malus(&self, m: &Mob, malus: &mut [f32]) {}
    /// `Animal.isFood`: what feeding, breeding and tempting use.
    fn is_food(&self, m: &Mob, item: &ItemStack) -> bool {
        false
    }
    /// `Animal.canFallInLove`.
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        m.in_love <= 0
    }
    /// `Animal.canMate`: another animal of the same kind, both in love.
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        partner.id != m.id && partner.ty == m.ty && m.in_love > 0 && partner.has(Ent::IN_LOVE)
    }
    /// `getBreedOffspring`: the baby of `a` and `b` (before it is made a baby and placed).
    /// `b` is None for a spawn egg used on `a` (vanilla passes the mob as its own partner).
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, cx: &mut Cx) -> Option<Mob> {
        Some(Mob::new(a.ty, 0, a.pos, super::SpawnReason::Breeding))
    }
    /// `onOffspringSpawnedFromEgg`: `player` used a spawn egg on this mob and `child` came of
    /// it (a fox cub trusts the player).
    fn egg_child(&self, m: &Mob, child: &mut Mob, player: &Ent) {}
    /// A `BreedGoal.breed` override, both parents being in love: true when the type did it
    /// all itself (a turtle carries an egg instead of having a baby).
    fn breed(&self, a: &mut Mob, b: &mut Mob, cx: &mut Cx) -> bool {
        false
    }
    /// `TamableAnimal.applyTamingSideEffects` (wolves get 40 health).
    fn apply_taming_side_effects(&self, m: &mut Mob) {}
    /// `TamableAnimal.canFlyToOwner` (parrots may teleport onto leaves).
    /// `canRandomlyTeleportTo` (endermen refuse some spots).
    fn can_randomly_teleport_to(&self, m: &Mob, cx: &Cx, to: [f64; 3]) -> bool {
        true
    }
    fn can_fly_to_owner(&self, m: &Mob) -> bool {
        false
    }
    /// `Animal.playEatingSound`.
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {}
    /// `Mob.ate`: the mob ate grass (`EatBlockGoal`).
    fn ate(&self, m: &mut Mob, cx: &mut Cx) {}
    /// Whether what a player uses up on it goes into its mouth (Bedrock shows it chewing).
    fn eats(&self, m: &Mob, item: &ItemStack) -> bool {
        self.is_food(m, item)
    }

    // ----- buckets -----
    /// `canBePickedUpWithBucket`: the bucket that catches the mob, for those one can.
    fn bucket(&self) -> &'static str {
        "water_bucket"
    }
    /// `Bucketable.getPickupSound`.
    fn bucket_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        ("item.bucket.fill_fish", "bucket.fill.fish")
    }
    /// The type's own part of `saveToBucketTag`: components and entries of
    /// `bucket_entity_data` beyond the ones every bucketed mob has.
    fn save_to_bucket(&self, m: &Mob, bucket: &mut ItemStack, tag: &mut Compound) {}
    /// The type's own part of `loadFromBucketTag`.
    fn load_from_bucket(&self, m: &mut Mob, tag: &Compound) {}
    /// `setFromBucket`.
    fn set_from_bucket(&self, m: &mut Mob, on: bool) {}
    /// `applyImplicitComponent`: a component of the item a mob came out of that says what it
    /// looks like (`salmon/size`); the name is without its namespace.
    fn apply_component(&self, m: &mut Mob, name: &str, value: &crate::nbt::Tag) {}
    /// What loot tables can test about the mob as "this" (variant and colour components).
    fn loot_this(&self, m: &Mob, t: &mut This) {}

    // ----- saving -----
    /// Whether the mob is written to disk (vanilla `shouldBeSaved`: not dead, a type that
    /// saves, and not a passenger saved with its vehicle).
    fn saved(&self, m: &Mob) -> bool {
        !m.removed && !m.dead && m.t.has(super::MobType::SAVE) && m.vehicle.is_none()
    }
    fn save(&self, m: &Mob, c: &mut Compound) {}
    fn load(&self, m: &mut Mob, c: &Compound) {}
    /// The `data` field of the entity's spawn packet (a projectile's owner id).
    fn spawn_data(&self, m: &Mob) -> i32 {
        0
    }
}

/// Types with nothing of their own yet.
pub struct Generic;
impl Behavior for Generic {}

/// Animals until their own types land: the goals every vanilla animal shares
/// (float, panic, stroll avoiding water, look at players, look around).
pub struct BasicAnimal;
impl Behavior for BasicAnimal {
    fn goals(&self, m: &mut Mob) {
        use crate::game::mob::goals::basic::*;
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, Panic::new(1.25));
        m.ai.goals.add(6, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(7, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(8, RandomLookAround::new());
    }
}

/// /data merge gives a mob its saved data again: what it does not save stays as it was
/// (`new` is `old` loaded anew).
pub fn carry_over(old: &Mob, new: &mut Mob) {
    if let Kind::Shulker(_) | Kind::Wither(_) = old.kind {
        new.kind = old.kind.clone();
    }
    // Whoever trades with it goes on.
    if let Some(player) = villager::trading(old) {
        villager::st(new).trading = Some(player);
    }
    super::projectile::carry_over(old, new);
    super::vehicle::carry_over(old, new);
}

/// `Mob.getBaseExperienceReward`: the mob's xp plus 1..3 for each equipped item that can drop.
pub fn equipment_xp(m: &mut Mob) -> i32 {
    let mut r = m.xp_reward;
    if r > 0 {
        for s in 0..slot::COUNT {
            if s == slot::SADDLE {
                continue;
            }
            if !m.equipment[s].is_empty() && m.drop_chances[s] <= 1.0 {
                r += 1 + m.rng.int(3);
            }
        }
    }
    r
}

static GENERIC: Generic = Generic;
static BASIC_ANIMAL: BasicAnimal = BasicAnimal;

/// The behaviour of a type.
pub fn behavior(ty: u16) -> &'static dyn Behavior {
    use super::types_gen::id;
    match ty {
        id::COW => return &animal::COW,
        id::PIG => return &animal::PIG,
        id::CHICKEN => return &animal::CHICKEN,
        id::SHEEP => return &animal::SHEEP,
        id::WOLF => return &wolf::WOLF,
        id::CAT => return &cat::CAT,
        id::OCELOT => return &ocelot::OCELOT,
        id::PARROT => return &parrot::PARROT,
        id::ZOMBIE => return &zombie::ZOMBIE,
        id::HUSK => return &zombie::HUSK,
        id::DROWNED => return &zombie::DROWNED,
        id::FROSTBITE => return &zombie::FROSTBITE,
        id::ZOMBIE_VILLAGER => return &zombie::ZOMBIE_VILLAGER,
        id::ZOMBIFIED_PIGLIN => return &zombie::ZOMBIFIED_PIGLIN,
        id::VILLAGER => return &villager::VILLAGER,
        id::IRON_GOLEM => return &iron_golem::IRON_GOLEM,
        id::SNOW_GOLEM => return &snow_golem::SNOW_GOLEM,
        id::WANDERING_TRADER => return &wandering_trader::WANDERING_TRADER,
        id::HORSE | id::DONKEY | id::MULE | id::SKELETON_HORSE | id::ZOMBIE_HORSE => return &horse::HORSE,
        id::CAMEL | id::CAMEL_HUSK => return &camel::CAMEL,
        id::HAPPY_GHAST => return &happy_ghast::HAPPY_GHAST,
        id::NAUTILUS | id::ZOMBIE_NAUTILUS => return &nautilus::NAUTILUS,
        id::LLAMA | id::TRADER_LLAMA => return &llama::LLAMA,
        id::SKELETON => return &skeleton::SKELETON,
        id::STRAY => return &skeleton::STRAY,
        id::BOGGED => return &skeleton::BOGGED,
        id::PARCHED => return &skeleton::PARCHED,
        id::WITHER_SKELETON => return &skeleton::WITHER_SKELETON,
        id::CREEPER => return &creeper::CREEPER,
        id::ENDERMAN => return &enderman::ENDERMAN,
        id::ENDERMITE => return &enderman::ENDERMITE,
        id::SILVERFISH => return &silverfish::SILVERFISH,
        id::WITCH => return &witch::WITCH,
        id::PILLAGER => return &pillager::PILLAGER,
        id::VINDICATOR => return &vindicator::VINDICATOR,
        id::RAVAGER => return &ravager::RAVAGER,
        id::EVOKER => return &evoker::EVOKER,
        id::ILLUSIONER => return &illusioner::ILLUSIONER,
        id::VEX => return &vex::VEX,
        id::EVOKER_FANGS => return &super::fangs::FANGS,
        id::PHANTOM => return &phantom::PHANTOM,
        id::BLAZE => return &blaze::BLAZE,
        id::SHULKER => return &shulker::SHULKER,
        id::WITHER => return &wither::WITHER,
        id::BREEZE => return &breeze::BREEZE,
        id::CREAKING => return &creaking::CREAKING,
        id::WARDEN => return &warden::WARDEN,
        id::GHAST => return &ghast::GHAST,
        id::STRIDER => return &strider::STRIDER,
        id::ZOGLIN => return &zoglin::ZOGLIN,
        id::HOGLIN => return &hoglin::HOGLIN,
        id::PIGLIN => return &piglin::PIGLIN,
        id::PIGLIN_BRUTE => return &piglin_brute::PIGLIN_BRUTE,
        id::SLIME => return &cube::SLIME,
        id::SULFUR_CUBE => return &sulfur_cube::SULFUR_CUBE,
        id::MAGMA_CUBE => return &cube::MAGMA_CUBE,
        id::SPIDER => return &spider::SPIDER,
        id::CAVE_SPIDER => return &spider::CAVE_SPIDER,
        id::BAT => return &bat::BAT,
        id::RABBIT => return &rabbit::RABBIT,
        id::FOX => return &fox::FOX,
        id::MOOSHROOM => return &mooshroom::MOOSHROOM,
        id::PANDA => return &panda::PANDA,
        id::POLAR_BEAR => return &polar_bear::POLAR_BEAR,
        id::TURTLE => return &turtle::TURTLE,
        id::ALLAY => return &allay::ALLAY,
        id::AXOLOTL => return &axolotl::AXOLOTL,
        id::FROG => return &frog::FROG,
        id::SNIFFER => return &sniffer::SNIFFER,
        id::ARMADILLO => return &armadillo::ARMADILLO,
        id::COPPER_GOLEM => return &copper_golem::COPPER_GOLEM,
        id::GOAT => return &goat::GOAT,
        id::TADPOLE => return &tadpole::TADPOLE,
        id::BEE => return &bee::BEE,
        id::COD => return &fish::COD,
        id::SALMON => return &fish::SALMON,
        id::PUFFERFISH => return &fish::PUFFERFISH,
        id::TROPICAL_FISH => return &fish::TROPICAL_FISH,
        id::SQUID => return &squid::SQUID,
        id::GLOW_SQUID => return &squid::GLOW_SQUID,
        id::DOLPHIN => return &dolphin::DOLPHIN,
        id::GUARDIAN => return &guardian::GUARDIAN,
        id::ELDER_GUARDIAN => return &guardian::ELDER_GUARDIAN,
        id::AREA_EFFECT_CLOUD => return &super::cloud::CLOUD,
        id::LIGHTNING_BOLT => return &super::lightning::LIGHTNING,
        id::ENDER_DRAGON => return &super::dragon::DRAGON,
        id::END_CRYSTAL => return &super::crystal::CRYSTAL,
        id::ARMOR_STAND => return &super::decor::stand::ARMOR_STAND,
        id::MANNEQUIN => return &super::decor::mannequin::MANNEQUIN,
        id::LEASH_KNOT => return &super::decor::knot::KNOT,
        id::CUSHION => return &super::decor::cushion::CUSHION,
        id::BLOCK_DISPLAY | id::ITEM_DISPLAY | id::TEXT_DISPLAY => return &super::decor::display::DISPLAY,
        id::INTERACTION => return &super::decor::display::INTERACTION,
        id::MARKER => return &super::decor::display::MARKER,
        id::OMINOUS_ITEM_SPAWNER => return &super::ominous::ITEM_SPAWNER,
        _ => {}
    }
    if super::types::get(ty).is_a(super::types_gen::base::ANIMAL) {
        return &BASIC_ANIMAL;
    }
    if super::projectile::is_flown(ty) {
        return &super::projectile::PROJECTILE;
    }
    if super::types::get(ty).is_a(super::types_gen::base::ABSTRACTBOAT) {
        return &super::vehicle::boat::BOAT;
    }
    if super::types::get(ty).is_a(super::types_gen::base::ABSTRACTMINECART) {
        return &super::vehicle::minecart::BEHAVIOR;
    }
    if super::types::get(ty).is_a(super::types_gen::base::HANGINGENTITY) {
        return &super::decor::HANGING;
    }
    &GENERIC
}
