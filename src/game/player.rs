//! A player as the simulation sees it, and its vanilla save file
//! (`<world>/players/data/<uuid>.dat`).

use super::mob::save::{uuid_of, uuid_tag};
use super::inventory::{self, Inventory};
use super::item::ItemStack;
use super::{Busy, DigOn, Edition, EventTx, PlayerSnapshot, Pos};
use crate::nbt::{self, Compound, Picked, Tag, Want};
use crate::plugin::Onlookers;
use std::borrow::Cow;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A block being mined.
#[cfg_attr(test, derive(Debug))]
pub struct Dig {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub start: u64,
    /// The side it is dug at: where its particles fly.
    pub face: u8,
    /// Last crack stage shown to others.
    pub stage: i8,
    /// It ends by itself (`Dig::WhenDue`).
    pub when_due: bool,
    /// How far it has come, tick by tick: a Bedrock game adds up what each tick does to the
    /// block, where Java's server takes the pace of the moment for all of them.
    pub done: f32,
    /// How long the block takes at the pace that Bedrock players last heard of.
    pub ticks: u16,
}

impl Dig {
    /// How far it is through by now, with what the last tick did to it.
    pub fn progress(&self, per_tick: f32, now: u64, adds_up: bool) -> f32 {
        if adds_up { self.done } else { per_tick * (now - self.start + 1) as f32 }
    }
}

/// A click that a plugin's block took. To a Java client it is a block that takes none, so its
/// game goes on as with a click on stone (`Minecraft.startUseItem`): it uses the item in the
/// main hand, then clicks with the other hand, then uses what that one holds.
#[derive(Clone, Copy)]
pub struct Answered {
    pub tick: u64,
    /// Of the last packet of these, which are numbered one after the other.
    pub seq: i32,
    pub step: ClickStep,
}

/// The packets of one press of the use button, in their order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClickStep {
    MainOnBlock,
    MainItem,
    OffOnBlock,
    OffItem,
}

/// An item being used (eaten, drunk, a shield raised...).
#[cfg_attr(test, derive(Debug))]
pub struct Using {
    pub hand: u8,
    pub start: u64,
    pub item: u16,
}

/// What else of a player's synched data others were told of, as it happened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doing {
    /// The hand that uses an item, and since when.
    pub using: Option<(u8, u64)>,
    pub spins: bool,
    pub bed: Option<[i32; 3]>,
    pub shoulders: [Option<super::Shoulder>; 2],
}

/// Lists of entities are in the order in which they came, which their ids tell. But a player
/// who comes back from death or goes to another level keeps the id, and stands at the end
/// again: after the entity that was the newest then, in the order of such arrivals.
#[derive(Clone, Copy, Default)]
#[cfg_attr(test, derive(Debug))]
pub struct Place {
    pub online: Option<(i32, u32)>,
    pub level: Option<(i32, u32)>,
}

/// Who hurt a player last (`lastHurtByMob`, which may be a player too).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HurtBy {
    /// (0 as long as nobody with that UUID was found: after the player joined.)
    pub id: i32,
    pub uuid: uuid::Uuid,
    /// The game time of the blow, and the player's own ticks since then.
    pub at: u64,
    pub ticks: i32,
}

/// What somebody plays with, as far as their game says.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct PlayedOn {
    /// The game's version (`26.4.1`, `1.26.71`).
    pub version: String,
    /// What a Java game calls itself (`vanilla`, `fabric`).
    pub brand: String,
    /// The device, which only Bedrock's tell.
    pub device: String,
    #[serde(with = "crate::replay::codec::controls")]
    pub controls: crate::plugin::Controls,
}

/// Who sees a player all the same that a plugin has hidden.
#[derive(Clone, Debug, PartialEq)]
pub enum SeenBy {
    Nobody,
    /// Those with a permission.
    Holders(String),
    /// These, wherever they are.
    Only(Vec<uuid::Uuid>),
}

