//! Bedrock Edition packets for mobs: AddActor, actor metadata translated from the Java data
//! values the server keeps (Geyser's entity translators are the reference), movement,
//! attributes, equipment, actor events and mob sounds.

use super::display::Form;
use super::hand;
use super::held::Told;
use super::item;
use super::packets::*;
use crate::game::{DamageKind, ItemStack};
use crate::game::on_body::OnBody;
use crate::game::mob::data::{Synced, Value, flag, mob_flag};
use crate::game::mob::decor::moving::Piece;
use crate::game::mob::kinds::sulfur_cube;
use crate::game::mob::ride::rotate;
use crate::game::mob::far::{self, News};
use crate::game::mob::track::{MobSpawn, MobUpdate, Path, Stance};
use crate::game::mob::types_gen::{attr, base, id as ty, meta as m};
use crate::game::mob::{attrs, projectile, slot, types};
use crate::net::buf::Put;
use crate::plugin::shapes;

mod under;
pub use under::set_near;

/// Bedrock metadata keys used here.
mod key {
    pub const FLAGS: u32 = 0;
    pub const STRUCTURAL_INTEGRITY: u32 = 1;
    pub const VARIANT: u32 = 2;
    pub const HURT: u32 = 11;
    pub const HURT_DIRECTION: u32 = 12;
    pub const ROW_TIME_LEFT: u32 = 13;
    pub const ROW_TIME_RIGHT: u32 = 14;
    pub const CONTAINER_TYPE: u32 = 44;
    pub const CONTAINER_SIZE: u32 = 45;
    /// A llama's slots for each point of its strength, its strength and the most of it.
    pub const CONTAINER_STRENGTH: u32 = 46;
    pub const STRENGTH: u32 = 75;
    pub const STRENGTH_MAX: u32 = 76;
    /// A horse's pose (shared with the display block state key): grazing, rearing, mouth open.
    pub const HORSE_FLAGS: u32 = 16;
    /// A minecart's display block (a block runtime id), how high it sits, and whether the
    /// block is shown at all.
    pub const DISPLAY_BLOCK_STATE: u32 = 16;
    pub const DISPLAY_OFFSET: u32 = 17;
    /// A command block minecart: that it has a command block, its command, its last output.
    pub const HAS_COMMAND_BLOCK: u32 = 70;
    pub const COMMAND_NAME: u32 = 71;
    pub const LAST_COMMAND_OUTPUT: u32 = 72;
    pub const SEAT_LOCK_RIDER_ROTATION_DEGREES: u32 = 58;
    pub const SEAT_ROTATION: u32 = 59;
    pub const SEAT_ROTATION_OFFSET: u32 = 60;
    pub const SEAT_CAMERA_RADIUS: u32 = 134;
    pub const SEAT_CAMERA_SMOOTHING: u32 = 135;
    pub const BUBBLE_TIME: u32 = 87;
    pub const IS_BUOYANT: u32 = 119;
    pub const BUOYANCY_DATA: u32 = 121;
    pub const MARK_VARIANT: u32 = 43;
    pub const HIT_BOX: u32 = 118;
    pub const TRADE_TIER: u32 = 101;
    pub const MAX_TRADE_TIER: u32 = 102;
    pub const TRADE_EXPERIENCE: u32 = 103;
    pub const TRADE_TARGET: u32 = 68;
    pub const COLOR: u32 = 3;
    /// The colour of a tropical fish's pattern.
    pub const COLOR_TWO: u32 = 82;
    /// How far a pufferfish has blown itself up (byte).
    pub const PUFFED_STATE: u32 = 86;
    pub const NAME: u32 = 4;
    /// A fishing bobber's owner (the client draws the line to them).
    pub const OWNER: u32 = 5;
    pub const AIR: u32 = 7;
    pub const EFFECT_COLOR: u32 = 8;
    /// A firework rocket's `Fireworks` (shared with the display block state key).
    pub const DISPLAY_FIREWORK: u32 = 16;
    pub const FIREWORK_DIRECTION: u32 = 17;
    pub const FIREWORK_RIDES: u32 = 18;
    pub const CUSTOM_DISPLAY: u32 = 18;
    pub const AUX_VALUE_DATA: u32 = 36;
    /// Who holds its lead (a unique id, -1 for nobody): the client draws the lead to them.
    pub const LEASH_HOLDER: u32 = 37;
    pub const SCALE: u32 = 38;
    pub const MAX_AIR: u32 = 42;
    pub const WIDTH: u32 = 53;
    pub const HEIGHT: u32 = 54;
    /// Where a rider sits on what it rides (vec3), and whether it keeps its rotation.
    pub const SEAT_OFFSET: u32 = 56;
    pub const SEAT_LOCK_RIDER_ROTATION: u32 = 57;
    pub const BLOCK_TARGET: u32 = 47;
    /// A shulker: how far it opens (percent), the face it holds on to, whether it does, and
    /// the block it sits in.
    pub const SHULKER_PEEK: u32 = 64;
    pub const SHULKER_ATTACH_FACE: u32 = 65;
    pub const SHULKER_ATTACHED: u32 = 66;
    pub const SHULKER_ATTACH_POS: u32 = 67;
    /// A wither: the ticks it still charges up, what each head looks at (-1 for nothing),
    /// whether its shield is down, and how long it charges in all.
    pub const WITHER_INVULNERABLE_TICKS: u32 = 48;
    pub const WITHER_TARGETS: [u32; 3] = [49, 50, 51];
    pub const WITHER_AERIAL_ATTACK: u32 = 52;
    pub const WITHER_SPAWNING_FRAMES: u32 = 105;
    /// The bed a sleeper lies in (block position).
    pub const BED_POSITION: u32 = 28;
    /// A player's flags: 2 while it sleeps.
    pub const PLAYER_FLAGS: u32 = 26;
    /// The line under a player's name.
    pub const SCORE: u32 = 84;
    /// Where the fish is that comes for a bobber (`MobUpdate::Fish`).
    pub const FISH_X: u32 = 33;
    pub const FISH_Z: u32 = 34;
    pub const FISH_ANGLE: u32 = 35;
    pub const CLOUD_RADIUS: u32 = 61;
    pub const CLOUD_PARTICLE: u32 = 63;
    pub const ALWAYS_SHOW_NAME: u32 = 81;
    /// The effects that swirl around it (`effect::Look::bedrock`).
    pub const VISIBLE_EFFECTS: u32 = 131;
    pub const FLAGS_TWO: u32 = 92;
    pub const TARGET: u32 = 6;
    /// How many horns a goat has (varint).
    pub const GOAT_HORN_COUNT: u32 = 122;
    /// A ghast about to shoot (byte): the client opens its mouth.
    pub const CHARGE_AMOUNT: u32 = 22;
    /// A rabbit's hop (byte, ticks).
    pub const JUMP_DURATION: u32 = 10;
    pub const SITTING_AMOUNT: u32 = 89;
    pub const SITTING_AMOUNT_PREVIOUS: u32 = 90;
    pub const EATING_COUNTER: u32 = 91;
    pub const LAYING_AMOUNT: u32 = 93;
    pub const LAYING_AMOUNT_PREVIOUS: u32 = 94;
    /// A spellcaster's particle colour while it casts (ARGB int).
    pub const SPELL_CASTING_COLOR: u32 = 77;
    /// Evoker fangs' life (int): the client draws the bite from it.
    pub const CLIENT_EVENT: u32 = 24;
    pub const FUSE_TIME: u32 = 55;
    pub const FALL_DAMAGE_MULTIPLIER: u32 = 111;
    /// What a warden's client plays by itself: its voice (every so many seconds, give or
    /// take), steps and heartbeat.
    pub const AMBIENT_SOUND_INTERVAL: u32 = 108;
    pub const AMBIENT_SOUND_INTERVAL_RANGE: u32 = 109;
    pub const AMBIENT_SOUND_EVENT_NAME: u32 = 110;
    pub const MOVEMENT_SOUND_DISTANCE_OFFSET: u32 = 124;
    pub const HEARTBEAT_INTERVAL_TICKS: u32 = 125;
    pub const HEARTBEAT_SOUND_EVENT: u32 = 126;
    pub const LIFETIME_TICKS: u32 = 78;
    /// An armor stand's pose (`STAND_POSES`).
    pub const POSE_INDEX: u32 = 79;
    pub const CLOUD_DURATION: u32 = 95;
    pub const CLOUD_CHANGE_RATE: u32 = 97;
    pub const CLOUD_CHANGE_ON_PICKUP: u32 = 98;
}

/// Bedrock actor flags (bit numbers; 64 and up go in `FLAGS_TWO`).
mod bf {
    pub const ON_FIRE: u32 = 0;
    pub const SNEAKING: u32 = 1;
    pub const RIDING: u32 = 2;
    pub const SPRINTING: u32 = 3;
    pub const USING_ITEM: u32 = 4;
    pub const INVISIBLE: u32 = 5;
    pub const IN_LOVE: u32 = 7;
    pub const SADDLED: u32 = 8;
    pub const BABY: u32 = 11;
    pub const POWERED: u32 = 9;
    pub const IGNITED: u32 = 10;
    pub const CRITICAL: u32 = 13;
    pub const SHOW_NAME: u32 = 14;
    pub const NO_AI: u32 = 16;
    pub const SILENT: u32 = 17;
    pub const WALL_CLIMBING: u32 = 18;
    pub const CLIMB: u32 = 19;
    /// What gets it about (`minecraft:can_climb` and swim navigation).
    pub const CAN_SWIM: u32 = 20;
    pub const CAN_FLY: u32 = 21;
    pub const RESTING: u32 = 23;
    pub const SITTING: u32 = 24;
    pub const ANGRY: u32 = 25;
    pub const INTERESTED: u32 = 26;
    pub const TAMED: u32 = 28;
    pub const LEASHED: u32 = 30;
    /// An elder guardian.
    pub const ELDER: u32 = 33;
    pub const MOVING: u32 = 34;
    pub const CHESTED: u32 = 36;
    /// Others can stand on it (boats and minecarts).
    pub const STACKABLE: u32 = 37;
    /// A horse or a polar bear on its hind legs.
    pub const STANDING: u32 = 39;
    /// The rider steers it, and its jump key charges a jump.
    pub const KEYBOARD_CONTROLLED: u32 = 44;
    pub const POWER_JUMP: u32 = 45;
    /// The jump key makes it dash, and the wait before it can again.
    pub const DASH: u32 = 46;
    pub const HAS_DASH_TIMEOUT: u32 = 108;
    pub const EATING: u32 = 63;
    pub const SHEARED: u32 = 31;
    pub const GLIDING: u32 = 32;
    pub const BREATHING: u32 = 35;
    pub const SHAKING: u32 = 40;
    pub const CHARGED: u32 = 27;
    pub const CHARGING: u32 = 43;
    pub const CASTING: u32 = 42;
    pub const DANCING: u32 = 51;
    pub const ADMIRING: u32 = 94;
    pub const RETURN_TRIDENT: u32 = 53;
    pub const TRANSFORMING: u32 = 55;
    /// `facing_target_to_range_attack` (skeletons draw their bows).
    pub const FACING_TARGET_TO_RANGE_ATTACK: u32 = 88;
    /// A ravager's bite (`delayed_attack`).
    pub const DELAYED_ATTACK: u32 = 85;
    /// A raid's captain, a stunned ravager, raiders who won.
    pub const CAPTAIN: u32 = 82;
    pub const STUNNED: u32 = 83;
    pub const CELEBRATING: u32 = 93;
    /// A warden's, a ravager's.
    pub const ROARING: u32 = 84;
    pub const EMERGING: u32 = 104;
    pub const SNIFFING: u32 = 105;
    pub const SONIC_BOOM: u32 = 107;
    pub const SHOW_BOTTOM: u32 = 38;
    pub const HAS_COLLISION: u32 = 48;
    pub const BODY_ROTATION_BLOCKED: u32 = 118;
    pub const BODY_ROTATION_AXIS_ALIGNED: u32 = 120;
    pub const COLLIDABLE: u32 = 121;
    pub const HIDDEN_WHEN_INVISIBLE: u32 = 89;
    pub const RENDER_WHEN_INVISIBLE: u32 = 119;
    /// A rider that turns with what carries it.
    pub const ROTATION_LOCKED_TO_VEHICLE: u32 = 126;
    pub const USES_LEGACY_FRICTION: u32 = 127;
    pub const DOOR_OPENER: u32 = 81;
    /// Nobody else may open what it carries.
    pub const CONTAINER_PRIVATE: u32 = 54;
    pub const TIMER_FLAG_1: u32 = 115;
    pub const WASD_AIR_CONTROLLED: u32 = 122;
    pub const BODY_ROTATION_ALWAYS_FOLLOWS_HEAD: u32 = 124;
    pub const CAN_USE_VERTICAL_MOVEMENT_ACTION: u32 = 125;
    pub const DOES_SERVER_AUTH_ONLY_DISMOUNT: u32 = 123;
    pub const HAS_GRAVITY: u32 = 49;
    pub const FIRE_IMMUNE: u32 = 50;
    pub const LINGERING: u32 = 47;
    pub const ENCHANTED: u32 = 52;
    pub const SWIMMING: u32 = 57;
    pub const TRUSTING: u32 = 66;
    pub const BRIBED: u32 = 58;
    pub const SLEEPING: u32 = 76;
    pub const PREGNANT: u32 = 59;
    pub const LAYING_EGG: u32 = 60;
    pub const TRANSITION_SITTING: u32 = 62;
    pub const LAYING_DOWN: u32 = 64;
    pub const SNEEZING: u32 = 65;
    pub const ROLLING: u32 = 67;
    pub const PLAYING_DEAD: u32 = 98;
    pub const CROAKING: u32 = 101;
    pub const DIGEST_MOB: u32 = 102;
    pub const JUMP_GOAL: u32 = 103;
    pub const RAM_ATTACK: u32 = 97;
    pub const DIGGING: u32 = 106;
    pub const SEARCHING: u32 = 113;
    pub const TIMER_1: u32 = 115;
    pub const TIMER_2: u32 = 116;
    pub const TIMER_3: u32 = 117;
}

/// Bedrock actor events used for mobs.
pub mod ev {
    pub const HURT: u8 = 2;
    pub const DEATH: u8 = 3;
    pub const START_ATTACKING: u8 = 4;
    pub const TAMING_FAILED: u8 = 6;
    pub const TAMING_SUCCEEDED: u8 = 7;
    pub const SHAKE_WETNESS: u8 = 8;
    pub const EAT_GRASS: u8 = 10;
    pub const START_OFFER_FLOWER: u8 = 19;
    pub const STOP_OFFER_FLOWER: u8 = 20;
    pub const LOVE_HEARTS: u8 = 21;
    pub const VILLAGER_ANGRY: u8 = 22;
    pub const VILLAGER_HAPPY: u8 = 23;
    pub const WITCH_HAT_MAGIC: u8 = 24;
    pub const FIREWORKS_EXPLODE: u8 = 25;
    pub const DRINK_POTION: u8 = 29;
    pub const DRAGON_START_DEATH_ANIM: u8 = 37;
    /// A mob or an armour stand landed hard.
    pub const GROUND_DUST: u8 = 38;
    /// The lead came off (the client stops drawing it).
    pub const REMOVE_LEASH: u8 = 63;
    pub const TALISMAN_ACTIVATE: u8 = 65;
    /// A dolphin on its way to a wreck.
    pub const TREASURE_HUNT: u8 = 72;
    pub const DRINK_MILK: u8 = 78;
    pub const BABY_ANIMAL_FEED: u8 = 60;
    pub const VIBRATION_DETECTED: u8 = 77;
    pub const WETNESS_STOP: u8 = 79;
    /// Hit without harm, with the kind of damage (a sulfur cube with a block inside).
    pub const HURT_WITHOUT_DAMAGE: u8 = 81;
}

/// The damage cause of a fall, whose hurt event also says where.
pub const HURT_BY_FALL: i32 = 5;

/// The damage cause a Bedrock hurt event carries (the client picks a burning, drowning or
/// freezing player's cry by it). Numbers from Mojang's server (bedrock_diff `hurtcause`).
#[allow(non_upper_case_globals)] // the kinds are named as vanilla names them
pub fn hurt_cause(kind: DamageKind) -> i32 {
    use crate::game::damage::kinds::*;
    match kind {
        Generic => -1,
        Cactus | SweetBerryBush => 1,
        PlayerAttack | MobAttack | Spear | Sting => 2,
        Arrow | Fireball | MobProjectile | Spit | Thrown | Trident | UnattributedFireball | WindCharge | WitherSkull => 3,
        InWall | Cramming => 4,
        Fall | EnderPearl => HURT_BY_FALL,
        // (Mojang's server has a number 32 for campfires too, but only for `/damage`.)
        InFire | Campfire => 6,
        OnFire => 7,
        Lava => 8,
        Drown => 9,
        BadRespawnPoint => 10,
        Explosion | PlayerExplosion => 11,
        Void | OutsideBorder => 12,
        Kill => 13,
        Magic | IndirectMagic | DragonBreath => 14,
        Wither => 15,
        Starve => 16,
        FallingAnvil => 17,
        Thorns => 18,
        FallingBlock => 19,
        FlyIntoWall => 21,
        HotFloor | SulfurCubeHot => 22,
        Fireworks => 23,
        LightningBolt => 24,
        DryOut => 26,
        Freeze => 27,
        FallingStalactite => 28,
        Stalagmite => 29,
        MobAttackNoAggro => 30,
        SonicBoom => 31,
        MaceSmash => 34,
        // A data pack's own: whichever of the client's comes nearest.
        k if k.is_drowning() => 9,
        k if k.is_freezing() => 27,
        k if k.is_fire() => 7,
        k if k.is_explosion() => 11,
        k if k.is_projectile() => 3,
        k if k.is_fall() => HURT_BY_FALL,
        _ => -1,
    }
}

/// The Bedrock actor event for a Java entity event, if Bedrock shows one.
/// The number of the level sound event "heartbeat".
const HEARTBEAT_SOUND: i32 = 376;

pub fn actor_event(java: u8) -> Option<u8> {
    Some(match java {
        3 => ev::DEATH,
        4 => ev::START_ATTACKING,
        6 => ev::TAMING_FAILED,
        7 => ev::TAMING_SUCCEEDED,
        // An ocelot's feeding try (Geyser: smoke and hearts as taming events).
        40 => ev::TAMING_FAILED,
        41 => ev::TAMING_SUCCEEDED,
        8 => ev::SHAKE_WETNESS,
        10 => ev::EAT_GRASS,
        11 => ev::START_OFFER_FLOWER,
        12 | 18 => ev::LOVE_HEARTS,
        13 => ev::VILLAGER_ANGRY,
        14 => ev::VILLAGER_HAPPY,
        15 => ev::WITCH_HAT_MAGIC,
        // 16 (a zombie villager bites the golden apple) is the remedy sound on Bedrock,
        // which the server sends itself (Geyser).
        // A firework rocket bursts (only rockets send 17).
        17 => ev::FIREWORKS_EXPLODE,
        34 => ev::STOP_OFFER_FLOWER,
        35 => ev::TALISMAN_ACTIVATE,
        38 => ev::TREASURE_HUNT,
        56 => ev::WETNESS_STOP,
        // A warden's tendrils (62, its sonic boom, is an actor flag).
        61 => ev::VIBRATION_DETECTED,
        _ => return None,
    })
}

/// What a Bedrock client knows about a mob it shows: enough to rebuild a full move.
#[derive(Clone, Debug)]
pub struct Shown {
    pub ty: u16,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
    /// Its equipment as the client last got it.
    pub eq: Box<[ItemStack; slot::COUNT]>,
    /// The block an enderman carries (shown in its hand), 0 for none.
    pub carry: u16,
    /// Boats: which paddles move (left, right) and how long each has rowed (Bedrock's
    /// rowing animation runs on a time the server counts up).
    pub paddles: [bool; 2],
    pub row_time: [f32; 2],
    /// How far above its place the actor is shown (a hidden, named armor stand, a minecart
    /// on rails).
    pub lift: f64,
    /// A mannequin posed asleep.
    pub asleep: bool,
    /// Its main hand is the left one (`left_handed`).
    pub left: bool,
    /// Where a villager in its bed is shown and which way it is turned (`in_bed`).
    pub sleep: Option<([f64; 3], f32)>,
    /// Displays: where the actor stands relative to the entity (`display::shift`), the
    /// data they were last shown with, and the client's dimension (for text shapes).
    pub shift: [f64; 3],
    pub display: Option<std::sync::Arc<Synced>>,
    pub dim: i32,
    /// A block that has to come anew to be seen elsewhere (`conn::steps`).
    still: Option<Still>,
    /// A block is shown by the second of its two actors, and what it moves with: its structure,
    /// or it alone.
    second: bool,
    group: i32,
    /// The actor that showed it until now, which is to go once the client has drawn the new one.
    pub replaced: Option<i32>,
    /// How a block of a structure is turned.
    turn: [f32; 4],
    /// How a display is shown, and what a fox that holds it was told, or a hand of Flint's own
    /// pack (`own_hand`: the client has one).
    pub form: Form,
    pub held: Option<Box<Told>>,
    hand: Option<Box<hand::Told>>,
    own_hand: bool,
    /// The client has a pack with whole pieces of structures (`hull`: whoever shows the mob says so),
    /// and this block is seen as a part of one.
    pub own_hull: bool,
    under: Option<under::Under>,
    /// The actor was taken away and came anew: who rides it, or it, has to be told again.
    pub anew: bool,
    /// When the client last drew the actor anew (`models::wall_ticks`): a plugin model's
    /// spin animation counts from then.
    pub seen: u64,
    /// The name an actor of its own shows over this one (`display::name_tag`).
    pub tag: Option<(std::sync::Arc<crate::nbt::Tag>, f64)>,
    /// How much an armor stand's head is turned over its pose (`stand_pose`).
    head: [f32; 3],
    /// The client's pack can hold an armor stand in any pose (whoever shows the mob says so),
    /// and how it is held then.
    pub any_pose: bool,
    stand: Option<super::stand::Held>,
    /// The actor data, properties and health the client has: only what differs is sent again.
    sent: Sent,
    props: Box<[u8]>,
    /// The same of a plugin model.
    model: Option<crate::plugin::models::Told>,
    /// Somebody rides it: an item display without an item is there for them, if nobody sees it.
    carries: bool,
    /// A display that is led to where it is to be, two ticks at a time (`conn::glides`).
    pub led: bool,
    health: [f32; 2],
}

/// How a client has a block that stays where it came.
#[derive(Clone, Copy, Debug)]
struct Still {
    at: [f64; 3],
    block: (Option<i32>, f32),
}

/// How far a block is from where a client draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lag {
    None,
    Near,
    Far,
}

/// The bit that tells the numbers of a block's two actors apart.
const SECOND: i32 = 0x2000_0000;

/// The actor that shows an entity now.
pub fn actor(id: i32, shown: &Shown) -> i32 {
    if shown.second { id ^ SECOND } else { id }
}

/// The entity an actor shows, if it is the second one of a block.
pub fn block_of(actor: i32) -> i32 {
    if actor & SECOND != 0 { actor ^ SECOND } else { actor }
}

/// Whether an actor is one of the two of this entity's block.
pub fn same_block(actor: i32, id: i32) -> bool {
    actor | SECOND == id | SECOND
}

/// The block a display shows, and how high it is to stand on.
fn block_drawn(d: &Synced, yaw: f32, pitch: f32) -> (Option<i32>, f32) {
    super::display::look(d, yaw, pitch).map_or((None, 0.0), |l| (l.variant, l.height))
}

/// A block's step to where it is now: the actor that is to go, and the one that comes.
pub fn step(id: i32, shown: &mut Shown) -> Option<(i32, Vec<(u32, Vec<u8>)>)> {
    let (old, data) = (actor(id, shown), shown.display.clone()?);
    let still = shown.still.as_mut()?;
    shown.second ^= true;
    still.at = [0, 1, 2].map(|i| shown.pos[i] + shown.shift[i]);
    still.block = block_drawn(&data, shown.yaw, shown.pitch);
    let shift = super::display::shift(&data, shown.yaw, shown.pitch);
    let pos = [0, 1, 2].map(|i| still.at[i] - shift[i]);
    let new = actor(id, shown);
    shown.sent = metadata(&data, new, [shown.yaw, shown.pitch]).prints();
    Some((old, add_actor(&spawned(new, data, pos, [shown.yaw, shown.pitch]), None)))
}

/// What a block moves with, and how far it is from where the client has it.
pub fn lags(shown: &Shown) -> Option<(i32, Lag)> {
    let still = shown.still.as_ref()?;
    let d2: f64 = (0..3).map(|i| (shown.pos[i] + shown.shift[i] - still.at[i]).powi(2)).sum();
    let other = shown.display.as_ref().is_some_and(|d| block_drawn(d, shown.yaw, shown.pitch) != still.block);
    let lag = if other || d2 >= STEP * STEP {
        Lag::Far
    } else if d2 > 0.01 * 0.01 {
        Lag::Near
    } else {
        Lag::None
    };
    Some((shown.group, lag))
}

/// How far a block moves before it is drawn there.
const STEP: f64 = 0.25;

impl Shown {
    /// Whether something held is as good as there, and turned like this: nobody sees less than a
    /// hundredth of a block or a tenth of a degree. (Told of it once it is more.)
    fn is_about_at(&self, pos: [f64; 3], turn: [f32; 4]) -> bool {
        let (a, b) = (self.turn, turn);
        let same = (0..4).map(|i| a[i] * b[i]).sum::<f32>().signum();
        (0..3).all(|i| (self.pos[i] - pos[i]).abs() < 0.01) && (0..4).all(|i| (a[i] - b[i] * same).abs() < 8e-4)
    }

    /// The block a display is to be drawn as by itself, from here on.
    fn stand_still(&mut self, id: i32, group: i32) {
        (self.second, self.group) = (false, if group == 0 { id } else { group });
        let Some(d) = self.display.as_ref().filter(|d| d.ty == ty::BLOCK_DISPLAY && self.form == Form::Own) else {
            self.still = None;
            return;
        };
        let at = [0, 1, 2].map(|i| self.pos[i] + self.shift[i]);
        self.still = Some(Still { at, block: block_drawn(d, self.yaw, self.pitch) });
    }

    /// An entity that comes into view. `own_hand`: the client has Flint's own hand for displays.
    pub fn of(s: &MobSpawn, own_hand: bool) -> Shown {
        let display = super::display::bedrock_type(s.ty).map(|_| s.data.clone());
        let form = form_of(&s.data, [s.yaw, s.pitch], !s.passengers.is_empty());
        let mut shift = super::display::shift(&s.data, s.yaw, s.pitch);
        let mut pos = shown_pos(s.ty, s.pos);
        // A block of a moving structure is told where it is itself, from here on.
        if s.data.piece.is_some() {
            pos = [pos[0] + shift[0], pos[1] + shift[1], pos[2] + shift[2]];
            shift = [0.0; 3];
        }
        let [yaw, pitch] = shown_turn(s);
        let mut shown = Shown {
            ty: s.ty,
            pos,
            yaw,
            pitch,
            head_yaw: s.head_yaw,
            on_ground: s.on_ground,
            eq: s.equipment.clone(),
            carry: carried(&s.data),
            paddles: paddles(&s.data),
            row_time: [0.0; 2],
            lift: lift(&s.data),
            asleep: asleep(&s.data),
            left: left_handed(&s.data),
            sleep: in_bed(&s.data),
            shift,
            display,
            dim: 0,
            still: None,
            second: false,
            group: 0,
            replaced: None,
            turn: [0.0, 0.0, 0.0, 1.0],
            form,
            held: None,
            hand: None,
            own_hand,
            own_hull: false,
            under: None,
            anew: false,
            seen: crate::plugin::models::wall_ticks(),
            tag: super::display::name_tag(&s.data, form),
            head: stand_pose(&s.data).map_or([0.0; 3], |p| p.1),
            any_pose: false,
            stand: super::stand::Held::of(&s.data),
            sent: {
                let mut meta = metadata_as(&s.data, s.id, shown_turn(s), own_hand);
                lie_down(&mut meta, &s.data, s.pos);
                meta.prints()
            },
            props: {
                let mut b = Vec::new();
                super::properties::write(&mut b, &s.data);
                b.into()
            },
            model: super::display::model_told(&s.data, s.yaw, crate::plugin::models::wall_ticks()),
            carries: !s.passengers.is_empty(),
            led: false,
            health: [s.health, s.max_health],
        };
        shown.stand_still(s.id, s.vehicle.filter(|_| s.data.piece.is_some()).unwrap_or(0));
        shown.hold(&s.data);
        shown
    }

    /// Work out what holds a display, if anything does: a hand, or a fox that stands `shift`
    /// from the display's place.
    fn hold(&mut self, d: &Synced) {
        (self.held, self.hand) = (None, None);
        if !matches!(self.form, Form::Held | Form::Thing) {
            return;
        }
        if self.own_hand || self.form == Form::Thing {
            self.hand = hand::Told::new(d, self.yaw, self.pitch, self.shift).map(Box::new);
        } else if let Some(drawn) = super::held::drawn(d) {
            self.held = Some(Box::new(Told::new(&drawn, drawn.pose(d, self.yaw, self.pitch, self.shift, None))));
        }
    }

    /// The place of a rider in the frame of the actor that is to carry it (`off` is the one in the
    /// entity's): what shows a display stands somewhere else, and may be turned another way.
    pub fn seat(&self, off: [f32; 3]) -> [f32; 3] {
        let Some(d) = self.display.as_deref().filter(|d| crate::game::mob::far::goes_alone(d.ty)) else { return off };
        let turn = if matches!(self.form, Form::Held | Form::Thing) { 0.0 } else { self.yaw - super::display::model_yaw(d, self.yaw) };
        if turn == self.yaw && self.shift == [0.0; 3] {
            return off;
        }
        let at = rotate(off.map(|v| v as f64), self.yaw);
        rotate([0, 1, 2].map(|i| at[i] - self.shift[i]), -turn).map(|v| if v.abs() < 1e-3 { 0.0 } else { v as f32 })
    }

    /// The hand that holds a display, for the packet that adds it.
    pub fn in_hand(&self) -> Option<&hand::Told> {
        self.hand.as_deref()
    }

    /// Takes in an update that goes to every client in the same words (`shared`). False for
    /// an actor that is shown in a way of its own: it has to be told by `update`.
    /// A move may name only `news` of it, and is none for clients that lack more.
    pub fn follow(&mut self, u: &MobUpdate, news: News) -> bool {
        if self.display.is_some() || self.tag.is_some() || self.sleep.is_some() || self.lift != 0.0 || own_turn(self.ty) {
            return false;
        }
        let (at, head_yaw, placed) = match *u {
            MobUpdate::Move { head_yaw, .. } | MobUpdate::Head { head_yaw, .. } => (u.stance(), head_yaw, true),
            MobUpdate::Far { at, head_yaw, placed, .. } | MobUpdate::Near { at, head_yaw, placed, .. } => (Some(at), head_yaw, placed),
            _ => return true,
        };
        let Some(at) = at else { return true };
        let as_told = self.lacks(&at, head_yaw, placed) & !news == 0;
        if as_told {
            self.take(&at, head_yaw, placed);
        }
        as_told
    }

    /// What of a mob that stands like this is new to the client.
    pub fn lacks(&self, at: &Stance, head_yaw: f32, placed: bool) -> News {
        let bit = |differs: bool, bit: News| if differs { bit } else { 0 };
        let turns = if own_turn(self.ty) { 0 } else { bit(byte_angle(self.pitch) != byte_angle(at.pitch), 0b1000) | bit(byte_angle(self.yaw) != byte_angle(at.yaw), 0b10000) };
        let place = if placed { far::gone(self.pos, shown_pos(self.ty, at.pos)) | bit(self.on_ground != at.on_ground, far::GROUND) } else { 0 };
        // (Shots have no head to turn.)
        turns | place | bit(told_often(self.ty) && !self.faces(head_yaw), far::HEAD)
    }