pub struct Player {
    pub snap: PlayerSnapshot,
    /// The chunk section they are in and since when (`sim/sections.rs`); `id` is the level's.
    pub listed: super::sim::sections::Listed,
    /// Their place among everybody online and among the entities of their level, if that is
    /// not the one their id gives them (`Player::online_place`, `level_place`).
    pub place: Place,
    pub tx: EventTx,
    /// How many times the game put the player somewhere (`Event::places`), and the moves
    /// ignored since because its connection had not heard of the last one.
    pub placed: std::sync::atomic::AtomicU32,
    /// Which way the last of those teleports turned the player (the bits of an `f32`).
    pub placed_facing: std::sync::atomic::AtomicU32,
    pub stale_moves: u8,
    /// Their Java client loaded the resource pack built from what plugins add.
    pub has_pack: bool,
    /// Their Bedrock client has the pack that gives it Java's look (src/looks).
    pub has_look: bool,
    pub moved: bool,
    /// The tick the player last moved more than a hundredth of a block in one step (0: its
    /// last step was smaller); Bedrock shows others as moving from it (stance.rs).
    pub move_tick: u64,
    /// What there is right around them (`sim/nook.rs`).
    pub nook: parking_lot::Mutex<super::sim::nook::Nook>,
    /// What Java viewers were last told of this player's position (vanilla `ServerEntity`).
    pub tracker: super::mob::track::PlayerTracker,
    /// What `tracker` last knew the player to do.
    pub doing_told: Doing,
    pub inv: Inventory,
    /// The open screen (the inventory screen when nothing else is open).
    pub menu: super::menu::Menu,
    pub book: super::recipe_book::RecipeBook,
    /// The rule `limited_crafting`: only recipes in the book can be crafted.
    pub limited_crafting: bool,
    /// Last container id handed out (1..=99, shared by both editions' numbering).
    pub window: u8,
    /// The ender chest inventory (27 slots, vanilla `EnderItems`).
    pub ender: Vec<ItemStack>,
    /// Bumped when the ender chest inventory changes (screens skip unchanged sources).
    pub ender_version: u32,
    pub gamemode: u8,
    /// The scoreboard team the player is on.
    pub team: Option<Arc<str>>,
    /// The game mode before this one, if it ever was another (F3+F4 offers it).
    pub previous_gamemode: Option<u8>,
    /// Where the player last died: a dimension's id and a block.
    pub last_death: Option<(String, [i32; 3])>,
    pub health: f32,
    pub absorption: f32,
    pub food: u8,
    pub saturation: f32,
    pub exhaustion: f32,
    pub food_timer: u32,
    pub fall_distance: f64,
    /// A fall that ended since the advancements last looked, and how far it was
    /// (`resetFallDistance`).
    pub fell: Option<f64>,
    /// `spawnExtraParticlesOnFall`: the landing after a mace smash throws up dust.
    pub smash_landing: bool,
    /// Frost Walker and Soul Speed (sim/enchant_effects.rs).
    pub(crate) boots: super::sim::enchant_effects::Boots,
    /// What the data packs' enchantments on this player are at (sim/enchant_fx.rs).
    pub fx: Option<Box<super::enchant_fx::Worn>>,
    /// The spear's jab and charge (sim/spear.rs).
    pub(crate) spear: super::sim::spear::SpearState,
    /// The mob this player rides (sim/riding.rs).
    pub vehicle: Option<i32>,
    /// What the client knows of the mount's effects (sim/rider_news.rs).
    pub mount_news: super::sim::rider_news::MountNews,
    /// `boardingCooldown`: ticks before the player may get on something again.
    pub boarding_cooldown: i32,
    /// The walking keys the client holds (`mob::vehicle::boat::key` bits), as it last told
    /// the server (vanilla `lastClientInput`): a minecart's rider nudges it with them.
    pub ride_keys: u8,
    /// How far the stick is pushed while riding (left and ahead are positive).
    pub ride_stick: [f32; 2],
    /// The client leaves moving the living mount it steers to the server (Bedrock).
    pub server_steers: bool,
    /// The mount this player took away when leaving (vanilla `RootVehicle`: the mob and its
    /// passengers, `Attach` naming the one the player rode); loaded back on the next join.
    pub root_vehicle: Option<Compound>,
    /// The ender pearls this player had in the air when leaving (vanilla `ender_pearls`).
    pub pearls: Vec<Tag>,
    /// `currentImpulseImpactPos`: a wind charge's push spares falls ending above it. Cleared by
    /// `impulse_grace` running out on a landing.
    pub impulse_at: Option<[f64; 3]>,
    /// `currentImpulseContextResetGraceTime`.
    pub impulse_grace: u32,
    /// The last tick in which they had a map with them.
    pub maps_due: u64,
    pub dead: bool,
    pub death_ticks: u32,
    /// Vanilla `invulnerableTime`: hits within 10 ticks of the last only deal the difference.
    /// `hurtTime`: 10 after a blow in full, then down to nothing.
    pub hurt_time: u8,
    pub invulnerable: u32,
    /// For how long after a blow another one does nothing, where a plugin has said so.
    pub rest_after_hurt: Option<u32>,
    pub last_hurt: f32,
    /// Mob memories (game time): the last damage, who last hurt the player and whom the
    /// player last hurt (tamed animals avenge and help their owner with these).
    pub last_damage: Option<(super::damage::DamageKind, u64)>,
    pub hurt_by: Option<HurtBy>,
    /// The player who hurt them last, or whose wolf did (`lastHurtByPlayer`), and for how many
    /// ticks more that counts.
    pub hurt_by_player: Option<(uuid::Uuid, i32)>,
    pub hurt_mob: Option<(i32, u64)>,
    /// The damage behind the death message (`CombatTracker`; sim/commands/deaths.rs).
    pub combat: super::combat_log::CombatLog,
    /// Ticks after joining or respawning during which nothing but the void can hurt.
    pub spawn_protection: u32,
    pub sprinting: bool,
    /// Sneaking, sprinting, swimming and the pose (sim/stance.rs), and what others have been
    /// shown of them: vanilla sends the swimming flag and the pose a tick after working them
    /// out, the sneak and sprint keys at once.
    pub stance: super::stance::Stance,
    pub stance_shown: super::stance::Stance,
    /// Gliding with an elytra (`isFallFlying`, shared flag 7) and for how many ticks.
    pub fall_flying: bool,
    pub fall_fly_ticks: i32,
    pub dig: Option<Dig>,
    /// Where it last began to dig, and when (`destroyPos`, `destroyProgressStart`): it may still
    /// finish that when it had given it up. And the cracks others heard of last (`lastSentState`).
    pub dug: ([i32; 3], u64, i8),
    /// A block the client said it finished before the server agreed: it breaks when its
    /// progress reaches 1, whatever is dug by then (`hasDelayedDestroy`).
    pub late_dig: Option<Dig>,
    /// A plugin's block took the last click, which a Java client does not know.
    pub answered: Option<Answered>,
    /// The tick in which a click of the main hand did something, which ends the press
    /// (`sim/press.rs`).
    pub main_did: Option<u64>,
    /// Items whose rest a Java client has yet to be told the end of, and the tick of it.
    pub resting: Vec<(std::borrow::Cow<'static, str>, u64)>,
    pub using: Option<Using>,
    /// What a Bedrock game has yet to say of a meal.
    pub meal: super::sim::meal::Meal,
    /// Ticks since the last attack or held-item change (attack cooldown).
    pub attack_ticker: u32,
    /// The arm swing under way: the tick it began in and how long it takes (sim/arm.rs).
    pub swinging: Option<(u64, i32)>,
    /// The ticks it last hit something in (a block, an entity, a structure) and last swung at
    /// nothing, as plugins hear of it (sim/plugin_news.rs).
    pub struck: Option<u64>,
    pub missed: Option<u64>,
    /// What the combat rules keep per player (game/combat.rs).
    pub melee: super::combat::MeleeState,
    pub last_held: u16,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub xp_total: i32,
    pub score: i32,
    /// The layers of the skin that show, a bit each (every one on Bedrock).
    pub skin_parts: u8,
    pub left_handed: bool,
    /// Bad words are hidden from this player if the server has a chat filter (sim/textfilter.rs).
    pub text_filter: bool,
    pub xp_delay: u8,
    /// What the client thinks the click that comes next will come to.
    pub guess: Option<Box<crate::game::hashed::Guess>>,
    pub health_dirty: bool,
    pub xp_dirty: bool,
    /// The last thing they did to a block (as a Java client counts them) that is still to be
    /// confirmed: once a tick, after the block changes (`ackBlockChangesUpTo`).
    pub ack: i32,
    /// `postEffectsDirty`: `/posteffect` changed them, and the client hears of it with the tick.
    pub post_effects_dirty: bool,
    /// The player's age at the last level-up sound, and that sound's volume until it is heard.
    pub level_up_age: u32,
    pub level_up: Option<f32>,
    /// The level plugins last heard of (None: just joined).
    pub level_told: Option<i32>,
    /// Running mob effects, and whether what others see of them (particles, attributes)
    /// needs sending again.
    pub effects: Vec<super::effect::Effect>,
    pub effects_dirty: bool,
    /// The flags among it go out even if they are what they were (`Event::LookAgain`).
    pub flags_again: bool,
    /// Its effects changed: others are told their colours again, the same or not.
    pub effects_again: bool,
    /// Attributes with their modifiers, each one's value (by registry id), what the client
    /// was last sent, and whether they changed since.
    pub attrs: Vec<super::attribute::Attr>,
    /// What the attributes count as worn (`lastEquipmentItems`, in the order of `equipment`).
    pub worn: [ItemStack; 8],
    pub attr_values: [f64; super::attribute::COUNT],
    /// What plugins add to them for the moment (`add-bonus`): the attribute, and what it is.
    pub bonuses: Vec<(u8, super::attribute::Modifier)>,
    /// The scale the player's box has: the attribute as it was when the last turn ended
    /// (`refreshDimensions`).
    pub scale_now: f64,
    pub attrs_sent: Vec<super::attribute::Attr>,
    pub attrs_changed: bool,
    /// Which ones their save tells of (`attribute::in_use`).
    pub attrs_used: u64,
    /// Ticks since the player joined or respawned (endless effects tick by it).
    pub age: u32,
    /// The client's view distance in chunks (vanilla `ChunkMap.getPlayerViewDistance`);
    /// 0 until a Java client has told it.
    pub view: i32,
    /// The chunk radius the player's connection keeps sent right now: its tuned view
    /// distance (`net::tune`), 0 until the connection has said. Mobs are shown within it.
    pub chunk_radius: i32,
    /// A Bedrock player who hears of the mobs near them in each tick, as their line is good
    /// (mob/near_by.rs).
    pub plenty: bool,
    /// The players this player's client has a body of, in id order (sim/player_tracking.rs).
    pub sees: Vec<i32>,
    /// Burning, breath and freezing (sim/environment.rs).
    pub env: Env,
    /// The saved forms of the parrots on the left and right shoulder (empty: none), and the
    /// game time the last one landed (sim/shoulders.rs).
    pub shoulder: [Compound; 2],
    pub shoulder_since: u64,
    /// Flying, as the client last said (only counts in creative and spectator).
    pub flying: bool,
    /// Standing in portals (sim/portal.rs).
    pub portal: PortalState,
    /// Sleeping in a bed (sim/bed.rs).
    pub sleep: Sleep,
    /// Shrieker warnings (`warden_spawn_tracker`; sim/sculk.rs).
    pub warden: super::vibration::WardenTracker,
    /// Statistics (game/stats.rs). They change through `Sim::award_stat`; code that only
    /// holds the player queues with `stat_later`.
    pub stats: Box<super::stats::Stats>,
    pub stats_later: Vec<(super::stats::Stat, i32)>,
    /// They came without anything saved of them: this is their first time here.
    pub newcomer: bool,
    /// What the scoreboard criteria health, food, air, armor, xp and level last saw
    /// (vanilla `lastHealthScore` and its kin), and whether the player was dead then.
    pub scores_seen: [i32; 6],
    pub scores_of_dead: bool,
    /// The last tick in which their own turn was over with all that ends it (`Sim::turn_ends`).
    pub turn_ended: u64,
    /// What was counted since plugins heard of it, and what was in the slots then, while one listens
    /// (sim/plugin_counts.rs).
    pub counted: std::collections::BTreeMap<super::stats::Stat, i32>,
    pub carried: Option<Box<[super::item::ItemStack]>>,
    /// Items worn down since the last look: the slot, the stack before and its new damage (for
    /// the item_durability_changed advancement trigger; sim/commands/triggers.rs).
    pub wear_later: Vec<(usize, super::item::ItemStack, u16)>,
    /// Where they began to fall, to levitate and the like, for advancements (sim/commands/triggers.rs).
    pub(in crate::game) began: super::sim::Began,
    /// Whether plugins have a say in how things wear, and what waits for them: the slot, what was
    /// in it and by how much (sim/plugin_makes.rs).
    pub wear_asks: bool,
    pub wear_asked: Vec<(usize, super::item::ItemStack, i32)>,
    /// The slots (`Event::ItemBroke`) in which something broke and what it was, to tell the others.
    pub broke_later: Vec<(u8, super::item::ItemStack)>,
    /// Step, fall and gear state behind the player's game events (sim/gameevent.rs).
    pub emit: super::vibration::Emit,
    /// The entity a Bedrock touch-screen player points at, and what its interact button
    /// says (sim/touch.rs).
    pub touch: Touch,
    /// A plugin lets them fly whatever their game mode, and how fast they fly (times
    /// creative mode's speed).
    pub fly_allowed: bool,
    pub fly_speed: f32,
    /// A plugin holds them where they are (`hold-still`).
    pub held_still: bool,
    /// A plugin has them lie down or crawl (`set-pose`), and what keeps them down in their game.
    pub flat: Option<super::stance::Flat>,
    pub lid: Option<super::sim::Lid>,
    /// A plugin has their camera (`game::scene`): their body stands still and does nothing.
    pub in_scene: bool,
    /// Where it is written down what the player gets to see, while a recording is made.
    pub tape: Option<Arc<crate::replay::record::Tape>>,
    /// Which part of their level they are in, while it is in areas (`sim/areas.rs`).
    pub area: u16,
    /// They have left their body behind to watch somebody, or a recording (sim/watch.rs).
    pub(in crate::game) watching: Option<Box<super::sim::watch::Watching>>,
    /// A plugin took them out of the others' sight: of everyone (`Some(None)`), or of
    /// everyone without a permission.
    pub hidden: Option<SeenBy>,
    /// Whose games do not show their body, and nothing else is different (a plugin's doing). Sorted.
    pub out_of_view_of: Vec<uuid::Uuid>,
    /// Plugins' models on their body.
    pub wears: super::on_body::Wears,
    /// Who and what takes no notice of them (a plugin's doing).
    pub unnoticed_by: Onlookers,
    /// Why the server sent them away, if it did: they are gone in a moment.
    pub kicked: Option<Arc<crate::text::Text>>,
    /// The language of the game they play with (`de_de`).
    pub language: String,
    /// What they play with.
    pub played_on: Arc<PlayedOn>,
    /// Their game may have been told of something in the server's menu.
    pub has_menu: bool,
    /// The hidden players this one may not see, sorted.
    pub cannot_see: Vec<i32>,
    /// Whether they were online when a live update (or a backup) took the game's place.
    pub carried_over: bool,
    /// Their game went through joining again for that (sim/returning.rs): the world is not on their
    /// screen all along.
    pub told_anew: bool,
    /// The blocks plugins show this player in place of the real ones, and since when it digs at
    /// one of them, and whether that takes it any time (sim/plugin_mirages.rs).
    pub mirages: std::collections::BTreeMap<(crate::world::dim::Dim, [i32; 3]), u16>,
    /// The sea as plugins show it to them, by chunk.
    pub seas: std::collections::HashMap<(crate::world::dim::Dim, crate::world::ChunkPos), std::sync::Arc<super::mirage::Sea>>,
    /// The chunks whose leaves plugins have shake as in a storm for them.
    pub storm_leaves: std::collections::HashSet<(crate::world::dim::Dim, crate::world::ChunkPos)>,
    pub at_mirage: Option<(u64, bool)>,
    /// The lights each plugin shows this player.
    pub lights: std::collections::BTreeMap<String, Vec<crate::plugin::ShownLight>>,
    /// The lines and words that plugins have drawn for them (sim/plugin_drawings.rs).
    pub drawings: super::drawing::Drawings,
    /// The channels that mods in their game listen to (`plugin::mods`).
    pub mod_channels: Vec<String>,
    /// The time of day and the weather (rain, thunder) a plugin shows them.
    pub(in crate::game) own_time: Option<super::sim::OwnTime>,
    /// Clocks that show them another time than the world's (`set-player-clock`).
    pub(in crate::game) own_clocks: Vec<(usize, super::sim::OwnTime)>,
    pub own_weather: Option<(f32, f32)>,
    /// The rain and thunder they are told of where it is not the same everywhere (`skies`).
    pub sky: Option<(f32, f32)>,
    /// How many chunks far a plugin lets them see, instead of what the server says.
    pub own_view: Option<i32>,
    /// How much nearer plugins bring what they see, and what of it their game knows.
    pub zoom: super::zoom::Zoom,
    /// How a plugin has the name above their head look.
    pub name_tag: Option<crate::plugin::NameTag>,
    /// How long a message takes there and back, as last measured (milliseconds).
    pub ping: Option<u32>,
    /// What the anti-cheat knows of how they play (sim/guard.rs).
    pub guard: Box<super::guard::Guard>,
    /// Everything else from the save file, written back unchanged.
    pub extra: Compound,
    /// Hears every sound of the level, however far (tests of mobs that wander).
    #[cfg(test)]
    pub all_ears: bool,
}

/// What a Bedrock player points at (the client's Interact "mouse over"), and the text the
/// interact button of touch screens was last given (empty: no button).
#[derive(Clone, Debug, Default)]
pub struct Touch {
    pub target: i32,
    pub text: Cow<'static, str>,
    /// What a plugin has it say for who points at this player.
    pub own: Option<Arc<str>>,
}

/// Where it is saved which of the worlds plugins made the player is in (`Dim::made`).
pub(super) const WORLD_NUMBER: &str = "flint:world";

/// The order vanilla writes a player's fields in (`saveWithoutId` and each class's
/// `addAdditionalSaveData`): `/data get` shows fields that share a hash bucket in it.
const FIELDS: [&str; 67] = [
    "Pos", "Motion", "Rotation", "fall_distance", "Fire", "Air", "OnGround", "Invulnerable", "PortalCooldown", "invulnerable_time", "UUID", "CustomName", "CustomNameVisible",
    "Silent", "NoGravity", "Glowing", "TicksFrozen", "HasVisualFire", "Tags", "data",
    "Health", "HurtTime", "DeathTime", "AbsorptionAmount", "current_impulse_context_reset_grace_time", "current_explosion_impact_pos", "attributes", "active_effects", "FallFlying",
    "sleeping_pos", "Brain", "last_hurt_by_player", "last_hurt_by_player_memory_time", "last_hurt_by_mob", "ticks_since_last_hurt_by_mob", "equipment", "locator_bar_icon",
    "DataVersion", "Inventory", "SelectedItemSlot", "SleepTimer", "XpP", "XpLevel", "XpTotal", "XpSeed", "Score", "foodLevel", "foodTickTimer", "foodSaturationLevel",
    "foodExhaustionLevel", "abilities", "EnderItems", "LastDeathLocation",
    "warden_spawn_tracker", "playerGameType", "previousPlayerGameType", "seenCredits", "entered_nether_pos", "last_explosion_impact_pos", "RootVehicle", "recipeBook", "Dimension",
    "respawn", "spawn_extra_particles_on_fall", "raid_omen_position", "ender_pearls", "post_effects",
];

/// Where the shoulder parrots are saved (vanilla ServerPlayer).
const SHOULDER_KEYS: [&str; 2] = ["ShoulderEntityLeft", "ShoulderEntityRight"];

/// `Entity.getMaxAirSupply`: what a player has who breathes freely.
pub const MAX_AIR: i32 = 300;

/// What the world is doing to a player: vanilla `remainingFireTicks` (below 0: ticks of
/// standing in fire before catching it), `airSupply`, `ticksFrozen` and the state the
/// environment tick keeps between ticks.
#[derive(Clone, Debug)]
pub struct Env {
    pub fire: i32,
    /// What set them alight, until plugins are asked about it (sim/plugin_fights.rs).
    pub lit: Option<super::sim::plugin_fights::Lit>,
    /// Whether it was seen burning after its last turn (vanilla's shared flag, set in `baseTick`).
    pub burns: bool,
    pub air: i32,
    pub frozen: i32,
    pub in_powder_snow: bool,
    /// Touching water (`isInWater`), as of the last environment tick.
    pub in_water: bool,
    /// The eyes were under water last tick.
    pub under: bool,
    pub in_lava: bool,
    /// Holding the sneak key (careful steps don't burn on magma blocks).
    pub sneaking: bool,
    pub extinguish_cooldown: i32,
    /// `movementThisTick`: the moves whose blocks count at the next environment tick, and how
    /// often the player had been put somewhere (`placed`) when they were made.
    pub moves: Vec<super::mob::way::Move>,
    pub moves_since: u32,
    /// The client's moves since the last tick.
    pub steps: super::sim::player_moves::Steps,
    /// `stuckSpeedMultiplier`: what a cobweb, berry bush or powder snow makes of the next move.
    pub held: [f64; 3],
    /// Water touched on the way since the last environment tick: it catches a fall.
    pub touched_water: bool,
    /// How deep in lava (`getFluidHeight`).
    pub lava_depth: f64,
    /// The air supply the client was last told.
    pub air_sent: i32,
    /// Arrows and bee stingers stuck in the player, and what counts down to the next one
    /// falling out.
    pub arrows: i32,
    pub stingers: i32,
    pub stuck: [super::effect::Stuck; 2],
}

/// Sleeping in a bed: vanilla `sleepingPos` and `Player.sleepCounter`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sleep {
    /// The bed block slept in (its head), while asleep.
    pub bed: Option<[i32; 3]>,
    /// Ticks asleep (up to 100: sleeping long enough to skip the night), then ticks since
    /// waking (back to 0 at 110).
    pub counter: i32,
}