    /// Whether this only says again where the mob is, which the client has just heard (`MobUpdate::Near`).
    pub fn knows(&self, u: &MobUpdate) -> bool {
        match u {
            _ if !self.is_plain() => false,
            MobUpdate::Move { sync: true, near: false, .. } => false,
            MobUpdate::Move { head_yaw, .. } => u.stance().is_some_and(|at| self.lacks(&at, *head_yaw, true) == 0),
            MobUpdate::Head { head_yaw, .. } => self.faces(*head_yaw),
            _ => false,
        }
    }

    /// Whether the client is not told of this at all, or not yet. `eye`: where its player is, if
    /// `Far` follows for those who are far away.
    pub fn skips(&self, u: &MobUpdate, eye: Option<[f64; 3]>) -> bool {
        match u {
            MobUpdate::Motion { .. } | MobUpdate::Unfelt { .. } => true,
            // A shot is where its last flight brought it.
            MobUpdate::Move { head_yaw, pos, sync, near, .. } if !told_often(self.ty) && self.is_plain() => (!*sync || *near) && u.stance().is_some_and(|at| self.lacks(&at, *head_yaw, *pos || *sync) == 0),
            MobUpdate::Head { .. } if !told_often(self.ty) => true,
            MobUpdate::Far { at, head_yaw, placed, .. } | MobUpdate::Near { at, head_yaw, placed, .. } => !self.is_plain() || self.lacks(at, *head_yaw, *placed) == 0,
            _ => eye.is_some_and(|eye| self.is_plain() && far::waits(u, eye)),
        }
    }

    fn take(&mut self, at: &Stance, head_yaw: f32, placed: bool) {
        if !own_turn(self.ty) {
            (self.yaw, self.pitch) = (at.yaw, at.pitch);
        }
        self.head_yaw = head_yaw;
        if placed {
            (self.pos, self.on_ground) = (shown_pos(self.ty, at.pos), at.on_ground);
        }
    }

    /// Where it stands and how it is turned, as its moves say it (`move_absolute`).
    fn stands(&self) -> ([[f64; 3]; 2], [f32; 3], bool) {
        ([self.pos, self.shift], [self.yaw, self.pitch, self.head_yaw], self.on_ground)
    }

    /// Whether a move brought nothing new to a client that had it there already (`was`). Java's
    /// clients are told of who stands still every three seconds, as the way they hear of moves is less sure.
    fn stayed(&self, u: &MobUpdate, was: ([[f64; 3]; 2], [f32; 3], bool)) -> bool {
        matches!(u, MobUpdate::Move { sync, near, .. } if !*sync || *near) && self.stands() == was
    }

    /// Whether the client has it as it is, not shifted, in a bed or in somebody's hand.
    pub fn is_plain(&self) -> bool {
        !own_way(self.ty) && self.display.is_none() && self.tag.is_none() && self.sleep.is_none() && self.held.is_none() && self.hand.is_none() && self.lift == 0.0 && self.shift == [0.0; 3]
    }

    /// Whether the client has the head this way already.
    pub fn faces(&self, head_yaw: f32) -> bool {
        byte_angle(self.head_yaw) == byte_angle(head_yaw)
    }

    /// Where the client has the actor's origin (without a sleeper's or display's shift).
    pub fn origin(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + y_offset(self.ty) + self.lift, self.pos[2]]
    }
}

/// Where Bedrock has an entity for the position Java clients get: a leash knot comes as
/// its fence block's corner, and Bedrock draws the knot around its own position (Geyser:
/// half a block in and a quarter up).
/// Whether an actor is turned another way than its Java self: a rocket stays as it was shot, and
/// skulls, fireballs and wind charges look where they fly (Java's yaw of these is mirrored, and
/// slow to follow).
fn own_turn(ty: u16) -> bool {
    ty == ty::FIREWORK_ROCKET || looks_ahead(ty)
}

fn looks_ahead(ty: u16) -> bool {
    projectile::class(ty) == Some(projectile::Class::Hurting)
}

/// The yaw and pitch of a shot that goes this way.
fn heading([x, y, z]: [f64; 3]) -> [f32; 2] {
    [x.atan2(z), y.atan2(x.hypot(z))].map(|a| a.to_degrees() as f32)
}

/// The yaw and pitch an entity comes with.
fn shown_turn(s: &MobSpawn) -> [f32; 2] {
    if own_turn(s.ty) && s.vel != [0.0; 3] { heading(s.vel) } else { [s.yaw, shown_pitch(&s.data, s.pitch)] }
}

fn shown_pos(ty: u16, pos: [f64; 3]) -> [f64; 3] {
    if ty == ty::LEASH_KNOT { [pos[0].floor() + 0.5, pos[1].floor() + 0.25, pos[2].floor() + 0.5] } else { pos }
}

/// How Bedrock shows an armor stand (Geyser's mapping). Java draws a stand's name only when
/// it is set to show always, and still draws the name and the armor of a hidden stand;
/// Bedrock hides the name of an invisible actor. So a hidden stand that is named and bare is
/// shown at no size instead of invisible (floating text), lifted by its height so the name
/// is where Java has it; one that wears something is invisible and shows its armor.
struct StandLook {
    small: bool,
    marker: bool,
    /// The name is shown at all.
    named: bool,
    /// Hidden, named and bare: drawn at no size, not invisible.
    text_only: bool,
}

fn stand_look(d: &Synced) -> Option<StandLook> {
    if d.ty != ty::ARMOR_STAND {
        return None;
    }
    let f = d.get(m::ARMOR_STAND_CLIENT_FLAGS).as_byte();
    let named = matches!(d.get(m::ENTITY_CUSTOM_NAME), Value::Text(Some(_))) && d.get(m::ENTITY_CUSTOM_NAME_VISIBLE).as_bool();
    let hidden = d.get(m::ENTITY_SHARED_FLAGS).as_byte() & flag::INVISIBLE != 0;
    Some(StandLook { small: f & 1 != 0, marker: f & 16 != 0, named, text_only: hidden && named && !d.dressed })
}

/// How far above its Java place an actor goes besides `y_offset` (`Shown.lift`).
fn lift(d: &Synced) -> f64 {
    if d.on_rails {
        // BDS 1.26.71 has a minecart's origin half a block above the block of its rail
        // (Java's cart is 0.0625 above it), which is higher than on the ground.
        return 0.5 - 0.0625 - y_offset(d.ty);
    }
    match stand_look(d) {
        Some(l) if l.text_only => stand_height(d),
        _ => 0.0,
    }
}

/// How tall an armor stand is, over which its name is.
pub(super) fn stand_height(d: &Synced) -> f64 {
    match stand_look(d) {
        Some(l) if !l.marker => types::get(d.ty).height as f64 * if l.small { 0.5 } else { 1.0 },
        _ => 0.0,
    }
}

/// Bedrock's armor stand poses, by their number: the head, the body, the left and the right
/// arm, the left and the right leg, in the angles Java's poses have too.
pub(crate) const STAND_POSES: [[[f32; 3]; 6]; 13] = [
    [[0.0; 3], [0.0; 3], [-10.0, 0.0, -10.0], [-15.0, 0.0, 10.0], [-1.0, 0.0, -1.0], [1.0, 0.0, 1.0]],
    [[0.0; 3]; 6],
    [[15.0, 0.0, 0.0], [0.0, 0.0, 2.0], [-30.0, 15.0, 15.0], [-60.0, -20.0, -10.0], [-1.0, 0.0, -1.0], [1.0, 0.0, 1.0]],
    [[-5.0, 0.0, 0.0], [0.0, 0.0, 2.0], [10.0, 0.0, -5.0], [-60.0, 20.0, -10.0], [-3.0, -3.0, -3.0], [3.0, 3.0, 3.0]],
    [[-15.0, 0.0, 0.0], [0.0, 0.0, -2.0], [20.0, 0.0, -10.0], [-110.0, 50.0, 0.0], [5.0, -3.0, -3.0], [-5.0, 3.0, 3.0]],
    [[-15.0, 0.0, 0.0], [0.0; 3], [-110.0, 35.0, 0.0], [-110.0, -35.0, 0.0], [5.0, -3.0, -3.0], [-5.0, 3.0, 3.0]],
    [[-15.0, 0.0, 0.0], [0.0; 3], [-110.0, -35.0, 0.0], [-110.0, 35.0, 0.0], [5.0, -3.0, -3.0], [-5.0, 3.0, 3.0]],
    [[0.0; 3], [0.0; 3], [10.0, 0.0, -5.0], [-70.0, -40.0, 0.0], [-1.0, 0.0, -1.0], [1.0, 0.0, 1.0]],
    [[16.0, 20.0, 0.0], [0.0; 3], [4.0, 8.0, 237.0], [246.0, 0.0, 89.0], [-14.0, -18.0, -16.0], [8.0, 20.0, 4.0]],
    [[-10.0, 0.0, -5.0], [0.0; 3], [-105.0, 0.0, 0.0], [-100.0, 0.0, 0.0], [7.0, 0.0, 0.0], [-46.0, 0.0, 0.0]],
    [[-5.0, 18.0, 0.0], [0.0, 22.0, 0.0], [8.0, 0.0, -114.0], [0.0, 84.0, 111.0], [-111.0, 55.0, 0.0], [0.0, 23.0, -13.0]],
    [[-10.0, -20.0, 0.0], [0.0, -18.0, 0.0], [0.0, 0.0, -112.0], [8.0, 90.0, 111.0], [0.0, 0.0, 13.0], [-119.0, -42.0, 0.0]],
    [[-4.0, 67.0, 0.0], [0.0, 8.0, 0.0], [16.0, 32.0, -8.0], [-99.0, 63.0, 0.0], [0.0, -75.0, -8.0], [4.0, 63.0, 8.0]],
];

/// How an armor stand holds itself on Bedrock, which knows only its thirteen poses: the one
/// whose limbs come nearest, and how much the head has to turn from there (an animation does
/// that: `held::turn_head`).
fn stand_pose(d: &Synced) -> Option<(i32, [f32; 3])> {
    if d.ty != ty::ARMOR_STAND {
        return None;
    }
    let part = |id: u8| match d.get(id) {
        Value::Rotations(r) => *r,
        _ => [0.0; 3],
    };
    let (arms, legs) = ([m::ARMOR_STAND_LEFT_ARM_POSE, m::ARMOR_STAND_RIGHT_ARM_POSE], [m::ARMOR_STAND_LEFT_LEG_POSE, m::ARMOR_STAND_RIGHT_LEG_POSE]);
    let limbs = [m::ARMOR_STAND_BODY_POSE, arms[0], arms[1], legs[0], legs[1]].map(part);
    // Java draws no arms unless told to; Bedrock's stand always has them.
    let arms = if d.get(m::ARMOR_STAND_CLIENT_FLAGS).as_byte() & 4 != 0 { 1.0 } else { 0.1 };
    let off = |p: &[[f32; 3]; 6]| -> f64 {
        [0.7, arms, arms, 0.7, 0.7].iter().enumerate().map(|(i, w)| w * super::held::turned_apart(limbs[i], p[i + 1])).sum()
    };
    let mut best = (0, off(&STAND_POSES[0]));
    for (i, p) in STAND_POSES.iter().enumerate().skip(1) {
        let o = off(p);
        if o < best.1 - 1e-3 {
            best = (i, o);
        }
    }
    let (head, has) = (part(m::ARMOR_STAND_HEAD_POSE), STAND_POSES[best.0][0]);
    Some((best.0 as i32, std::array::from_fn(|i| head[i] - has[i])))
}

/// Whether a type is a boat, chest boat or raft.
pub fn is_boat(t: u16) -> bool {
    types::get(t).is_a(base::ABSTRACTBOAT)
}

/// Whether a type is a minecart of any kind.
pub fn is_minecart(t: u16) -> bool {
    types::get(t).is_a(base::ABSTRACTMINECART)
}

/// How much higher than Java's attachment points put it a player sits on a vehicle on
/// Bedrock: BDS 1.26.71 seats a player 1.2825 above a cushion (Java: 1.27).
pub fn player_seat_lift(t: u16) -> f32 {
    if t == ty::CUSHION { 0.0125 } else { 0.0 }
}

/// Where BDS 1.26.71 puts rider `i` of `n` on a vehicle, in Bedrock's frame (a boat's bow is
/// to the side of its yaw) and from Bedrock's origin of the vehicle: the seat of its
/// definition plus what the rider's type adds. `rider` is a mob's type, `None` for a player.
/// `None`: a vehicle whose seats were not measured.
pub fn seat(vehicle: u16, i: usize, n: usize, rider: Option<u16>) -> Option<[f32; 3]> {
    // A player's origin is at its eyes; the monsters that walk upright sit lower.
    let up = match rider {
        None | Some(ty::MANNEQUIN) => 1.22001,
        Some(ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::ZOMBIE_VILLAGER | ty::ZOMBIFIED_PIGLIN) => -0.5,
        Some(ty::SKELETON | ty::STRAY | ty::BOGGED | ty::PARCHED | ty::WITHER_SKELETON) => -0.5,
        Some(ty::PILLAGER | ty::VINDICATOR | ty::EVOKER | ty::ILLUSIONER | ty::PIGLIN | ty::PIGLIN_BRUTE) => -0.5,
        Some(ty::ENDERMITE) => 0.2,
        Some(_) => 0.0,
    };
    let [x, y, z] = if vehicle == u16::MAX {
        return None;
    } else if is_boat(vehicle) {
        let t = types::get(vehicle);
        let x = match (n, i) {
            (2.., 0) => 0.2,
            (2.., _) => -0.6,
            _ if t.is_a(base::ABSTRACTCHESTBOAT) => 0.2,
            _ => 0.0,
        };
        [x, if matches!(t.class, "Raft" | "ChestRaft") { 0.1 } else { -0.2 }, 0.0]
    } else if is_minecart(vehicle) {
        [0.0, -0.2, 0.0]
    } else {
        match (vehicle, i, rider) {
            (ty::HORSE | ty::SKELETON_HORSE | ty::ZOMBIE_HORSE, 0, None) => [0.0, 1.1, -0.2],
            (ty::DONKEY, 0, None) => [0.0, 0.925, -0.2],
            (ty::MULE, 0, None) => [0.0, 0.975, -0.2],
            (ty::NAUTILUS | ty::ZOMBIE_NAUTILUS, 0, None) => [0.0, 0.925, 0.0],
            _ => return None,
        }
    };
    Some([x, y + up, z])
}

/// How far above its Java position Bedrock has an actor's origin: a Bedrock boat's position
/// is 0.375 above its bottom, a minecart's half its height (Geyser's entity offsets).
pub fn y_offset(t: u16) -> f64 {
    if is_boat(t) {
        0.375
    } else if is_minecart(t) {
        0.35
    } else if t == ty::MANNEQUIN {
        // A mannequin is a player to Bedrock, and a player's origin is at its eyes (moves;
        // AddPlayer takes the feet).
        1.62001
    } else {
        0.0
    }
}

/// The block a minecart shows when it has no custom one, for the carts Bedrock has no
/// entity of its own for (they are plain minecarts carrying a block, as Geyser shows them)
/// and for the command block cart (Bedrock's own would be purple).
fn cart_default_block(d: &Synced) -> Option<u16> {
    let r = crate::data::blocks::registry();
    match d.ty {
        ty::FURNACE_MINECART => {
            let lit = if d.get(m::MINECART_FURNACE_ID_FUEL).as_bool() { "true" } else { "false" };
            r.state("furnace", |k| (k == "lit").then_some(lit))
        }
        ty::SPAWNER_MINECART => r.state("spawner", |_| None),
        ty::COMMAND_BLOCK_MINECART => r.state("command_block", |_| None),
        _ => None,
    }
}

/// How much further Bedrock turns an actor than Java does: Bedrock boats point a quarter
/// turn to the side of their yaw.
pub fn yaw_offset(t: u16) -> f32 {
    if is_boat(t) { 90.0 } else { 0.0 }
}

/// Which paddles of a boat move (left, right).
fn paddles(d: &Synced) -> [bool; 2] {
    if !is_boat(d.ty) {
        return [false; 2];
    }
    [d.get(m::ABSTRACT_BOAT_ID_PADDLE_LEFT).as_bool(), d.get(m::ABSTRACT_BOAT_ID_PADDLE_RIGHT).as_bool()]
}

/// Bedrock's boat variant (its wood) for a Java boat type.
fn boat_variant(name: &str) -> i32 {
    const WOODS: [&str; 11] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "bamboo", "cherry", "pale_oak", "poplar"];
    let wood = name.trim_end_matches("_chest_boat").trim_end_matches("_chest_raft").trim_end_matches("_boat").trim_end_matches("_raft");
    WOODS.iter().position(|w| *w == wood).unwrap_or(0) as i32
}

/// What BDS sends for a sulfur cube with a floating block inside.
const CUBE_BUOYANCY: &str = concat!(
    "{\"apply_gravity\":false,\"base_buoyancy\":1.0,\"big_wave_probability\":0.02999999932944775,\"big_wave_speed\":10.0,",
    "\"can_auto_step_from_liquid\":true,\"drag_down_on_buoyancy_removed\":0.0,",
    "\"liquid_blocks\":[\"minecraft:water\",\"minecraft:flowing_water\",\"minecraft:lava\",\"minecraft:flowing_lava\"],\"movement_type\":\"bobbing\"}\n"
);

/// What lets a Bedrock boat float, fall and slide on land (Geyser sends the same).
const BUOYANCY_DATA: &str = "{\"apply_gravity\":true,\"base_buoyancy\":1.0,\"big_wave_probability\":0.02999999932944775,\"big_wave_speed\":10.0,\"can_auto_step_from_liquid\":false,\"drag_down_on_buoyancy_removed\":0.0,\"liquid_blocks\":[\"minecraft:water\",\"minecraft:flowing_water\"],\"movement_type\":\"waves\"}\n";

/// The block an enderman carries. Bedrock endermen hold it as their main-hand item (as
/// Geyser shows it).
fn carried(d: &Synced) -> u16 {
    // Other types' layouts are shorter: look at the type first.
    if d.ty != ty::ENDERMAN {
        return 0;
    }
    match d.get(m::ENDERMAN_CARRY_STATE) {
        Value::State(s) => *s,
        _ => 0,
    }
}

/// The item of a carried block.
pub(super) fn block_item(state: u16) -> ItemStack {
    if let Some(own) = crate::plugin::content::get().and_then(|c| Some(c.block_item(c.block_at(state)?))) {
        return own;
    }
    let block = crate::data::blocks::registry().block_index(state);
    crate::data::items::item_for_block(block).map_or(ItemStack::EMPTY, |id| ItemStack::new(id, 1))
}

/// One entity-metadata key and its type (with the legacy type byte).
fn meta(b: &mut Vec<u8>, key: u32, ty: u32) {
    b.uvar(key);
    b.uvar(ty);
    b.u8(ty as u8);
}

/// One whole number of an actor's data.
pub(super) fn meta_int(b: &mut Vec<u8>, key: u32, v: i32) {
    meta(b, key, META_T_I32);
    b.zz32(v);
}

/// Actor data being put together: (key, type, where its value is in the bytes).
#[derive(Default)]
struct Meta {
    entries: Vec<(u32, u32, std::ops::Range<usize>)>,
    values: Vec<u8>,
}

/// What a client was last sent of an actor's data: one number for each key, in key order.
pub type Sent = Box<[u64]>;

impl Meta {
    fn put(&mut self, k: u32, t: u32, f: impl FnOnce(&mut Vec<u8>)) {
        let from = self.values.len();
        f(&mut self.values);
        self.entries.push((k, t, from..self.values.len()));
    }
    fn write(mut self, b: &mut Vec<u8>) {
        self.entries.sort_by_key(|e| e.0);
        b.uvar(self.entries.len() as u32);
        for (k, t, v) in self.entries {
            meta(b, k, t);
            b.extend_from_slice(&self.values[v]);
        }
    }

    /// The key in the top byte, then the value itself where it is short (a key's value always
    /// has the same type, so equal bytes are equal values), or a hash of it.
    fn print(&self, (k, _, v): &(u32, u32, std::ops::Range<usize>)) -> u64 {
        debug_assert!(*k < 256);
        let v = &self.values[v.clone()];
        let low = if v.len() <= 7 {
            v.iter().fold(0, |n, b| n << 8 | *b as u64)
        } else {
            v.iter().fold(0xcbf2_9ce4_8422_2325u64, |n, b| (n ^ *b as u64).wrapping_mul(0x100_0000_01b3)) >> 8
        };
        (*k as u64) << 56 | low
    }
    fn prints(&self) -> Sent {
        let mut all: Vec<u64> = self.entries.iter().map(|e| self.print(e)).collect();
        all.sort_unstable();
        all.into()
    }
    /// Leave out what the client has already (`sent`, which becomes what it has now).
    fn only_new(&mut self, sent: &mut Sent) {
        let now = self.prints();
        let mut entries = std::mem::take(&mut self.entries);
        entries.retain(|e| sent.binary_search(&self.print(e)).is_err());
        self.entries = entries;
        *sent = now;
    }
}

fn is_baby(d: &Synced) -> bool {
    let t = types::get(d.ty);
    if t.is_a(base::AGEABLEMOB) {
        return d.get(m::AGEABLE_MOB_BABY).as_bool();
    }
    match d.ty {
        ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::FROSTBITE | ty::ZOMBIE_VILLAGER | ty::ZOMBIFIED_PIGLIN => d.get(m::ZOMBIE_BABY).as_bool(),
        ty::PIGLIN => d.get(m::PIGLIN_BABY).as_bool(),
        ty::ZOGLIN => d.get(m::ZOGLIN_BABY).as_bool(),
        _ => false,
    }
}

/// The scale Bedrock draws a mob at, as BDS has it in its entity files.
fn scale(d: &Synced) -> f32 {
    if d.ty == ty::PHANTOM {
        // Geyser: a phantom grows 15% a size.
        return 1.0 + 0.15 * d.get(m::PHANTOM_ID_SIZE).as_int() as f32;
    }
    let baby = is_baby(d);
    match d.ty {
        ty::SALMON => [0.5, 1.0, 1.5][d.get(m::SALMON_TYPE).as_int().clamp(0, 2) as usize],
        ty::PUFFERFISH => 1.2,
        ty::TROPICAL_FISH => 1.3,
        ty::WITHER_SKELETON => 1.2,
        ty::CAT => if baby { 0.4 } else { 0.8 },
        ty::RABBIT => if baby { 0.4 } else { 0.6 },
        ty::ARMADILLO if baby => 0.6,
        ty::CAMEL | ty::SNIFFER if baby => 0.45,
        ty::DOLPHIN if baby => 0.65,
        ty::HAPPY_GHAST if baby => 0.2375,
        ty::PANDA if baby => 0.4,
        ty::TURTLE if baby => 0.16,
        // A model of its own.
        ty::NAUTILUS => 1.0,
        _ if baby => 0.5,
        _ => 1.0,
    }
}

/// The mobs that do not climb ladders and vines on Mojang's server (those without
/// `can_climb` in their entity file).
fn never_climbs(kind: u16) -> bool {
    let t = types::get(kind);
    if t.is_a(base::ABSTRACTHORSE) {
        return !matches!(kind, ty::CAMEL | ty::CAMEL_HUSK);
    }
    t.is_a(base::ABSTRACTNAUTILUS)
        || matches!(
            kind,
            ty::ALLAY | ty::ARMOR_STAND | ty::AXOLOTL | ty::BAT | ty::BEE | ty::FROG | ty::GHAST | ty::HAPPY_GHAST | ty::PARROT | ty::PHANTOM | ty::PIGLIN | ty::PIGLIN_BRUTE | ty::PILLAGER | ty::RAVAGER | ty::SHULKER | ty::STRIDER | ty::TADPOLE | ty::TURTLE | ty::VINDICATOR
        )
}

/// The mobs Mojang's server still slides with the old friction.
fn legacy_friction(kind: u16) -> bool {
    types::get(kind).is_a(base::ABSTRACTFISH | base::GUARDIAN)
        || matches!(
            kind,
            ty::ALLAY | ty::ARMADILLO | ty::AXOLOTL | ty::BAT | ty::BEE | ty::BREEZE | ty::CAT | ty::CHICKEN | ty::COPPER_GOLEM | ty::COW | ty::CREEPER | ty::DOLPHIN | ty::FROG | ty::GHAST | ty::GOAT | ty::MOOSHROOM
                | ty::PARROT | ty::PIGLIN_BRUTE | ty::POLAR_BEAR | ty::RAVAGER | ty::SLIME | ty::SNIFFER | ty::VEX | ty::WANDERING_TRADER | ty::WARDEN | ty::WITCH | ty::WOLF
        )
}

/// The box Bedrock gives a mob (width, height), before the client scales it with the mob.
fn unscaled_box(d: &Synced) -> (f32, f32) {
    let t = types::get(d.ty);
    if t.is_a(base::ABSTRACTCUBEMOB) {
        // A cube's box grows with its size (its variant), not with the scale.
        let size = cube_size(d) as f32;
        return (t.width * size, t.height * size);
    }
    // What BDS has in its entity files, where that is not the grown Java box.
    match d.ty {
        ty::RABBIT => if is_baby(d) { (0.6, 1.0) } else { (0.81666666, 1.0) },
        ty::WITHER_SKELETON => (0.72, 2.01),
        ty::SALMON => (0.5, 0.5),
        ty::PUFFERFISH => (0.8, 0.8),
        ty::TROPICAL_FISH => (0.4, 0.4),
        ty::TURTLE if is_baby(d) => (4.0, 1.333333),
        ty::FOX if is_baby(d) => (0.72, 0.84),
        ty::BEE => (0.55, 0.5),
        ty::AXOLOTL => (0.75, 0.42),
        ty::FROG => (0.5, 0.55),
        ty::TADPOLE => (0.8, 0.6),
        ty::SQUID | ty::GLOW_SQUID if is_baby(d) => (1.0, 1.0),
        ty::HORSE | ty::SKELETON_HORSE | ty::ZOMBIE_HORSE if is_baby(d) => (1.96, 2.24),
        ty::HOGLIN | ty::ZOGLIN if is_baby(d) => (1.5, 1.7),
        ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::ZOMBIE_VILLAGER | ty::ZOMBIFIED_PIGLIN | ty::PIGLIN | ty::VILLAGER if is_baby(d) => (0.98, 1.96),
        ty::NAUTILUS if is_baby(d) => (0.44, 0.5),
        ty::CAMEL if is_baby(d) => (2.11, 3.11),
        ty::HORSE | ty::SKELETON_HORSE | ty::ZOMBIE_HORSE | ty::MULE => (1.4, 1.6),
        ty::DONKEY => (1.4, 1.6),
        ty::HOGLIN | ty::ZOGLIN => (1.4, 1.4),
        ty::DROWNED | ty::FROSTBITE | ty::HUSK | ty::ZOMBIE | ty::ZOMBIE_VILLAGER | ty::ZOMBIFIED_PIGLIN | ty::PIGLIN | ty::PIGLIN_BRUTE => (0.6, 1.9),
        ty::BOGGED | ty::PARCHED | ty::SKELETON | ty::STRAY => (0.6, 1.9),
        ty::EVOKER | ty::PILLAGER | ty::VILLAGER | ty::VINDICATOR | ty::WANDERING_TRADER | ty::WITCH => (0.6, 1.9),
        ty::COW | ty::MOOSHROOM => (0.9, 1.3),
        ty::CHICKEN => (0.6, 0.8),
        ty::WOLF => (0.6, 0.8),
        ty::CREEPER => (0.6, 1.8),
        ty::ELDER_GUARDIAN => (1.99, 1.99),
        ty::IRON_GOLEM => (1.4, 2.9),
        ty::BLAZE => (0.5, 1.8),
        ty::COD => (0.6, 0.3),
        ty::COPPER_GOLEM => (0.6, t.height),
        ty::GHAST => (4.02, 4.0),
        ty::PARROT => (0.5, 1.0),
        ty::WITHER => (1.0, 3.5),
        ty::SNOW_GOLEM => (0.4, 1.8),
        _ => (t.width, t.height),
    }
}

/// What Bedrock calls `custom_hit_test`: a box that goes `reach` to every side, from
/// one height to another.
fn hit_box((reach, low, high): (f32, f32, f32)) -> crate::nbt::Compound {
    use crate::nbt::{Compound, Tag};
    let mut one = Compound::new();
    for (name, v) in [("MaxX", reach), ("MaxY", high), ("MaxZ", reach), ("MinX", -reach), ("MinY", low), ("MinZ", -reach), ("PivotX", 0.0), ("PivotY", (low + high) / 2.0), ("PivotZ", 0.0)] {
        one.insert(name, Tag::Float(v));
    }
    let mut c = Compound::new();
    c.insert("Hitboxes", Tag::List(10, vec![Tag::Compound(one)]));
    c
}

/// A slime's or magma cube's size (Java `ID_SIZE`).
fn cube_size(d: &Synced) -> i32 {
    d.get(m::ABSTRACT_CUBE_MOB_ID_SIZE).as_int().max(1)
}

/// The whole metadata of a mob, translated from its Java data values.
fn metadata(d: &Synced, id: i32, rot: [f32; 2]) -> Meta {
    metadata_as(d, id, rot, false)
}

/// The same for a client that has a hand of Flint's own for displays (`own_hand`) or not.
fn metadata_as(d: &Synced, id: i32, rot: [f32; 2], own_hand: bool) -> Meta {
    let t = types::get(d.ty);
    let living = t.has(types::MobType::LIVING);
    let mut flags: u128 = 1 << bf::HAS_COLLISION;
    let mut set = |f: u32, on: bool| {
        if on {
            flags |= 1u128 << f;
        }
    };
    let shared = d.get(m::ENTITY_SHARED_FLAGS).as_byte();
    set(bf::ON_FIRE, shared & flag::ON_FIRE != 0 && !d.fireproof);
    set(bf::SNEAKING, shared & flag::CROUCHING != 0);
    set(bf::SPRINTING, shared & flag::SPRINTING != 0);
    set(bf::SWIMMING, shared & flag::SWIMMING != 0);
    let stand = stand_look(d);
    let display = super::display::look(d, rot[0], rot[1]);
    set(bf::INVISIBLE, shared & flag::INVISIBLE != 0 && !stand.as_ref().is_some_and(|l| l.text_only) || display.as_ref().is_some_and(|l| l.invisible && !(own_hand && l.held)));
    set(bf::GLIDING, shared & flag::FALL_FLYING != 0);
    // Fish and happy ghasts float (Geyser, BDS).
    let fish = t.is_a(base::ABSTRACTFISH) && d.ty != ty::TADPOLE;
    set(bf::HAS_GRAVITY, !fish && d.ty != ty::PHANTOM && d.ty != ty::HAPPY_GHAST && d.ty != ty::ALLAY && !d.get(m::ENTITY_NO_GRAVITY).as_bool() && display.as_ref().is_none_or(|l| l.gravity));
    set(bf::RIDING, d.riding);
    set(bf::IN_LOVE, d.in_love);
    // A copper golem's flower is a property of its own (properties.rs).
    set(bf::SADDLED, d.saddled && d.ty != ty::COPPER_GOLEM);
    set(bf::LEASHED, d.leash != 0);
    // The server sends every mob sound, so the client must not play its own (boats and
    // minecarts aside: paddle splashes and rolling are the client's; and cushions, which BDS
    // leaves unsilenced while it sends their sounds itself; and wardens and breezes, whose
    // clients play what goes with an animation, and a warden's voice, steps and heartbeat).
    let boat = t.is_a(base::ABSTRACTBOAT);
    let cart = t.is_a(base::ABSTRACTMINECART);
    set(bf::SILENT, !boat && !cart && !matches!(d.ty, ty::CUSHION | ty::LEASH_KNOT | ty::WARDEN | ty::BREEZE | ty::FISHING_BOBBER) || d.get(m::ENTITY_SILENT).as_bool());
    // A block of a structure to stand on is as solid as a boat.
    let solid = tall(d) > 0.0;
    set(bf::STACKABLE, boat || cart || solid);
    if solid {
        set(bf::COLLIDABLE, true);
    }
    set(bf::MOVING, d.moving);
    set(bf::FIRE_IMMUNE, t.has(types::MobType::FIRE_IMMUNE) || d.fireproof);
    let air = d.get(m::ENTITY_AIR_SUPPLY).as_int();
    // `isFullyFrozen`: they shiver, on Mojang's server too.
    let freezes = living && d.get(m::ENTITY_TICKS_FROZEN).as_int() >= 140;
    if living {
        let guardian = t.is_a(base::GUARDIAN);
        // Not a sulfur cube with a block inside, which rolls, nor a shulker, which stays put.
        set(bf::CLIMB, !fish && !guardian && d.swallowed == 0 && !never_climbs(d.ty));
        set(bf::CAN_SWIM, fish || guardian || matches!(d.ty, ty::AXOLOTL | ty::DOLPHIN | ty::FROG | ty::TADPOLE | ty::TURTLE) || t.is_a(base::ABSTRACTNAUTILUS));
        // Geyser: a cold strider holds its breath (Bedrock turns it purple and shivering).
        let cold = d.ty == ty::STRIDER && d.get(m::STRIDER_SUFFOCATING).as_bool();
        set(bf::BREATHING, air >= 300 && !cold);
        set(bf::SHAKING, cold || freezes);
        set(bf::BABY, is_baby(d));
        set(bf::SLEEPING, d.get(m::ENTITY_POSE).as_int() == crate::game::mob::data::pose::SLEEPING);
        // Geyser: a mob using an item (drinking, drawing a bow) is using it on Bedrock too;
        // BDS sets it on a drinking wandering trader.
        set(bf::USING_ITEM, d.get(m::LIVING_ENTITY_LIVING_ENTITY_FLAGS).as_byte() & 1 != 0);
        set(bf::HIDDEN_WHEN_INVISIBLE, t.is_a(base::MOB) || d.ty == ty::ARMOR_STAND);
        if t.is_a(base::MOB) {
            // What Mojang's entity files give each kind (BDS 1.26.71, script `everymob`).
            // Drawn all the same while invisible: a spider's or an enderman's eyes stay.
            set(bf::RENDER_WHEN_INVISIBLE, matches!(d.ty, ty::CAVE_SPIDER | ty::CREAKING | ty::ENDERMAN | ty::HAPPY_GHAST | ty::PHANTOM | ty::SHULKER | ty::SPIDER | ty::SULFUR_CUBE));
            set(bf::CAN_FLY, matches!(d.ty, ty::ALLAY | ty::BAT | ty::BEE | ty::GHAST | ty::HAPPY_GHAST | ty::PARROT | ty::WITHER));
            set(bf::DOOR_OPENER, matches!(d.ty, ty::COPPER_GOLEM | ty::PIGLIN | ty::PIGLIN_BRUTE | ty::VILLAGER));
            set(bf::CONTAINER_PRIVATE, matches!(d.ty, ty::PANDA | ty::VILLAGER));
            set(bf::ROTATION_LOCKED_TO_VEHICLE, matches!(d.ty, ty::DROWNED | ty::FROSTBITE | ty::HUSK | ty::SKELETON | ty::ZOMBIE));
            set(bf::USES_LEGACY_FRICTION, legacy_friction(d.ty));
            set(bf::NO_AI, d.get(m::MOB_MOB_FLAGS).as_byte() & mob_flag::NO_AI != 0);
        }
    }
    let name = match d.get(m::ENTITY_CUSTOM_NAME) {
        Value::Text(Some(t)) => Some(crate::text::Text((**t).clone()).to_bedrock()),
        _ => None,
    };
    let visible = d.get(m::ENTITY_CUSTOM_NAME_VISIBLE).as_bool();
    // A stand's name shows always or never.
    let name = if stand.as_ref().is_some_and(|l| !l.named) || display.as_ref().is_some_and(|l| l.nameless) { None } else { name };
    set(bf::SHOW_NAME, name.is_some());
    let mut out = Meta::default();
    if t.is_a(base::LEASHABLE) {
        // Geyser: the holder's id, or -1.
        let holder = if d.leash != 0 { d.leash as i64 } else { -1 };
        out.put(key::LEASH_HOLDER, META_T_I64, |b| b.zz64(holder));
    }
    // Per type.
    let mut color = None;
    if d.ty == ty::SHEEP {
        let wool = d.get(m::SHEEP_WOOL).as_byte();
        color = Some(wool & 15);
        set(bf::SHEARED, wool & 16 != 0);
    }
    if t.is_a(base::TAMABLEANIMAL) {
        let f = d.get(m::TAMABLE_ANIMAL_FLAGS).as_byte();
        set(bf::SITTING, f & 1 != 0);
        set(bf::TAMED, f & 4 != 0);
    }
    if d.ty == ty::FISHING_BOBBER {
        let hooked = d.get(m::FISHING_HOOK_HOOKED_ENTITY).as_int();
        if hooked > 0 {
            out.put(key::TARGET, META_T_I64, |b| b.zz64(hooked as i64 - 1));
        }
    }
    if d.ty == ty::ENDER_DRAGON {
        // Geyser: the perched phases (flaming, scanning, attacking) sit.
        set(bf::SITTING, matches!(d.get(m::ENDER_DRAGON_PHASE).as_int(), 5..=7));
    }
    if d.ty == ty::END_CRYSTAL {
        // Geyser: fire immune so the fire under it doesn't show on it; no beam is (0, 0, 0).
        set(bf::FIRE_IMMUNE, true);
        set(bf::SHOW_BOTTOM, d.get(m::END_CRYSTAL_SHOW_BOTTOM).as_bool());
        let t = match d.get(m::END_CRYSTAL_BEAM_TARGET) {
            Value::Pos(Some(p)) => *p,
            _ => [0; 3],
        };
        out.put(key::BLOCK_TARGET, META_T_POS, |b| {
            b.zz32(t[0]);
            b.zz32(t[1]);
            b.zz32(t[2]);
        });
    }
    if d.ty == ty::WOLF {
        // Geyser shows the collar colour on COLOR; anger ends are game times, and a calm
        // wolf has -1 (stopBeingAngry), so any other value is shown as angry.
        set(bf::INTERESTED, d.get(m::WOLF_INTERESTED).as_bool());
        set(bf::ANGRY, !matches!(d.get(m::WOLF_ANGER_END_TIME), Value::Long(-1) | Value::Long(0)));
        if d.get(m::TAMABLE_ANIMAL_FLAGS).as_byte() & 4 != 0 {
            color = Some(d.get(m::WOLF_COLLAR_COLOR).as_int() as u8 & 15);
        }
    }
    if d.ty == ty::BEE {
        // (Its nectar is a property: see `properties`.)
        set(bf::ANGRY, !matches!(d.get(m::BEE_ANGER_END_TIME), Value::Long(-1) | Value::Long(0)));
        let stung = d.get(m::BEE_FLAGS).as_byte() & crate::game::mob::kinds::bee::FLAG_STUNG != 0;
        out.put(key::MARK_VARIANT, META_T_I32, |b| b.zz32(stung as i32));
    }
    if d.ty == ty::CAT || d.ty == ty::OCELOT {
        // Stalking cats crouch (a pose, not the shift flag); Bedrock's feline models
        // animate from the sneaking flag.
        set(bf::SNEAKING, d.get(m::ENTITY_POSE).as_int() == crate::game::mob::data::pose::CROUCHING);
    }
    if d.ty == ty::OCELOT {
        set(bf::TRUSTING, d.get(m::OCELOT_TRUSTING).as_bool());
    }
    if d.ty == ty::MANNEQUIN {
        // A mannequin's pose, as Geyser shows a player's: crouching sneaks, swimming swims
        // (Bedrock's crawl looks the same), gliding glides.
        let pose = d.get(m::ENTITY_POSE).as_int();
        set(bf::SNEAKING, pose == crate::game::mob::data::pose::CROUCHING);
        set(bf::SWIMMING, pose == crate::game::mob::data::pose::SWIMMING);
        set(bf::GLIDING, pose == crate::game::mob::data::pose::FALL_FLYING);
    }
    if matches!(d.ty, ty::ZOMBIE | ty::HUSK | ty::DROWNED | ty::FROSTBITE | ty::ZOMBIE_VILLAGER) {
        // Bedrock zombies shake (is_shaking) while they turn into drowned or frostbites.
        let converting = d.get(m::ZOMBIE_DROWNED_CONVERSION).as_bool() || d.get(m::ZOMBIE_FROSTBITE_CONVERSION).as_bool();
        set(bf::SHAKING, converting || freezes);
    }
    if d.ty == ty::FROSTBITE {
        // BDS 1.26.71: while it throws ice balls it aims at its target (with the property
        // below); when it fights hand to hand it shows neither.
        out.put(key::TARGET, META_T_I64, |b| b.zz64(if d.ranged { d.target as i64 } else { 0 }));
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, d.ranged);
    }
    if t.is_a(base::ABSTRACTSKELETON) {
        // It aims while it holds its bow.
        let aggressive = d.get(m::MOB_MOB_FLAGS).as_byte() & mob_flag::AGGRESSIVE != 0;
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, aggressive && d.ranged);
    }
    if t.is_a(base::HOGLINBASE) {
        // Players hit these in a box wider than the one they walk with (BDS 1.26.71).
        let hit = hit_box(if is_baby(d) { (0.5, 0.075, 0.925) } else { (1.0, 0.125, 1.875) });
        out.put(key::HIT_BOX, META_T_NBT, |b| crate::nbt::write_bedrock_network(&hit, b));
    }
    if d.ty == ty::HOGLIN {
        // A hoglin turning into a zoglin shakes.
        set(bf::SHAKING, d.shaking || freezes);
    }
    if matches!(d.ty, ty::PIGLIN | ty::PIGLIN_BRUTE) {
        // Geyser: one turning into a zombified piglin shakes.
        set(bf::SHAKING, d.shaking || freezes);
    }
    if d.ty == ty::PIGLIN {
        // BDS 1.26.71 (script `deeds`): its crossbow is a pillager's, below. Geyser: dancing, and
        // looking at gold in its off hand.
        set(bf::CHARGED, d.charged);
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, d.charged);
        set(bf::DANCING, d.get(m::PIGLIN_IS_DANCING).as_bool());
        set(bf::ADMIRING, d.admiring);
        out.put(key::CHARGE_AMOUNT, META_T_BYTE, |b| b.u8(d.charge));
    }
    if matches!(d.ty, ty::PILLAGER | ty::VINDICATOR | ty::RAVAGER | ty::EVOKER | ty::VEX) {
        // BDS 1.26.71 (probe `illager` in tools/bedrock_diff): a vindicator with a target is angry; a ravager's bite is a delayed attack; a pillager
        // drawing its crossbow uses it (the living flag, above) with ChargeAmount rising to
        // 127, and holds it loaded as charged and aiming, with ChargeAmount 0 again.
        // (Java's aggressive flag drops whenever its path ends next to the target: BDS keeps
        // Angry on while it has one.)
        set(bf::ANGRY, d.ty == ty::VINDICATOR && d.target != 0);
        set(bf::DELAYED_ATTACK, d.delayed_attack);
        // (Script `stirred`.)
        use crate::game::mob::data::stance;
        let has = |s: u8| d.stance & s != 0;
        set(bf::STUNNED, has(stance::STUNNED));
        set(bf::ROARING, has(stance::ROARING));
        set(bf::CAPTAIN, has(stance::CAPTAIN));
        set(bf::CELEBRATING, d.ty != ty::VEX && d.get(m::RAIDER_IS_CELEBRATING).as_bool());
        if d.ty == ty::PILLAGER {
            set(bf::CHARGED, d.charged);
            set(bf::FACING_TARGET_TO_RANGE_ATTACK, d.charged);
            out.put(key::CHARGE_AMOUNT, META_T_BYTE, |b| b.u8(d.charge));
        }
    }
    if d.ty == ty::HAPPY_GHAST {
        // BDS 1.26.71: flown by its first rider once harnessed; while somebody stands on it,
        // square to the grid and solid.
        let still = d.get(m::HAPPY_GHAST_STAYS_STILL).as_bool();
        set(bf::TAMED, true);
        set(bf::BODY_ROTATION_ALWAYS_FOLLOWS_HEAD, true);
        for f in [bf::WASD_AIR_CONTROLLED, bf::DOES_SERVER_AUTH_ONLY_DISMOUNT, bf::CAN_USE_VERTICAL_MOVEMENT_ACTION] {
            set(f, d.dressed);
        }
        for f in [bf::BODY_ROTATION_BLOCKED, bf::BODY_ROTATION_AXIS_ALIGNED, bf::COLLIDABLE] {
            set(f, still);
        }
    }
    if t.is_a(base::ABSTRACTHORSE) {
        // BDS 1.26.71 (probes of every mount) for the flags and the container; Geyser's
        // AbstractHorseEntity for the pose bits.
        let f = d.get(m::ABSTRACT_HORSE_ID_FLAGS).as_byte();
        let (tame, eating, rearing, mouth) = (f & 2 != 0, f & 16 != 0, f & 32 != 0, f & 64 != 0);
        let chested = t.is_a(base::ABSTRACTCHESTEDHORSE) && d.get(m::ABSTRACT_CHESTED_HORSE_ID_CHEST).as_bool();
        let camel = matches!(d.ty, ty::CAMEL | ty::CAMEL_HUSK);
        // Camels need no taming.
        let tame = tame || camel;
        if camel {
            // Camel.isCamelSitting
            set(bf::SITTING, matches!(d.get(m::CAMEL_LAST_POSE_CHANGE_TICK), Value::Long(at) if *at < 0));
            set(bf::DASH, d.saddled);
            set(bf::HAS_DASH_TIMEOUT, d.dash_wait);
        }
        let jumps = !t.is_a(base::LLAMA) && !camel;
        set(bf::TAMED, tame);
        set(bf::CHESTED, chested);
        set(bf::EATING, eating);
        set(bf::STANDING, rearing);
        set(bf::KEYBOARD_CONTROLLED, d.saddled);
        set(bf::POWER_JUMP, d.saddled && jumps);
        out.put(key::HORSE_FLAGS, META_T_I32, |b| b.zz32((mouth as i32) << 7 | (eating && !mouth) as i32 * 0x20 | (rearing as i32) << 6));
        let size = match d.ty {
            ty::CAMEL | ty::CAMEL_HUSK => 5,
            _ if t.is_a(base::ABSTRACTCHESTEDHORSE) => 16,
            _ => 2,
        };
        out.put(key::CONTAINER_TYPE, META_T_BYTE, |b| b.u8(if tame { CONTAINER_HORSE } else { 0 }));
        out.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(size));
        if d.ty == ty::HORSE {
            let v = d.get(m::HORSE_ID_TYPE_VARIANT).as_int();
            out.put(key::MARK_VARIANT, META_T_I32, |b| b.zz32((v >> 8 & 255) % 5));
        }
        if t.is_a(base::LLAMA) {
            // The client draws as many chest columns as the llama is strong.
            out.put(key::CONTAINER_STRENGTH, META_T_I32, |b| b.zz32(3));
            out.put(key::STRENGTH, META_T_I32, |b| b.zz32(d.get(m::LLAMA_STRENGTH).as_int()));
            out.put(key::STRENGTH_MAX, META_T_I32, |b| b.zz32(5));
        }
    }
    if t.is_a(base::ABSTRACTNAUTILUS) {
        // BDS 1.26.71 (probe of a saddled one).
        let tame = d.get(m::TAMABLE_ANIMAL_FLAGS).as_byte() & 4 != 0;
        set(bf::TAMED, tame);
        set(bf::KEYBOARD_CONTROLLED, d.saddled);
        set(bf::DASH, d.saddled);
        set(bf::HAS_DASH_TIMEOUT, d.dash_wait);
        out.put(key::CONTAINER_TYPE, META_T_BYTE, |b| b.u8(if tame { CONTAINER_HORSE } else { 0 }));
        out.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(5));
    }
    if matches!(d.ty, ty::EVOKER | ty::ILLUSIONER) {
        // BDS 1.26.71 (probe `evoker`): Casting while a spell runs, with the spell's particle
        // colour (Geyser's colours for the three evoker spells, sent with full alpha as BDS
        // does; `IllagerSpell`'s for the illusioner's two).
        let rgb: u32 = match d.get(m::SPELLCASTER_ILLAGER_SPELL_CASTING).as_byte() {
            1 => 0xB3B3CC,
            2 => 0x664D59,
            3 => 0xB38033,
            4 => 0x4D4DCC,
            5 => 0x1A1A33,
            _ => 0,
        };
        set(bf::CASTING, rgb != 0);
        let argb = if rgb == 0 { 0 } else { (0xFF00_0000 | rgb) as i32 };
        out.put(key::SPELL_CASTING_COLOR, META_T_I32, |b| b.zz32(argb));
    }
    if d.ty == ty::ILLUSIONER {
        // Bedrock has none and shows an evoker. The pack with Java's look knows one that is
        // bribed by its own face, and has it draw its bow as Java does (`IllagerArmPose`).
        set(bf::BRIBED, true);
        let aggressive = d.get(m::MOB_MOB_FLAGS).as_byte() & mob_flag::AGGRESSIVE != 0;
        out.put(key::TARGET, META_T_I64, |b| b.zz64(if aggressive { id as i64 } else { 0 }));
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, aggressive);
    }
    if d.ty == ty::VEX {
        set(bf::CHARGING, d.get(m::VEX_FLAGS).as_byte() & 1 != 0);
    }
    if t.is_a(base::ABSTRACTCUBEMOB) {
        // BDS 1.26.71: 1 as it lands and 2 as it takes off, for the squash and stretch.
        out.put(key::CLIENT_EVENT, META_T_BYTE, |b| b.u8(d.client_event));
    }
    if d.ty == ty::SULFUR_CUBE {
        // BDS 1.26.71: a cube with a block inside turns in quarter turns, takes no harm from
        // falls and floats if the block does; a lit one counts its fuse down.
        let kind = sulfur_cube::archetype(d.swallowed);
        let (full, lit) = (d.swallowed != 0, d.get(m::SULFUR_CUBE_MAX_FUSE).as_int() >= 0);
        let floats = full && kind.is_some_and(|k| k.buoyant);
        set(bf::BODY_ROTATION_AXIS_ALIGNED, full);
        set(bf::IGNITED, lit);
        out.put(key::FUSE_TIME, META_T_I32, |b| b.zz32(if lit { d.lifetime } else { -1 }));
        out.put(key::FALL_DAMAGE_MULTIPLIER, META_T_F32, |b| b.f32_le(if full { 0.0 } else { 1.0 }));
        out.put(key::IS_BUOYANT, META_T_BYTE, |b| b.u8(floats as u8));
        out.put(key::BUOYANCY_DATA, META_T_STRING, |b| b.str(if floats { CUBE_BUOYANCY } else { "" }));
    }
    if d.ty == ty::SHULKER {
        // BDS 1.26.71: the client opens the shell to the peek amount by itself. (Its solid
        // box comes from the same data, which is why width and height, below, never change.)
        set(bf::COLLIDABLE, true);
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, d.target != 0);
        out.put(key::SHULKER_PEEK, META_T_I32, |b| b.zz32(d.get(m::SHULKER_PEEK).as_byte() as i32));
        out.put(key::SHULKER_ATTACH_FACE, META_T_BYTE, |b| b.u8(d.get(m::SHULKER_ATTACH_FACE).as_int() as u8));
        out.put(key::SHULKER_ATTACHED, META_T_I16, |b| b.i16_le(1));
        out.put(key::SHULKER_ATTACH_POS, META_T_POS, |b| d.anchor.iter().for_each(|&c| b.zz32(c)));
    }
    if d.ty == ty::WITHER {
        // BDS 1.26.71. The client turns the side heads by itself.
        out.put(key::WITHER_INVULNERABLE_TICKS, META_T_I32, |b| b.zz32(d.get(m::WITHER_BOSS_ID_INV).as_int()));
        for (k, id) in key::WITHER_TARGETS.into_iter().zip([m::WITHER_BOSS_TARGET_A, m::WITHER_BOSS_TARGET_B, m::WITHER_BOSS_TARGET_C]) {
            let target = d.get(id).as_int();
            out.put(k, META_T_I64, |b| b.zz64(if target > 0 { target as i64 } else { -1 }));
        }
        out.put(key::WITHER_AERIAL_ATTACK, META_T_I16, |b| b.i16_le((d.charge == 0) as i16));
        out.put(key::WITHER_SPAWNING_FRAMES, META_T_I32, |b| b.zz32(crate::game::mob::kinds::wither::INVULNERABLE_TICKS));
    }
    if d.ty == ty::BREEZE {
        // BDS 1.26.71: the client breathes in and winds up a leap, sounds too, by these flags.
        use crate::game::mob::data::pose;
        let now = d.get(m::ENTITY_POSE).as_int();
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, now == pose::SHOOTING);
        set(bf::JUMP_GOAL, matches!(now, pose::INHALING | pose::LONG_JUMPING));
        out.put(key::FALL_DAMAGE_MULTIPLIER, META_T_F32, |b| b.f32_le(0.0));
    }
    if d.ty == ty::CREAKING {
        // BDS 1.26.71; how it looks and sways are entity properties (properties.rs).
        let heart_bound = matches!(d.get(m::CREAKING_HOME_POS), Value::Pos(Some(_)));
        let twitching = d.get(m::CREAKING_IS_TEARING_DOWN).as_bool();
        set(bf::FIRE_IMMUNE, heart_bound);
        set(bf::BODY_ROTATION_BLOCKED, twitching || !d.get(m::CREAKING_CAN_MOVE).as_bool());
        set(bf::TIMER_FLAG_1, twitching);
    }
    if d.ty == ty::WARDEN {
        // BDS 1.26.71.
        use crate::game::mob::data::pose;
        use crate::game::mob::suspects::Level;
        let now = d.get(m::ENTITY_POSE).as_int();
        let anger = d.get(m::WARDEN_CLIENT_ANGER_LEVEL).as_int();
        set(bf::EMERGING, now == pose::EMERGING);
        set(bf::DIGGING, now == pose::DIGGING);
        set(bf::SNIFFING, now == pose::SNIFFING);
        set(bf::ROARING, now == pose::ROARING);
        set(bf::SONIC_BOOM, d.lifetime > 0);
        out.put(key::AMBIENT_SOUND_INTERVAL, META_T_F32, |b| b.f32_le(2.0));
        out.put(key::AMBIENT_SOUND_INTERVAL_RANGE, META_T_F32, |b| b.f32_le(4.0));
        let voice = match Level::of(anger) {
            Level::Calm => "ambient",
            Level::Agitated => "agitated",
            Level::Angry => "angry",
        };
        out.put(key::AMBIENT_SOUND_EVENT_NAME, META_T_STRING, |b| b.str(voice));
        out.put(key::MOVEMENT_SOUND_DISTANCE_OFFSET, META_T_F32, |b| b.f32_le(0.55));
        // Two seconds from beat to beat, down to half a second.
        let pause = 2.0 - (anger as f32 / Level::ANGRY as f32 * 1.5).clamp(0.0, 1.5);
        out.put(key::HEARTBEAT_INTERVAL_TICKS, META_T_I32, |b| b.zz32((pause * 20.0) as i32));
        out.put(key::HEARTBEAT_SOUND_EVENT, META_T_I32, |b| b.zz32(HEARTBEAT_SOUND));
    }
    if d.ty == ty::EVOKER_FANGS {
        out.put(key::LIFETIME_TICKS, META_T_I32, |b| b.zz32(d.lifetime));
    }
    if d.ty == ty::SKELETON {
        set(bf::SHAKING, d.get(m::SKELETON_STRAY_CONVERSION).as_bool() || freezes);
    }
    if d.ty == ty::ZOMBIE_VILLAGER {
        // Geyser: a zombie villager being cured is transforming and shakes.
        let curing = d.get(m::ZOMBIE_VILLAGER_CONVERTING).as_bool();
        set(bf::TRANSFORMING, curing);
        if curing {
            set(bf::SHAKING, true);
        }
    }
    let villager_data = match d.ty {
        ty::VILLAGER => Some(d.get(m::VILLAGER_VILLAGER_DATA)),
        ty::ZOMBIE_VILLAGER => Some(d.get(m::ZOMBIE_VILLAGER_VILLAGER_DATA)),
        _ => None,
    };
    let mut trade = None;
    if let Some(Value::Villager { ty: region, profession, level }) = villager_data {
        // Geyser: Bedrock numbers professions and biome types its own way; trade tiers count
        // from 0.
        const PROFESSIONS: [i32; 15] = [0, 8, 11, 6, 7, 1, 2, 4, 12, 5, 13, 14, 3, 10, 9];
        const REGIONS: [i32; 7] = [1, 2, 0, 3, 4, 5, 6];
        trade = Some((PROFESSIONS.get(*profession as usize).copied().unwrap_or(0), REGIONS.get(*region as usize).copied().unwrap_or(0), level - 1));
    }
    if d.ty == ty::BOGGED {
        set(bf::SHEARED, d.get(m::BOGGED_SHEARED).as_bool());
    }
    if d.ty == ty::SNOW_GOLEM {
        // Geyser: a snow golem without its pumpkin shows as sheared.
        set(bf::SHEARED, d.get(m::SNOW_GOLEM_PUMPKIN).as_byte() & 16 == 0);
    }
    if d.ty == ty::CREEPER {
        // Geyser: swelling or lit shows as ignited (the client swells it), charged as powered.
        let lit = d.get(m::CREEPER_IS_IGNITED).as_bool();
        set(bf::IGNITED, d.get(m::CREEPER_SWELL_DIR).as_int() == 1 || lit);
        set(bf::POWERED, d.get(m::CREEPER_IS_POWERED).as_bool());
    }
    // BDS 1.26.71 (script `deeds` of tools/bedrock_diff): every mob says whom it is after, which
    // is what many of its movements go by. (These say more, or another one, with it.)
    if t.is_a(base::MOB) && !matches!(d.ty, ty::FROSTBITE | ty::ILLUSIONER | ty::GUARDIAN | ty::ELDER_GUARDIAN | ty::FROG | ty::WITHER) {
        out.put(key::TARGET, META_T_I64, |b| b.zz64(d.target as i64));
    }
    if living {
        out.put(key::VISIBLE_EFFECTS, META_T_I64, |b| b.zz64(d.swirls));
    }
    // Some are angry meanwhile, and those that shoot face their target.
    let hunts = d.target != 0;
    if t.is_a(base::LLAMA) || t.is_a(base::ABSTRACTNAUTILUS) || t.is_a(base::HOGLINBASE) || matches!(d.ty, ty::PIGLIN | ty::PIGLIN_BRUTE | ty::ZOMBIFIED_PIGLIN | ty::SILVERFISH | ty::POLAR_BEAR | ty::PANDA | ty::DOLPHIN) {
        set(bf::ANGRY, hunts);
    }
    if t.is_a(base::LLAMA) || matches!(d.ty, ty::BLAZE | ty::GHAST | ty::WITCH | ty::SNOW_GOLEM) {
        set(bf::FACING_TARGET_TO_RANGE_ATTACK, hunts);
    }
    if d.ty == ty::BLAZE {
        // Geyser: a charged blaze (about to shoot) burns.
        let charged = d.get(m::BLAZE_FLAGS).as_byte() & 1 != 0;
        set(bf::ON_FIRE, charged);
        set(bf::CHARGED, charged);
    }
    if d.ty == ty::GHAST {
        set(bf::CHARGED, d.get(m::GHAST_IS_CHARGING).as_bool());
    }
    if d.ty == ty::ENDERMAN {
        // The open-mouthed look Java shows while it has a target (`isCreepy`).
        set(bf::ANGRY, d.get(m::ENDERMAN_CREEPY).as_bool());
    }
    if t.is_a(base::SPIDER) {
        // Geyser: the climbing bit of the spider flags.
        set(bf::WALL_CLIMBING, d.get(m::SPIDER_FLAGS).as_byte() & 1 != 0);
    }
    let mut variant = None;
    if matches!(d.ty, ty::PILLAGER | ty::VINDICATOR) {
        // BDS 1.26.71 (script `stirred`): a captain.
        variant = Some((d.stance & crate::game::mob::data::stance::CAPTAIN != 0) as i32);
    }
    if d.ty == ty::WOLF {
        // Its coat (`minecraft:variant` in Mojang's Bedrock wolf).
        let coats = ["pale", "ashen", "black", "chestnut", "rusty", "snowy", "spotted", "striped", "woods"];
        let coat = crate::game::mob::kinds::animal::variant_name("wolf_variant", d.get(m::WOLF_VARIANT).as_int());
        let own = coat.and_then(|name| crate::plugin::coats::of("wolf_variant", name));
        variant = Some(own.map_or_else(|| coats.iter().position(|c| Some(*c) == coat).unwrap_or(0) as i32, |own| own.number));
    }
    // Those that go by the climate have a property for it, and a number only if a data pack brings more of them.
    let by_climate = match d.ty {
        ty::PIG => Some(("pig_variant", m::PIG_VARIANT)),
        ty::COW => Some(("cow_variant", m::COW_VARIANT)),
        ty::CHICKEN => Some(("chicken_variant", m::CHICKEN_VARIANT)),
        _ => None,
    };
    if let Some((registry, i)) = by_climate {
        variant = crate::plugin::coats::number(registry, crate::game::mob::kinds::animal::variant_name(registry, d.get(i).as_int()));
    }
    if d.ty == ty::HORSE {
        variant = Some(d.get(m::HORSE_ID_TYPE_VARIANT).as_int() & 255);
    }
    if t.is_a(base::LLAMA) {
        variant = Some(d.get(m::LLAMA_VARIANT).as_int());
        // A trader's own.
        out.put(key::MARK_VARIANT, META_T_I32, |b| b.zz32((d.ty == ty::TRADER_LLAMA) as i32));
    }
    if matches!(d.ty, ty::PIGLIN | ty::PIGLIN_BRUTE) {
        // Bedrock's piglins: variant 1 fights with what it holds, 0 shoots a crossbow.
        // (Its young, which never fight, have 0 on BDS.)
        variant = Some(if d.ty == ty::PIGLIN && (d.ranged || is_baby(d)) { 0 } else { 1 });
    }
    // Which of its kin it is, for the looks they share (BDS 1.26.71).
    match d.ty {
        ty::WITHER_SKELETON => variant = Some(1),
        ty::HUSK | ty::STRAY => variant = Some(2),
        ty::BOGGED => variant = Some(3),
        ty::PARCHED => variant = Some(4),
        _ => {}
    }
    if t.is_a(base::ABSTRACTCUBEMOB) {
        // BDS: a slime's size is its variant.
        variant = Some(cube_size(d));
    }
    if boat || cart {
        // The wobble of a hit one (BDS 1.26.71): the time it has left, the side it goes to and
        // 40 less the damage.
        let hurt = d.get(m::VEHICLE_ENTITY_ID_HURT).as_int();
        let dir = d.get(m::VEHICLE_ENTITY_ID_HURTDIR).as_int();
        let damage = d.get(m::VEHICLE_ENTITY_ID_DAMAGE).as_float();
        out.put(key::HURT, META_T_I32, |b| b.zz32(hurt));
        out.put(key::HURT_DIRECTION, META_T_I32, |b| b.zz32(dir));
        out.put(key::STRUCTURAL_INTEGRITY, META_T_I32, |b| b.zz32((40 - damage as i32).max(0)));
    }
    if d.ty == ty::ARMOR_STAND {
        // The same for a hit stand, which has one step of health to lose (BDS 1.26.71).
        let (time, side) = d.wobble;
        out.put(key::HURT, META_T_I32, |b| b.zz32(time as i32));
        out.put(key::HURT_DIRECTION, META_T_I32, |b| b.zz32(if side == 0 { 1 } else { side as i32 }));
        out.put(key::STRUCTURAL_INTEGRITY, META_T_I32, |b| b.zz32(if side == 0 { 1 } else { -10 }));
    }
    if boat {
        // The wood, what makes them float and the bubble column shake. Without COLLIDABLE
        // nobody could stand on one.
        variant = Some(boat_variant(t.name));
        set(bf::COLLIDABLE, true);
        out.put(key::IS_BUOYANT, META_T_BYTE, |b| b.u8(1));
        out.put(key::BUOYANCY_DATA, META_T_STRING, |b| b.str(BUOYANCY_DATA));
        let bubbles = d.get(m::ABSTRACT_BOAT_ID_BUBBLE_TIME).as_int();
        out.put(key::BUBBLE_TIME, META_T_I32, |b| b.zz32(bubbles));
        // A paddle at rest; the connection counts the time of a moving one.
        let rowing = paddles(d);
        if !rowing[0] {
            out.put(key::ROW_TIME_LEFT, META_T_F32, |b| b.f32_le(0.0));
        }
        if !rowing[1] {
            out.put(key::ROW_TIME_RIGHT, META_T_F32, |b| b.f32_le(0.0));
        }
        if t.is_a(base::ABSTRACTCHESTBOAT) {
            out.put(key::CONTAINER_TYPE, META_T_BYTE, |b| b.u8(CONTAINER_CHEST_BOAT));
            out.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(27));
        }
    }
    if cart {
        // The block it carries, if it is not its type's own (Geyser).
        let custom = match d.get(m::ABSTRACT_MINECART_ID_CUSTOM_DISPLAY_BLOCK) {
            Value::State(s) => *s,
            _ => 0,
        };
        let offset = d.get(m::ABSTRACT_MINECART_ID_DISPLAY_OFFSET).as_int();
        let shown = if custom != 0 { Some((custom, offset)) } else { cart_default_block(d).map(|b| (b, 6)) };
        match shown {
            Some((block, offset)) => {
                let hash = crate::data::java_to_bedrock()[block as usize];
                out.put(key::CUSTOM_DISPLAY, META_T_BYTE, |b| b.u8(1));
                out.put(key::DISPLAY_BLOCK_STATE, META_T_I32, |b| b.zz32(hash as i32));
                out.put(key::DISPLAY_OFFSET, META_T_I32, |b| b.zz32(offset));
            }
            None => {
                out.put(key::CUSTOM_DISPLAY, META_T_BYTE, |b| b.u8(0));
                out.put(key::DISPLAY_OFFSET, META_T_I32, |b| b.zz32(6));
            }
        }
        // A chest or hopper cart's container, as Bedrock's own carts name it.
        match d.ty {
            ty::CHEST_MINECART => {
                out.put(key::CONTAINER_TYPE, META_T_BYTE, |b| b.u8(CONTAINER_MINECART_CHEST));
                out.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(27));
            }
            ty::HOPPER_MINECART => {
                out.put(key::CONTAINER_TYPE, META_T_BYTE, |b| b.u8(CONTAINER_MINECART_HOPPER));
                out.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(5));
            }
            // Lit: it flashes and swells as the time runs out.
            ty::TNT_MINECART => {
                set(bf::IGNITED, d.fuse >= 0);
                out.put(META_FUSE_TIME, META_T_I32, |b| b.zz32(d.fuse));
            }
            _ => {}
        }
        if d.ty == ty::COMMAND_BLOCK_MINECART {
            // What the client needs before it opens the cart's screen and sends the command
            // back (Geyser's CommandBlockMinecartEntity).
            out.put(key::CONTAINER_TYPE, META_T_BYTE, |b| b.u8(CONTAINER_COMMAND_BLOCK));
            out.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(1));
            out.put(key::HAS_COMMAND_BLOCK, META_T_BYTE, |b| b.u8(1));
            if let Value::Str(command) = d.get(m::MINECART_COMMAND_BLOCK_ID_COMMAND_NAME) {
                out.put(key::COMMAND_NAME, META_T_STRING, |b| b.str(command));
            }
            if let Value::Text(Some(output)) = d.get(m::MINECART_COMMAND_BLOCK_ID_LAST_OUTPUT) {
                let text = crate::text::Text((**output).clone()).to_bedrock_plain();
                out.put(key::LAST_COMMAND_OUTPUT, META_T_STRING, |b| b.str(&text));
            }
        }
    }
    if let Some((profession, region, tier)) = trade {
        variant = Some(profession);
        out.put(key::MARK_VARIANT, META_T_I32, |b| b.zz32(region));
        out.put(key::TRADE_TIER, META_T_I32, |b| b.zz32(tier));
        if d.ty == ty::VILLAGER {
            // BDS: the top tier, the experience the trading screen's bar shows, and the
            // player it trades with (0 for nobody).
            let levels = d.shape.and_then(|x| crate::game::trade::own_levels(&x.own.id)).unwrap_or(5);
            out.put(key::MAX_TRADE_TIER, META_T_I32, |b| b.zz32(levels - 1));
            out.put(key::TRADE_EXPERIENCE, META_T_I32, |b| b.zz32(d.trade_xp));
            out.put(key::TRADE_TARGET, META_T_I64, |b| b.zz64(d.trade_target as i64));
        }
    }
    if d.ty == ty::SHULKER {
        // Bedrock counts dyes the other way round; 16, undyed, is the same.
        let dye = d.get(m::SHULKER_COLOR).as_byte() as i32;
        variant = Some(if dye < 16 { 15 - dye } else { 16 });
    }
    if d.ty == ty::PUFFERFISH {
        let puff = d.get(m::PUFFERFISH_PUFF_STATE).as_int();
        variant = Some(puff);
        out.put(key::PUFFED_STATE, META_T_BYTE, |b| b.u8(puff as u8));
    }
    if d.ty == ty::TROPICAL_FISH {
        // Geyser: the body shape, the pattern and both colours, in the four bytes Java packs
        // them into.
        let v = d.get(m::TROPICAL_FISH_ID_TYPE_VARIANT).as_int();
        variant = Some((v & 0xFF).min(1));
        out.put(key::MARK_VARIANT, META_T_I32, |b| b.zz32((v >> 8 & 0xFF).min(5)));
        color = Some((v >> 16 & 0xFF) as u8);
        out.put(key::COLOR_TWO, META_T_BYTE, |b| b.u8((v >> 24 & 0xFF) as u8));
    }
    if d.ty == ty::AXOLOTL {
        // BDS numbers the colours its own way: lucy, cyan, gold, wild, blue.
        variant = Some([0, 3, 2, 1, 4][d.get(m::AXOLOTL_VARIANT).as_int().clamp(0, 4) as usize]);
        set(bf::PLAYING_DEAD, d.get(m::AXOLOTL_PLAYING_DEAD).as_bool());
    }
    if d.ty == ty::FROG {
        use crate::game::mob::data::pose;
        // BDS numbers them temperate, cold, warm.
        let name = crate::game::mob::kinds::animal::variant_name("frog_variant", d.get(m::FROG_VARIANT).as_int()).unwrap_or("temperate");
        variant = Some(match (crate::plugin::coats::of("frog_variant", name), name) {
            (Some(own), _) => own.number,
            (_, "cold") => 1,
            (_, "warm") => 2,
            _ => 0,
        });
        let now = d.get(m::ENTITY_POSE).as_int();
        set(bf::CROAKING, now == pose::CROAKING);
        set(bf::JUMP_GOAL, now == pose::LONG_JUMPING);
        // The tongue goes to its target (Geyser).
        set(bf::DIGEST_MOB, now == pose::USING_TONGUE);
        let target = match d.get(m::FROG_TONGUE_TARGET) {
            crate::game::mob::data::Value::OptUint(id) => id.map_or(0, |i| i as i64),
            _ => 0,
        };
        out.put(key::TARGET, META_T_I64, |b| b.zz64(target));
    }
    if d.ty == ty::GOAT {
        variant = Some(d.get(m::GOAT_IS_SCREAMING_GOAT).as_bool() as i32);
        if !is_baby(d) {
            let horns = d.get(m::GOAT_HAS_LEFT_HORN).as_bool() as i32 + d.get(m::GOAT_HAS_RIGHT_HORN).as_bool() as i32;
            out.put(key::GOAT_HORN_COUNT, META_T_I32, |b| b.zz32(horns));
        }
        // Head down for a ram (Geyser), and in the air of a leap.
        set(bf::RAM_ATTACK, d.charge != 0);
        set(bf::JUMP_GOAL, d.get(m::ENTITY_POSE).as_int() == crate::game::mob::data::pose::LONG_JUMPING);
    }
    if d.ty == ty::ARMADILLO {
        // BDS: rolled up it does not turn, and a timer runs while it is not peeking.
        let now = d.get(m::ARMADILLO_ARMADILLO_STATE).as_int();
        set(bf::BODY_ROTATION_BLOCKED, now != 0);
        set(bf::TIMER_1, matches!(now, 1 | 2) && d.charge == 0);
    }
    if d.ty == ty::SNIFFER {
        use crate::game::mob::kinds::sniffer::state;
        // BDS: scenting, getting up and being happy are three timers. Java's sniffing, which
        // Bedrock's sniffers do not do, looks most like scenting.
        let now = d.get(m::SNIFFER_STATE).as_int();
        set(bf::TIMER_1, matches!(now, state::SCENTING | state::SNIFFING));
        set(bf::SEARCHING, now == state::SEARCHING);
        set(bf::DIGGING, now == state::DIGGING);
        set(bf::TIMER_2, now == state::RISING);
        set(bf::TIMER_3, now == state::FEELING_HAPPY);
    }
    if d.ty == ty::TADPOLE {
        set(bf::BABY, true);
    }
    if t.is_a(base::GUARDIAN) {
        // Its beam goes to its target (Geyser, BDS).
        out.put(key::TARGET, META_T_I64, |b| b.zz64(d.get(m::GUARDIAN_ID_ATTACK_TARGET).as_int() as i64));
        set(bf::ELDER, d.ty == ty::ELDER_GUARDIAN);
    }
    if d.ty == ty::ALLAY {
        set(bf::DANCING, d.get(m::ALLAY_DANCING).as_bool());
        // (BDS 1.26.71: what it was given.)
        set(bf::USING_ITEM, d.dressed);
    }
    if d.ty == ty::BAT {
        set(bf::RESTING, d.get(m::BAT_ID_FLAGS).as_byte() & 1 != 0);
    }
    if d.ty == ty::RABBIT {
        // BDS numbers the coats as Java does; it has no killer rabbit, shown white (and by
        // the pack with Java's look, which knows it as bribed, in its own coat). Its
        // JumpDuration goes to 18 with the first hop and stays there.
        let v = d.get(m::RABBIT_TYPE).as_int();
        variant = Some(if v == 99 { 1 } else { v });
        set(bf::BRIBED, v == 99);
        out.put(key::JUMP_DURATION, META_T_BYTE, |b| b.u8(d.charge));
    }
    if d.ty == ty::FOX {
        // As BDS 1.26.71 has them: one that lies in wait is Interested, not Sneaking.
        let f = d.get(m::FOX_FLAGS).as_byte();
        variant = Some(d.get(m::FOX_TYPE).as_int());
        set(bf::SITTING, f & 1 != 0);
        set(bf::INTERESTED, f & 8 != 0);
        set(bf::SLEEPING, f & 32 != 0);
    }
    if d.ty == ty::PANDA {
        // BDS 1.26.71: the look its genes give it, and sitting down and leaning back in
        // steps of 0.15 a tick, with a flag of its own until it sits.
        let f = d.get(m::PANDA_ID_FLAGS).as_byte();
        let gene = |id| d.get(id).as_byte() as i8;
        variant = Some(crate::game::mob::kinds::panda::variant_of(gene(m::PANDA_MAIN_GENE), gene(m::PANDA_HIDDEN_GENE)) as i32);
        set(bf::SNEEZING, f & 2 != 0);
        set(bf::ROLLING, f & 4 != 0);
        let (sits, lies) = (f & 8 != 0, f & 16 != 0);
        set(bf::SITTING, sits && d.recline[0] == 7);
        set(bf::TRANSITION_SITTING, sits && d.recline[0] < 7);
        set(bf::LAYING_DOWN, lies);
        let steps = |now: u8, on: bool| {
            let before = if on { now.saturating_sub(1) } else { (now + 1).min(7) };
            (now as f32 * 0.15, if now == 0 || now == 7 { now as f32 * 0.15 } else { before as f32 * 0.15 })
        };
        let (sit, lie) = (steps(d.recline[0], sits), steps(d.recline[1], lies));
        out.put(key::SITTING_AMOUNT, META_T_F32, |b| b.f32_le(sit.0));
        out.put(key::SITTING_AMOUNT_PREVIOUS, META_T_F32, |b| b.f32_le(sit.1));
        out.put(key::LAYING_AMOUNT, META_T_F32, |b| b.f32_le(lie.0.min(1.0)));
        out.put(key::LAYING_AMOUNT_PREVIOUS, META_T_F32, |b| b.f32_le(lie.1.min(1.0)));
        // Geyser: the eating counter runs while it chews.
        let eating = d.get(m::PANDA_EAT_COUNTER).as_int();
        set(bf::EATING, eating > 0);
        out.put(key::EATING_COUNTER, META_T_I32, |b| b.zz32(eating));
    }
    if d.ty == ty::POLAR_BEAR {
        set(bf::STANDING, d.get(m::POLAR_BEAR_STANDING).as_bool());
    }
    if d.ty == ty::MOOSHROOM {
        variant = Some(d.get(m::MUSHROOM_COW_TYPE).as_int());
    }
    if d.ty == ty::TURTLE {
        set(bf::PREGNANT, d.get(m::TURTLE_HAS_EGG).as_bool());
        set(bf::LAYING_EGG, d.get(m::TURTLE_LAYING_EGG).as_bool());
    }
    if d.ty == ty::PARROT {
        variant = Some(d.get(m::PARROT_VARIANT).as_int());
    }
    if d.ty == ty::CAT {
        // Geyser: lying is RESTING; Bedrock numbers cat variants its own way; wild cats
        // get no collar colour (or they show a red one).
        set(bf::RESTING, d.get(m::CAT_IS_LYING).as_bool());
        let name = crate::game::mob::kinds::animal::variant_name("cat_variant", d.get(m::CAT_VARIANT).as_int()).unwrap_or("black");
        variant = Some(match name {
            "white" => 0,
            "black" => 1,
            "red" => 2,
            "siamese" => 3,
            "british_shorthair" => 4,
            "calico" => 5,
            "persian" => 6,
            "ragdoll" => 7,
            "tabby" => 8,
            "all_black" => 9,
            "jellie" => 10,
            _ => 1,
        });
        variant = crate::plugin::coats::of("cat_variant", name).map(|own| own.number).or(variant);
        if d.get(m::TAMABLE_ANIMAL_FLAGS).as_byte() & 4 != 0 {
            color = Some(d.get(m::CAT_COLLAR_COLOR).as_int() as u8 & 15);
        }
    }
    // Projectiles, as Geyser shows them: crit arrows, spectral arrows (BRIBED picks their
    // texture), tipped arrows by colour, shiny tridents, thrown items at half size, potions
    // by Bedrock potion id.
    let mut custom_display = None;
    let mut aux = None;
    let mut s = scale(d);
    if t.is_a(base::ABSTRACTARROW) {
        set(bf::CRITICAL, d.get(m::ABSTRACT_ARROW_ID_FLAGS).as_byte() & 1 != 0);
        set(bf::BRIBED, d.ty == ty::SPECTRAL_ARROW);
        if d.ty == ty::ARROW {
            custom_display = Some(tipped_arrow_id(d.get(m::ARROW_ID_EFFECT_COLOR).as_int()));
        }
        if d.ty == ty::TRIDENT {
            set(bf::ENCHANTED, d.get(m::THROWN_TRIDENT_ID_FOIL).as_bool());
            // On its way back it passes through everything (`noPhysics`).
            set(bf::RETURN_TRIDENT, d.get(m::ABSTRACT_ARROW_ID_FLAGS).as_byte() & 2 != 0);
        }
    }
    if t.is_a(base::THROWABLEITEMPROJECTILE) {
        s = 0.5;
        if t.is_a(base::ABSTRACTTHROWNPOTION) {
            if let Value::Item(stack) = d.get(m::THROWABLE_ITEM_PROJECTILE_ITEM_STACK) {
                let potion = item::potion_of(stack);
                aux = Some(potion.unwrap_or(0) as i16);
                // Water, mundane, thick and awkward potions don't shine.
                set(bf::ENCHANTED, potion.is_some_and(|p| !matches!(p, 0 | 1 | 3 | 4)));
            }
            set(bf::LINGERING, d.ty == ty::LINGERING_POTION);
        }
    }
    // Area effect clouds, as Geyser shows them: the client's own timer and shrinking are
    // turned off (Java's Float.MIN_VALUE), so the radius and colour come from the Java data.
    let (mut width, mut height) = unscaled_box(d);
    if d.ty == ty::AREA_EFFECT_CLOUD {
        // Crumbs of air: a cloud nobody sees, which data packs use as a mark.
        let unseen = matches!(d.get(m::AREA_EFFECT_CLOUD_PARTICLE), Value::ParticleWith(p) if crate::game::particle::shows_nothing(p));
        let r = if unseen { 0.0 } else { d.get(m::AREA_EFFECT_CLOUD_RADIUS).as_float().clamp(0.5, 32.0) };
        width = 2.0 * r;
        out.put(key::CLOUD_DURATION, META_T_I32, |b| b.zz32(i32::MAX));
        out.put(key::CLOUD_RADIUS, META_T_F32, |b| b.f32_le(r));
        out.put(key::CLOUD_CHANGE_RATE, META_T_F32, |b| b.f32_le(f32::from_bits(1)));
        out.put(key::CLOUD_CHANGE_ON_PICKUP, META_T_F32, |b| b.f32_le(f32::from_bits(1)));
        let particle = match d.get(m::AREA_EFFECT_CLOUD_PARTICLE) {
            Value::Particle(p) => Some((p.ty, crate::game::effect::particle_has_color(p.ty as u16).then_some(p.color))),
            // (Of what else one carries, Bedrock's has room for a colour.)
            Value::ParticleWith(all) => {
                let mut r = crate::net::buf::Reader::new(all);
                r.var().ok().map(|ty| (ty, if cloud_colour(ty) { r.i32_be().ok() } else { None }))
            }
            _ => None,
        };
        if let Some((ty, c)) = particle {
            if let Some(bp) = cloud_particle(ty) {
                out.put(key::CLOUD_PARTICLE, META_T_I32, |b| b.zz32(bp));
            }
            if let Some(c) = c {
                out.put(key::EFFECT_COLOR, META_T_I32, |b| b.zz32(c));
            }
        }
    }
    if let Some(c) = custom_display {
        out.put(key::CUSTOM_DISPLAY, META_T_BYTE, |b| b.u8(c));
    }
    if d.ty == ty::FIREWORK_ROCKET {
        if let Value::Item(rocket) = d.get(m::FIREWORK_ROCKET_ENTITY_ID_FIREWORKS_ITEM) {
            let nbt = item::firework_display(rocket);
            out.put(key::DISPLAY_FIREWORK, META_T_NBT, |b| crate::nbt::write_bedrock_network(&nbt, b));
        }
        // Up, or the way a crossbow or a dispenser shot it, or nowhere behind who glides with it.
        let rides = match d.get(m::FIREWORK_ROCKET_ENTITY_ATTACHED_TO_TARGET) {
            Value::OptUint(on) => *on,
            _ => None,
        };
        let to = if rides.is_some() {
            [0.0; 3]
        } else if d.get(m::FIREWORK_ROCKET_ENTITY_SHOT_AT_ANGLE).as_bool() {
            let [yaw, pitch] = rot.map(f32::to_radians);
            [yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()]
        } else {
            [0.0, 1.0, 0.0]
        };
        out.put(key::FIREWORK_DIRECTION, META_T_VEC3, |b| b.vec3(to[0], to[1], to[2]));
        out.put(key::FIREWORK_RIDES, META_T_I64, |b| b.zz64(rides.map_or(-1, |on| on as i64)));
    }
    if let Some(a) = aux {
        out.put(key::AUX_VALUE_DATA, META_T_I16, |b| b.i16_le(a));
    }
    if d.ty == ty::GHAST {
        // Geyser: the charging ghast.
        let charging = d.get(m::GHAST_IS_CHARGING).as_bool();
        out.put(key::CHARGE_AMOUNT, META_T_BYTE, |b| b.u8(charging as u8));
    }
    if d.ty == ty::CUSHION {
        // BDS 1.26.71: no gravity or collision flags, only the one that leaves getting off
        // the seat to the server.
        flags = flags & !(1 << bf::HAS_COLLISION | 1 << bf::HAS_GRAVITY) | 1 << bf::DOES_SERVER_AUTH_ONLY_DISMOUNT;
    }
    if d.ty == ty::BLOCK_DISPLAY && super::display::form(d, rot[0], rot[1]) == Form::Own {
        // Geyser: Bedrock's own game moves falling blocks, and lets them fall without the
        // gravity flag too. This is what keeps one where the server says it is.
        flags |= 1 << bf::NO_AI;
    }
    if matches!(d.ty, ty::VEX | ty::EVOKER_FANGS | ty::LEASH_KNOT) {
        // BDS 1.26.71: vexes (which fly through blocks), fangs and knots have neither.
        flags &= !(1 << bf::HAS_COLLISION | 1 << bf::HAS_GRAVITY);
    }
    out.put(key::FLAGS, META_T_I64, |b| b.zz64(flags as u64 as i64));
    let two = (flags >> 64) as u64 as i64;
    // A key left out keeps the client's old value: a type whose flags above 63 can all go
    // off again (a skeleton lowering its bow, a piglin done admiring, a camel ready to dash) sends the word anyway.
    if two != 0 || matches!(d.ty, ty::PIGLIN | ty::PILLAGER | ty::RAVAGER | ty::CAMEL | ty::CAMEL_HUSK | ty::NAUTILUS | ty::ZOMBIE_NAUTILUS) || t.is_a(base::ABSTRACTSKELETON) {
        out.put(key::FLAGS_TWO, META_T_I64, |b| b.zz64(two));
    }
    if let Some(c) = color {
        out.put(key::COLOR, META_T_BYTE, |b| b.u8(c));
    }
    out.put(key::NAME, META_T_STRING, |b| b.str(name.as_deref().unwrap_or("")));
    out.put(key::ALWAYS_SHOW_NAME, META_T_BYTE, |b| b.u8(visible as u8));
    out.put(key::AIR, META_T_I16, |b| b.i16_le(air.clamp(-32768, 32767) as i16));
    out.put(key::MAX_AIR, META_T_I16, |b| b.i16_le(if d.ty == ty::DOLPHIN { 4800 } else { 300 }));
    if d.ty == ty::LEASH_KNOT {
        // BDS 1.26.71 gives it a player's size, whatever the knot looks like.
        (width, height) = (0.6, 1.8);
    }
    if let Some(l) = &stand {
        let size = if l.small { 0.5 } else { 1.0 };
        s = if l.text_only { 0.0 } else { size };
        (width, height) = if l.marker { (0.0, 0.0) } else { (t.width * size, t.height * size) };
    }
    // A sleeper lies in its bed, a small box.
    if in_bed(d).is_some() {
        // (BDS 1.26.71 tells a villager's client of no bed: the box and the flag are all.)
        (width, height) = (1.0, 0.3);
    } else if let Some(p) = sleeping_in(d) {
        out.put(key::BED_POSITION, META_T_POS, |b| {
            b.zz32(p[0]);
            b.zz32(p[1]);
            b.zz32(p[2]);
        });
        (width, height) = (0.2, 0.2);
    }
    if let Some((pose, _)) = stand_pose(d) {
        out.put(key::POSE_INDEX, META_T_I32, |b| b.zz32(pose));
    }
    if let Some(l) = &display {
        (s, width, height) = (l.scale, l.width, l.height);
        if let Some(v) = l.variant {
            variant = Some(v);
        }
    }
    if d.ty == ty::MANNEQUIN {
        let (w, h, _) = crate::game::mob::decor::mannequin::size(d.get(m::ENTITY_POSE).as_int());
        (width, height) = (w, h);
        // The line Java shows under its name goes where Bedrock has a player's score.
        let below = match d.get(m::MANNEQUIN_DESCRIPTION) {
            Value::Text(Some(t)) => crate::text::Text((**t).clone()).to_bedrock(),
            _ => String::new(),
        };
        out.put(key::SCORE, META_T_STRING, |b| b.str(&below));
        // A player lies down when it is told to sleep and in which bed (`lie_down`).
        out.put(key::PLAYER_FLAGS, META_T_BYTE, |b| b.u8((asleep(d) as u8) << 1));
    }
    if d.ty == ty::SHULKER {
        // What BDS sends.
        (width, height) = (0.6, 1.8);
    }
    if d.ty == ty::WARDEN {
        // Bedrock's stays as tall while it is half in the ground.
        height = t.height;
    }
    if d.ty == ty::WITHER_SKULL {
        // What BDS sends, 1 for a blue one.
        out.put(key::DISPLAY_BLOCK_STATE, META_T_I32, |b| b.zz32(d.get(m::WITHER_SKULL_DANGEROUS).as_bool() as i32));
        (width, height) = (0.15, 0.15);
    }
    if d.ty == ty::CUSHION {
        // Bedrock numbers the colours the other way round (white 15: Geyser, BDS), and BDS
        // makes the box a hair smaller than Java's.
        variant = Some(15 - (d.get(m::CUSHION_COLOR).as_int() & 15));
        (width, height) = (0.999, 0.249);
    }
    if boat {
        (width, height) = (1.4, 0.455);
    }
    if let Some(v) = variant {
        out.put(key::VARIANT, META_T_I32, |b| b.zz32(v));
    }
    if living {
        s *= d.grown;
    }
    if let Some(shape) = &d.shape {
        // A plugin's own shape is as large as its file says, with the box it is hit in.
        s = shape.size;
        if in_bed(d).is_none() {
            (width, height) = (t.width, t.height);
        }
    }
    if d.ty == ty::FISHING_BOBBER {
        (width, height) = (0.15, 0.15);
    }
    out.put(key::SCALE, META_T_F32, |b| b.f32_le(s));
    out.put(key::WIDTH, META_T_F32, |b| b.f32_le(width));
    out.put(key::HEIGHT, META_T_F32, |b| b.f32_le(height));
    out
}