/// Which kind of portal a player stands in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PortalKind {
    Nether,
    End,
    /// End gateways (they lead somewhere in the same dimension).
    Gateway,
}

/// Time spent in a portal (vanilla `PortalProcessor`).
#[derive(Clone, Copy, Debug)]
pub struct PortalTimer {
    pub kind: PortalKind,
    /// The portal block the player went in by (the exit lines up with it).
    pub entry: [i32; 3],
    pub time: i32,
    pub inside: bool,
}

/// A trip through a portal, from where the player stands in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortalTrip {
    pub kind: PortalKind,
    pub entry: [i32; 3],
    pub dim: crate::world::dim::Dim,
    pub pos: [f64; 3],
    /// A spectator clicked on the portal: they need not stand in it.
    pub clicked: bool,
}

/// A player's portal state: vanilla `portalProcess`, `portalCooldown` and
/// `isChangingDimension`, and the end credits (`wonGame`).
#[derive(Clone, Copy, Debug, Default)]
pub struct PortalState {
    pub timer: Option<PortalTimer>,
    /// Ticks before portals work again after a trip; standing in a portal keeps it up.
    pub cooldown: i32,
    /// Between a trip and the client's first movement in the new dimension.
    pub changing: bool,
    /// On the way through a portal whose far side is not there yet (`sim/land.rs`).
    pub trip: Option<PortalTrip>,
    /// Watching the end credits: leaving them respawns the player.
    pub won_game: bool,
}

impl Default for Env {
    fn default() -> Env {
        Env { fire: 0, lit: None, burns: false, air: 300, steps: Default::default(), frozen: 0, in_powder_snow: false, in_water: false, under: false, in_lava: false, sneaking: false, extinguish_cooldown: 0, moves: Vec::new(), moves_since: 0, held: [0.0; 3], touched_water: false, lava_depth: 0.0, air_sent: 300, arrows: 0, stingers: 0, stuck: Default::default() }
    }
}

impl Player {
    /// The post-processing shaders `/posteffect` gave the player (saved as `post_effects`).
    pub fn post_effects(&self) -> Vec<String> {
        match self.extra.get("post_effects") {
            Some(Tag::List(_, l)) => l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect(),
            _ => Vec::new(),
        }
    }

    pub fn set_post_effects(&mut self, list: Vec<String>) {
        self.extra.insert("post_effects", Tag::List(8, list.into_iter().map(Tag::String).collect()));
        self.post_effects_dirty = true;
    }

    /// `sendPostEffects`.
    pub fn tell_post_effects(&mut self) {
        self.post_effects_dirty = false;
        self.send(super::Event::Cmd(Arc::new(super::command_out::CmdEvent::PostEffects(self.post_effects()))));
    }

    pub fn online_place(&self) -> (i32, u32) {
        self.place.online.unwrap_or((self.snap.id, 0))
    }
    pub fn level_place(&self) -> (i32, u32) {
        self.place.level.unwrap_or((self.snap.id, 0))
    }
    /// The player dies here (vanilla `setLastDeathLocation`).
    pub fn died_here(&mut self) -> super::DeathPlace {
        let (dim, p) = (self.snap.dim, self.snap.pos);
        let pos = [p.x, p.y, p.z].map(|v| v.floor() as i32);
        self.last_death = Some((dim.key().to_string(), pos));
        (dim, pos)
    }