/// Whether a mannequin lies as if asleep.
fn asleep(d: &Synced) -> bool {
    d.ty == ty::MANNEQUIN && d.get(m::ENTITY_POSE).as_int() == crate::game::mob::data::pose::SLEEPING
}

/// A mannequin posed asleep without a bed lies where it is: that block is its bed then.
fn lie_down(out: &mut Meta, d: &Synced, pos: [f64; 3]) {
    if asleep(d) && sleeping_in(d).is_none() {
        out.put(key::BED_POSITION, META_T_POS, |b| pos.iter().for_each(|v| b.zz32(v.floor() as i32)));
    }
}

/// Animate: a player gets up from its bed.
fn wake_up(id: i32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.u8(3);
    b.uvar64(id as u64);
    b.f32_le(0.0);
    b.bool(false);
    b.u8(0);
    (ANIMATE, b)
}

/// Whether a figure's main hand is its left one. Bedrock's players are all right-handed, so
/// what such a figure holds is shown in the other hand.
fn left_handed(d: &Synced) -> bool {
    d.ty == ty::MANNEQUIN && d.get(m::AVATAR_PLAYER_MAIN_HAND).as_int() == 0
}

/// The bed a living entity sleeps in (Java `SLEEPING_POS` while in the sleeping pose).
fn sleeping_in(d: &Synced) -> Option<[i32; 3]> {
    if !types::get(d.ty).has(types::MobType::LIVING) || d.get(m::ENTITY_POSE).as_int() != crate::game::mob::data::pose::SLEEPING {
        return None;
    }
    match d.get(m::LIVING_ENTITY_SLEEPING_POS) {
        Value::Pos(p) => *p,
        _ => None,
    }
}

/// Where Bedrock has a villager that sleeps, and which way it is turned: a little below the
/// pillow, looking away from it. The client lays it down backwards from there (BDS 1.26.71, for
/// babies as well; script `bedtime` of tools/bedrock_diff). One whose bed is not known to face any way
/// lies on the pillow: it must not pass for a sleeper of another kind, which is told of its bed: the
/// client would keep that bed for as long as it has the villager.
///
/// No client lays down a mob with a shape of a plugin's own: an animation of Flint's does (`plugin::shapes`),
/// from a place that goes by how large it is.
pub(crate) fn in_bed(d: &Synced) -> Option<([f64; 3], f32)> {
    if d.ty != ty::VILLAGER && d.shape.is_none() {
        return None;
    }
    let [x, y, z] = sleeping_in(d)?.map(f64::from);
    let (dx, dz, yaw) = d.bed_facing.and_then(shapes::away_from_pillow).unwrap_or((0.0, 0.0, 0.0));
    let (away, up) = match &d.shape {
        Some(s) => (shapes::middle(s.eyes, s.size) as f64, 0.6875),
        None => (0.62, 0.6),
    };
    Some(([x + 0.5 + dx * away, y + up, z + 0.5 + dz * away], yaw))
}

/// The number of the Bedrock particle a cloud shows for a Java particle. (The kinds are Geyser's
/// particle mappings. The numbers move when Bedrock gets new particles: BDS 1.26.71 has 35 for a
/// lingering potion's.)
fn cloud_particle(java: i32) -> Option<i32> {
    Some(match crate::game::particle::name(java as u16) {
        "entity_effect" | "effect" => 35, // mob_spell_ambient
        "instant_effect" => 36,           // mob_spell_instantaneous
        "dust" | "dust_color_transition" => 33, // falling_dust
        "witch" => 45,                    // witch_spell
        "dragon_breath" => 49,
        "smoke" => 5,
        "large_smoke" => 11,
        "flame" => 8,
        "heart" => 20,
        "portal" => 23,
        "note" => 44,
        "end_rod" => 48,
        "totem_of_undying" => 51,
        _ => return None,
    })
}

/// Whether the first thing one of these carries is its colour.
fn cloud_colour(java: i32) -> bool {
    matches!(crate::game::particle::name(java as u16), "effect" | "instant_effect" | "dust" | "dust_color_transition")
}

/// Geyser's `Potion.toTippedArrowId`: a Java arrow colour to the Bedrock tipped arrow
/// (potion id + 1; 0 for a plain arrow or a colour no potion has).
fn tipped_arrow_id(color: i32) -> u8 {
    if color == -1 {
        return 0;
    }
    const COLORS: [(i32, u8); 22] = [
        (3694022, 0), // water, mundane, thick, awkward
        (12779366, 5),
        (16185078, 7),
        (16646020, 9),
        (16750848, 12),
        (3402751, 14),
        (9154528, 17),
        (9274086, 37),
        (9274854, 39),
        (10017472, 19),
        (16262179, 21),
        (11101546, 23),
        (8889187, 25),
        (13458603, 28),
        (16762624, 31),
        (4738376, 34),
        (5882118, 2),
        (15978425, 40),
        (12438015, 43),
        (7891290, 44),
        (10092451, 45),
        (9214860, 46),
    ];
    let c = color & 0xFF_FFFF;
    COLORS.iter().find(|e| e.0 == c).map_or(0, |e| e.1 + 1)
}

/// AddActor for a mob, followed by what pairing sends (equipment). The caller checks the
/// type has a Bedrock identifier.
/// A shown mob's actor data once more (`SetActorData`).
pub fn actor_data(s: &MobSpawn) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.uvar64(s.id as u64);
    metadata(&s.data, s.id, [s.yaw, s.pitch]).write(&mut b);
    super::properties::write(&mut b, &s.data);
    b.uvar64(0);
    (SET_ACTOR_DATA, b)
}

/// AddActor and what goes with it. `hand`: what holds a display, for a client that has the
/// entity type for it.
pub fn add_actor(s: &MobSpawn, hand: Option<&hand::Told>) -> Vec<(u32, Vec<u8>)> {
    let t = types::get(s.ty);
    let mut b = Vec::with_capacity(256);
    b.zz64(s.id as i64);
    b.uvar64(s.id as u64);
    let model = super::display::model(&s.data);
    // Blue wither skulls are a type of their own on Bedrock.
    let blue = s.ty == ty::WITHER_SKULL && s.data.get(m::WITHER_SKULL_DANGEROUS).as_bool();
    let kind = if blue { "minecraft:wither_skull_dangerous" } else { t.bedrock };
    let shape = s.data.shape.and_then(|x| x.own.shape.as_ref());
    let held = matches!(super::display::form(&s.data, s.yaw, s.pitch), Form::Held | Form::Thing);
    let holder = hand.map_or("minecraft:fox", |h| h.actor());
    let display = if held { Some(holder) } else { super::display::bedrock_type(s.ty) };
    b.str(model.as_ref().map(|(m, _)| m.actor.as_str()).or(shape.map(|x| x.actor.as_str())).or(display).unwrap_or(kind));
    let turn = yaw_offset(s.ty);
    let sleep = in_bed(&s.data);
    let at = shown_pos(s.ty, s.pos);
    let shift = super::display::shift(&s.data, s.yaw, s.pitch);
    let at = sleep.map_or([at[0] + shift[0], at[1] + shift[1] + y_offset(s.ty) + lift(&s.data), at[2] + shift[2]], |o| o.0);
    b.vec3(at[0] as f32, at[1] as f32, at[2] as f32);
    b.vec3(s.vel[0] as f32, s.vel[1] as f32, s.vel[2] as f32);
    // An armor stand has only the one angle, and its head goes with it (BDS 1.26.71); a
    // sleeping villager looks the way its bed lies.
    let (pitch, yaw, head) = if let Some((_, yaw)) = sleep {
        (0.0, yaw, yaw)
    } else if s.ty == ty::ARMOR_STAND {
        (0.0, s.yaw + turn, s.yaw + turn)
    } else if is_boat(s.ty) {
        (s.pitch, s.yaw + turn, 0.0)
    } else if held {
        // (Its animation turns what it holds.)
        (0.0, 0.0, 0.0)
    } else {
        let less = super::display::model_yaw(&s.data, s.yaw);
        let [yaw, pitch] = shown_turn(s);
        (pitch, yaw + turn - less, s.head_yaw + turn - less)
    };
    b.f32_le(pitch);
    b.f32_le(yaw);
    b.f32_le(head);
    b.f32_le(if is_boat(s.ty) { 0.0 } else { yaw }); // body yaw
    if t.has(types::MobType::LIVING) {
        // What a client needs to move a mount it rides (BDS sends every actor's).
        let ridden = ridden_attrs(s.ty, |a| s.attrs.iter().find(|(id, ..)| *id == a).map_or(t.attr(a), |(_, base, mods)| Some(attrs::value_of(a, *base, mods))));
        b.uvar(1 + ridden.len() as u32);
        b.str("minecraft:health");
        b.f32_le(0.0);
        b.f32_le(s.health.max(0.0).ceil());
        b.f32_le(s.max_health);
        for (name, value) in ridden {
            b.str(name);
            b.f32_le(0.0);
            b.f32_le(value);
            b.f32_le(f32::MAX);
        }
    } else {
        b.uvar(0);
    }
    let mut meta = metadata_as(&s.data, s.id, shown_turn(s), hand.is_some());
    if s.ty == ty::FISHING_BOBBER {
        meta.put(key::OWNER, META_T_I64, |b| b.zz64(s.spawn_data as i64));
    }
    meta.write(&mut b);
    // (AddActor: the client draws it from now.)
    match (hand, super::display::model_told(&s.data, s.yaw, crate::plugin::models::wall_ticks())) {
        (Some(hand), _) => hand.write(&mut b, None),
        (_, Some(told)) => told.write(&mut b, None),
        _ => super::properties::write(&mut b, &s.data),
    }
    b.uvar(0); // links: sent on their own (the connection seats passengers it shows)
    b.bool(false); // not riding a block
    let mut out = vec![(ADD_ACTOR, b)];
    let carry = carried(&s.data);
    if carry != 0 || s.equipment.iter().any(|i| !i.is_empty()) {
        out.extend(equipment(s.id, &s.equipment, carry, false));
    }
    out
}

/// A mannequin's body: a player with no name of its own (`bedrock::mannequin`; its skin
/// follows on the player list), with what pairing sends (health, equipment).
pub fn add_mannequin(s: &MobSpawn) -> Vec<(u32, Vec<u8>)> {
    let mut b = Vec::with_capacity(256);
    b.b_uuid(&s.uuid);
    b.str(""); // the name tag is the custom name, in the data
    b.uvar64(s.id as u64);
    b.str(""); // platform chat id
    // AddPlayer takes the feet (BDS too); moves take the eyes (`y_offset`).
    b.vec3(s.pos[0] as f32, s.pos[1] as f32, s.pos[2] as f32);
    b.vec3(s.vel[0] as f32, s.vel[1] as f32, s.vel[2] as f32);
    b.f32_le(s.pitch);
    b.f32_le(s.yaw);
    b.f32_le(s.head_yaw);
    let left = left_handed(&s.data);
    item::write_instance(&mut b, &s.equipment[if left { slot::OFFHAND } else { slot::MAINHAND }], 0);
    b.zz32(0); // survival
    let mut meta = metadata(&s.data, s.id, [s.yaw, s.pitch]);
    lie_down(&mut meta, &s.data, s.pos);
    meta.write(&mut b);
    end_player(&mut b, s.id);
    let mut out = vec![(ADD_PLAYER, b), health_attr(s.id, s.health, s.max_health)];
    if s.equipment.iter().any(|i| !i.is_empty()) {
        out.extend(equipment(s.id, &s.equipment, 0, left));
    }
    out
}

/// What an AddPlayer packet ends with, for a figure that nobody plays.
fn end_player(b: &mut Vec<u8>, id: i32) {
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    // Ability data, as for a player (Geyser: only for viewing permissions).
    b.i64_le(id as i64);
    b.u8(1); // player permissions: member
    b.u8(0); // command permissions: normal
    b.uvar(1);
    b.u16_le(1); // base layer
    b.u32_le(ABILITY_ALL);
    b.u32_le(ABILITY_SURVIVAL);
    b.f32_le(0.05);
    b.f32_le(1.0);
    b.f32_le(0.1);
    b.uvar(0); // links: sent on their own
    b.bool(false); // not riding a block
    b.str(""); // device id
    b.i32_le(-1); // platform
}

/// Who stands in for a head (`bedrock::heads`), not to be seen before the skin is there (`show_head`).
pub fn add_head(uuid: &uuid::Uuid, id: i32, pos: [f32; 3], yaw: f32) -> (u32, Vec<u8>) {
    let mut b = Vec::with_capacity(160);
    b.b_uuid(uuid);
    b.str(""); // no name
    b.uvar64(id as u64);
    b.str(""); // platform chat id
    b.vec3(pos[0], pos[1], pos[2]);
    b.vec3(0.0, 0.0, 0.0);
    b.f32_le(0.0); // pitch
    b.f32_le(yaw);
    b.f32_le(yaw); // head yaw
    item::write_instance(&mut b, &ItemStack::EMPTY, 0);
    b.zz32(0); // survival
    let mut meta = Meta::default();
    head_flags(&mut meta, true);
    meta.put(key::NAME, META_T_STRING, |b| b.str(""));
    // A little larger than the head below it; and a click or a stroke goes past it, to the block.
    meta.put(key::SCALE, META_T_F32, |b| b.f32_le(super::heads::SCALE));
    meta.put(key::WIDTH, META_T_F32, |b| b.f32_le(0.001));
    meta.put(key::HEIGHT, META_T_F32, |b| b.f32_le(0.001));
    meta.write(&mut b);
    end_player(&mut b, id);
    (ADD_PLAYER, b)
}

fn head_flags(meta: &mut Meta, hidden: bool) {
    let flags: u64 = u64::from(hidden) << bf::INVISIBLE | 1 << bf::SILENT | 1 << bf::FIRE_IMMUNE;
    meta.put(key::FLAGS, META_T_I64, |b| b.zz64(flags as i64));
}

/// The skin of who stands in for a head is there: now they can be seen.
pub fn show_head(id: i32) -> (u32, Vec<u8>) {
    let mut b = Vec::with_capacity(16);
    b.uvar64(id as u64);
    let mut meta = Meta::default();
    head_flags(&mut meta, false);
    meta.write(&mut b);
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    b.uvar64(0);
    (SET_ACTOR_DATA, b)
}

/// A parrot on a player's shoulder as Mojang's server shows it: a parrot actor sitting left or
/// right on the player. Returns the
/// AddActor and the SetEntityLink that seats it; clients need a moment between the two when
/// the player is new to them.
pub fn shoulder_parrot(actor: i32, player: i32, variant: u8, left: bool, pos: [f32; 3]) -> (Vec<u8>, Vec<u8>) {
    let mut data = crate::game::mob::data::Data::new(ty::PARROT);
    data.set_int(m::PARROT_VARIANT, variant as i32);
    let mut meta = metadata(&data.snapshot(), actor, [0.0; 2]);
    let side = if left { 0.4 } else { -0.4 };
    meta.put(key::SEAT_OFFSET, META_T_VEC3, |b| b.vec3(side, -0.2, -0.1));
    meta.put(key::SEAT_LOCK_RIDER_ROTATION, META_T_BYTE, |b| b.u8(1));
    let mut b = Vec::with_capacity(160);
    b.zz64(actor as i64);
    b.uvar64(actor as u64);
    b.str(types::get(ty::PARROT).bedrock);
    b.vec3(pos[0], pos[1], pos[2]);
    b.vec3(0.0, 0.0, 0.0);
    for _ in 0..4 {
        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
    }
    b.uvar(1);
    b.str("minecraft:health");
    b.f32_le(0.0);
    b.f32_le(6.0);
    b.f32_le(6.0);
    meta.write(&mut b);
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    b.uvar(0); // links (sent on their own)
    b.bool(false); // not riding a block
    let mut link = Vec::with_capacity(24);
    link.zz64(player as i64);
    link.zz64(actor as i64);
    link.u8(if left { 1 } else { 2 }); // rider / passenger
    link.bool(false); // immediate
    link.bool(true); // rider initiated
    link.f32_le(0.0); // vehicle angular velocity
    (b, link)
}

/// Where a plugin's model on a player's body sits on them, and how it stands there: turned to have its
/// north ahead, and tipped as far as the body leans. (It is tipped before it is turned, so what does
/// not stand straight or backwards leans a little less than the body.)
fn on_body(on: &OnBody, m: &crate::game::on_body::Model, skin: usize) -> ([f32; 3], crate::plugin::models::Told) {
    use crate::plugin::models::{Look, Told};
    // A player's origin is at the eyes, and a model's in the middle of its underside.
    const EYES: f64 = 1.62;
    let [x, y, z] = on.middle(m);
    let seat = [x, y - 0.5 * on.scale(m) as f64 - EYES, z].map(|v| v as f32);
    let leans = on.held.lean() as f32 * m.pose[1].to_radians().cos();
    let look = Look { model: String::new(), pose: [m.pose[0] + leans, m.pose[1] + 180.0], axis: 1, spin: 0.0 };
    (seat, Told::new(skin, &look, 0.0, [0.0; 3], 0))
}

/// One of them as an actor of its own, and the link that has the player carry it as they do a
/// parrot (`shoulder_parrot`): it turns with them.
pub fn add_on_body(player: i32, on: &OnBody, m: &crate::game::on_body::Model, model: &crate::plugin::models::Model, pos: [f32; 3], hidden: bool) -> (Vec<u8>, Vec<u8>) {
    let (seat, told) = on_body(on, m, model.skin);
    let mut meta = metadata(&crate::game::mob::data::Data::new(ty::ITEM_DISPLAY).snapshot(), m.id, [0.0; 2]);
    const OWN: [u32; 3] = [key::SCALE, key::WIDTH, key::HEIGHT];
    meta.entries.retain(|e| !OWN.contains(&e.0));
    meta.put(key::SCALE, META_T_F32, |b| b.f32_le(if hidden { 0.0 } else { on.scale(m) }));
    meta.put(key::WIDTH, META_T_F32, |b| b.f32_le(0.0));
    meta.put(key::HEIGHT, META_T_F32, |b| b.f32_le(0.0));
    meta.put(key::SEAT_OFFSET, META_T_VEC3, |b| b.vec3(seat[0], seat[1], seat[2]));
    meta.put(key::SEAT_LOCK_RIDER_ROTATION, META_T_BYTE, |b| b.u8(1));
    let mut b = Vec::with_capacity(160);
    b.zz64(m.id as i64);
    b.uvar64(m.id as u64);
    b.str(&model.actor);
    b.vec3(pos[0], pos[1], pos[2]);
    b.vec3(0.0, 0.0, 0.0);
    for _ in 0..4 {
        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
    }
    b.uvar(0); // attributes
    meta.write(&mut b);
    told.write(&mut b, None);
    b.uvar(0); // links (sent on their own)
    b.bool(false); // not riding a block
    (b, link(player, m.id, 2))
}

/// SetActorData for one that lies another way than before.
pub fn on_body_moves(on: &OnBody, m: &crate::game::on_body::Model, model: &crate::plugin::models::Model, hidden: bool) -> Vec<u8> {
    let (seat, told) = on_body(on, m, model.skin);
    let mut meta = Meta { entries: Vec::new(), values: Vec::new() };
    meta.put(key::SCALE, META_T_F32, |b| b.f32_le(if hidden { 0.0 } else { on.scale(m) }));
    meta.put(key::SEAT_OFFSET, META_T_VEC3, |b| b.vec3(seat[0], seat[1], seat[2]));
    let mut b = Vec::with_capacity(96);
    b.uvar64(m.id as u64);
    meta.write(&mut b);
    told.write(&mut b, None);
    b.uvar64(0); // tick
    b
}

/// The villager a trade screen with nobody behind it opens on (Bedrock's needs an actor), too
/// small to see and below the player, whose passenger it is so that it stays near. Geyser does
/// the same. Returns the AddActor and the SetActorLink.
pub fn shopkeeper(actor: i32, player: i32, pos: [f32; 3]) -> (Vec<u8>, Vec<u8>) {
    companion(ty::VILLAGER, actor, player, pos, |_| {})
}

/// The same for a chest screen of somebody who is on the move: a cart with a chest of so many slots
/// that is called so.
pub fn chest_along(actor: i32, player: i32, pos: [f32; 3], slots: i32, name: &str) -> (Vec<u8>, Vec<u8>) {
    companion(ty::CHEST_MINECART, actor, player, pos, |meta| {
        meta.entries.retain(|e| ![key::CONTAINER_SIZE, key::NAME].contains(&e.0));
        meta.put(key::CONTAINER_SIZE, META_T_I32, |b| b.zz32(slots));
        meta.put(key::NAME, META_T_STRING, |b| b.str(name));
    })
}

fn companion(kind: u16, actor: i32, player: i32, pos: [f32; 3], also: impl FnOnce(&mut Meta)) -> (Vec<u8>, Vec<u8>) {
    let mut meta = metadata(&crate::game::mob::data::Data::new(kind).snapshot(), actor, [0.0; 2]);
    also(&mut meta);
    const NONE: [u32; 3] = [key::SCALE, key::WIDTH, key::HEIGHT];
    meta.entries.retain(|e| !NONE.contains(&e.0));
    for k in NONE {
        meta.put(k, META_T_F32, |b| b.f32_le(0.0));
    }
    let mut b = Vec::with_capacity(160);
    b.zz64(actor as i64);
    b.uvar64(actor as u64);
    b.str(types::get(kind).bedrock);
    b.vec3(pos[0], pos[1] - 3.0, pos[2]);
    b.vec3(0.0, 0.0, 0.0);
    for _ in 0..4 {
        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
    }
    b.uvar(0); // attributes
    meta.write(&mut b);
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    b.uvar(0); // links (sent on their own)
    b.bool(false); // not riding a block
    (b, link(player, actor, 2))
}

/// SetActorLink: `rider` gets on `vehicle` (`kind` 1 as the one in control, 2 as a passenger)
/// or off (`kind` 0).
pub fn link(vehicle: i32, rider: i32, kind: u8) -> Vec<u8> {
    let mut b = Vec::with_capacity(24);
    b.zz64(vehicle as i64);
    b.zz64(rider as i64);
    b.u8(kind);
    b.bool(false); // immediate
    b.bool(true); // rider initiated (BDS says so of every link)
    b.f32_le(0.0); // vehicle angular velocity
    b
}

/// Whether plugins sit players on it (a display or an interaction), which Java's players leave by
/// sneaking alone.
pub fn is_plugin_seat(vehicle: u16) -> bool {
    super::display::bedrock_type(vehicle).is_some()
}

/// SetActorData for who sits down on a plugin's seat: getting off is for the server to say, as on
/// Mojang's cushions and happy ghasts (BDS 1.26.71). Without it the jump key takes them off, on
/// the client's own word.
pub fn server_says_off(id: i32, shown: &Shown) -> Vec<u8> {
    let mut two = 1i64 << (bf::DOES_SERVER_AUTH_ONLY_DISMOUNT - 64);
    if shown.display.as_ref().is_some_and(|d| tall(d) > 0.0) {
        two |= 1 << (bf::COLLIDABLE - 64);
    }
    let mut meta = Meta::default();
    meta.put(key::FLAGS_TWO, META_T_I64, |b| b.zz64(two));
    let mut b = Vec::with_capacity(20);
    b.uvar64(actor(id, shown) as u64);
    meta.write(&mut b);
    b.uvar(0);
    b.uvar(0);
    b.uvar64(0);
    b
}

/// Whether a rider sees the hearts of what they ride: only of what is alive, which displays, boats,
/// minecarts and armor stands are not.
pub fn has_hearts(vehicle: u16) -> bool {
    vehicle != ty::ARMOR_STAND && types::get(vehicle).has(types::MobType::LIVING)
}

/// How far off the camera is behind a rider's back, and how softly it follows (0: as usual).
fn seat_camera(vehicle: u16) -> (f32, f32) {
    match vehicle {
        ty::HAPPY_GHAST => (8.0, 6.0),
        ty::NAUTILUS | ty::ZOMBIE_NAUTILUS => (7.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// SetActorData with only the seat offset of a rider (where on its vehicle it sits, in the
/// vehicle's frame); other metadata keys keep their values.
///
/// In a boat the rider's head turns at most a quarter turn from the bow (Geyser's
/// `updateRiderRotationLock`); the seat's own quarter turn undoes the boat's. Elsewhere the
/// angles are the ones BDS 1.26.71 sends, without the switches that use them.
///
/// Only what is new since the seat this rider had last (`sent`) is sent, if anything is.
pub fn seat_data(id: i32, seat: [f32; 3], vehicle: u16, sent: &mut Sent) -> Option<Vec<u8>> {
    let boat = vehicle != u16::MAX && is_boat(vehicle);
    let camera = seat_camera(vehicle);
    let mut meta = seat_meta(seat, boat, if boat { 90.0 } else { 181.0 }, if boat || vehicle == ty::CUSHION { -90.0 } else { 0.0 }, camera);
    meta.only_new(sent);
    if meta.entries.is_empty() {
        return None;
    }
    // How softly the camera follows goes with how far off it is, even when that is as usual.
    if camera.0 > 0.0 && meta.entries.iter().any(|e| e.0 == key::SEAT_CAMERA_RADIUS) && !meta.entries.iter().any(|e| e.0 == key::SEAT_CAMERA_SMOOTHING) {
        meta.put(key::SEAT_CAMERA_SMOOTHING, META_T_F32, |b| b.f32_le(camera.1));
    }
    let mut b = Vec::with_capacity(32);
    b.uvar64(id as u64);
    meta.write(&mut b);
    b.uvar(0);
    b.uvar(0);
    b.uvar64(0);
    Some(b)
}

/// What a client takes an actor that never sat on anything to have.
pub fn no_seat() -> Sent {
    seat_meta([0.0; 3], false, 0.0, 0.0, (0.0, 0.0)).prints()
}

fn seat_meta(seat: [f32; 3], lock: bool, lock_degrees: f32, turn: f32, camera: (f32, f32)) -> Meta {
    let mut meta = Meta::default();
    meta.put(key::SEAT_OFFSET, META_T_VEC3, |b| b.vec3(seat[0], seat[1], seat[2]));
    meta.put(key::SEAT_LOCK_RIDER_ROTATION, META_T_BYTE, |b| b.u8(lock as u8));
    meta.put(key::SEAT_LOCK_RIDER_ROTATION_DEGREES, META_T_F32, |b| b.f32_le(lock_degrees));
    meta.put(key::SEAT_ROTATION, META_T_BYTE, |b| b.u8(lock as u8));
    meta.put(key::SEAT_ROTATION_OFFSET, META_T_F32, |b| b.f32_le(turn));
    meta.put(key::SEAT_CAMERA_RADIUS, META_T_F32, |b| b.f32_le(camera.0));
    meta.put(key::SEAT_CAMERA_SMOOTHING, META_T_F32, |b| b.f32_le(camera.1));
    meta
}

/// Geyser's dragon parts: invisible armour stands as big as each part's hit box, so Bedrock
/// players hit the dragon where Java players do. They take the ids Java clients give the
/// parts (the dragon's own id plus 1 to 8).
pub fn dragon_parts(id: i32, pos: [f64; 3]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    for (i, (w, h)) in crate::game::mob::dragon::part::SIZES.iter().enumerate() {
        let pid = id + 1 + i as i32;
        let mut b = Vec::with_capacity(96);
        b.zz64(pid as i64);
        b.uvar64(pid as u64);
        b.str("minecraft:armor_stand");
        b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
        b.vec3(0.0, 0.0, 0.0);
        for _ in 0..4 {
            b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
        }
        b.uvar(0); // attributes
        let mut meta = Meta::default();
        let flags: u64 = 1 << bf::INVISIBLE | 1 << bf::SILENT | 1 << bf::FIRE_IMMUNE | 1 << bf::HAS_COLLISION;
        meta.put(key::FLAGS, META_T_I64, |b| b.zz64(flags as i64));
        meta.put(key::NAME, META_T_STRING, |b| b.str(""));
        meta.put(key::SCALE, META_T_F32, |b| b.f32_le(1.0));
        meta.put(key::WIDTH, META_T_F32, |b| b.f32_le(*w));
        meta.put(key::HEIGHT, META_T_F32, |b| b.f32_le(*h));
        meta.write(&mut b);
        b.uvar(0); // int properties
        b.uvar(0); // float properties
        b.uvar(0); // links
        b.bool(false); // not riding a block
        out.push((ADD_ACTOR, b));
    }
    out
}

/// An actor of the kind `kind` that is nothing but something to look at: nobody can hit it and
/// it is in nobody's way. `pos` is the middle of its foot.
pub fn picture(id: i32, kind: &str, pos: [f32; 3], yaw: f32) -> (u32, Vec<u8>) {
    let mut b = Vec::with_capacity(96);
    b.zz64(id as i64);
    b.uvar64(id as u64);
    b.str(kind);
    b.vec3(pos[0], pos[1], pos[2]);
    b.vec3(0.0, 0.0, 0.0);
    for angle in [0.0, yaw, yaw, yaw] {
        b.f32_le(angle); // pitch, yaw, head yaw, body yaw
    }
    b.uvar(0); // attributes
    let mut meta = Meta::default();
    meta.put(key::FLAGS, META_T_I64, |b| b.zz64(1 << bf::SILENT | 1 << bf::FIRE_IMMUNE));
    meta.put(key::NAME, META_T_STRING, |b| b.str(""));
    meta.put(key::SCALE, META_T_F32, |b| b.f32_le(1.0));
    meta.put(key::WIDTH, META_T_F32, |b| b.f32_le(0.0));
    meta.put(key::HEIGHT, META_T_F32, |b| b.f32_le(0.0));
    meta.write(&mut b);
    b.uvar(0); // int properties
    b.uvar(0); // float properties
    b.uvar(0); // links
    b.bool(false); // not riding a block
    (ADD_ACTOR, b)
}

/// Moves for a dragon's parts (bottom centres of their boxes).
pub fn dragon_part_moves(id: i32, parts: &[[f32; 3]; 8]) -> Vec<(u32, Vec<u8>)> {
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mut b = Vec::with_capacity(24);
            b.uvar64((id + 1 + i as i32) as u64);
            b.u8(0);
            b.vec3(p[0], p[1], p[2]);
            b.u8(0);
            b.u8(0);
            b.u8(0);
            (MOVE_ACTOR_ABSOLUTE, b)
        })
        .collect()
}

/// MobEquipment (hands) and MobArmourEquipment for a mob's equipment (`carry`: an
/// enderman's block, held in the main hand; `left`: `left_handed`).
fn equipment(id: i32, eq: &[ItemStack; slot::COUNT], carry: u16, left: bool) -> Vec<(u32, Vec<u8>)> {
    let mut out = vec![hand(id, eq, carry, slot::MAINHAND, left), hand(id, eq, carry, slot::OFFHAND, left)];
    out.push(armour(id, eq));
    out
}

/// MobEquipment for one hand.
fn hand(id: i32, eq: &[ItemStack; slot::COUNT], carry: u16, which: usize, left: bool) -> (u32, Vec<u8>) {
    // (Only sulfur cubes have a block for body armour: BDS shows it in the main hand.)
    let held = if which != slot::MAINHAND {
        eq[which].clone()
    } else if carry != 0 {
        block_item(carry)
    } else if eq[which].is_empty() && sulfur_cube::swallowable(eq[slot::BODY].id) {
        eq[slot::BODY].clone()
    } else {
        eq[which].clone()
    };
    let mut b = Vec::new();
    b.uvar64(id as u64);
    item::write_instance(&mut b, &held, 0);
    b.u8(0);
    b.u8(0);
    b.u8(if (which == slot::MAINHAND) != left { 0 } else { 119 });
    (MOB_EQUIPMENT, b)
}

/// MobArmourEquipment: head, chest, legs, feet and body.
fn armour(id: i32, eq: &[ItemStack; slot::COUNT]) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.uvar64(id as u64);
    for s in [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET, slot::BODY] {
        let shown = if s == slot::BODY && sulfur_cube::swallowable(eq[s].id) { &ItemStack::EMPTY } else { &eq[s] };
        item::write_instance(&mut b, shown, 0);
    }
    (MOB_ARMOUR_EQUIPMENT, b)
}

/// A full move (MoveActorAbsolute) to where the client should now show the mob.
/// The pitch to show: a squid's body tilt (which Java clients work out themselves) in place
/// of its own.
fn shown_pitch(d: &Synced, pitch: f32) -> f32 {
    if types::get(d.ty).is_a(base::SQUID) { d.tilt as f32 * 4.0 } else { pitch }
}

fn move_absolute(id: i32, s: &Shown, teleport: bool) -> (u32, Vec<u8>) {
    let turn = yaw_offset(s.ty);
    let at = s.sleep.map_or([s.pos[0] + s.shift[0], s.pos[1] + s.shift[1] + y_offset(s.ty) + s.lift, s.pos[2] + s.shift[2]], |o| o.0);
    let turned = if let Some((_, yaw)) = s.sleep {
        (0.0, yaw, yaw)
    } else if s.ty == ty::ARMOR_STAND {
        (0.0, s.yaw + turn, s.yaw + turn)
    } else if s.held.is_some() || s.hand.is_some() {
        (0.0, 0.0, 0.0)
    } else {
        let less = s.display.as_deref().map_or(0.0, |d| super::display::model_yaw(d, s.yaw));
        (s.pitch, s.yaw + turn - less, s.head_yaw + turn - less)
    };
    let mut b = Vec::with_capacity(24);
    put_place(&mut b, id, s.on_ground, teleport, at, turned);
    (MOVE_ACTOR_ABSOLUTE, b)
}

/// MoveActorAbsolute: `turned` is pitch, yaw and head yaw.
fn put_place(b: &mut Vec<u8>, id: i32, on_ground: bool, teleport: bool, at: [f64; 3], turned: (f32, f32, f32)) {
    b.uvar64(id as u64);
    b.u8(on_ground as u8 | if teleport { 2 } else { 0 });
    b.vec3(at[0] as f32, at[1] as f32, at[2] as f32);
    b.u8(byte_angle(turned.0));
    b.u8(byte_angle(turned.1));
    b.u8(byte_angle(turned.2));
}

/// MoveActorDelta, as Mojang's own server moves everything but players: what is new of where one
/// that is shown as it stands (`Shown::follow`) is. It gets there within `ticks`, or `at_once`.
pub fn put_move(b: &mut Vec<u8>, id: i32, at: &Stance, head_yaw: f32, news: News, at_once: bool, ticks: u16) {
    let (p, turn) = (shown_pos(at.ty, at.pos), yaw_offset(at.ty));
    let to = [p[0], p[1] + y_offset(at.ty), p[2]].map(|c| c as f32);
    put_delta(b, id, to, [at.pitch, at.yaw + turn, head_yaw + turn].map(byte_angle), news, at.on_ground, at_once, ticks);
}

/// The same for anything: where it is, its pitch, yaw and head's yaw.
#[allow(clippy::too_many_arguments)]
pub fn put_delta(b: &mut Vec<u8>, id: i32, to: [f32; 3], turns: [u8; 3], news: News, on_ground: bool, at_once: bool, ticks: u16) {
    b.uvar64(id as u64);
    for (k, c) in to.into_iter().enumerate() {
        b.bool(news & 1 << k != 0);
        if news & 1 << k != 0 {
            b.f32_le(c);
        }
    }
    for (k, a) in turns.into_iter().enumerate() {
        b.bool(news & 8 << k != 0);
        if news & 8 << k != 0 {
            b.u8(a);
        }
    }
    b.bool(on_ground);
    b.bool(at_once);
    b.bool(false); // also what the player moves
    b.bool(false); // end what it is doing first
    b.uvar64(if at_once { 0 } else { ticks as u64 });
}

/// The ticks clients are to take for a move: those until the next one. (Shots are told of every tick,
/// `MobUpdate::Flight`.)
pub fn glide(ty: u16, path: &Path) -> u16 {
    if !told_often(ty) {
        1
    } else if path.is_plain() {
        types::get(ty).interval as u16
    } else {
        path.ticks
    }
}