    /// The open screen with the storage behind it, for applying clicks.
    pub fn view(&mut self) -> super::menu::View<'_> {
        let creative = self.gamemode == 1;
        let mut v = super::menu::View::new(&mut self.inv, &mut [], &mut self.menu, creative);
        v.only = self.limited_crafting.then_some(&self.book.known);
        v
    }

    /// The grid beside the inventory was changed by something other than a click
    /// (`InventoryMenu.slotsChanged`): what it makes now.
    pub fn own_grid_changed(&mut self) {
        let mut own = super::menu::Menu::inventory();
        let mut v = super::menu::View::new(&mut self.inv, &mut [], &mut own, false);
        v.only = self.limited_crafting.then_some(&self.book.known);
        v.update_result();
    }

    /// Close the open screen: the cursor and any crafting grid go back into the inventory.
    /// Returns what did not fit, and the window of the container screen closed (None when
    /// it was the inventory screen). `gone`: the player goes too, and nothing goes back.
    pub fn close_menu(&mut self, gone: bool) -> (inventory::Drops, Option<u8>) {
        let drops = self.view().close(gone);
        let closed = (self.menu.kind != super::menu::MenuKind::Inventory).then_some(self.menu.window);
        if closed.is_some() {
            self.menu = super::menu::Menu::inventory();
            if self.snap.edition == Edition::Java {
                self.inv.take_back();
            }
        }
        (drops, closed)
    }

    /// The next container id (vanilla's 1..=100; Bedrock's end at 99).
    pub fn next_window(&mut self) -> u8 {
        let most = if self.snap.edition == Edition::Java { 100 } else { 99 };
        self.window = self.window % most + 1;
        self.window
    }

    /// A running effect, if any.
    pub fn effect(&self, id: u8) -> Option<&super::effect::Effect> {
        self.effects.iter().find(|e| e.id == id)
    }

    /// The level of an effect counted from 1 (0 when it is not running).
    pub fn effect_level(&self, id: u8) -> u32 {
        self.effect(id).map_or(0, |e| e.amplifier as u32 + 1)
    }

    /// An attribute's current value.
    pub fn attr(&self, id: u8) -> f64 {
        self.attr_values[id as usize]
    }

    pub fn max_health(&self) -> f32 {
        self.attr(super::attribute::MAX_HEALTH) as f32
    }

    pub fn max_absorption(&self) -> f32 {
        self.attr(super::attribute::MAX_ABSORPTION) as f32
    }

    /// Work the attributes out again after worn items, effects or sprinting changed.
    pub fn refresh_attrs(&mut self) {
        let list = super::attribute::snapshot(self);
        self.attrs_used |= super::attribute::in_use(&list);
        self.attr_values = super::attribute::values(&list);
        self.attrs = list;
        self.attrs_changed = true;
    }

    /// Health and absorption shrink to fit their maximum (`onAttributeUpdated` for the two):
    /// at the end of the player's tick, or when an effect ends or changes. Until then a player
    /// may have more than the new maximum, and the size from before.
    pub fn fit_health(&mut self) {
        self.scale_now = self.attr(super::attribute::SCALE);
        let (mh, ma) = (self.max_health(), self.max_absorption());
        if self.health > mh {
            self.health = mh;
            self.health_dirty = true;
        }
        if self.absorption > ma {
            self.absorption = ma;
            self.health_dirty = true;
        }
    }

    /// What was in an armour slot is gone without `onEquipItem` (worn out, cleared, dropped at
    /// death), or replaced by more of the same: only what comes next is heard.
    pub fn forget_worn(&mut self, slot: usize) {
        if let (Some(a), Some(i)) = (self.emit.armor.as_mut(), super::sim::equip::WORN.iter().position(|s| *s == slot)) {
            a[i] = 0;
        }
    }

    /// What is in this slot now got there without `onEquipItem`: nobody hears of it.
    pub fn hush_worn(&mut self, slot: usize) {
        if let (Some(a), Some(i)) = (self.emit.armor.as_mut(), super::sim::equip::WORN.iter().position(|s| *s == slot)) {
            a[i] = self.inv.at(slot).id;
        }
    }

    /// `LivingEntity.detectEquipmentUpdates`: what is worn and held counts for the attributes
    /// from the player's tick on, not from the moment it is put on.
    pub fn dress(&mut self) {
        let mut worn = self.equipment().into_iter().chain(self.inv.tack.iter().cloned());
        self.worn = std::array::from_fn(|_| worn.next().unwrap_or(ItemStack::EMPTY));
        self.refresh_attrs();
    }

    /// Whether `dress` has something to do.
    pub fn changed_clothes(&self) -> bool {
        let s = &self.inv.slots;
        let now = [self.inv.held(), &s[inventory::OFFHAND], &s[inventory::FEET], &s[inventory::LEGS], &s[inventory::CHEST], &s[inventory::HEAD]];
        now.into_iter().chain(&self.inv.tack).zip(&self.worn).any(|(a, b)| a != b)
    }

    /// What goes with the login and every respawn.
    pub fn spawn_info(&self) -> super::SpawnInfo {
        super::SpawnInfo { previous_gamemode: self.previous_gamemode, last_death: self.last_death.clone(), portal_cooldown: self.portal.cooldown }
    }

    pub fn new(snap: PlayerSnapshot, tx: EventTx, gamemode: u8) -> Player {
        // Bedrock's skins come whole; a Java client says which layers it shows.
        let skin_parts = if snap.edition == super::Edition::Bedrock { 0x7f } else { 0 };
        let grounded = snap.pos.on_ground;
        Player {
            snap,
            listed: Default::default(),
            place: Default::default(),
            tx,
            placed: Default::default(),
            placed_facing: Default::default(),
            stale_moves: 0,
            has_pack: false,
            has_look: false,
            moved: false,
            move_tick: 0,
            nook: Default::default(),
            tracker: Default::default(),
            doing_told: Default::default(),
            inv: Inventory::default(),
            menu: super::menu::Menu::inventory(),
            ender: vec![ItemStack::EMPTY; 27],
            ender_version: 0,
            window: 0,
            book: Default::default(),
            limited_crafting: false,
            gamemode,
            team: None,
            health: 20.0,
            absorption: 0.0,
            effects: Vec::new(),
            effects_dirty: false,
            flags_again: false,
            effects_again: false,
            worn: std::array::from_fn(|_| ItemStack::EMPTY),
            attrs: Vec::new(),
            attrs_used: 0,
            attr_values: super::attribute::values(&[]),
            bonuses: Vec::new(),
            scale_now: 1.0,
            attrs_sent: Vec::new(),
            attrs_changed: false,
            age: 0,
            view: 0,
            chunk_radius: 0,
            plenty: false,
            sees: Vec::new(),
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            food_timer: 0,
            fall_distance: 0.0,
            fell: None,
            smash_landing: false,
            boots: Default::default(),
            fx: None,
            spear: Default::default(),
            vehicle: None,
            mount_news: Default::default(),
            boarding_cooldown: 0,
            ride_keys: 0,
            ride_stick: [0.0; 2],
            server_steers: false,
            root_vehicle: None,
            pearls: Vec::new(),
            impulse_at: None,
            impulse_grace: 0,
            maps_due: 0,
            dead: false,
            death_ticks: 0,
            previous_gamemode: None,
            last_death: None,
            hurt_time: 0,
            invulnerable: 0,
            rest_after_hurt: None,
            last_hurt: 0.0,
            last_damage: None,
            hurt_by: None,
            hurt_by_player: None,
            hurt_mob: None,
            combat: Default::default(),
            spawn_protection: 60,
            sprinting: false,
            stance: Default::default(),
            stance_shown: Default::default(),
            fall_flying: false,
            fall_fly_ticks: 0,
            dig: None,
            dug: Default::default(),
            late_dig: None,
            answered: None,
            main_did: None,
            resting: Vec::new(),
            using: None,
            meal: Default::default(),
            attack_ticker: 0,
            swinging: None,
            struck: None,
            missed: None,
            melee: super::combat::MeleeState { grounded, ..Default::default() },
            last_held: 0,
            xp_level: 0,
            xp_progress: 0.0,
            xp_total: 0,
            skin_parts,
            left_handed: false,
            text_filter: false,
            score: 0,
            xp_delay: 0,
            guess: None,
            health_dirty: true,
            ack: 0,
            xp_dirty: true,
            post_effects_dirty: false,
            level_up_age: 0,
            level_up: None,
            level_told: None,
            env: Env::default(),
            shoulder: [Compound::new(), Compound::new()],
            shoulder_since: 0,
            flying: false,
            portal: PortalState::default(),
            sleep: Sleep::default(),
            warden: Default::default(),
            stats: Default::default(),
            stats_later: Vec::new(),
            newcomer: false,
            scores_seen: [i32::MIN; 6],
            scores_of_dead: false,
            turn_ended: u64::MAX,
            counted: Default::default(),
            carried: None,
            wear_later: Vec::new(),
            began: Default::default(),
            wear_asks: false,
            wear_asked: Vec::new(),
            broke_later: Vec::new(),
            emit: Default::default(),
            touch: Touch::default(),
            fly_allowed: false,
            fly_speed: 1.0,
            held_still: false,
            flat: None,
            lid: None,
            in_scene: false,
            tape: None,
            area: 0,
            watching: None,
            hidden: None,
            out_of_view_of: Vec::new(),
            wears: Default::default(),
            unnoticed_by: Onlookers::empty(),
            kicked: None,
            language: "en_us".into(),
            played_on: Default::default(),
            has_menu: true,
            cannot_see: Vec::new(),
            carried_over: false,
            told_anew: false,
            mirages: Default::default(),
            seas: Default::default(),
            storm_leaves: Default::default(),
            at_mirage: None,
            lights: Default::default(),
            drawings: Default::default(),
            mod_channels: Vec::new(),
            own_time: None,
            own_view: None,
            own_clocks: Vec::new(),
            zoom: Default::default(),
            own_weather: None,
            sky: None,
            name_tag: None,
            ping: None,
            guard: Default::default(),
            extra: Compound::new(),
            #[cfg(test)]
            all_ears: false,
        }
    }

    /// Whether mobs take notice of the player, and come into the world on their account.
    pub fn draws_mobs(&self) -> bool {
        self.gamemode != 3 && !self.unnoticed_by.contains(Onlookers::MOBS)
    }

    /// Whether pressure plates, sculk and the ground take notice of the player.
    pub fn stirs_blocks(&self) -> bool {
        self.gamemode != 3 && !self.unnoticed_by.contains(Onlookers::BLOCKS)
    }

    /// Whether the player picks up what lies about.
    pub fn picks_up(&self) -> bool {
        self.gamemode != 3 && !self.unnoticed_by.contains(Onlookers::ITEMS)
    }

    /// Creative and spectator players may fly, and whom a plugin lets
    /// (`getAbilities().mayfly`).
    pub fn may_fly(&self) -> bool {
        self.gamemode == 1 || self.gamemode == 3 || self.fly_allowed
    }

    /// Flying, if they may (`getAbilities().flying`).
    pub fn is_flying(&self) -> bool {
        self.flying && self.may_fly()
    }

    /// A new body flies if it is a spectator's. It starts in the world's `default` mode, and who
    /// goes on in a creative one from there is still up in the air for the server (vanilla's
    /// `updatePlayerAbilities`; the client does not fly).
    pub fn lands_in_a_new_body(&mut self, default: u8) {
        self.resting.clear();
        let java = self.snap.edition == Edition::Java;
        let flies = self.gamemode == 3 || java && self.gamemode == 1 && default == 3;
        if self.flying && !flies && !java {
            self.flying = false;
            self.send_flight();
        }
        self.flying = flies;
        // It knows nothing of what the old one was at.
        self.swinging = None;
        (self.fall_flying, self.fall_fly_ticks) = (false, 0);
        (self.impulse_at, self.smash_landing) = (None, false);
        (self.impulse_grace, self.boarding_cooldown, self.portal.cooldown) = (0, 0, 0);
        // Its screens are counted anew.
        if java {
            self.window = 0;
            self.inv.count_anew();
        }
    }

    /// Tell the client whether and how it may fly.
    pub fn send_flight(&self) {
        self.send(super::Event::Flight(self.flight()));
    }

    /// Whether their keys take them nowhere, as a plugin wants it.
    pub fn stays_put(&self) -> bool {
        self.held_still || self.in_scene || self.flat == Some(super::stance::Flat::Lying)
    }

    pub fn flight(&self) -> super::Flight {
        super::Flight { allowed: self.fly_allowed, flying: self.flying, speed: self.fly_speed, walk: self.walk_for_view(), still: self.stays_put() }
    }

    /// Their save's speeds in the air (times the usual one) and on foot, which other servers let
    /// be changed.
    pub fn saved_speeds(&self) -> (f32, f32) {
        let of = |name: &str, usual: f32| self.extra.compound("abilities").and_then(|a| a.get(name)).and_then(Tag::as_f64).map_or(usual, |v| v as f32);
        (of("flySpeed", 0.05) / 0.05, of("walkSpeed", 0.1))
    }

    #[inline]
    pub fn send(&self, ev: super::Event) {
        self.send_shared(Arc::new(ev));
    }

    /// Send what others are sent as well.
    pub fn send_shared(&self, ev: Arc<super::Event>) {
        if let Some(pos) = ev.places() {
            self.placed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.placed_facing.store(pos.yaw.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
        self.guard.hears(&ev);
        if let Some(t) = &self.tape {
            t.take_shown(self.snap.id, self.snap.dim, &ev);
        }
        let _ = self.tx.send(ev);
    }

    /// Send a sound that no plugin is to have a say in (`Tx::sift`).
    pub fn send_unshaped(&self, ev: super::Event) {
        let ev = Arc::new(ev);
        if let Some(t) = &self.tape {
            t.take_shown(self.snap.id, self.snap.dim, &ev);
        }
        let _ = self.tx.send_through(ev);
    }

    /// Whether a position the client's connection took after `placed` teleports is from before
    /// the last one: the two crossed on their way. It would put the player back, and the next
    /// one would look like a fall. (After two seconds of it the client is believed.)
    pub fn stale_move(&mut self, placed: u32) -> bool {
        let stale = placed != self.placed.load(std::sync::atomic::Ordering::Relaxed) && self.stale_moves < 40;
        self.stale_moves = if stale { self.stale_moves + 1 } else { 0 };
        stale
    }

    /// Whether they are in a recording's world, which has a time and a weather of its own.
    pub fn at_a_show(&self) -> bool {
        self.watching.as_ref().is_some_and(|w| matches!(w.what, super::sim::watch::What::Show(_)))
    }

    /// Survival or adventure: takes damage, gets hungry, drops what it mines.
    #[inline]
    pub fn survival_like(&self) -> bool {
        self.gamemode == 0 || self.gamemode == 2
    }

    /// What others see of the player: its effects, and whether it burns or shivers.
    pub fn look(&self) -> super::effect::Look {
        let mut l = super::effect::look(&self.effects);
        l.on_fire = self.env.burns;
        l.frozen = self.env.frozen;
        (l.arrows, l.stingers) = (self.env.arrows, self.env.stingers);
        l.gliding = self.fall_flying;
        l.stance = self.stance_shown;
        l.health = self.health.max(0.0);
        (l.left_handed, l.skin_parts) = (self.left_handed, self.skin_parts);
        (l.absorption, l.score) = (self.absorption, self.score);
        l.breathless = MAX_AIR - self.env.air;
        l.spectator = self.gamemode == 3;
        if l.spectator {
            // `ServerPlayer.updateInvisibilityStatus`: no swirls around somebody nobody sees.
            l.particles.clear();
            l.bedrock = 0;
        }
        if l.spectator || self.effects.is_empty() {
            // (Whether the last swirls were a beacon's stays as it was.)
            l.ambient = self.snap.look.ambient;
        }
        l
    }

    /// Whoever comes to see the player from now on is told its attributes as they are.
    pub fn show_attrs(&mut self) {
        self.snap.attrs = Arc::new(self.attrs.iter().filter(|a| a.synced() && !a.is_default()).cloned().collect());
    }

    /// Others come to see a new body from now on: the player just came into the world.
    pub fn new_body(&mut self) {
        self.tracker = super::mob::track::PlayerTracker::start(&self.snap.pos, self.melee.server_vel, self.melee.grounded);
    }

    /// Where Java clients that see the player have the body.
    pub fn told_at(&self) -> super::EntityToldAt {
        let pos = &self.snap.pos;
        self.tracker.told().unwrap_or(super::EntityToldAt { pos: self.feet(), vel: [0.0; 3], yaw: pos.yaw, pitch: pos.pitch, head: pos.yaw })
    }

    /// Where the feet are.
    pub fn feet(&self) -> [f64; 3] {
        [self.snap.pos.x, self.snap.pos.y, self.snap.pos.z]
    }

    /// `EntityDimensions.scale`, which counts in small numbers.
    pub(super) fn scaled(&self, d: f64) -> f64 {
        (d as f32 * self.scale() as f32) as f64
    }

    /// `getDimensions(pose)`: the width of the box; sleepers are small cubes, not scaled.
    pub fn width(&self) -> f64 {
        self.scaled(super::stance::width(self.stance.pose))
    }

    /// The height of the box: lower for sneaking, crawling, swimming and gliding players.
    pub fn height(&self) -> f64 {
        self.scaled(super::stance::height(self.stance.pose))
    }

    pub fn eye_height(&self) -> f64 {
        self.scaled(super::stance::eye_height(self.stance.pose))
    }

    /// The `scale` attribute (a sleeper's box ignores it).
    pub fn scale(&self) -> f64 {
        if self.stance.pose == super::stance::pose::SLEEPING { 1.0 } else { self.scale_now }
    }

    /// The player's box, which follows its pose.
    pub fn bb(&self) -> super::physics::Aabb {
        super::physics::Aabb::at(self.feet(), self.width(), self.height())
    }

    pub fn eye(&self) -> [f64; 3] {
        [self.snap.pos.x, self.snap.pos.y + self.eye_height(), self.snap.pos.z]
    }

    /// The stack in `slot` is moved elsewhere or replaced as a whole. If it is in use, the end of
    /// that is heard, as of nothing that is used up.
    pub fn put_away(&mut self, slot: usize) {
        self.emit.put_away |= self.emit.using.is_some_and(|u| u.slot == slot);
    }

    /// `entityInteractionRange`: how far it reaches to mobs. (Creative players have +2 on the
    /// attribute, and +0.5 for blocks: `attribute::snapshot`.)
    pub fn entity_reach(&self) -> f64 {
        self.attr(super::mob::types_gen::attr::ENTITY_INTERACTION_RANGE)
    }

    /// `blockInteractionRange`. A Bedrock client reaches further than a Java one by itself (5
    /// blocks, and 12 in creative): what its own client lets it do must not be refused.
    pub fn block_reach(&self) -> f64 {
        let creative = self.gamemode == 1;
        let reach = self.use_reach();
        match self.snap.edition {
            Edition::Bedrock => reach.max(if creative { 12.0 } else { 5.0 }),
            Edition::Java => reach,
        }
    }

    /// `blockInteractionRange` for an item that looks for a block itself (buckets, boats).
    pub fn use_reach(&self) -> f64 {
        self.attr(super::mob::types_gen::attr::BLOCK_INTERACTION_RANGE)
    }

    /// `isWithinEntityInteractionRange(box, buffer)`: from the eyes to the nearest point of the
    /// box.
    pub fn reaches_entity(&self, bb: &super::physics::Aabb, buffer: f64) -> bool {
        self.near(bb, self.entity_reach() + buffer)
    }

    /// `isWithinBlockInteractionRange(pos, buffer)`.
    pub fn reaches_block(&self, pos: [i32; 3], buffer: f64) -> bool {
        let min = pos.map(|c| c as f64);
        self.near(&super::physics::Aabb { min, max: min.map(|c| c + 1.0) }, self.block_reach() + buffer)
    }

    /// Whether the box is less than this far from the eyes.
    fn near(&self, bb: &super::physics::Aabb, far: f64) -> bool {
        let eye = self.eye();
        let d2: f64 = (0..3).map(|a| (bb.min[a] - eye[a]).max(eye[a] - bb.max[a]).max(0.0).powi(2)).sum();
        d2 < far * far
    }

    /// Award a statistic at the player's next tick (for code without the game at hand).
    pub fn stat_later(&mut self, stat: super::stats::Stat, n: i32) {
        self.stats_later.push((stat, n));
    }

    pub fn add_exhaustion(&mut self, e: f32) {
        if self.survival_like() {
            self.exhaustion = (self.exhaustion + e).min(40.0);
        }
    }

    /// Experience needed to go from `level` to the next (vanilla `getXpNeededForNextLevel`).
    pub fn xp_needed(level: i32) -> i32 {
        if level >= 30 {
            (level - 30).wrapping_mul(9).wrapping_add(112)
        } else if level >= 15 {
            37 + (level - 15) * 5
        } else {
            7 + level * 2
        }
    }

    /// `Inventory.add`: what there is no room for comes back, but in creative mode it is gone.
    pub fn add_item(&mut self, stack: ItemStack) -> ItemStack {
        let left = self.inv.add(stack);
        if self.gamemode == 1 { ItemStack::EMPTY } else { left }
    }

    pub fn give_xp(&mut self, n: i32) {
        // (Both run over as Java's numbers do: past the largest one, the total is 0.)
        self.score = self.score.wrapping_add(n);
        self.xp_progress += n as f32 / Self::xp_needed(self.xp_level) as f32;
        self.xp_total = self.xp_total.wrapping_add(n).max(0);
        while self.xp_progress < 0.0 {
            let f = self.xp_progress * Self::xp_needed(self.xp_level) as f32;
            if self.xp_level > 0 {
                self.xp_level -= 1;
                self.xp_progress = 1.0 + f / Self::xp_needed(self.xp_level) as f32;
            } else {
                (self.xp_level, self.xp_progress, self.xp_total) = (0, 0.0, 0);
            }
        }
        while self.xp_progress >= 1.0 {
            self.xp_progress = (self.xp_progress - 1.0) * Self::xp_needed(self.xp_level) as f32;
            self.xp_level += 1;
            self.xp_progress /= Self::xp_needed(self.xp_level) as f32;
            self.levelled_up();
        }
        self.xp_dirty = true;
    }

    /// `Player.giveExperienceLevels`: every fifth level is heard, at most once in five seconds.
    fn levelled_up(&mut self) {
        if self.xp_level % 5 == 0 && self.age > self.level_up_age + 100 {
            self.level_up_age = self.age;
            self.level_up = Some((self.xp_level as f32 / 30.0).min(1.0) * 0.75);
        }
    }

    /// Whole levels given or taken (`/xp add .. levels`).
    pub fn give_levels(&mut self, n: i32) {
        self.xp_level = self.xp_level.saturating_add(n);
        // Down to level 0 the started level stays; only below it all is gone.
        if self.xp_level < 0 {
            self.xp_level = 0;
            self.xp_progress = 0.0;
            self.xp_total = 0;
        }
        if n > 0 {
            self.levelled_up();
        }
        self.xp_dirty = true;
    }

    /// `Entity.onGround`: what the client last said, corrected by every tick of the server's own
    /// copy of the player (whoever stands does so also right after a teleport, which clients
    /// answer with "in the air").
    pub fn on_ground(&self) -> bool {
        self.melee.grounded
    }

    /// The server turns its body and head.
    pub fn faces(&mut self, rot: [f32; 2]) {
        [self.snap.pos.yaw, self.snap.pos.pitch] = rot;
        self.moved = true;
        // (Later than any teleport before it.)
        self.tracker.facing = rot[0];
        self.tracker.placed = self.placed.load(std::sync::atomic::Ordering::Relaxed);
    }

    /// What it stands on is to be looked for here: where it was last asked, or right below it if
    /// it was put elsewhere since. Nowhere for who is in the air.
    pub fn footing(&self) -> Option<super::combat::Footing> {
        let (f, at) = (self.melee.footing, self.feet());
        let near = (0..3).all(|a| (f.at[a] - at[a]).abs() < 1.0);
        self.melee.grounded.then_some(if near { f } else { super::combat::Footing { at, came: [0.0; 3] } })
    }

    /// `Entity.setOnGroundWithMovement`, after a move by `came` to `at`.
    pub fn stands(&mut self, on_ground: bool, at: [f64; 3], came: [f64; 3]) {
        (self.melee.grounded, self.melee.footing) = (on_ground, super::combat::Footing { at, came });
    }

    /// Experience dropped on death (vanilla: 7 per level, at most 100).
    pub fn death_xp(&self) -> i32 {
        (self.xp_level * 7).min(100)
    }

    /// Four points of exhaustion cost one of saturation, or else one of food (`FoodData.tick`).
    pub fn tires(&mut self, hungrier: bool) {
        self.exhaustion -= 4.0;
        if self.saturation > 0.0 {
            self.saturation = (self.saturation - 1.0).max(0.0);
        } else if hungrier {
            self.food = self.food.saturating_sub(1);
        }
        self.health_dirty = true;
    }

    /// `LivingEntity.isAlive`: not dead, nor out of the world to read the End's poem.
    pub fn alive(&self) -> bool {
        !self.dead && self.health > 0.0 && !self.portal.won_game
    }

    /// `Entity.isRemoved`: a second after dying the body is taken out of the world
    /// (`LivingEntity.tickDeath`), and at once when the credits begin (`showEndCredits`).
    pub fn body_gone(&self) -> bool {
        self.dead && self.death_ticks >= 20 || self.portal.won_game
    }

    /// Dead, and nothing more happens to the body. (On Mojang's Bedrock server that is so at once.)
    pub fn laid_to_rest(&self) -> bool {
        self.body_gone() || self.dead && self.snap.edition == super::Edition::Bedrock
    }

    /// A dead Java player whose body is gone sees nobody and nothing until it respawns, and nor
    /// does anybody who reads the End's poem.
    pub fn unseeing(&self) -> bool {
        self.portal.won_game || self.snap.edition == super::Edition::Java && self.body_gone()
    }

    /// Whether the world around the player goes on (`ChunkMap.skipPlayer`, `updatePlayerStatus`): it
    /// stands still around a body that is gone, so what somebody dropped waits for them, and
    /// around `spectators` if a game rule says so.
    pub fn keeps_going(&self, spectators: bool) -> bool {
        (spectators || self.gamemode != 3) && !self.unseeing()
    }

    /// The chunk the player is in.
    pub fn chunk(&self) -> (i32, i32) {
        ((self.snap.pos.x.floor() as i32) >> 4, (self.snap.pos.z.floor() as i32) >> 4)
    }

    /// Whether `inventory_news` may come to something.
    pub fn has_inventory_news(&self) -> bool {
        self.inv.may_have_changed(if self.menu.kind == super::menu::MenuKind::Inventory { 0 } else { self.menu.window })
    }

    /// The slots that changed since the last look (`Inventory::take_changed`). New items may teach
    /// plugins' recipes.
    pub fn inventory_news(&mut self) -> u64 {
        let screen = if self.menu.kind == super::menu::MenuKind::Inventory { 0 } else { self.menu.window };
        // (Mostly at the end; a crafter has its result behind them.)
        let shown = screen == 0 || self.menu.slots.iter().rev().any(|s| matches!(s.at, super::menu::At::Inv(_)));
        let news = self.inv.take_changed(screen, shown, self.menu.kind == super::menu::MenuKind::Crafter);
        if news == 0 {
            return 0;
        }
        let changed: Vec<u16> = (0..41).filter(|&i| news & (1u64 << i) != 0 && !self.inv.slots[i].is_empty()).map(|i| self.inv.slots[i].id).collect();
        if !changed.is_empty() {
            let new = self.book.taught(&self.inv, &changed);
            if !new.is_empty() {
                self.send(super::Event::RecipesUnlocked(new));
            }
        }
        news
    }

    /// Whether `equipment` is still what others know.
    pub fn equipment_told(&self) -> bool {
        let (s, told) = (&self.inv.slots, &self.snap.equipment);
        *self.inv.held() == told[0] && [inventory::OFFHAND, inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD].iter().zip(&told[1..]).all(|(&i, t)| s[i] == *t)
    }

    /// What others see the player holding and wearing: main hand, offhand, feet..head.
    pub fn equipment(&self) -> [ItemStack; 6] {
        let s = &self.inv.slots;
        [
            self.inv.held().clone(),
            s[inventory::OFFHAND].clone(),
            s[inventory::FEET].clone(),
            s[inventory::LEGS].clone(),
            s[inventory::CHEST].clone(),
            s[inventory::HEAD].clone(),
        ]
    }

    // ---------- save file ----------

    /// The dimension a saved player is in. None when it does not say; `Some(None)` for one
    /// this server does not have (any more: plugins remove theirs), nor does a new world that
    /// has the name of theirs. That puts the player at the world spawn.
    pub fn saved_dim(c: &Compound) -> Option<Option<crate::world::dim::Dim>> {
        use crate::world::dim::Dim;
        let dim = c.str("Dimension").map(Dim::from_key).or_else(|| c.int("Dimension").map(|i| Dim::from_key(&i.to_string())))?;
        Some(dim.filter(|d| d.made() == c.int(WORLD_NUMBER).unwrap_or(0) as u64))
    }

    /// `isSleepingLongEnough`.
    pub fn sleeps_deeply(&self) -> bool {
        self.sleep.bed.is_some() && self.sleep.counter >= 100
    }

    /// What another game has to know of them beside their save.
    pub fn frozen(&self, tick: u64) -> super::FrozenPlayer {
        let Pos { x, y, z, yaw, pitch, .. } = self.snap.pos;
        super::FrozenPlayer { sprinting: self.sprinting, sneaking: self.env.sneaking, busy: self.busy(tick), at: super::Whereabouts { dim: self.snap.dim, pos: [x, y, z], yaw, pitch, dead: self.dead } }
    }

    /// What their hands are at, for the process that carries on after a live update.
    pub fn busy(&self, tick: u64) -> Busy {
        let on = |d: &Dig| DigOn { at: [d.x, d.y, d.z], ticks: tick - d.start, face: d.face, stage: d.stage, when_due: d.when_due, done: d.done, pace: d.ticks };
        let (at, start, stage) = self.dug;
        Busy {
            dig: self.dig.as_ref().map(on),
            late: self.late_dig.as_ref().map(on),
            // (Of a block given up long ago nobody hears again.)
            dug: (start > 0 && tick - start < 6000).then(|| DigOn { at, ticks: tick - start, stage, ..DigOn::default() }),
            using: self.using.as_ref().map(|u| (u.hand, tick - u.start)),
            live_stats: false,
        }
    }

    /// They go on with it.
    pub fn go_on(&mut self, busy: &Busy, tick: u64) {
        let back = |d: DigOn| Dig { x: d.at[0], y: d.at[1], z: d.at[2], start: tick.saturating_sub(d.ticks), face: d.face, stage: d.stage, when_due: d.when_due, done: d.done, ticks: d.pace };
        (self.dig, self.late_dig) = (busy.dig.map(back), busy.late.map(back));
        self.dug = busy.dug.map(|d| (d.at, tick.saturating_sub(d.ticks), d.stage)).unwrap_or_default();
        self.using = busy.using.and_then(|(hand, ticks)| {
            let item = if hand == 0 { self.inv.held() } else { &self.inv.slots[super::inventory::OFFHAND] };
            (!item.is_empty()).then(|| Using { hand, start: tick.saturating_sub(ticks), item: item.id })
        });
    }

    /// Apply a save file. Returns the saved position, if any.
    pub fn load_nbt(&mut self, mut c: Compound) -> Option<Pos> {
        let pos = match (c.list("Pos"), c.list("Rotation")) {
            (Some([x, y, z]), rot) => {
                let (yaw, pitch) = match rot {
                    Some([a, b]) => (a.as_f64().unwrap_or(0.0) as f32, b.as_f64().unwrap_or(0.0) as f32),
                    _ => (0.0, 0.0),
                };
                let p = Pos { x: x.as_f64()?, y: y.as_f64()?, z: z.as_f64()?, yaw, pitch, on_ground: c.flag("OnGround") };
                (p.x.is_finite() && p.y.is_finite() && p.z.is_finite()).then_some(p)
            }
            _ => None,
        };
        self.effects = super::effect::Effect::read_all(&c);
        self.effects_dirty = true;
        super::attribute::take_effect_modifiers(&mut c);
        self.health = c.float("Health").unwrap_or(20.0).clamp(0.0, 1024.0) as f32;
        self.absorption = c.float("AbsorptionAmount").unwrap_or(0.0).max(0.0) as f32;
        self.food = c.int("foodLevel").unwrap_or(20).clamp(0, 20) as u8;
        self.saturation = c.float("foodSaturationLevel").unwrap_or(5.0).clamp(0.0, 20.0) as f32;
        self.exhaustion = c.float("foodExhaustionLevel").unwrap_or(0.0).clamp(0.0, 40.0) as f32;
        self.food_timer = c.int("foodTickTimer").unwrap_or(0).max(0) as u32;
        self.fall_distance = c.float("fall_distance").unwrap_or(0.0).max(0.0);
        self.env.fire = c.int("Fire").unwrap_or(0) as i32;
        self.env.air = c.int("Air").unwrap_or(300).clamp(-20, 300) as i32;
        self.fall_flying = c.flag("FallFlying");
        self.env.frozen = c.int("TicksFrozen").unwrap_or(0).clamp(0, 140) as i32;
        self.portal.cooldown = c.int("PortalCooldown").unwrap_or(0).max(0) as i32;
        self.sleep.counter = c.int("SleepTimer").unwrap_or(0).clamp(0, 110) as i32;
        self.impulse_grace = c.int("current_impulse_context_reset_grace_time").unwrap_or(0).max(0) as u32;
        self.impulse_at = c.numbers::<3>("current_explosion_impact_pos");
        self.smash_landing = c.flag("spawn_extra_particles_on_fall");
        self.hurt_by_player = c.get("last_hurt_by_player").and_then(uuid_of).map(|u| (u, c.int("last_hurt_by_player_memory_time").unwrap_or(0) as i32));
        let ticks = c.int("ticks_since_last_hurt_by_mob").unwrap_or(0) as i32;
        self.hurt_by = c.get("last_hurt_by_mob").and_then(uuid_of).map(|uuid| HurtBy { id: 0, uuid, at: 1, ticks });
        self.xp_level = c.int("XpLevel").unwrap_or(0).max(0) as i32;
        self.xp_progress = c.float("XpP").unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        self.xp_total = c.int("XpTotal").unwrap_or(0).max(0) as i32;
        self.score = c.int("Score").unwrap_or(0) as i32;
        if let Some(g) = c.int("playerGameType") {
            if (0..=3).contains(&g) {
                self.gamemode = g as u8;
            }
        }
        self.flying = c.compound("abilities").and_then(|a| a.int("flying")).is_some_and(|v| v != 0);
        self.previous_gamemode = c.int("previousPlayerGameType").and_then(|g| u8::try_from(g).ok()).filter(|g| *g <= 3);
        self.last_death = c.compound("LastDeathLocation").and_then(|d| match d.get("pos") {
            Some(Tag::IntArray(p)) => Some((d.str("dimension")?.to_string(), <[i32; 3]>::try_from(p.as_slice()).ok()?)),
            _ => None,
        });
        self.inv.load_nbt(c.list("Inventory"), c.compound("equipment"));
        self.inv.selected = c.int("SelectedItemSlot").unwrap_or(0).clamp(0, 8) as usize;
        self.book.load_nbt(c.compound("recipeBook"));
        self.ender = super::container::read_items(c.list("EnderItems"), 27);
        self.dead = self.health <= 0.0;
        // (Whose body was gone already loses it again in the first tick.)
        self.death_ticks = c.int("DeathTime").unwrap_or(0).clamp(0, 19) as u32;
        for (i, k) in SHOULDER_KEYS.iter().enumerate() {
            self.shoulder[i] = c.compound(k).cloned().unwrap_or_default();
        }
        let dim = Player::saved_dim(&c);
        let lost = dim == Some(None);
        if !lost {
            self.snap.dim = dim.flatten().unwrap_or_default();
        }
        self.warden = super::vibration::WardenTracker::load(c.compound("warden_spawn_tracker"));
        self.extra = c;
        // (Large, and always written from what was read of it here.)
        for k in ["recipeBook", "Inventory", "EnderItems"] {
            self.extra.remove(k);
        }
        self.fly_speed = self.saved_speeds().0;
        super::attribute::walk_as_able(&mut self.extra);
        if let Some(icon) = self.extra.remove("locator_bar_icon")
            && let Some(icon) = icon.as_compound().and_then(super::component_format::waypoint_icon)
        {
            self.extra.insert("locator_bar_icon", Tag::Compound(icon));
        }
        if self.extra.int("XpSeed").unwrap_or(0) == 0 {
            self.extra.insert("XpSeed", crate::nbt::Tag::Int(fastrand::i32(..)));
        }
        self.root_vehicle = match self.extra.remove("RootVehicle") {
            Some(Tag::Compound(r)) => Some(r),
            _ => None,
        };
        self.pearls = match self.extra.remove("ender_pearls") {
            Some(Tag::List(_, l)) => l,
            _ => Vec::new(),
        };
        // A player saved asleep wakes up on loading (vanilla `ServerPlayer.readAdditionalSaveData`).
        self.extra.remove("sleeping_pos");
        if lost { None } else { pos }
    }

    pub fn to_nbt(&self) -> Compound {
        self.save_some(Want::ALL)
    }

    /// The fields of the save that somebody asks for.
    pub fn save_some(&self, want: Want) -> Compound {
        self.gather(want, true)
    }

    /// The save as it is now, for a thread to finish: more than a thousand names of recipes are
    /// most of the work.
    pub fn save_later(&self) -> impl FnOnce() -> Compound + Send + 'static {
        let (mut c, book, recipes) = (self.gather(Want::ALL, false), self.book.clone(), super::recipe::recipes());
        move || {
            c.insert("recipeBook", Tag::Compound(book.written(recipes)));
            in_order(&mut c);
            c
        }
    }

    fn gather(&self, want: Want, book: bool) -> Compound {
        let mut c = Picked::from(&self.extra, want);
        // (Whoever watches something is saved as they were before.)
        let back = self.watching.as_ref().map(|w| w.back);
        let p = back.map_or(self.snap.pos, |b| b.pos);
        let (dim, world) = back.map_or_else(|| (self.snap.dim, self.snap.dim.made()), |b| (b.dim, b.world));
        let (gamemode, before) = back.map_or((self.gamemode, self.previous_gamemode), |b| (b.gamemode, b.before));
        c.put("DataVersion", || Tag::Int(crate::data::generated::DATA_VERSION));
        c.put("Pos", || Tag::List(6, vec![Tag::Double(p.x), Tag::Double(p.y), Tag::Double(p.z)]));
        c.put("Rotation", || Tag::List(5, vec![Tag::Float(p.yaw), Tag::Float(p.pitch)]));
        // The speed the server knows of (joining sets it to nothing, so it is never read back).
        c.put("Motion", || Tag::List(6, self.melee.server_vel.iter().map(|&v| Tag::Double(v)).collect()));
        c.put("OnGround", || Tag::Byte(self.melee.grounded as i8));
        c.put("Dimension", || Tag::String(dim.key().into()));
        c.put_or_remove(WORLD_NUMBER, || (world != 0).then_some(Tag::Long(world as i64)));
        let u = self.snap.uuid.as_u128();
        c.put("UUID", || Tag::IntArray(vec![(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32]));
        c.put("Health", || Tag::Float(self.health));
        c.put("warden_spawn_tracker", || Tag::Compound(self.warden.save()));
        c.put("AbsorptionAmount", || Tag::Float(self.absorption));
        c.put_some("RootVehicle", || self.root_vehicle.clone().map(Tag::Compound));
        c.put_some("ender_pearls", || (!self.pearls.is_empty()).then(|| Tag::List(10, self.pearls.clone())));
        for (i, k) in SHOULDER_KEYS.iter().enumerate() {
            c.put_or_remove(k, || (!self.shoulder[i].0.is_empty()).then(|| Tag::Compound(self.shoulder[i].clone())));
        }
        c.put_or_remove("active_effects", || (!self.effects.is_empty()).then(|| Tag::List(10, self.effects.iter().map(|e| Tag::Compound(e.write())).collect())));
        if want.has("attributes") {
            super::attribute::put_effect_modifiers(self, &mut c.data);
            super::attribute::put_used(self, &mut c.data);
        }
        c.put("foodLevel", || Tag::Int(self.food as i32));
        c.put("foodSaturationLevel", || Tag::Float(self.saturation));
        c.put("foodExhaustionLevel", || Tag::Float(self.exhaustion));
        c.put("foodTickTimer", || Tag::Int(self.food_timer as i32));
        c.put("fall_distance", || Tag::Double(self.fall_distance));
        c.put("Fire", || Tag::Short(self.env.fire.clamp(-32768, 32767) as i16));
        c.put("Air", || Tag::Short(self.env.air as i16));
        c.put("HurtTime", || Tag::Short(self.hurt_time as i16));
        c.put("current_impulse_context_reset_grace_time", || Tag::Int(self.impulse_grace as i32));
        c.put_or_remove("current_explosion_impact_pos", || self.impulse_at.map(|p| Tag::List(6, p.map(Tag::Double).into())));
        c.put("spawn_extra_particles_on_fall", || Tag::Byte(self.smash_landing as i8));
        c.put_or_remove("last_hurt_by_player", || self.hurt_by_player.map(|b| uuid_tag(b.0)));
        c.put_or_remove("last_hurt_by_player_memory_time", || self.hurt_by_player.map(|b| Tag::Int(b.1)));
        c.put_or_remove("last_hurt_by_mob", || self.hurt_by.map(|b| uuid_tag(b.uuid)));
        c.put_or_remove("ticks_since_last_hurt_by_mob", || self.hurt_by.map(|b| Tag::Int(b.ticks)));
        c.put("DeathTime", || Tag::Short(self.death_ticks.min(20) as i16));
        c.put("FallFlying", || Tag::Byte(self.fall_flying as i8));
        c.put_or_remove("TicksFrozen", || (self.env.frozen > 0).then_some(Tag::Int(self.env.frozen)));
        c.put("PortalCooldown", || Tag::Int(self.portal.cooldown));
        c.put("SleepTimer", || Tag::Short(self.sleep.counter as i16));
        c.put_or_remove("sleeping_pos", || self.sleep.bed.map(|b| Tag::IntArray(b.to_vec())));
        c.put("XpLevel", || Tag::Int(self.xp_level));
        c.put("XpP", || Tag::Float(self.xp_progress));
        c.put("XpTotal", || Tag::Int(self.xp_total));
        c.put("XpSeed", || Tag::Int(self.extra.int("XpSeed").unwrap_or(0) as i32));
        c.put("Score", || Tag::Int(self.score));
        c.put("playerGameType", || Tag::Int(gamemode as i32));
        c.put_or_remove("previousPlayerGameType", || before.map(|g| Tag::Int(g as i32)));
        c.put_or_remove("LastDeathLocation", || {
            let (dim, pos) = self.last_death.as_ref()?;
            let mut d = Compound::new();
            d.insert("dimension", Tag::String(dim.clone()));
            d.insert("pos", Tag::IntArray(pos.to_vec()));
            Some(Tag::Compound(d))
        });
        c.put("SelectedItemSlot", || Tag::Int(self.inv.selected as i32));
        // (`/data` shows the held stack too, the file does not: `Sim::ent_compare_nbt`.)
        c.put_or_remove("SelectedItem", || None);
        if want.has("Inventory") || want.has("equipment") {
            let (inv, eq) = self.inv.to_nbt();
            c.put("Inventory", || inv);
            // (`PlayerEquipment.isEmpty` asks the hand, which is not among them, as well.)
            c.put_or_remove("equipment", || (!eq.0.is_empty() || !self.inv.held().is_empty()).then_some(Tag::Compound(eq)));
        }
        if book {
            c.put("recipeBook", || Tag::Compound(self.book.to_nbt()));
        }
        // What vanilla always writes, though nothing of it is ever so for a player here.
        c.put("Brain", || {
            let mut brain = Compound::new();
            brain.insert("memories", Tag::Compound(Compound::new()));
            Tag::Compound(brain)
        });
        let usual = [
            ("Invulnerable", Tag::Byte(0)),
            ("seenCredits", Tag::Byte(0)),
            ("post_effects", Tag::List(0, Vec::new())),
        ];
        for (k, v) in usual {
            if c.data.get(k).is_none() {
                c.put(k, || v);
            }
        }
        c.put("EnderItems", || super::container::write_items(&self.ender));
        if want.has("abilities") {
            let creative = self.gamemode == 1;
            let spectator = self.gamemode == 3;
            let mut ab = c.data.compound("abilities").cloned().unwrap_or_default();
            ab.insert("invulnerable", Tag::Byte((creative || spectator) as i8));
            ab.insert("mayfly", Tag::Byte((creative || spectator) as i8));
            ab.insert("instabuild", Tag::Byte(creative as i8));
            ab.insert("mayBuild", Tag::Byte((self.gamemode != 2 && !spectator) as i8));
            ab.insert("flying", Tag::Byte(self.is_flying() as i8));
            if ab.get("flySpeed").is_none() {
                ab.insert("flySpeed", Tag::Float(0.05));
                ab.insert("walkSpeed", Tag::Float(0.1));
            }
            c.data.insert("abilities", Tag::Compound(ab));
        }
        in_order(&mut c.data);
        c.data
    }
}

/// The fields of a player as vanilla orders them.
fn in_order(c: &mut Compound) {
    c.0.sort_by_cached_key(|(k, _)| FIELDS.iter().position(|f| f == k).unwrap_or(FIELDS.len()));
}

pub fn data_path(world: &Path, uuid: &uuid::Uuid) -> PathBuf {
    world.join("players/data").join(format!("{}.dat", uuid.hyphenated()))
}

/// Whether there is a player's file, or the one before it.
pub fn is_there(path: &Path) -> bool {
    if crate::cluster::depot::of_file(path).is_some() {
        return crate::files::read(path).is_ok();
    }
    path.exists() || path.with_extension("dat_old").exists()
}

/// What was saved of a player.
pub fn read_file(path: &Path) -> Option<Compound> {
    let read = |path: &Path| -> std::io::Result<Compound> {
        let raw = crate::files::read(path)?;
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out)?;
        nbt::read_root(&out).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    };
    let wrong = match read(path) {
        Ok(c) => return Some(c),
        Err(e) => e,
    };
    // The one before is all there is if the server was cut off while it saved (vanilla looks
    // there as well).
    let there = wrong.kind() != std::io::ErrorKind::NotFound;
    let old = read(&path.with_extension("dat_old")).ok();
    if there {
        // (It is out of the way of the next save, which would put it in the place of the old one.)
        let now = crate::journal::date().as_secs();
        let name = path.file_stem().map_or_else(Default::default, |n| n.to_string_lossy().into_owned());
        let aside = path.with_file_name(format!("{name}_corrupted_{now}.dat"));
        let kept = std::fs::rename(path, &aside).map_or_else(|e| format!("and cannot be set aside ({e})"), |()| format!("and is kept as {}", aside.display()));
        log::error!("{} cannot be read ({wrong}), {kept}{}", path.display(), if old.is_some() { "; the one before it is used" } else { "" });
    } else if old.is_some() {
        log::warn!("{} is missing; the one before it is used", path.display());
    }
    old
}