/// Things whose moves are not told as they are: a stand turns by its one angle, a squid by how
/// far it leans, a display by its transformation, and what looks like a player is one here.
pub fn own_way(kind: u16) -> bool {
    matches!(kind, ty::ARMOR_STAND | ty::MANNEQUIN | ty::PLAYER) || types::get(kind).is_a(base::SQUID) || types::get(kind).is_a(base::DISPLAY)
}

/// Whether clients are told where such a thing is so often that they need not know how fast it goes.
/// Mojang's server never says it of anything but players.
pub fn told_often(ty: u16) -> bool {
    types::get(ty).interval <= 3
}


/// Put a shown mob on its seat on something that carries nobody here.
pub fn seated(id: i32, shown: &mut Shown, pos: [f64; 3]) -> Option<(u32, Vec<u8>)> {
    shown.pos = shown_pos(shown.ty, pos);
    shown.still.is_none().then(|| move_absolute(id, shown, false))
}

/// Put a shown mob where the server has it, at once (a refused vehicle move).
pub fn teleport(id: i32, shown: &mut Shown, pos: [f64; 3], yaw: f32, pitch: f32) -> (u32, Vec<u8>) {
    shown.pos = pos;
    shown.yaw = yaw;
    shown.head_yaw = yaw;
    shown.pitch = pitch;
    move_absolute(id, shown, true)
}

/// SetActorData with only a boat's rowing times.
pub fn row_times(id: i32, shown: &Shown) -> Vec<u8> {
    let mut meta = Meta::default();
    if shown.paddles[0] {
        meta.put(key::ROW_TIME_LEFT, META_T_F32, |b| b.f32_le(shown.row_time[0]));
    }
    if shown.paddles[1] {
        meta.put(key::ROW_TIME_RIGHT, META_T_F32, |b| b.f32_le(shown.row_time[1]));
    }
    let mut b = Vec::with_capacity(32);
    b.uvar64(id as u64);
    meta.write(&mut b);
    b.uvar(0);
    b.uvar(0);
    b.uvar64(0);
    b
}

fn byte_angle(deg: f32) -> u8 {
    (deg.rem_euclid(360.0) / (360.0 / 256.0)) as u8
}

/// The Bedrock packets for one tracked change. `shown` is the client's picture of the mob,
/// kept up to date here.
pub fn update(u: &MobUpdate, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    let was = shown.pos;
    if shown.display.as_ref().is_none_or(|d| d.piece.is_some()) {
        if under::update(u, shown, out) {
            return;
        }
        update_actor(u, shown, out);
    } else {
        update_display(u, shown, out);
    }
    match u {
        MobUpdate::Data { id, data, .. } => {
            if let Some((_, head)) = stand_pose(data) {
                let stand = super::stand::Held::of(data);
                if shown.any_pose && stand != shown.stand {
                    out.extend(stand.as_ref().map(|s| s.play(*id)));
                } else if !shown.any_pose && head != shown.head {
                    out.extend(super::held::turn_head(*id, head));
                }
                (shown.stand, shown.head) = (stand, head);
            }
            let tag = super::display::name_tag(data, shown.form);
            if tag != shown.tag {
                if shown.tag.is_some() {
                    out.push(remove(tag_actor(*id)));
                }
                shown.tag = tag;
                out.extend(add_tag(*id, shown));
            }
        }
        _ if shown.tag.is_some() && shown.pos != was => out.extend(move_tag(u.id(), shown)),
        _ => {}
    }
}

/// The actor that shows the name over entity `id`.
pub fn tag_actor(id: i32) -> i32 {
    id ^ 0x4000_0000
}

/// The actor of the chest that goes along with a player (`chest_along`).
pub fn menu_actor(player: i32) -> i32 {
    tag_actor(player) ^ SECOND
}

pub fn remove(id: i32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.zz64(id as i64);
    (REMOVE_ACTOR, b)
}

/// An armor stand at no size that shows a name (`Shown.tag`).
fn add_tag(id: i32, shown: &Shown) -> Option<(u32, Vec<u8>)> {
    let (name, up) = shown.tag.as_ref()?;
    let mut data = Synced::new(ty::ARMOR_STAND);
    data.vals[m::ENTITY_SHARED_FLAGS as usize] = Value::Byte(flag::INVISIBLE);
    data.vals[m::ENTITY_NO_GRAVITY as usize] = Value::Bool(true);
    data.vals[m::ENTITY_CUSTOM_NAME as usize] = Value::Text(Some(name.clone()));
    data.vals[m::ENTITY_CUSTOM_NAME_VISIBLE as usize] = Value::Bool(true);
    data.vals[m::ARMOR_STAND_CLIENT_FLAGS as usize] = Value::Byte(16);
    let p = shown.pos;
    add_actor(&spawned(tag_actor(id), data.into(), [p[0], p[1] + up, p[2]], [0.0; 2]), None).into_iter().next()
}

fn move_tag(id: i32, shown: &Shown) -> Option<(u32, Vec<u8>)> {
    let (_, up) = shown.tag.as_ref()?;
    let mut b = Vec::with_capacity(24);
    b.uvar64(tag_actor(id) as u64);
    b.u8(0);
    b.vec3(shown.pos[0] as f32, (shown.pos[1] + up) as f32, shown.pos[2] as f32);
    b.extend([0; 3]);
    Some((MOVE_ACTOR_ABSOLUTE, b))
}

/// An entity as `add_actor` wants it, with nothing but its data and place.
fn spawned(id: i32, data: std::sync::Arc<Synced>, pos: [f64; 3], [yaw, pitch]: [f32; 2]) -> MobSpawn {
    MobSpawn {
        id,
        uuid: uuid::Uuid::nil(),
        ty: data.ty,
        pos,
        vel: [0.0; 3],
        told_vel: [0.0; 3],
        yaw,
        pitch,
        head_yaw: yaw,
        body_yaw: yaw,
        on_ground: false,
        data,
        attrs: Vec::new(),
        equipment: Box::new([ItemStack::EMPTY; slot::COUNT]),
        vehicle: None,
        passengers: Vec::new(),
        seats: Vec::new(),
        vehicle_passengers: Default::default(),
        vehicle_seats: Default::default(),
        health: 0.0,
        max_health: 0.0,
        baby: false,
        spawn_data: 0,
        leash: None,
        instead: None,
    }
}

/// A copy of a hidden illusioner (`conn::mirrors`), `off` from it, for all to see: without a
/// box, so that nobody hits it, and without the swirls, which are around the real one.
pub fn copy(id: i32, real: &Shown, data: &std::sync::Arc<Synced>, [health, max_health]: [f32; 2], off: [f64; 3]) -> (Shown, Vec<(u32, Vec<u8>)>) {
    let mut s = spawned(id, copied(data), std::array::from_fn(|k| real.pos[k] + off[k]), [real.yaw, real.pitch]);
    (s.head_yaw, s.on_ground, s.equipment) = (real.head_yaw, real.on_ground, real.eq.clone());
    (s.health, s.max_health) = (health, max_health);
    let mut out = add_actor(&s, None);
    let mut meta = Meta::default();
    meta.put(key::WIDTH, META_T_F32, |b| b.f32_le(0.0));
    meta.put(key::HEIGHT, META_T_F32, |b| b.f32_le(0.0));
    let mut b = Vec::with_capacity(24);
    b.uvar64(id as u64);
    meta.write(&mut b);
    b.uvar(0);
    b.uvar(0);
    b.uvar64(0);
    out.push((SET_ACTOR_DATA, b));
    (Shown::of(&s, false), out)
}

fn copied(data: &Synced) -> std::sync::Arc<Synced> {
    let mut data = data.clone();
    data.swirls = 0;
    let flags = data.get(m::ENTITY_SHARED_FLAGS).as_byte() & !flag::INVISIBLE;
    data.vals[m::ENTITY_SHARED_FLAGS as usize] = Value::Byte(flags);
    data.into()
}

/// What a copy does along with the real one.
pub fn for_copy(u: &MobUpdate, id: i32) -> Option<MobUpdate> {
    let mut u = u.clone();
    match &mut u {
        MobUpdate::Data { id: i, data, .. } => (*i, *data) = (id, copied(data)),
        MobUpdate::Damage { id: i, .. } | MobUpdate::Equipment { id: i, .. } | MobUpdate::Event { id: i, .. } | MobUpdate::Swing { id: i, .. } => *i = id,
        _ => return None,
    }
    Some(u)
}

/// Nothing in its hands or on its body, though it has something; and what it really has.
pub fn empty_hands(id: i32) -> Vec<(u32, Vec<u8>)> {
    equipment(id, &std::array::from_fn(|_| ItemStack::EMPTY), 0, false)
}

pub fn in_hands_again(id: i32, shown: &Shown) -> Vec<(u32, Vec<u8>)> {
    equipment(id, &shown.eq, shown.carry, shown.left)
}

/// What a client gets with an actor that was just added, besides its equipment: a display's
/// text or the item that is held up for it, the turn of an armor stand's head, and the name shown by
/// an actor of its own.
pub fn dress(id: i32, data: &Synced, shown: &Shown) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if data.ty == ty::TEXT_DISPLAY {
        out.push((super::display::PRIMITIVE_SHAPES, super::display::text_shape(id, data, shown.yaw, shown.pitch, shown.dim)));
    }
    if let Some(told) = &shown.held {
        out.push(hold(id, &told.item));
        out.extend(told.play(id));
    }
    if let Some(item) = shown.hand.as_ref().and_then(|h| h.holds()) {
        out.push(hold(id, item));
    }
    if let Some(stand) = shown.stand.as_ref().filter(|_| shown.any_pose) {
        out.push(stand.play(id));
    } else if shown.head != [0.0; 3] {
        out.extend(super::held::turn_head(id, shown.head));
    }
    out.extend(add_tag(id, shown));
    out
}

/// MobEquipment: an item in a fox's mouth or in a hand.
fn hold(id: i32, stack: &ItemStack) -> (u32, Vec<u8>) {
    let mut eq = [ItemStack::EMPTY; slot::COUNT];
    eq[slot::MAINHAND] = stack.clone();
    hand(id, &eq, 0, slot::MAINHAND, false)
}

/// A display moved, turned or changed.
/// How a display is shown (`display::form`) when somebody rides it, or nobody.
fn form_of(d: &Synced, turn: [f32; 2], carries: bool) -> Form {
    match super::display::form(d, turn[0], turn[1]) {
        Form::Hidden if carries && d.ty == ty::ITEM_DISPLAY => Form::Own,
        form => form,
    }
}

fn update_display(u: &MobUpdate, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    let Some(old) = shown.display.clone() else { return };
    let was = shown.stands();
    let turned = (shown.yaw, shown.pitch);
    let (id, data, dirty) = match u {
        MobUpdate::Data { id, data, dirty, .. } => (*id, data.clone(), *dirty),
        MobUpdate::Air { id, data, .. } => (*id, data.clone(), crate::game::mob::track::AIR),
        MobUpdate::Move { id, to, pos, rot, sync, yaw, pitch, on_ground, .. } => {
            if *pos || *sync {
                shown.pos = *to;
            }
            if *rot || *sync {
                (shown.yaw, shown.pitch) = (*yaw, *pitch);
            }
            shown.on_ground = *on_ground;
            (*id, old, 0)
        }
        // (It rides something: `far::tick`.)
        MobUpdate::Flight { id, pos, .. } => {
            shown.pos = *pos;
            (*id, old, 0)
        }
        MobUpdate::Passengers { id, list, .. } => {
            shown.carries = !list.is_empty();
            if form_of(&old, [shown.yaw, shown.pitch], shown.carries) == shown.form {
                return;
            }
            (*id, old, 0)
        }
        MobUpdate::Head { head_yaw, .. } => {
            shown.head_yaw = *head_yaw;
            return;
        }
        // (An interaction that is hit or used has no animation.)
        _ => return,
    };
    let data_came = matches!(u, MobUpdate::Data { .. } | MobUpdate::Air { .. });
    let turned = turned != (shown.yaw, shown.pitch);
    // (A model of another family is another entity type.)
    let family = |d: &Synced| super::display::model(d).map(|(m, _)| &m.actor);
    // (Its actor or its pose has the display's yaw, which can change with the data.)
    let less = |d: &Synced| super::display::model_yaw(d, shown.yaw);
    let swapped = data_came && shown.display.as_deref().is_some_and(|d| less(d) != less(&data));
    let other = data_came && shown.form == Form::Own && shown.display.as_deref().and_then(family) != family(&data);
    shown.display = Some(data.clone());
    let form = form_of(&data, [shown.yaw, shown.pitch], shown.carries);
    if form != shown.form || other {
        if shown.form != Form::Hidden {
            out.push(remove(actor(id, shown)));
        }
        shown.form = form;
        shown.anew = true;
        shown.shift = super::display::shift(&data, shown.yaw, shown.pitch);
        shown.hold(&data);
        shown.stand_still(id, 0);
        if form != Form::Hidden {
            shown.sent = metadata_as(&data, id, [shown.yaw, shown.pitch], shown.own_hand).prints();
            shown.seen = crate::plugin::models::wall_ticks();
            shown.model = super::display::model_told(&data, shown.yaw, shown.seen);
            out.extend(add_actor(&spawned(id, data.clone(), shown.pos, [shown.yaw, shown.pitch]), shown.in_hand()));
            // (The name follows: it may have changed as well.)
            let tag = shown.tag.take();
            out.extend(dress(id, &data, shown));
            shown.tag = tag;
        }
        return;
    }
    if form == Form::Hidden {
        return;
    }
    // (A hand has its turn in its properties, and so has a model that turned at once.)
    let only_turned = matches!(u, MobUpdate::Move { pos: false, sync: false, .. });
    let mut moved = swapped || !data_came && !(only_turned && (shown.hand.is_some() || shown.pitch == 0.0 && super::display::model_yaw(&data, 1.0) != 0.0));
    let mut jumps = data_came;
    if data_came || turned {
        // (Another block comes as a new actor.)
        if shown.still.is_none_or(|s| s.block == block_drawn(&data, shown.yaw, shown.pitch)) {
            out.extend(changed_data(actor(id, shown), &data, dirty, shown));
        }
        match form {
            Form::Held | Form::Thing if shown.hand.is_some() => {
                jumps = pose_in_hand(id, &data, dirty, data_came, shown, out);
                moved |= jumps;
            }
            Form::Held => moved |= pose_held(id, &data, dirty, data_came, shown, out),
            _ => {
                let shift = super::display::shift(&data, shown.yaw, shown.pitch);
                moved |= shift != shown.shift;
                shown.shift = shift;
                if data.ty == ty::TEXT_DISPLAY && (data_came || super::display::billboard(&data) == 0) {
                    out.push((super::display::PRIMITIVE_SHAPES, super::display::text_shape(id, &data, shown.yaw, shown.pitch, shown.dim)));
                }
            }
        }
    }
    if moved && shown.still.is_none() && !shown.stayed(u, was) {
        // (A hand goes at once where Java's display does; what it holds glides by itself.)
        let at_once = shown.hand.is_some() && (jumps || data.get(m::DISPLAY_POS_ROT_INTERPOLATION_DURATION).as_int() == 0);
        out.push(move_absolute(id, shown, at_once || matches!(u, MobUpdate::Move { sync: true, .. })));
    }
}

/// Where what holds a display has to be: it stays while it can show the rest by its pose, and
/// follows what it holds when that goes far. Says whether it does.
fn follow_far(data: &Synced, at: [f64; 3], shown: &mut Shown) -> bool {
    let far = (0..3).any(|i| (at[i] - shown.shift[i]).abs() > 4.0) || super::display::billboard(data) != 0 && shown.shift != at;
    if far {
        shown.shift = at;
    }
    far
}

/// How long a display waits, and how long it takes to get to what its data say now, in seconds.
fn change_time(data: &Synced, dirty: u64) -> (f64, f64) {
    let ticks = |id: u8| data.get(id).as_int() as f64 / 20.0;
    if dirty & 1 << m::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS != 0 {
        (ticks(m::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS), ticks(m::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION))
    } else {
        // (The time runs from when a display was last told to start: long ago.)
        (0.0, 0.0)
    }
}

/// How long a display takes to turn, in seconds.
fn turn_time(data: &Synced, led: bool) -> f64 {
    if led {
        return 0.1;
    }
    data.get(m::DISPLAY_POS_ROT_INTERPOLATION_DURATION).as_int() as f64 / 20.0
}

/// Have a hand hold what a display shows now, the way it is shown now. Says whether it has to
/// be moved for that.
fn pose_in_hand(id: i32, data: &Synced, dirty: u64, data_came: bool, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) -> bool {
    let at = super::display::shift(data, shown.yaw, shown.pitch);
    let far = follow_far(data, at, shown);
    let Some(new) = hand::Told::new(data, shown.yaw, shown.pitch, shown.shift) else { return false };
    let Some(told) = shown.hand.as_mut() else { return false };
    let change = if data_came { change_time(data, dirty) } else { (0.0, 0.0) };
    tell_hand(id, new.after(told, change, turn_time(data, shown.led)), told, out);
    far
}

/// Tell a hand what it holds now, and how, if that is not what it was told.
fn tell_hand(id: i32, new: hand::Told, told: &mut hand::Told, out: &mut Vec<(u32, Vec<u8>)>) {
    if new.item != told.item {
        out.extend(new.holds().map(|item| hold(id, item)));
    }
    if new.moved(told) {
        let mut b = Vec::with_capacity(64);
        b.uvar64(id as u64);
        b.uvar(0); // nothing of its metadata
        new.write(&mut b, Some(told));
        b.uvar64(0); // tick
        out.push((SET_ACTOR_DATA, b));
    }
    *told = new;
}

/// Have the fox hold what a display shows now, the way it is shown now. Says whether the fox
/// has to be moved for that.
fn pose_held(id: i32, data: &Synced, dirty: u64, data_came: bool, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) -> bool {
    let Some(drawn) = super::held::drawn(data) else { return false };
    let Some(told) = shown.held.as_mut() else { return false };
    if told.item != drawn.item {
        told.item = drawn.item.clone();
        out.push(hold(id, &told.item));
    }
    let (wait, time) = if data_came { change_time(data, dirty) } else { (0.0, turn_time(data, shown.led)) };
    let differs = told.differs(&drawn.pose(data, shown.yaw, shown.pitch, shown.shift, Some(&told.pose)));
    if differs && super::display::billboard(data) == 0 && !super::held::glides(wait, time) && told.is_led() {
        // What it holds is where the fox is, so one expression does for every turn.
        let at = drawn.at(data, shown.yaw, shown.pitch);
        told.turn_display(id, &drawn, shown.yaw, shown.pitch, out);
        return std::mem::replace(&mut shown.shift, at) != at;
    }
    let far = follow_far(data, drawn.at(data, shown.yaw, shown.pitch), shown);
    let Some(told) = shown.held.as_mut() else { return false };
    let pose = drawn.pose(data, shown.yaw, shown.pitch, shown.shift, Some(&told.pose));
    if pose.is_like(&told.pose) {
        return far;
    }
    told.go(pose, wait, if far { 0.0 } else { time });
    out.push(told.set(id));
    far
}

/// How high a structure's block is to stand on.
fn tall(data: &Synced) -> f32 {
    match data.piece {
        Some(Piece::Block { tall, .. } | Piece::Held { tall, .. }) => tall,
        _ => 0.0,
    }
}

impl Shown {
    /// Whether this is a block of a structure of too many for this client to have them held, so that they go in
    /// steps. (One that nothing can hold is `many` too, but goes on to be asked after.)
    fn too_many(&self) -> bool {
        match self.display.as_ref().and_then(|d| d.piece) {
            Some(Piece::Block { many, gathered, .. }) => many && gathered && !self.own_hull,
            _ => false,
        }
    }
}

/// The data of a structure's block, for what holds it.
fn in_hands(data: &Synced) -> Synced {
    let piece = match data.piece {
        Some(Piece::Block { state, at, tall, .. }) => Some(Piece::Held { state, at, tall }),
        other => other,
    };
    Synced { piece, ..data.clone() }
}

/// What tells of a structure's block that just came into view how it is turned, if that is a
/// way no falling block can stand.
pub fn askew(id: i32, shown: &Shown) -> Option<MobUpdate> {
    let data = shown.display.as_ref().filter(|d| matches!(d.piece, Some(Piece::Block { many, gathered, .. }) if !many || gathered && shown.own_hull))?;
    let turn = super::display::quat(data, m::DISPLAY_LEFT_ROTATION);
    let straight = super::display::from_quat(turn).iter().flatten().all(|v| (v - v.round()).abs() < 0.01);
    (!straight).then_some(MobUpdate::Piece { id, pos: shown.pos, turn })
}

/// Such a block comes into view held already: the packets for it. `None` if nothing can hold it.
/// (Else each block of a ship under way would come twice, first as a falling block.)
pub fn come_held(id: i32, shown: &mut Shown) -> Option<Vec<(u32, Vec<u8>)>> {
    if let Some(out) = under::come_unseen(id, shown) {
        return Some(out);
    }
    let Some(MobUpdate::Piece { turn, .. }) = askew(id, shown) else { return None };
    if let Some(out) = under::come(id, turn, shown) {
        return Some(out);
    }
    let (data, mut out) = (shown.display.clone()?, Vec::new());
    (shown.turn, shown.second) = (turn, true); // (`hold_piece` takes the other number)
    hold_piece(id, &data, shown, &mut out);
    shown.replaced = None;
    shown.second = false;
    (shown.form == Form::Held).then_some(out)
}

/// Have something hold a structure's block, turned as it is now (`Shown::turn`): that glides on
/// the client, which a falling block does not. True if it was held already and still is. False
/// too for what cannot be held, which goes on in steps.
fn hold_piece(id: i32, data: &std::sync::Arc<Synced>, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) -> bool {
    let Value::State(state) = *data.get(m::BLOCK_DISPLAY_BLOCK_STATE) else { return false };
    let Some(drawn) = super::held::standing(state, shown.turn) else {
        if shown.form == Form::Held {
            let_go(shown);
        }
        if !matches!(data.piece, Some(Piece::Held { .. })) {
            shown.display = Some(data.clone());
        }
        return false;
    };
    let hand = shown.own_hand.then(|| hand::Told::piece(&drawn));
    if shown.form != Form::Held {
        shown.replaced = Some(actor(id, shown));
        shown.second ^= true;
        (shown.form, shown.still, shown.shift) = (Form::Held, None, [0.0; 3]);
        let data = std::sync::Arc::new(in_hands(data));
        shown.display = Some(data.clone());
        match hand {
            Some(hand) => shown.hand = Some(Box::new(hand)),
            None => shown.held = Some(Box::new(Told::piece(&drawn))),
        }
        let new = actor(id, shown);
        shown.sent = metadata_as(&data, new, [0.0; 2], shown.own_hand).prints();
        out.extend(add_actor(&spawned(new, data.clone(), shown.pos, [0.0; 2]), shown.in_hand()));
        out.extend(dress(new, &data, shown));
        return false;
    }
    let new = actor(id, shown);
    if !matches!(data.piece, Some(Piece::Held { .. })) {
        let data = std::sync::Arc::new(in_hands(data));
        if shown.display.as_ref().is_none_or(|d| tall(d) != tall(&data)) {
            out.extend(changed_data(new, &data, 0, shown));
        }
        shown.display = Some(data);
    }
    if let (Some(hand), Some(told)) = (hand, shown.hand.as_mut()) {
        // (As long as it takes the client to get to its new place.)
        tell_hand(new, hand.after(told, (0.0, 0.15), 0.0), told, out);
    } else if let Some(told) = shown.held.as_mut() {
        if told.item != drawn.item {
            told.item = drawn.item.clone();
            out.push(hold(new, &told.item));
        }
        told.turn_piece(new, &drawn, out);
    }
    true
}

/// Nothing holds a structure's block any more: it is to come as a falling block (`step`).
fn let_go(shown: &mut Shown) {
    (shown.held, shown.hand, shown.form) = (None, None, Form::Own);
    // (What it is drawn as by itself.)
    if let Some((data, Piece::Held { state, at, tall })) = shown.display.as_ref().and_then(|d| Some((d, d.piece?))) {
        shown.display = Some(std::sync::Arc::new(Synced { piece: Some(Piece::Block { state, at, tall, many: true, gathered: false, joined: Default::default() }), ..(**data).clone() }));
    }
    shown.still = Some(Still { at: shown.pos, block: (None, -1.0) });
}

/// A move of `news` to a mob that is shown plainly, if there are any.
fn moved(id: i32, shown: &mut Shown, at: &Stance, head_yaw: f32, news: News, at_once: bool, ticks: u16) -> Option<(u32, Vec<u8>)> {
    shown.take(at, head_yaw, true);
    let [yaw, pitch] = if own_turn(shown.ty) { [shown.yaw, shown.pitch] } else { [at.yaw, at.pitch] };
    let mut b = Vec::with_capacity(32);
    put_move(&mut b, id, &Stance { ty: shown.ty, yaw, pitch, ..*at }, head_yaw, news, at_once, ticks);
    (news != 0).then_some((MOVE_ACTOR_DELTA, b))
}

fn update_actor(u: &MobUpdate, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    match u {
        MobUpdate::Move { id, head_yaw, sync, near, path, .. } if shown.is_plain() => {
            let Some(at) = u.stance() else { return };
            let at_once = *sync && !near;
            let news = if at_once { far::ALL } else { shown.lacks(&at, *head_yaw, true) };
            out.extend(moved(*id, shown, &at, *head_yaw, news, at_once, glide(shown.ty, path)));
        }
        MobUpdate::Head { id, head_yaw, at } if shown.is_plain() => {
            out.extend(moved(*id, shown, at, *head_yaw, shown.lacks(at, *head_yaw, true), false, glide(shown.ty, &Path::default())));
        }
        MobUpdate::Far { id, head_yaw, at, placed, .. } if shown.is_plain() => {
            let at = if *placed { *at } else { Stance { pos: shown.pos, on_ground: shown.on_ground, ..*at } };
            out.extend(moved(*id, shown, &at, *head_yaw, shown.lacks(&at, *head_yaw, true), false, far::EVERY));
        }
        MobUpdate::Near { id, head_yaw, at, placed, .. } if shown.is_plain() => {
            let at = if *placed { *at } else { Stance { pos: shown.pos, on_ground: shown.on_ground, ..*at } };
            out.extend(moved(*id, shown, &at, *head_yaw, shown.lacks(&at, *head_yaw, true), false, 1));
        }
        // (Who is shown in another way hears of each move.)
        MobUpdate::Far { .. } | MobUpdate::Near { .. } => {}
        MobUpdate::Move { id, to, pos, rot, sync, yaw, pitch, head_yaw, on_ground, .. } => {
            let was = shown.stands();
            if *pos || *sync {
                shown.pos = shown_pos(shown.ty, *to);
            }
            if *rot || *sync {
                shown.yaw = *yaw;
                if !types::get(shown.ty).is_a(base::SQUID) {
                    shown.pitch = *pitch;
                }
            }
            if *sync {
                shown.head_yaw = *head_yaw;
            }
            shown.on_ground = *on_ground;
            if !shown.stayed(u, was) {
                out.push(move_absolute(*id, shown, *sync));
            }
        }
        MobUpdate::Head { head_yaw, .. } if shown.faces(*head_yaw) => {}
        MobUpdate::Head { id, head_yaw, .. } => {
            shown.head_yaw = *head_yaw;
            out.push(move_absolute(*id, shown, false));
        }
        // An experiment cart's way: Bedrock has no such packet, so it goes where it ends.
        MobUpdate::CartSteps { id, steps } => {
            let Some(last) = steps.last() else { return };
            shown.pos = shown_pos(shown.ty, last.pos);
            shown.yaw = last.yaw;
            shown.pitch = last.pitch;
            out.push(move_absolute(*id, shown, false));
        }
        MobUpdate::Power { .. } | MobUpdate::Exact { .. } => {}
        // (Mojang's server never says how fast anything but a player goes.)
        MobUpdate::Motion { .. } | MobUpdate::Unfelt { .. } => {}
        // A block of a moving structure: the rest of its data is how Java clients turn it.
        MobUpdate::Data { id, data, .. } if data.piece.is_some() => {
            if shown.form == Form::Held {
                // (Mostly it is only how Java clients turn it.)
                let state = |d: &Synced| d.get(m::BLOCK_DISPLAY_BLOCK_STATE).clone();
                if shown.display.as_ref().is_none_or(|d| tall(d) != tall(data) || state(d) != state(data)) {
                    hold_piece(*id, data, shown, out);
                }
            } else {
                shown.display = Some(data.clone());
            }
        }
        // (Others see whole pieces of it, which are few enough.)
        MobUpdate::Piece { id, pos, .. } if shown.too_many() => update_actor(&MobUpdate::Flight { id: *id, pos: *pos, yaw: 0.0, pitch: 0.0 }, shown, out),
        MobUpdate::Piece { id, pos, turn } => {
            if shown.form == Form::Held && shown.is_about_at(*pos, *turn) {
                return;
            }
            (shown.pos, shown.turn) = (*pos, *turn);
            let Some(data) = shown.display.clone() else { return };
            if hold_piece(*id, &data, shown, out) {
                out.push(move_absolute(actor(*id, shown), shown, false));
            }
        }
        MobUpdate::Air { id, data, .. } => out.extend(changed_data(*id, data, 0, shown)),
        MobUpdate::Data { id, data, health, max_health, .. } => {
            out.extend(changed_data(*id, data, 0, shown));
            if std::mem::replace(&mut shown.asleep, asleep(data)) && !shown.asleep {
                out.push(wake_up(*id));
            }
            let rowing = paddles(data);
            for side in 0..2 {
                if !rowing[side] {
                    shown.row_time[side] = 0.0;
                }
            }
            shown.paddles = rowing;
            let carry = carried(data);
            if carry != shown.carry {
                shown.carry = carry;
                out.push(hand(*id, &shown.eq, carry, slot::MAINHAND, false));
            }
            let left = left_handed(data);
            if left != shown.left {
                shown.left = left;
                out.extend([slot::MAINHAND, slot::OFFHAND].map(|h| hand(*id, &shown.eq, 0, h, left)));
            }
            let pitch = shown_pitch(data, shown.pitch);
            if pitch != shown.pitch {
                shown.pitch = pitch;
                out.push(move_absolute(*id, shown, false));
            }
            let (lift, sleep) = (lift(data), in_bed(data));
            if lift != shown.lift || sleep != shown.sleep {
                shown.lift = lift;
                shown.sleep = sleep;
                out.push(move_absolute(*id, shown, !is_minecart(data.ty)));
            }
            // A creaking whose heart broke twitches before it goes: BDS keeps its health up.
            let twitches = data.ty == ty::CREAKING && data.get(m::CREAKING_IS_TEARING_DOWN).as_bool();
            if types::get(data.ty).has(types::MobType::LIVING) && !twitches && shown.health != [*health, *max_health] {
                shown.health = [*health, *max_health];
                out.push(health_attr(*id, *health, *max_health));
            }
            // Geyser: a dying dragon at no health starts the death animation.
            if data.ty == ty::ENDER_DRAGON && *health <= 0.0 && data.get(m::ENDER_DRAGON_PHASE).as_int() == 9 {
                out.push(actor_event_packet(*id, ev::DRAGON_START_DEATH_ANIM));
            }
        }
        MobUpdate::Attributes { id, list } => {
            let changed = ridden_attrs(shown.ty, |a| list.iter().find(|(id, ..)| *id == a).map(|(_, base, mods)| attrs::value_of(a, *base, mods)));
            if !changed.is_empty() {
                let mut b = Vec::new();
                b.uvar64(*id as u64);
                b.uvar(changed.len() as u32);
                for (name, value) in changed {
                    b.f32_le(0.0);
                    b.f32_le(f32::MAX);
                    b.f32_le(value);
                    b.f32_le(0.0);
                    b.f32_le(f32::MAX);
                    b.f32_le(value);
                    b.str(name);
                    b.uvar(0);
                }
                b.uvar64(0);
                out.push((UPDATE_ATTRIBUTES, b));
            }
        }
        MobUpdate::Equipment { id, slots } | MobUpdate::OnShape { id, slots } => {
            let (mut hands, mut armor) = ([false; 2], false);
            for (i, stack) in slots {
                let i = *i as usize;
                if i >= slot::COUNT || shown.eq[i] == *stack {
                    continue;
                }
                shown.eq[i] = stack.clone();
                match i {
                    slot::MAINHAND | slot::OFFHAND => hands[i] = true,
                    slot::SADDLE => {}
                    slot::BODY if shown.ty == ty::SULFUR_CUBE => hands[0] = true,
                    _ => armor = true,
                }
            }
            for (which, changed) in hands.into_iter().enumerate() {
                if changed && !(which == slot::MAINHAND && shown.carry != 0) {
                    out.push(hand(*id, &shown.eq, shown.carry, which, shown.left));
                }
            }
            if armor {
                out.push(armour(*id, &shown.eq));
            }
        }
        // Broken thrown items: `Event::BedrockItemBreak`.
        MobUpdate::JavaEvent { .. } => {}
        MobUpdate::Event { event: 3, .. } if !types::get(shown.ty).has(types::MobType::LIVING) => {}
        // An animal's hearts come one by one for as long as it is in love (`Hearts`).
        MobUpdate::Event { event: 18, .. } if types::get(shown.ty).is_a(base::ANIMAL) => {}
        // A lowered spear hit something.
        MobUpdate::Event { id, event: 2 } => out.push(actor_event_data(*id, ACTOR_EVENT_KINETIC_DAMAGE_DEALT, 1, None)),
        MobUpdate::Event { id, event } => {
            if let Some(e) = actor_event(*event) {
                out.push(actor_event_packet(*id, e));
            }
            // Something it held or wore broke (`entityEventForEquipmentBreak`; BDS 1.26.71).
            if *event == 65 && shown.ty == ty::WOLF {
                out.push(sound("armor.break_wolf", shown.pos, -1, types::get(shown.ty).bedrock, false));
            } else if matches!(event, 47..=52 | 65 | 68) && types::get(shown.ty).has(types::MobType::LIVING) {
                out.push(sound("break", shown.pos, -1, "", false));
            }
            // Java clients play evoker fangs' bite themselves (BDS 1.26.71 sends "throw" from a little above them, then
            // "fang").
            if *event == 4 && shown.ty == ty::EVOKER_FANGS {
                let p = shown.pos;
                out.push(sound("throw", [p[0], p[1] + 0.4, p[2]], -1, types::get(shown.ty).bedrock, false));
                out.push(sound("fang", p, -1, types::get(shown.ty).bedrock, false));
            }
        }
        // BDS 1.26.71 at the end of a wandering trader's drink.
        MobUpdate::Drank { id, milk } => out.push(actor_event_packet(*id, if *milk { ev::DRINK_MILK } else { ev::DRINK_POTION })),
        MobUpdate::Shrugged { id, kind } => out.push(actor_event_data(*id, ev::HURT_WITHOUT_DAMAGE, hurt_cause(*kind), None)),
        MobUpdate::BedrockAttack { id } => out.push(actor_event_packet(*id, ev::START_ATTACKING)),
        // BDS 1.26.71: what it is fed, and that it grows by it.
        MobUpdate::Fed { id, item, grows } => {
            let (item, meta, _) = super::item::ids(item);
            out.push(actor_event_data(*id, ACTOR_EVENT_FEED, (item as i32) << 16 | meta as i32, None));
            if *grows {
                out.push(actor_event_packet(*id, ev::BABY_ANIMAL_FEED));
            }
        }
        MobUpdate::Hearts { id } => out.push(actor_event_packet(*id, ev::LOVE_HEARTS)),
        MobUpdate::BedrockEvent { id, event, data } => out.push(actor_event_data(*id, *event, *data, None)),
        // (Mojang's server says where after the event; before it, the client has it in time.)
        MobUpdate::Fish { id, event, at } => {
            let mut b = Vec::new();
            b.uvar64(*id as u64);
            let mut meta = Meta::default();
            for (k, v) in [(key::FISH_X, at[0]), (key::FISH_Z, at[1]), (key::FISH_ANGLE, at[2])] {
                meta.put(k, META_T_F32, |b| b.f32_le(v));
            }
            meta.write(&mut b);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
            out.push((SET_ACTOR_DATA, b));
            out.push(actor_event_packet(*id, *event));
        }
        MobUpdate::LandingDust { id } => out.push(actor_event_packet(*id, ev::GROUND_DUST)),
        // What kills has no hurt animation on Bedrock, only the death.
        MobUpdate::Damage { kind: DamageKind::Kill, .. } | MobUpdate::Damage { deadly: true, .. } => {}
        MobUpdate::Damage { id, kind, at, .. } => {
            let cause = hurt_cause(*kind);
            out.push(actor_event_data(*id, ev::HURT, cause, (cause == HURT_BY_FALL).then_some(at.unwrap_or(shown.pos))));
        }
        // BDS 1.26.71: a vindicator's or frostbite's blow (and its throw) is an attack event,
        // not a swing; a ravager's or warden's comes from its Java entity event 4 alone.
        MobUpdate::Swing { id, .. } if matches!(shown.ty, ty::VINDICATOR | ty::FROSTBITE) => out.push(actor_event_packet(*id, ev::START_ATTACKING)),
        MobUpdate::Swing { .. } if matches!(shown.ty, ty::RAVAGER | ty::WARDEN) => {}
        MobUpdate::Swing { id, .. } => {
            let mut b = Vec::new();
            b.u8(1); // swing arm
            b.uvar64(*id as u64);
            b.f32_le(0.0);
            b.bool(false);
            b.u8(0);
            out.push((ANIMATE, b));
        }
        MobUpdate::Passengers { .. } => {}
        // The lead itself is drawn from the actor data; taking it off is an event
        // (Geyser).
        MobUpdate::Leash { id, holder } => {
            if holder.is_none() {
                out.push(actor_event_packet(*id, ev::REMOVE_LEASH));
            }
        }
        MobUpdate::Flight { id, pos, yaw, pitch } => {
            let at = Stance { ty: shown.ty, pos: *pos, yaw: *yaw, pitch: *pitch, on_ground: false };
            if !shown.is_plain() {
                if shown.form == Form::Held && shown.display.as_ref().is_some_and(|d| d.piece.is_some()) {
                    let_go(shown);
                }
                shown.take(&at, *yaw, true);
                if shown.still.is_none() {
                    out.push(move_absolute(*id, shown, false));
                }
                return;
            }
            let mut news = shown.lacks(&at, *yaw, true);
            if looks_ahead(shown.ty) && *pos != shown.pos {
                let new = |a: f32, b: f32, bit: News| if byte_angle(a) != byte_angle(b) { bit } else { 0 };
                let [yaw, pitch] = heading([0, 1, 2].map(|i| pos[i] - shown.pos[i]));
                news |= new(pitch, shown.pitch, 0b1000) | new(yaw, shown.yaw, 0b10000);
                (shown.yaw, shown.pitch) = (yaw, pitch);
            }
            out.extend(moved(*id, shown, &at, *yaw, news, false, 1));
        }
    }
}

/// SetActorData with what changed in an actor's data since the client was last told, if
/// anything did.
fn changed_data(id: i32, data: &Synced, dirty: u64, shown: &mut Shown) -> Option<(u32, Vec<u8>)> {
    let mut meta = metadata_as(data, id, [shown.yaw, shown.pitch], shown.own_hand && shown.under.is_none());
    lie_down(&mut meta, data, shown.pos);
    meta.only_new(&mut shown.sent);
    let mut model = super::display::model_told(data, shown.yaw, shown.seen);
    if let (Some(new), Some(last)) = (&mut model, &shown.model) {
        *new = new.after(last, super::display::glide_time(data, dirty));
    }
    let mut props = Vec::new();
    super::properties::write(&mut props, data);
    let new_props = *props != *shown.props;
    if meta.entries.is_empty() && model == shown.model && !new_props {
        return None;
    }
    let mut b = Vec::with_capacity(16 + meta.values.len());
    b.uvar64(id as u64);
    meta.write(&mut b);
    match model {
        // How a plugin model stands, moves and spins.
        Some(told) => {
            told.write(&mut b, shown.model.as_ref());
            shown.model = model;
        }
        None if new_props => {
            b.extend_from_slice(&props);
            shown.props = props.into();
        }
        None => {
            b.uvar(0);
            b.uvar(0);
        }
    }
    b.uvar64(0);
    Some((SET_ACTOR_DATA, b))
}

/// What takes an actor off a client, with what goes with it.
pub fn gone(id: i32, shown: &Shown) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if shown.ty == ty::TEXT_DISPLAY {
        out.push((super::display::PRIMITIVE_SHAPES, super::display::clear_shape(id)));
    }
    if shown.tag.is_some() {
        out.push(remove(tag_actor(id)));
    }
    out.extend(shown.plate(id).map(remove));
    if shown.form != Form::Hidden {
        out.push(remove(actor(id, shown)));
    }
    if shown.ty == ty::ENDER_DRAGON {
        out.extend((1..=8).map(|i| remove(id + i)));
    }
    out
}

/// Whether Bedrock clients never hear of an entity.
pub fn not_shown(s: &MobSpawn) -> bool {
    super::display::not_shown(&s.data)
}

fn actor_event_packet(id: i32, event: u8) -> (u32, Vec<u8>) {
    actor_event_data(id, event, 0, None)
}

fn actor_event_data(id: i32, event: u8, data: i32, at: Option<[f64; 3]>) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.uvar64(id as u64);
    b.u8(event);
    b.zz32(data);
    b.bool(at.is_some());
    if let Some([x, y, z]) = at {
        b.vec3(x as f32, y as f32, z as f32);
    }
    (ACTOR_EVENT, b)
}

/// The attributes of a mount its rider's client needs, by their Bedrock names (`value` gives
/// those that are known or changed).
fn ridden_attrs(mount: u16, value: impl Fn(u8) -> Option<f64>) -> Vec<(&'static str, f32)> {
    let t = types::get(mount);
    if mount == ty::SULFUR_CUBE {
        // How it bounces and slides (the client moves it on by itself between updates).
        let named = [
            (attr::AIR_DRAG_MODIFIER, "minecraft:air_drag_modifier"),
            (attr::BOUNCINESS, "minecraft:bounciness"),
            (attr::FRICTION_MODIFIER, "minecraft:friction_modifier"),
        ];
        return named.into_iter().filter_map(|(a, name)| value(a).map(|v| (name, v as f32))).collect();
    }
    if !(t.is_a(base::ABSTRACTHORSE) || t.is_a(base::ABSTRACTNAUTILUS) || matches!(mount, ty::PIG | ty::STRIDER | ty::HAPPY_GHAST)) {
        return Vec::new();
    }
    let mut list = Vec::new();
    // (Mojang's Bedrock server gives a happy ghast 0.016 where Java gives it 0.05.)
    // (A ridden nautilus: 0.015, and 0.055 under water, where Java counts from 1.)
    let nautilus = t.is_a(base::ABSTRACTNAUTILUS);
    let share = if mount == ty::HAPPY_GHAST {
        0.32
    } else if nautilus {
        0.015
    } else {
        1.0
    };
    list.extend(value(attr::MOVEMENT_SPEED).map(|v| ("minecraft:movement", v as f32 * share)));
    if nautilus {
        list.extend(value(attr::MOVEMENT_SPEED).map(|v| ("minecraft:underwater_movement", v as f32 * 0.055)));
    }
    if t.is_a(base::ABSTRACTHORSE) {
        list.extend(value(attr::JUMP_STRENGTH).map(|v| ("minecraft:horse.jump_strength", v as f32)));
    }
    list
}

fn health_attr(id: i32, health: f32, max: f32) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.uvar64(id as u64);
    b.uvar(1);
    b.f32_le(0.0);
    b.f32_le(max);
    b.f32_le(health.max(0.0).ceil());
    b.f32_le(0.0);
    b.f32_le(max);
    b.f32_le(max);
    b.str("minecraft:health");
    b.uvar(0);
    b.uvar64(0);
    (UPDATE_ATTRIBUTES, b)
}

/// LevelSoundEvent for a mob's own sound (played by actor identifier, like vanilla Bedrock).
/// `extra` is the block a step sound is for (network block id), -1 otherwise.
pub fn sound(name: &str, pos: [f64; 3], extra: i32, entity: &str, baby: bool) -> (u32, Vec<u8>) {
    actor_sound(name, pos, extra, entity, baby, -1)
}