/// Write a save file the way vanilla does: to a temporary file, keeping the previous one as
/// `.dat_old`, so a crash mid-write never loses a player.
pub fn write_file(path: &Path, c: &Compound) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::files::replace_keeping(path, crate::world::gzip_nbt(c), &path.with_extension("dat_old"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;
    use crate::game::Edition;

    fn player() -> Player {
        let snap = PlayerSnapshot {
            id: 1,
            uuid: uuid::Uuid::nil(),
            name: "t".into(),
            edition: Edition::Java,
            pos: Pos { x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, on_ground: true },
            gamemode: 0,
            properties: Arc::new([]),
            bedrock: None,
            skin: None,
            equipment: Arc::new(Default::default()),
            look: Default::default(),
            attrs: Default::default(),
            shoulders: [None; 2], on_body: None,
            list_name: None,
            list_order: 0,
            shown_name: None,
            op: false,
            chat_key: None,
            dim: Default::default(),
        };
        Player::new(snap, super::super::post::post().0, 0)
    }

    /// A player whose file is missing or broken is who they were one save before, and the broken
    /// file is kept.
    #[test]
    fn the_file_before_is_used() {
        let dir = std::env::temp_dir().join(format!("flint-player-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("p.dat");
        let of = |n: i32| Compound::of([("n".into(), Tag::Int(n))].into_iter().collect());
        let n = |path: &Path| read_file(path).and_then(|c| c.get("n")?.as_i64());
        assert!(!is_there(&path) && n(&path).is_none());
        write_file(&path, &of(1)).unwrap();
        write_file(&path, &of(2)).unwrap();
        assert_eq!(n(&path), Some(2));
        // Cut off between two renames.
        std::fs::remove_file(&path).unwrap();
        assert!(is_there(&path));
        assert_eq!(n(&path), Some(1));
        write_file(&path, &of(3)).unwrap();
        // Half a file.
        std::fs::write(&path, &std::fs::read(&path).unwrap()[..20]).unwrap();
        assert_eq!(n(&path), Some(1));
        write_file(&path, &of(4)).unwrap();
        assert_eq!((n(&path), n(&dir.join("p.dat_old"))), (Some(4), Some(1)));
        let aside = std::fs::read_dir(&dir).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains("_corrupted_"));
        assert_eq!(aside.map(|f| f.metadata().unwrap().len()).collect::<Vec<_>>(), [20]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// However the fields were ordered in the file, they are written as vanilla writes them.
    #[test]
    fn fields_are_in_vanilla_s_order() {
        let mut p = player();
        for k in ["locator_bar_icon", "post_effects", "Tags"] {
            p.extra.insert(k, Tag::List(8, vec![Tag::String("x".into())]));
        }
        let keys = |p: &Player| p.to_nbt().0.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
        let first = keys(&p);
        assert_eq!(first[..4], ["Pos", "Motion", "Rotation", "fall_distance"]);
        assert_eq!(first.last().map(String::as_str), Some("post_effects"));
        assert!(first.iter().all(|k| FIELDS.contains(&k.as_str())), "{first:?}");
        p.extra = p.to_nbt();
        p.extra.0.reverse();
        assert_eq!(keys(&p), first);
    }

    /// Points past the largest number leave a total of nothing, as Java's numbers run over.
    #[test]
    fn too_many_points() {
        let mut p = player();
        p.give_xp(7270);
        p.give_xp(i32::MAX);
        assert_eq!((p.xp_total, p.xp_level), (0, 21863));
        p.give_xp(100);
        p.give_xp(-5000);
        assert_eq!(p.xp_total, 0);
    }

    /// The save names the attributes vanilla's names: four always, and what was ever changed. The
    /// recipe book tells of its switches when they are on.
    #[test]
    fn what_a_save_says_of_attributes_and_recipes() {
        let names = |p: &Player| {
            let c = p.to_nbt();
            let list = c.list("attributes").unwrap();
            let mut names: Vec<_> = list.iter().map(|t| t.as_compound().unwrap().get("id").unwrap().as_str().unwrap()["minecraft:".len()..].to_string()).collect();
            names.sort();
            names
        };
        let mut p = player();
        p.refresh_attrs();
        let four = ["block_interaction_range", "entity_interaction_range", "movement_speed", "waypoint_transmit_range"];
        assert_eq!(names(&p), four);
        p.inv.slots[inventory::HEAD] = ItemStack::new(item_id("diamond_helmet").unwrap(), 1);
        p.dress();
        p.inv.slots[inventory::HEAD] = ItemStack::EMPTY;
        p.dress();
        assert_eq!(names(&p), [&["armor", "armor_toughness"], &four[..]].concat());
        let book = |p: &Player| p.to_nbt().compound("recipeBook").unwrap().0.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        assert_eq!(book(&p), ["recipes", "toBeDisplayed"]);
        p.book.settings[1][0] = true;
        assert_eq!(book(&p), ["recipes", "toBeDisplayed", "isFurnaceGuiOpen"]);
    }

    #[test]
    fn a_dimension_that_is_gone_is_left() {
        use crate::world::dim::Dim;
        let comes_back = |saved: &str| {
            let mut p = player();
            p.snap.dim = Dim::End; // the world spawn
            let mut c = Compound::new();
            c.insert("Pos", Tag::List(6, vec![Tag::Double(9.0); 3]));
            c.insert("Dimension", Tag::String(saved.into()));
            let pos = p.load_nbt(c);
            (pos.map(|p| p.x), p.snap.dim)
        };
        assert_eq!(comes_back("minecraft:the_nether"), (Some(9.0), Dim::Nether));
        assert_eq!(comes_back("pit:never_was"), (None, Dim::End));
    }

    /// Loads every vanilla-written player file it is pointed at (`FLINT_VANILLA_PLAYERS`), and
    /// writes a save with enchanted, damaged and named items to `FLINT_DUMP_PLAYER` so that
    /// tools/validator can decode it with vanilla's own codecs.
    #[test]
    #[ignore]
    fn vanilla_player_files() {
        if let Ok(dir) = std::env::var("FLINT_VANILLA_PLAYERS") {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.extension().and_then(|e| e.to_str()) != Some("dat") {
                    continue;
                }
                let c = read_file(&path).expect("vanilla file reads");
                let mut p = player();
                let pos = p.load_nbt(c.clone()).expect("position");
                assert_eq!(pos.x, c.list("Pos").unwrap()[0].as_f64().unwrap());
                // Everything Flint does not model survives a save unchanged.
                let out = p.to_nbt();
                for k in ["recipeBook", "attributes", "warden_spawn_tracker", "EnderItems", "abilities"] {
                    assert!(out.get(k).is_some(), "{k} lost from {}", path.display());
                }
            }
        }
        if let Ok(out) = std::env::var("FLINT_DUMP_PLAYER") {
            let mut p = player();
            let mut sword = ItemStack::new(item_id("diamond_sword").unwrap(), 1);
            sword.set_damage(40);
            let mut e = Compound::new();
            e.insert("minecraft:sharpness", Tag::Int(5));
            e.insert("minecraft:unbreaking", Tag::Int(3));
            sword.set_component("enchantments", Tag::Compound(e));
            p.inv.slots[0] = sword;
            p.inv.slots[1] = ItemStack::new(item_id("cobblestone").unwrap(), 64);
            p.inv.slots[35] = ItemStack::new(item_id("bread").unwrap(), 7);
            p.inv.slots[crate::game::inventory::HEAD] = ItemStack::new(item_id("iron_helmet").unwrap(), 1);
            p.inv.slots[crate::game::inventory::OFFHAND] = ItemStack::new(item_id("shield").unwrap(), 1);
            write_file(Path::new(&out), &p.to_nbt()).unwrap();
            let back = read_file(Path::new(&out)).unwrap();
            let mut q = player();
            q.load_nbt(back);
            assert_eq!(q.inv.slots[0], p.inv.slots[0]);
            assert_eq!(q.inv.slots[crate::game::inventory::OFFHAND].id, item_id("shield").unwrap());
        }
    }
}