/// The same, tied to the actor with unique id `id` (-1: none).
pub fn actor_sound(name: &str, pos: [f64; 3], extra: i32, entity: &str, baby: bool, id: i64) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    b.str(name);
    b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
    b.zz32(extra);
    b.str(entity);
    b.bool(baby);
    b.bool(false); // relative volume
    b.i64_le(id);
    b.bool(false); // no separate firing position
    (LEVEL_SOUND_EVENT, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn(data: Synced) -> MobSpawn {
        MobSpawn {
            id: 9,
            uuid: Default::default(),
            ty: data.ty,
            pos: [8.5, 64.0, 8.5],
            vel: [0.0; 3],
            told_vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: true,
            data: std::sync::Arc::new(data),
            attrs: Vec::new(),
            equipment: Box::new(std::array::from_fn(|_| ItemStack::EMPTY)),
            vehicle: None,
            passengers: Vec::new(),
            seats: Vec::new(),
            vehicle_passengers: Default::default(),
            vehicle_seats: Default::default(),
            health: 6.0,
            max_health: 6.0,
            baby: false,
            spawn_data: 0,
            leash: None,
            instead: None,
        }
    }

    #[test]
    fn a_cloud_has_the_particle_and_the_colour_bedrock_knows() {
        use crate::game::mob::data::Particle;
        use crate::game::particle::{by_name, parse};
        let told = |v: Value| {
            let mut d = Synced::new(ty::AREA_EFFECT_CLOUD);
            d.vals[m::AREA_EFFECT_CLOUD_PARTICLE as usize] = v;
            let all = metadata(&d, 9, [0.0; 2]);
            [key::CLOUD_PARTICLE, key::EFFECT_COLOR].map(|k| all.entries.iter().find(|e| e.0 == k).map(|e| crate::net::buf::Reader::new(&all.values[e.2.clone()]).zz32().unwrap()))
        };
        let ty = |n: &str| by_name(&format!("minecraft:{n}")).unwrap();
        // BDS 1.26.71: a lingering water bottle's.
        let water = 0xff385dc6u32 as i32;
        assert_eq!(told(Value::Particle(Particle { ty: ty("entity_effect") as i32, color: water })), [Some(35), Some(water)]);
        assert_eq!(told(Value::Particle(Particle { ty: ty("flame") as i32, color: 0 })), [Some(8), None]);
        let with = |n: &str, options: &str| {
            let options = crate::command::snbt::parse_str(options).ok().unwrap();
            told(Value::ParticleWith(parse(ty(n), options.as_compound()).unwrap().java.into()))
        };
        assert_eq!(with("dust", "{color:[0.0,0.0,1.0],scale:1.0}"), [Some(33), Some(0xff0000ffu32 as i32)]);
        assert_eq!(with("instant_effect", "{color:[1.0,0.0,0.0]}"), [Some(36), Some(0xffff0000u32 as i32)]);
        assert_eq!(with("block", "{block_state:\"minecraft:stone\"}"), [None, None]);
    }

    fn near(a: Option<[f32; 3]>, b: [f32; 3]) -> bool {
        a.is_some_and(|a| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4))
    }

    /// The seats `tools/bedrock_diff` measured on BDS 1.26.71 (scripts `boat`, `chestboat`,
    /// `minecart`, `riders` and `mount_horse`).
    #[test]
    fn riders_sit_where_mojangs_server_has_them() {
        for (vehicle, i, n, rider, want) in [
            (ty::OAK_BOAT, 0, 1, None, [0.0, 1.02001, 0.0]),
            (ty::OAK_BOAT, 0, 2, None, [0.2, 1.02001, 0.0]),
            (ty::OAK_BOAT, 1, 2, None, [-0.6, 1.02001, 0.0]),
            (ty::OAK_CHEST_BOAT, 0, 1, None, [0.2, 1.02001, 0.0]),
            (ty::BAMBOO_RAFT, 0, 1, None, [0.0, 1.32001, 0.0]),
            (ty::MINECART, 0, 1, None, [0.0, 1.02001, 0.0]),
            (ty::HORSE, 0, 1, None, [0.0, 2.32001, -0.2]),
            (ty::OAK_BOAT, 1, 2, Some(ty::PIG), [-0.6, -0.2, 0.0]),
            (ty::MINECART, 0, 1, Some(ty::ZOMBIE), [0.0, -0.7, 0.0]),
            (ty::MINECART, 0, 1, Some(ty::SKELETON), [0.0, -0.7, 0.0]),
            (ty::MINECART, 0, 1, Some(ty::ENDERMITE), [0.0, 0.0, 0.0]),
        ] {
            assert!(near(seat(vehicle, i, n, rider), want), "{} {i}/{n} {rider:?}: {:?}", types::get(vehicle).name, seat(vehicle, i, n, rider));
        }
        assert_eq!(seat(u16::MAX, 0, 1, None), None, "a player's shoulder is no vehicle");
        assert_eq!(seat(ty::PIG, 0, 1, None), None, "not measured: Java's place is used");
    }

    /// How many keys of actor data a `SetActorData` body for actor 9 carries.
    fn keys(b: &[u8]) -> u8 {
        assert_eq!(b[0], 9);
        b[1]
    }

    /// A rider gets its seat once, then only what changes: the seat's place when somebody
    /// joins it, and everything again after it sat elsewhere.
    #[test]
    fn a_seat_is_told_once() {
        let mut sent = no_seat();
        let alone = [0.0, 1.02001, 0.0];
        assert_eq!(keys(&seat_data(9, alone, ty::OAK_BOAT, &mut sent).unwrap()), 5, "place, lock and turn");
        assert!(seat_data(9, alone, ty::OAK_BOAT, &mut sent).is_none(), "the client has all of it");
        assert_eq!(keys(&seat_data(9, [0.2, 1.02001, 0.0], ty::OAK_BOAT, &mut sent).unwrap()), 1, "only the place is new");
        assert_eq!(keys(&seat_data(9, alone, ty::MINECART, &mut sent).unwrap()), 5, "a minecart locks nothing");
        let mut fresh = no_seat();
        assert_eq!(keys(&seat_data(9, alone, ty::MINECART, &mut fresh).unwrap()), 2, "the place and the 181 degrees");
        // A nautilus puts the camera 7 blocks back, and says that it follows as usual.
        assert_eq!(keys(&seat_data(9, alone, ty::NAUTILUS, &mut fresh).unwrap()), 2, "both values of the camera");
        assert!(seat_data(9, alone, ty::NAUTILUS, &mut fresh).is_none());
        assert_eq!(keys(&seat_data(9, alone, ty::MINECART, &mut fresh).unwrap()), 1, "the camera comes back");
    }

    /// An actor's data is sent when it is shown and after that key by key.
    #[test]
    fn only_new_actor_data_is_sent() {
        let mut data = Synced::new(ty::OAK_BOAT);
        let mut shown = Shown::of(&spawn(data.clone()), false);
        assert!(changed_data(9, &data, 0, &mut shown).is_none(), "the client has it from the spawn");
        data.moving = true;
        let (_, b) = changed_data(9, &data, 0, &mut shown).unwrap();
        assert_eq!(keys(&b), 1, "the flags");
        assert!(changed_data(9, &data, 0, &mut shown).is_none());
    }

    /// A mannequin lies down in its own block when posed asleep and gets up again, and a
    /// left-handed one holds its things in the other hand.
    #[test]
    fn mannequins_lie_down_and_change_hands() {
        use crate::game::mob::data::{Data, pose};
        let mut data = Data::new(ty::MANNEQUIN);
        data.set_int(m::AVATAR_PLAYER_MAIN_HAND, 1);
        let mut shown = Shown::of(&spawn((*data.snapshot()).clone()), false);
        let mut told = |data: &mut Data| {
            let mut out = Vec::new();
            update(&MobUpdate::Data { id: 9, data: data.snapshot(), health: 20.0, max_health: 20.0, dirty: Default::default() }, &mut shown, &mut out);
            out.iter().map(|(pid, _)| *pid).filter(|p| *p != UPDATE_ATTRIBUTES).collect::<Vec<_>>()
        };
        data.set_int(m::ENTITY_POSE, pose::SLEEPING);
        assert_eq!(told(&mut data), [SET_ACTOR_DATA]);
        assert!(told(&mut data).is_empty());
        data.set_int(m::ENTITY_POSE, pose::STANDING);
        assert_eq!(told(&mut data), [SET_ACTOR_DATA, ANIMATE]);
        data.set_int(m::AVATAR_PLAYER_MAIN_HAND, 0);
        assert_eq!(told(&mut data), [MOB_EQUIPMENT, MOB_EQUIPMENT]);
    }

    /// A villager lies in its bed as Mojang's server has it: just below the pillow, with its
    /// back to it. It stays there whatever else is told of it, until it gets up.
    #[test]
    fn villagers_lie_in_their_beds() {
        use crate::game::mob::data::{Data, pose};
        let place = |s: &Shown| {
            let (id, b) = move_absolute(9, s, false);
            let f = |i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
            assert_eq!(id, MOVE_ACTOR_ABSOLUTE);
            ([f(2), f(6), f(10)], [b[14], b[15], b[16]])
        };
        for (facing, at, turned) in [(3, [100.5, 64.6, 7.88], 128), (4, [101.12, 64.6, 8.5], 192), (2, [100.5, 64.6, 9.12], 0), (5, [99.88, 64.6, 8.5], 64)] {
            let mut data = Data::new(ty::VILLAGER);
            let mut shown = Shown::of(&spawn((*data.snapshot()).clone()), false);
            let stood = place(&shown);
            data.set_int(m::ENTITY_POSE, pose::SLEEPING);
            data.set(m::LIVING_ENTITY_SLEEPING_POS, Value::Pos(Some([100, 64, 8])));
            data.set_bed_facing(Some(facing));
            let told = |shown: &mut Shown, u: &MobUpdate| {
                let mut out = Vec::new();
                update(u, shown, &mut out);
                out.iter().map(|(pid, _)| *pid).filter(|p| *p != UPDATE_ATTRIBUTES).collect::<Vec<_>>()
            };
            let news = |data: &mut Data| MobUpdate::Data { id: 9, data: data.snapshot(), health: 20.0, max_health: 20.0, dirty: Default::default() };
            assert_eq!(told(&mut shown, &news(&mut data)), [SET_ACTOR_DATA, MOVE_ACTOR_ABSOLUTE]);
            assert_eq!(place(&shown), (at, [0, turned, turned]), "{facing}");
            assert!(told(&mut shown, &MobUpdate::Motion { id: 9, vel: [0.0, -0.08, 0.0] }).is_empty());
            // One who comes later has it there from the first moment.
            assert_eq!(place(&Shown::of(&spawn((*data.snapshot()).clone()), false)), place(&shown));
            data.set_int(m::ENTITY_POSE, pose::STANDING);
            data.set(m::LIVING_ENTITY_SLEEPING_POS, Value::Pos(None));
            data.set_bed_facing(None);
            told(&mut shown, &news(&mut data));
            assert_eq!(place(&shown), stood);
        }
    }

    /// Nobody is ever told in which bed a villager lies, also not of one that was just loaded and does
    /// not know which way its bed faces: Bedrock keeps what it was told once.
    #[test]
    fn no_villager_is_told_with_its_bed() {
        use crate::game::mob::data::{Data, pose};
        let told_of_bed = |d: &Synced| metadata(d, 9, [0.0; 2]).entries.iter().any(|e| e.0 == key::BED_POSITION);
        for (kind, told) in [(ty::VILLAGER, false), (ty::CAT, true)] {
            let mut data = Data::new(kind);
            data.set_int(m::ENTITY_POSE, pose::SLEEPING);
            data.set(m::LIVING_ENTITY_SLEEPING_POS, Value::Pos(Some([100, 64, 8])));
            assert_eq!(told_of_bed(&data.snapshot()), told);
            data.set_bed_facing(Some(3));
            assert_eq!(told_of_bed(&data.snapshot()), told);
        }
    }

    /// A minecart stands half a block above the block of its rail, and lower on the ground.
    #[test]
    fn minecarts_stand_higher_on_rails() {
        let mut data = Synced::new(ty::MINECART);
        let ground = Shown::of(&spawn(data.clone()), false).origin()[1];
        assert!((ground - 64.35).abs() < 1e-9);
        data.on_rails = true;
        let mut s = spawn(data);
        s.pos[1] = 64.0625;
        assert!((Shown::of(&s, false).origin()[1] - 64.5).abs() < 1e-9);
    }

    /// Every kind of mob has the scale, the box and the flags of its kind that Mojang's Bedrock
    /// server gives it (`mob_table.txt`, written by tools/bedrock_diff/mob_table.py).
    #[test]
    fn mobs_have_the_bodies_mojangs_server_gives_them() {
        const FLAGS: [(&str, u32); 11] = [
            ("CanFly", bf::CAN_FLY),
            ("CanSwim", bf::CAN_SWIM),
            ("Climb", bf::CLIMB),
            ("DoorOpener", bf::DOOR_OPENER),
            ("FireImmune", bf::FIRE_IMMUNE),
            ("HasCollision", bf::HAS_COLLISION),
            ("HasGravity", bf::HAS_GRAVITY),
            ("HiddenWhenInvisible", bf::HIDDEN_WHEN_INVISIBLE),
            ("RenderWhenInvisible", bf::RENDER_WHEN_INVISIBLE),
            ("RotationLockedToVehicle", bf::ROTATION_LOCKED_TO_VEHICLE),
            ("UsesLegacyFriction", bf::USES_LEGACY_FRICTION),
        ];
        let mut wrong = Vec::new();
        let mut kinds = 0;
        for line in include_str!("mob_table.txt").lines().filter(|l| !l.starts_with('#')) {
            let row: Vec<&str> = line.split('|').map(str::trim).collect();
            let kind = (0..crate::game::mob::types_gen::TYPES.len() as u16).find(|&k| types::get(k).bedrock.strip_prefix("minecraft:") == Some(row[0]) && types::get(k).is_a(base::MOB) && k != ty::GIANT);
            let kind = kind.unwrap_or_else(|| panic!("no mob is {}", row[0]));
            let mut data = crate::game::mob::data::Data::new(kind);
            if row[1] == "baby" {
                let t = types::get(kind);
                let id = match kind {
                    ty::PIGLIN => m::PIGLIN_BABY,
                    ty::ZOGLIN => m::ZOGLIN_BABY,
                    _ if t.is_a(base::AGEABLEMOB) => m::AGEABLE_MOB_BABY,
                    _ => m::ZOMBIE_BABY,
                };
                // (Bedrock calls every tadpole a baby.)
                if kind != ty::TADPOLE {
                    data.set(id, Value::Bool(true));
                }
            }
            let data = data.snapshot();
            assert_eq!(is_baby(&data), row[1] == "baby" && kind != ty::TADPOLE, "{line}");
            let sent = metadata(&data, 9, [0.0; 2]);
            let value = |k: u32| sent.entries.iter().find(|e| e.0 == k).map(|e| &sent.values[e.2.clone()]);
            let number = |k: u32| f32::from_le_bytes(value(k).unwrap().try_into().unwrap());
            for (name, key, want) in [("scale", key::SCALE, row[2]), ("width", key::WIDTH, row[3]), ("height", key::HEIGHT, row[4])] {
                if want != "-" && (number(key) - want.parse::<f32>().unwrap()).abs() > 0.004 {
                    wrong.push(format!("{} {}: {name} {} instead of {want}", row[0], row[1], number(key)));
                }
            }
            let word = |k: u32| value(k).map_or(0, |b| crate::net::buf::Reader::new(b).zz64().unwrap() as u64);
            let flags = word(key::FLAGS) as u128 | (word(key::FLAGS_TWO) as u128) << 64;
            for (name, bit) in FLAGS {
                let (has, want) = (flags >> bit & 1 != 0, row[5].split(' ').any(|f| f == name));
                if has != want {
                    wrong.push(format!("{} {}: {name} is {has}", row[0], row[1]));
                }
            }
            kinds += 1;
        }
        assert!(kinds > 120, "{kinds}");
        assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn only_what_is_alive_has_hearts_for_its_rider() {
        for seat in [ty::TEXT_DISPLAY, ty::ITEM_DISPLAY, ty::BLOCK_DISPLAY, ty::INTERACTION, ty::ARMOR_STAND, ty::OAK_BOAT, ty::MINECART] {
            assert!(!has_hearts(seat), "{}", types::get(seat).name);
        }
        for mount in [ty::HORSE, ty::CAMEL, ty::PIG, ty::STRIDER, ty::HAPPY_GHAST, ty::NAUTILUS] {
            assert!(has_hearts(mount), "{}", types::get(mount).name);
        }
    }

    #[test]
    fn armor_stands_take_the_nearest_pose_and_turn_their_heads() {
        let parts = [m::ARMOR_STAND_HEAD_POSE, m::ARMOR_STAND_BODY_POSE, m::ARMOR_STAND_LEFT_ARM_POSE, m::ARMOR_STAND_RIGHT_ARM_POSE];
        let parts: Vec<u8> = parts.into_iter().chain([m::ARMOR_STAND_LEFT_LEG_POSE, m::ARMOR_STAND_RIGHT_LEG_POSE]).collect();
        let stand = |pose: &[[f32; 3]; 6], arms: bool| {
            let mut d = Synced::new(ty::ARMOR_STAND);
            d.vals[m::ARMOR_STAND_CLIENT_FLAGS as usize] = Value::Byte(if arms { 4 } else { 0 });
            for (id, r) in parts.iter().zip(pose) {
                d.vals[*id as usize] = Value::Rotations(*r);
            }
            d
        };
        for (i, pose) in STAND_POSES.iter().enumerate() {
            assert_eq!(stand_pose(&stand(pose, true)), Some((i as i32, [0.0; 3])), "{i}");
        }
        // Java's own pose with the head turned, and near a pose Bedrock has.
        let mut own = STAND_POSES[0];
        own[0] = [0.0, 45.0, -10.0];
        assert_eq!(stand_pose(&stand(&own, false)), Some((0, [0.0, 45.0, -10.0])));
        let mut zombie = STAND_POSES[9];
        (zombie[2][0], zombie[3][0], zombie[0]) = (-90.0, -90.0, [0.0; 3]);
        assert_eq!(stand_pose(&stand(&zombie, true)), Some((9, [10.0, 0.0, 5.0])));
        // The actor data says which, and the head is turned only where it has to.
        let shown = |d: Synced| {
            let s = spawn(d);
            dress(s.id, &s.data, &Shown::of(&s, false)).len()
        };
        assert_eq!((shown(stand(&own, false)), shown(stand(&STAND_POSES[4], true))), (1, 0));
        assert_eq!(stand_pose(&Synced::new(ty::PIG)), None);
    }

    fn named(t: u16, name: &str) -> Synced {
        let mut d = Synced::new(t);
        d.vals[m::ENTITY_CUSTOM_NAME as usize] = Value::Text(Some(std::sync::Arc::new(crate::nbt::Tag::String(name.into()))));
        d.vals[m::ENTITY_CUSTOM_NAME_VISIBLE as usize] = Value::Bool(true);
        d
    }

    fn kinds(out: &[(u32, Vec<u8>)]) -> Vec<u32> {
        out.iter().map(|p| p.0).collect()
    }

    #[test]
    fn names_bedrock_would_not_show_have_an_actor_of_their_own() {
        // A hidden stand that wears something; one that wears nothing is its name itself.
        let mut d = named(ty::ARMOR_STAND, "Guard");
        d.vals[m::ENTITY_SHARED_FLAGS as usize] = Value::Byte(flag::INVISIBLE);
        assert!(Shown::of(&spawn(d.clone()), false).tag.is_none());
        d.dressed = true;
        let s = spawn(d.clone());
        let mut shown = Shown::of(&s, false);
        assert_eq!(shown.tag.as_ref().map(|t| t.1), Some(types::get(ty::ARMOR_STAND).height as f64));
        assert_eq!(kinds(&dress(s.id, &s.data, &shown)), [ADD_ACTOR]);
        // It moves along, and goes with its armor or with the stand.
        let mut out = Vec::new();
        let to = [9.0, 65.0, 8.5];
        let u = MobUpdate::Move { id: 9, ty: s.ty, from: s.pos, to, pos: true, rot: false, sync: false, near: false, yaw: 0.0, pitch: 0.0, head_yaw: 0.0, on_ground: true, path: Default::default() };
        update(&u, &mut shown, &mut out);
        assert_eq!(kinds(&out), [MOVE_ACTOR_ABSOLUTE; 2]);
        assert_eq!(kinds(&gone(9, &shown)), [REMOVE_ACTOR; 2]);
        d.dressed = false;
        out.clear();
        update(&MobUpdate::Data { id: 9, data: d.into(), dirty: 0, health: 6.0, max_health: 6.0 }, &mut shown, &mut out);
        assert!(shown.tag.is_none() && kinds(&out).contains(&REMOVE_ACTOR), "{:?}", kinds(&out));
        // An interaction's is over its box.
        let mut d = named(ty::INTERACTION, "Press");
        d.vals[m::INTERACTION_HEIGHT as usize] = Value::Float(2.5);
        assert_eq!(Shown::of(&spawn(d), false).tag.map(|t| t.1), Some(2.5));
    }

    /// The flags (the first 64) that `d` is sent with.
    fn flags_of(d: &Synced) -> u64 {
        let sent = metadata(d, 9, [0.0; 2]);
        let e = sent.entries.iter().find(|e| e.0 == key::FLAGS).unwrap();
        crate::net::buf::Reader::new(&sent.values[e.2.clone()]).zz64().unwrap() as u64
    }

    /// What a mob after somebody shows (BDS 1.26.71, script `deeds` of tools/bedrock_diff).
    #[test]
    fn who_hunts_is_angry_and_who_shoots_takes_aim() {
        let two = |d: &Synced| {
            let sent = metadata(d, 9, [0.0; 2]);
            let e = sent.entries.iter().find(|e| e.0 == key::FLAGS_TWO).unwrap();
            crate::net::buf::Reader::new(&sent.values[e.2.clone()]).zz64().unwrap() as u64
        };
        let shows = |kind: u16, target: i32| {
            let mut d = Synced::new(kind);
            d.target = target;
            (flags_of(&d) >> bf::ANGRY & 1 != 0, two(&d) >> (bf::FACING_TARGET_TO_RANGE_ATTACK - 64) & 1 != 0)
        };
        for (kind, hunting) in [
            (ty::HOGLIN, (true, false)),
            (ty::PIGLIN, (true, false)),
            (ty::POLAR_BEAR, (true, false)),
            (ty::LLAMA, (true, true)),
            (ty::GHAST, (false, true)),
            (ty::BLAZE, (false, true)),
            (ty::WITCH, (false, true)),
            (ty::SNOW_GOLEM, (false, true)),
            (ty::ZOMBIE, (false, false)),
        ] {
            assert_eq!((shows(kind, 0), shows(kind, 5)), ((false, false), hunting), "{kind}");
        }
        let mut d = Synced::new(ty::GHAST);
        d.vals[m::GHAST_IS_CHARGING as usize] = Value::Bool(true);
        assert!(flags_of(&d) >> bf::CHARGED & 1 != 0);
    }

    #[test]
    fn a_block_that_hangs_in_the_air_does_not_fall_on_the_client() {
        let mut d = Synced::new(ty::BLOCK_DISPLAY);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
        let stays = |d: &Synced| flags_of(d) & (1 << bf::HAS_GRAVITY | 1 << bf::NO_AI) == 1 << bf::NO_AI;
        assert!(stays(&d));
        // The blocks of a moving structure, solid ones too.
        for tall in [0.0, 1.0] {
            d.piece = Some(crate::game::mob::decor::moving::Piece::Block { state: 1, at: [0.0; 3], tall, many: false, gathered: false, joined: Default::default() });
            assert!(stays(&d));
        }
        // An armor stand falls.
        assert_eq!(flags_of(&Synced::new(ty::ARMOR_STAND)) & (1 << bf::HAS_GRAVITY | 1 << bf::NO_AI), 1 << bf::HAS_GRAVITY);
    }

    /// Shots are moved every tick, never told how fast to go; a skull looks where it flies and a
    /// rocket stays as it was shot.
    #[test]
    fn shots_fly_step_by_step() {
        let flight = |x: f64, y: f64| MobUpdate::Flight { id: 9, pos: [x, y, 8.5], yaw: 33.0, pitch: 7.0 };
        for (kind, turned) in [(ty::ARROW, [33.0, 7.0]), (ty::WITHER_SKULL, [90.0, 0.0]), (ty::FIREWORK_ROCKET, [0.0, 90.0])] {
            let mut s = spawn(Synced::new(kind));
            s.vel = [0.0, 0.5, 0.0];
            let mut shown = Shown::of(&s, false);
            let mut tell = |u: MobUpdate| {
                let mut out = Vec::new();
                if !shown.skips(&u, None) {
                    update(&u, &mut shown, &mut out);
                }
                (kinds(&out), [shown.yaw, shown.pitch])
            };
            assert_eq!(tell(flight(9.5, 64.0)), (vec![MOVE_ACTOR_DELTA], turned), "{kind}");
            assert!(tell(MobUpdate::Motion { id: 9, vel: [1.0, 0.0, 0.0] }).0.is_empty());
            // What the tracker says of where it is, is no news.
            let at = |to: [f64; 3], sync: bool| MobUpdate::Move { id: 9, ty: kind, from: s.pos, to, pos: true, rot: true, sync, near: false, yaw: 33.0, pitch: 7.0, head_yaw: 0.0, on_ground: false, path: Default::default() };
            assert!(tell(at([9.5, 64.0, 8.5], false)).0.is_empty());
            assert_eq!(tell(at([9.5, 60.0, 8.5], true)), (vec![MOVE_ACTOR_DELTA], turned));
        }
        assert_eq!(heading([0.0, 1.0, -1.0]), [180.0, 45.0]);
    }

    /// A client never moves a block that does not fall: it is told of no move, and gets the
    /// block anew under its other number.
    #[test]
    fn a_block_that_moves_comes_anew() {
        use crate::game::mob::decor::moving::Piece;
        let mut d = Synced::new(ty::BLOCK_DISPLAY);
        d.piece = Some(Piece::Block { state: 1, at: [2.0, -0.5, 0.0], tall: 0.0, many: false, gathered: false, joined: Default::default() });
        let mut s = spawn(d.clone());
        (s.vehicle, s.pos) = (Some(8), [0.5, 64.5, 0.5]);
        let mut shown = Shown::of(&s, false);
        let tell = |shown: &mut Shown, u: MobUpdate| {
            let mut out = Vec::new();
            update(&u, shown, &mut out);
            assert!(out.is_empty());
        };
        assert_eq!(lags(&shown), Some((8, Lag::None)));
        let fly = |x: f64| MobUpdate::Flight { id: 9, pos: [x, 64.0, 0.5], yaw: 0.0, pitch: 0.0 };
        tell(&mut shown, fly(2.6));
        assert_eq!(lags(&shown), Some((8, Lag::Near)));
        tell(&mut shown, fly(3.0));
        assert_eq!(lags(&shown), Some((8, Lag::Far)));
        let (old, body) = step(9, &mut shown).unwrap();
        assert_eq!((old, body.len(), body[0].0), (9, 1, ADD_ACTOR));
        assert_eq!((actor(9, &shown), block_of(9 | SECOND), lags(&shown)), (9 | SECOND, 9, Some((8, Lag::None))));
        // (After its two numbers and its kind: where it is.)
        let mut r = crate::net::buf::Reader::new(&body[0].1);
        (r.zz64().unwrap(), r.uvar64().unwrap());
        assert_eq!(r.str(64).unwrap(), "minecraft:falling_block");
        assert_eq!([r.f32_le().unwrap(), r.f32_le().unwrap(), r.f32_le().unwrap()], [3.0, 64.0, 0.5]);
        // As another block, or one to stand on.
        for (state, tall) in [(2, 0.0), (1, 1.0)] {
            d.piece = Some(Piece::Block { state, at: [2.0, -0.5, 0.0], tall, many: false, gathered: false, joined: Default::default() });
            tell(&mut shown, MobUpdate::Data { id: 9, data: d.clone().into(), dirty: 1, health: 0.0, max_health: 0.0 });
            assert_eq!(lags(&shown), Some((8, Lag::Far)));
        }
        assert_eq!(step(9, &mut shown).unwrap().0, 9 | SECOND);
        assert_eq!(gone(9, &shown).len(), 1);
        assert_eq!(actor(9, &shown), 9);
    }

    /// A block of a structure that moves is held by something that glides, turned as the structure
    /// is, until it becomes a block that nothing can hold.
    #[test]
    fn a_structures_block_is_held_once_it_moves() {
        let stone = crate::data::blocks::registry().block("stone").unwrap().default;
        let door = crate::data::blocks::registry().block("oak_door").unwrap().default;
        let data = |state: u16, tall: f32| {
            let mut d = Synced::new(ty::BLOCK_DISPLAY);
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(state);
            d.piece = Some(Piece::Block { state, at: [2.0, -0.5, 0.0], tall, many: false, gathered: false, joined: Default::default() });
            d
        };
        let mut s = spawn(data(stone, 1.0));
        (s.vehicle, s.pos) = (Some(8), [0.5, 64.5, 0.5]);
        for own_hand in [false, true] {
            let mut shown = Shown::of(&s, own_hand);
            let tell = |shown: &mut Shown, u: MobUpdate| {
                let mut out = Vec::new();
                update(&u, shown, &mut out);
                out
            };
            let go = |x: f64, deg: f32| {
                let (sin, cos) = (deg.to_radians() / 2.0).sin_cos();
                MobUpdate::Piece { id: 9, pos: [x, 64.0, 0.5], turn: [0.0, sin, 0.0, cos] }
            };
            let out = tell(&mut shown, go(2.6, 0.0));
            assert_eq!(kinds(&out)[..2], [ADD_ACTOR, MOB_EQUIPMENT]);
            let mut r = crate::net::buf::Reader::new(&out[0].1);
            assert_eq!((r.zz64().unwrap(), r.uvar64().unwrap()), ((9 | SECOND) as i64, (9 | SECOND) as u64));
            assert_eq!(r.str(64).unwrap(), if own_hand { hand::ACTOR } else { "minecraft:fox" });
            assert_eq!([r.f32_le().unwrap(), r.f32_le().unwrap(), r.f32_le().unwrap()], [2.6, 64.0, 0.5]);
            assert_eq!((shown.replaced.take(), actor(9, &shown), lags(&shown)), (Some(9), 9 | SECOND, None), "it takes no steps");
            // Still something to stand on, and not to be seen.
            let held = shown.display.clone().unwrap();
            assert_eq!(flags_of(&held) & (1 << bf::STACKABLE | 1 << bf::INVISIBLE), 1 << bf::STACKABLE | 1 << bf::INVISIBLE);
            // It moves by itself, and is told of a turn only when there is one.
            assert_eq!(kinds(&tell(&mut shown, go(3.0, 0.0))), [MOVE_ACTOR_ABSOLUTE]);
            // (Either is numbers of the actor: a client does not follow one expression after another.)
            assert_eq!(kinds(&tell(&mut shown, go(3.1, 4.0))), [SET_ACTOR_DATA, MOVE_ACTOR_ABSOLUTE]);
            let change = |state: u16, tall: f32| MobUpdate::Data { id: 9, data: data(state, tall).into(), dirty: 1, health: 0.0, max_health: 0.0 };
            assert!(tell(&mut shown, change(stone, 1.0)).is_empty(), "how Java turns it");
            assert_eq!(kinds(&tell(&mut shown, change(stone, 0.0))), [SET_ACTOR_DATA]);
            // A door is no picture in a hand: a falling block again.
            assert!(tell(&mut shown, change(door, 0.0)).is_empty());
            assert_eq!(lags(&shown), Some((8, Lag::Far)));
            assert_eq!(step(9, &mut shown).unwrap().0, 9 | SECOND);
            assert!(tell(&mut shown, go(3.3, 8.0)).is_empty() && actor(9, &shown) == 9);
            // And one that is told of no turn (a very large structure) too.
            tell(&mut shown, change(stone, 0.0));
            assert_eq!(kinds(&tell(&mut shown, go(3.4, 8.0)))[0], ADD_ACTOR);
            shown.replaced = None;
            assert!(tell(&mut shown, MobUpdate::Flight { id: 9, pos: [4.0, 64.0, 0.5], yaw: 0.0, pitch: 0.0 }).is_empty());
            assert_eq!(lags(&shown), Some((8, Lag::Far)));
            // (By itself, not as something empty that would hold it.)
            let (_, body) = step(9, &mut shown).unwrap();
            let mut r = crate::net::buf::Reader::new(&body[0].1);
            (r.zz64().unwrap(), r.uvar64().unwrap());
            assert_eq!(r.str(64).unwrap(), "minecraft:falling_block");
        }
        // One that comes into view while it stands askew.
        let mut d = data(stone, 0.0);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        assert!(askew(9, &Shown::of(&spawn(d.clone()), false)).is_none());
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.6, 0.0, 0.8]);
        assert!(matches!(askew(9, &Shown::of(&spawn(d.clone()), false)), Some(MobUpdate::Piece { turn: [0.0, 0.6, 0.0, 0.8], .. })));
        // It is held from the start, under its own number.
        let mut shown = Shown::of(&spawn(d.clone()), false);
        let out = come_held(9, &mut shown).unwrap();
        assert_eq!(kinds(&out)[..2], [ADD_ACTOR, MOB_EQUIPMENT]);
        let mut r = crate::net::buf::Reader::new(&out[0].1);
        assert_eq!((r.zz64().unwrap(), r.uvar64().unwrap(), r.str(64).unwrap()), (9, 9, "minecraft:fox"));
        assert!(shown.form == Form::Held && shown.replaced.is_none() && actor(9, &shown) == 9 && lags(&shown).is_none());
        // Moves too small to see are not told, until they are more together.
        let at = shown.pos;
        let mut go = |x: f64| {
            let mut out = Vec::new();
            update(&MobUpdate::Piece { id: 9, pos: [at[0] + x, at[1], at[2]], turn: [0.0, 0.6, 0.0, 0.8] }, &mut shown, &mut out);
            kinds(&out)
        };
        assert!(go(0.004).is_empty() && go(0.008).is_empty());
        assert_eq!(go(0.012), [MOVE_ACTOR_ABSOLUTE]);
        // A door comes as a falling block.
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(door);
        let mut shown = Shown::of(&spawn(d.clone()), false);
        assert!(come_held(9, &mut shown).is_none() && shown.form == Form::Own && actor(9, &shown) == 9);
        // (Nothing holds those of a very large structure.)
        d.piece = Some(Piece::Block { state: stone, at: [0.0; 3], tall: 0.0, many: true, gathered: false, joined: Default::default() });
        assert!(askew(9, &Shown::of(&spawn(d), false)).is_none());
    }

    /// A display that rides something is told of where it is (its transformation takes it off any
    /// seat); one that shows nothing is there for whoever rides it, whose seat is the display's place.
    #[test]
    fn displays_ride_by_themselves_and_carry() {
        let list = |list: Vec<i32>| MobUpdate::Passengers { id: 9, list, seats: Vec::new() };
        let tell = |shown: &mut Shown, u: MobUpdate| {
            let mut out = Vec::new();
            update(&u, shown, &mut out);
            kinds(&out)
        };
        let mut d = Synced::new(ty::ITEM_DISPLAY);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        let mut empty = Shown::of(&spawn(d.clone()), false);
        assert_eq!(empty.form, Form::Hidden);
        assert_eq!(tell(&mut empty, list(vec![5])), [ADD_ACTOR]);
        assert!(std::mem::take(&mut empty.anew) && empty.form == Form::Own);
        assert!(tell(&mut empty, list(vec![5, 6])).is_empty());
        assert_eq!(empty.seat([0.0, 0.5, 0.0]), [0.0, 0.5, 0.0]);
        assert_eq!((tell(&mut empty, list(vec![])), empty.form), (vec![REMOVE_ACTOR], Form::Hidden));
        let mut s = spawn(d.clone());
        s.passengers = vec![5];
        assert_eq!(Shown::of(&s, false).form, Form::Own);

        let fly = |x: f64| MobUpdate::Flight { id: 9, pos: [x, 64.0, 8.5], yaw: 0.0, pitch: 0.0 };
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(ItemStack::new(crate::data::items::item_id("apple").unwrap(), 1));
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([1.0, 2.0, 0.0]);
        let stone = crate::data::blocks::registry().block("stone").unwrap().default;
        let mut b = Synced::new(ty::BLOCK_DISPLAY);
        for (k, v) in [(m::DISPLAY_SCALE, Value::Vec3([1.0; 3])), (m::DISPLAY_TRANSLATION, Value::Vec3([-1.0, 2.0, 0.0])), (m::DISPLAY_LEFT_ROTATION, Value::Quat([0.0, 0.0, 0.0, 1.0])), (m::DISPLAY_RIGHT_ROTATION, Value::Quat([0.0, 0.0, 0.0, 1.0])), (m::BLOCK_DISPLAY_BLOCK_STATE, Value::State(stone))] {
            b.vals[k as usize] = v;
        }
        for (d, form) in [(d, Form::Held), (b, Form::Own)] {
            let mut s = spawn(d);
            let yaw = if form == Form::Held { 90.0 } else { 0.0 };
            (s.vehicle, s.yaw) = (Some(8), yaw);
            let mut shown = Shown::of(&s, false);
            assert!(shown.form == form && shown.shift != [0.0; 3], "{:?} at {:?}", shown.form, shown.shift);
            let told = tell(&mut shown, fly(9.5));
            assert_eq!(shown.pos, [9.5, 64.0, 8.5]);
            if form == Form::Held {
                assert_eq!(told, [MOVE_ACTOR_ABSOLUTE]);
            } else {
                assert!(told.is_empty() && lags(&shown) == Some((9, Lag::Far)));
            }
            // Its actor (which looks one way for good) and the seat on it: together where Java has
            // the seat.
            let seat = shown.seat([0.25, 0.5, 0.0]).map(|v| v as f64);
            let want = rotate([0.25, 0.5, 0.0], yaw);
            assert!((0..3).all(|i| (seat[i] + shown.shift[i] - want[i]).abs() < 1e-3), "{seat:?} from {:?} for {want:?}", shown.shift);
        }
    }

    #[test]
    fn an_item_display_comes_changes_and_goes_with_its_item() {
        let item = |name: &str| Value::Item(ItemStack::new(crate::data::items::item_id(name).unwrap(), 1));
        let mut d = Synced::new(ty::ITEM_DISPLAY);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        let s = spawn(d.clone());
        let mut shown = Shown::of(&s, false);
        assert!(!not_shown(&s) && shown.form == Form::Hidden && dress(9, &s.data, &shown).is_empty());
        let change = |shown: &mut Shown, d: &Synced, dirty: u64| {
            let mut out = Vec::new();
            update(&MobUpdate::Data { id: 9, data: std::sync::Arc::new(d.clone()), dirty, health: 0.0, max_health: 0.0 }, shown, &mut out);
            kinds(&out)
        };
        let mut all = vec![ADD_ACTOR, MOB_EQUIPMENT];
        all.extend([ANIMATE_ENTITY; 6]);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("apple");
        assert_eq!(change(&mut shown, &d, 0), all);
        assert!(std::mem::take(&mut shown.anew));
        // The same again says nothing; another flat item is only put in its mouth.
        assert!(change(&mut shown, &d, 0).is_empty());
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("paper");
        assert_eq!(change(&mut shown, &d, 0), [MOB_EQUIPMENT]);
        // Changed again and again it is led: the expression comes once, then its fox moves.
        let mut often = shown.clone();
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 1.0, 0.0]);
        assert_eq!(change(&mut often, &d, 0), [SET_ACTOR_DATA, ANIMATE_ENTITY, MOVE_ACTOR_ABSOLUTE]);
        assert!(change(&mut often, &d, 0).is_empty());
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 1.5, 0.0]);
        assert_eq!(change(&mut often, &d, 0), [MOVE_ACTOR_ABSOLUTE]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.6, 0.0, 0.8]);
        change(&mut often, &d, 0);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        assert_eq!(change(&mut often, &d, 0), [SET_ACTOR_DATA]);
        let change = |shown: &mut Shown, d: &Synced, dirty: u64| {
            shown.held.as_mut().unwrap().calm();
            change(shown, d, dirty)
        };
        // Moved a little it stays where it is and holds the item elsewhere; far off it goes too.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 1.0, 0.0]);
        assert_eq!((change(&mut shown, &d, 0), shown.shift), (vec![ANIMATE_ENTITY], [0.0; 3]));
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 9.0, 0.0]);
        assert_eq!((change(&mut shown, &d, 0), shown.shift), (vec![ANIMATE_ENTITY, MOVE_ACTOR_ABSOLUTE], [0.0, 9.0, 0.0]));
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(ItemStack::EMPTY);
        assert_eq!(change(&mut shown, &d, 0), [REMOVE_ACTOR]);
        assert!(gone(9, &shown).is_empty());
    }

    /// The game says every three seconds where things are that stand still.
    #[test]
    fn who_stands_still_is_not_told_of_again() {
        let mut held = Synced::new(ty::ITEM_DISPLAY);
        held.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(ItemStack::new(crate::data::items::item_id("apple").unwrap(), 1));
        for d in [held, Synced::new(ty::ARMOR_STAND)] {
            let s = spawn(d);
            let mut shown = Shown::of(&s, false);
            let mut told = |to: [f64; 3], yaw: f32, sync: bool, near: bool| {
                let u = MobUpdate::Move { id: 9, ty: s.ty, from: s.pos, to, pos: true, rot: true, sync, near, yaw, pitch: 0.0, head_yaw: yaw, on_ground: true, path: Default::default() };
                let mut out = Vec::new();
                update(&u, &mut shown, &mut out);
                kinds(&out)
            };
            assert!(told(s.pos, 0.0, true, true).is_empty(), "{}", types::get(s.ty).name);
            assert!(told([9.5, 64.0, 8.5], 0.0, false, false).contains(&MOVE_ACTOR_ABSOLUTE));
            assert!(told([9.5, 64.0, 8.5], 0.0, true, true).is_empty());
            assert!(told([9.5, 64.0, 8.5], 90.0, true, true).contains(&MOVE_ACTOR_ABSOLUTE));
            // Set down somewhere, even where it was: a client may have it on the way there.
            assert!(told([9.5, 64.0, 8.5], 90.0, true, false).contains(&MOVE_ACTOR_ABSOLUTE));
        }
    }

    /// The same for a client that has a hand of Flint's own: one packet a change, and a body that
    /// is not said to be hidden (which might hide what it holds).
    #[test]
    fn a_hand_of_flints_own_holds_a_display() {
        let mut d = Synced::new(ty::ITEM_DISPLAY);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(ItemStack::new(crate::data::items::item_id("apple").unwrap(), 1));
        let mut s = spawn(d.clone());
        s.yaw = 90.0;
        let mut shown = Shown::of(&s, true);
        let mut out = add_actor(&s, shown.in_hand());
        out.extend(dress(9, &s.data, &shown));
        assert_eq!(kinds(&out), [ADD_ACTOR, MOB_EQUIPMENT]);
        let mut r = crate::net::buf::Reader::new(&out[0].1);
        (r.zz64().unwrap(), r.uvar64().unwrap());
        assert_eq!(r.str(64).unwrap(), "flint:hand");
        let hidden = |own| {
            let b = metadata_as(&d, 9, [0.0; 2], own).prints();
            b.iter().find(|p| **p >> 56 == key::FLAGS as u64).copied()
        };
        assert!(hidden(true).is_some() && hidden(true) != hidden(false));
        let tell = |shown: &mut Shown, u: MobUpdate| {
            let mut out = Vec::new();
            update(&u, shown, &mut out);
            out
        };
        let change = |shown: &mut Shown, d: &Synced, dirty: u64| tell(shown, MobUpdate::Data { id: 9, data: std::sync::Arc::new(d.clone()), dirty, health: 0.0, max_health: 0.0 });
        assert!(change(&mut shown, &d, 0).is_empty());
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(ItemStack::new(crate::data::items::item_id("paper").unwrap(), 1));
        assert_eq!(kinds(&change(&mut shown, &d, 0)), [MOB_EQUIPMENT]);
        // Moved a little it stays; far off it goes along, at once.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 1.0, 0.0]);
        assert_eq!((kinds(&change(&mut shown, &d, 0)), shown.shift), (vec![SET_ACTOR_DATA], [0.0; 3]));
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 9.0, 0.0]);
        let out = change(&mut shown, &d, 0);
        assert_eq!((kinds(&out), shown.shift), (vec![SET_ACTOR_DATA, MOVE_ACTOR_ABSOLUTE], [0.0, 9.0, 0.0]));
        assert_eq!(out[1].1[1] & 2, 2, "it does not glide there");
        // Turned: by its pose alone, in the time the display takes. Moved: the actor, likewise.
        d.vals[m::DISPLAY_POS_ROT_INTERPOLATION_DURATION as usize] = Value::Int(3);
        assert!(change(&mut shown, &d, 0).is_empty());
        let go = |x: f64, yaw: f32| MobUpdate::Move {
            id: 9,
            ty: ty::ITEM_DISPLAY,
            from: s.pos,
            to: [s.pos[0] + x, s.pos[1], s.pos[2]],
            pos: x != 0.0,
            rot: yaw != 90.0,
            sync: false,
            near: false,
            yaw,
            pitch: 0.0,
            head_yaw: yaw,
            on_ground: false,
            path: Default::default(),
        };
        assert_eq!(kinds(&tell(&mut shown, go(0.0, 120.0))), [SET_ACTOR_DATA]);
        let out = tell(&mut shown, go(1.0, 120.0));
        assert_eq!((kinds(&out), out[0].1[1] & 2), (vec![MOVE_ACTOR_ABSOLUTE], 0));
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(ItemStack::EMPTY);
        assert_eq!(kinds(&change(&mut shown, &d, 0)), [REMOVE_ACTOR]);
    }

    /// A model's yaw is in its pose or, if its display glides round, its actor's: from one to the other
    /// both are told.
    #[test]
    fn a_turned_model_that_begins_to_glide_stays_turned() {
        let _content = crate::plugin::content::tests::with_test_blocks();
        let reg = crate::plugin::content::get().unwrap();
        let wheel = reg.model("flint_test:wheel").unwrap();
        let look = crate::plugin::models::Look { model: wheel.id.clone(), pose: [0.0, 0.0], axis: 1, spin: 0.0 };
        let mut d = Synced::new(ty::ITEM_DISPLAY);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(wheel.stack(reg.carrier, &look));
        let mut s = spawn(d.clone());
        s.yaw = 90.0;
        let mut shown = Shown::of(&s, false);
        for ticks in [3, 0] {
            d.vals[m::DISPLAY_POS_ROT_INTERPOLATION_DURATION as usize] = Value::Int(ticks);
            let mut out = Vec::new();
            let mut tell = || {
                out.clear();
                update(&MobUpdate::Data { id: 9, data: std::sync::Arc::new(d.clone()), dirty: 0, health: 0.0, max_health: 0.0 }, &mut shown, &mut out);
                kinds(&out)
            };
            assert_eq!(tell(), [SET_ACTOR_DATA, MOVE_ACTOR_ABSOLUTE], "{ticks}");
            assert!(tell().is_empty());
        }
    }

    /// The packets every client gets in the same words leave a mob as those of its own would.
    #[test]
    fn shared_moves_are_what_each_client_would_be_told() {
        use crate::bedrock::shared::{Say, Shared};
        use crate::game::mob::types_gen;
        let mut rng = fastrand::Rng::with_seed(31);
        let (mut told, mut own_way, mut along) = (0, 0, 0);
        for round in 0..3000 {
            let kind = rng.u16(..types_gen::COUNT as u16);
            if types::get(kind).bedrock.is_empty() || kind == ty::PLAYER {
                continue;
            }
            let mut s = spawn(Synced::new(kind));
            s.ty = kind;
            (s.yaw, s.head_yaw) = (rng.u8(..) as f32 * 360.0 / 256.0, rng.u8(..) as f32 * 360.0 / 256.0);
            let (mut alone, mut together) = (Shown::of(&s, false), Shown::of(&s, false));
            let mut base = s.pos;
            for _ in 0..12 {
                // What a tracker says of a mob in one tick.
                let mut turn = || rng.i16(-720..720) as f32 / 3.0;
                let (yaw, pitch, head_yaw) = (turn(), turn() / 8.0, turn());
                let (pos, sync, on_ground) = (rng.bool(), rng.u8(..4) == 0, rng.bool());
                let to = if pos || sync { base.map(|v| v + rng.f64() * 4.0 - 2.0) } else { base };
                let mut list = Vec::new();
                if rng.u8(..3) > 0 {
                    list.push(MobUpdate::Move { id: 9, ty: kind, from: base, to, pos: pos || sync, rot: true, sync, near: false, yaw, pitch, head_yaw, on_ground, path: Default::default() });
                    base = to;
                }
                let at = match list.first() {
                    Some(u) => u.stance().unwrap(),
                    None => Stance { ty: kind, pos: base, yaw: alone.yaw, pitch: alone.pitch, on_ground: alone.on_ground },
                };
                // (A tracker tells of a head only once it has turned.)
                if rng.bool() && !alone.faces(head_yaw) && !(sync && !list.is_empty()) {
                    list.push(MobUpdate::Head { id: 9, head_yaw, at });
                } else if let Some(MobUpdate::Move { head_yaw, sync: false, .. }) = list.first_mut() {
                    *head_yaw = alone.head_yaw;
                }
                let mut each = Vec::new();
                list.iter().for_each(|u| update(u, &mut alone, &mut each));
                let shared = Shared::new(&list);
                let mut got = Vec::new();
                for (i, u) in list.iter().enumerate() {
                    match shared.say(i, u, &mut together, true) {
                        Say::Packet(n) => {
                            let mut packet = Vec::new();
                            shared.packets.copy(&[n], &mut packet);
                            // (Its length and its id are a byte each.)
                            got.push(packet.split_off(2));
                        }
                        Say::Nothing => along += 1,
                        Say::Own => {
                            own_way += 1;
                            update(u, &mut together, &mut Vec::new());
                        }
                    }
                }
                assert!(got.len() <= 1, "{} in round {round}", types::get(kind).name);
                told += got.len();
                let stands = |s: &Shown| (s.pos, [s.yaw, s.pitch, s.head_yaw].map(byte_angle));
                assert_eq!(stands(&alone), stands(&together));
            }
        }
        assert!(told > 10_000 && own_way > 500 && along > 3000, "{told} {own_way} {along}");
    }
}
