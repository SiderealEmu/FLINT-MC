//! Write plugins for the [Flint](https://github.com/SiderealEmu/FLINT-MC) Minecraft server.
//!
//! A Flint plugin is a WebAssembly component that runs on the server only. Everything it
//! does works the same for Java and Bedrock players: Flint turns it into each edition's
//! packets, so players install nothing: no mods, and the resource packs a plugin's own
//! items need are built and sent by Flint. The same `.wasm` file runs on Windows, macOS
//! and Linux.
//!
//! ```ignore
//! use flint_plugin::prelude::*;
//!
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     fn enable() -> Result<Self, String> {
//!         Command::new("hello").description("Say hello").register()?;
//!         Ok(Hello)
//!     }
//!
//!     fn on_join(&mut self, player: Player) {
//!         player.send_message(&format!("§aWelcome, {}!", player.name));
//!     }
//!
//!     fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
//!         server::reply(&format!("§eHello, {}!", sender.name()));
//!         Outcome::Allow
//!     }
//! }
//!
//! flint_plugin::export!(Hello);
//! ```
//!
//! Build it with `cargo build --release --target wasm32-wasip2` (the crate's type is
//! `cdylib`) and copy `target/wasm32-wasip2/release/<name>.wasm` into the server's
//! `plugins/` folder.
//!
//! Events a plugin leaves out answer [`Outcome::Unhandled`], which tells Flint not to send
//! that kind of event again, so unused events cost nothing.

#[doc(hidden)]
pub mod bindings {
    wit_bindgen::generate!({
        world: "plugin",
        path: "wit",
        pub_export_macro: true,
        export_macro_name: "__export_plugin_world",
        default_bindings_module: "flint_plugin::bindings",
        additional_derives: [PartialEq],
        // (One player is equal to another record of the same one: below.)
        additional_derives_ignore: ["player", "entity"],
        with: { "flint:plugin/types@0.163.0/error": crate::Error },
    });
}

pub use bindings::flint::plugin::types::{BlockEffect, GivenOff, GivenParticles, GivenSound};
pub use bindings::flint::plugin::types::{Controls, Drawing, DrawingShape, MenuEntry, PlayerClient, PointOfInterest, ScreenEffect, StructureHere};
pub use bindings::flint::plugin::types::{
    Announcement, ArmourLook, ArmourPiece, ArmourSpec, Asked, AwayPlayer, BarColor, BarStyle, BlockBox, BlockBoxesKind, BlockCause, BlockDrop, BlockDrops,
    BlockGrowth, BlockHolds, BlockInfo, BlockLook, BlockMaterial, BlockPos, BlockProperty, BlockSeat, BlockShape, BlockTurn, BlockValue, Book, BlockRange, BossBar, ChangeRule,
    BrewingInput, ButtonForm, ButtonPicture, ChatOutcome, ChunkBlocks, ChunkChanges, ChunkPos, CommandGiven, CommandPart, CommandSender, CommandSpec,
    BoardItems, CommandTakes, CommandValue, ConfirmForm, Content, CookingInput, CookingStation, CustomBlock, CustomHorn, CustomIcon, CustomItem, CustomMob, CustomModel,
    CustomPainting, CustomParticle, CustomRecipe, CustomSkin, CustomSong, CustomSound, DbRows, DbValue, Dimension, DimensionInfo, Direction, DropdownField,
    DrawnOver, DrawnPiece, DrawnText, ItemBoard, ItemPlace,
    Edition, Effect, Enchanting, Enchantment, Entity, EquipmentSlot, ExplodeOutcome, Flight, Fluid, FoodSpec, Form, FormField, FormResponse, FormValue, FullPicture,
    GameMode, Hand, HeldKeys, HttpRequest, HttpResponse, InputForm, ItemBehaviour, ItemMenu, ItemStack, LandAddition, LandPart, Location, LogLevel,
    LoginOutcome, LootChange, LootEdit, LootEntry, LootOutcome, LootPool, MapMarker, MenuClick, MenuItem, MenuPicture, MobChange, MobLook, MobShape, MobSounds, MobSpawn, ModelAxis, ModelPose, Ore,
    OreSpread, OreTarget, Outcome, PermissionSpec, Picked, PictureChange, PictureMoves, PlantBoneMeal, PlantSpec, PlantSway, Player, PlayerItems, PlayerTime, PluginClash, PluginEnd, PluginInfo,
    PluginNeed, PluginStanding, PluginState, ProjectileHit, RayBlock, RayHit, RayStops, RayTarget, RecipeInput, ScreenCorner, ScreenPicture, ServerInfo, ShapedInput,
    ShieldSpec, SignOutcome, SliderField, SmithingInput, SoundCategory, Structure, StructureBlock, StructureMotion, TextField, Toast, ToggleField, ToolKind,
    ToolLevel, ToolSpec, ToolTier, Turn, Vec3, Weather, WeatherArea, Workstation, WorldFile, WorldFileMode, WornLook,
};

pub use bindings::flint::plugin::types::{BodyPose, ClockTime, Counted, InventoryChange, OffersOutcome, Splash, SplashOutcome, Splashed};
pub use bindings::flint::plugin::types::{Difficulty, ErrorKind, Viewers};
pub use bindings::flint::plugin::types::{Hunger, ItemFood};
pub use bindings::flint::plugin::types::{WornModel, WornOn};
pub use bindings::flint::plugin::types::{HeardAs, HeardSound, Hearer, PlayedSound, SoundsOutcome};
pub use bindings::flint::plugin::types::{BlockNews, FollowedBlock, Grant, GroupMember, PlayerGroup, WordSpec};
pub use bindings::flint::plugin::types::{ChoiceSetting, NumberSetting, Setting, SettingTakes, SettingValue, WholeSetting};

pub use bindings::flint::plugin::types::{
    Advancement, AdvancementProgress, AmountOutcome, AreaPlacing, ArmMotion, ArmMotionKind, AttributeBonus, AttributeChange, AvoidTask, Ban, BedBlock, BlockArea, BlockClick,
    BlockSounds, Blow, BoltCause, Border, BorderMove, Breath, Building, BuildingEntity, BuildingFormat, CameraShot, Click, CreativeTab, CustomEnchantment,
    DamageOutcome, DataHolder, Disguise, Drops, DropsOutcome, DyingOutcome, Ease, EnchantOffer, EnchantOutcome, EnchantmentAttribute, EnchantmentFound,
    ExperienceOutcome, FightWay, Fighter, FireCause, FishOutcome, FishWaitOutcome, FlatLayer, FluidMeeting, FluidSpec, FollowTask, FoundPlace, GlowingPicture, HealCause,
    HealOutcome, HeldPose, HeldSpec, HeldStage, InHand, ItemInfo, ItemTraits, ItemUse, KnockbackCause, KnockbackOutcome, KnownCommand, KnownPlayer, KnownTrade,
    LanguageTexts, LayeredOre, LeadEnd, LeafSway, LeavesInWind, Leftover, LightLevel, LookSetting, LootCondition, LootLine, MachineOutcome, Made, MadeChunk, MadeOutcome, Mark,
    MarkPlace, MenuKeeping, MessagePart, MobState, MobTask, NameTag, Named, NewWorld, Npc, NpcPose, NpcSkin, Objective, Onlookers, OpenSlot, Operator, OreBed,
    Origin, OwnLand, PackEdition, PackFile, PatrolTask, PlaceKind, PlainMove, PlayerAnimations, PlayerDrops, PlayerDropsOutcome, PortalWay, Product, Raid,
    DragonState, FoundWay, SpawnGroup, Spawning, RaidState, RaidStep, Rarity, RecipeInfo, RecipePlace, Reply, SaplingSpec, ScorePlace, ScreenSlot, ServerList, Shot, ShownBlock, ShownLight, ShownSea, CoveredSea, SkinParts, SkyStrength, SlotChange,
    SlotUse, SocketEnd, SocketEvent, SocketMessage, StayTask, StructureClick, StructureClicks, StructureHit, StructurePos, Suspicion, SuspicionOutcome, TagKind, TcpCaller, TcpEvent, Team,
    TeamSide, TeleportCause, TemplateMirror, TemplatePlacing, TemplateTurn, TextColour, TradeOffer, Tree, WantedChunk, WorldGround,
};

mod area;
mod building;
mod command;
mod land;
pub mod settings;
pub mod tasks;
pub mod tcp;
pub mod words;
pub use command::{Call, Command, Given, part};
pub use land::{Dice, IntoLandBlock, LandBlock, LandChunk, Noise};
pub use tcp::{TcpInbox, TcpLine};

impl BlockSounds {
    /// As what the block is made of sounds, until something else is said. A sound is an id
    /// (`minecraft:block.bell.use`, or one of a plugin's own, `gems:clink`), and an empty text is
    /// silence.
    pub fn new() -> BlockSounds {
        BlockSounds { breaks: None, places: None, hits: None, steps: None, falls: None, volume: 1.0, pitch: 1.0 }
    }
    /// The same sound for all there is to hear.
    pub fn all(sound: &str) -> BlockSounds {
        BlockSounds::new().breaks(sound).places(sound).hits(sound).steps(sound).falls(sound)
    }
    /// When it breaks.
    pub fn breaks(mut self, sound: &str) -> BlockSounds {
        self.breaks = Some(sound.to_string());
        self
    }
    /// When it is placed.
    pub fn places(mut self, sound: &str) -> BlockSounds {
        self.places = Some(sound.to_string());
        self
    }
    /// Again and again while somebody digs it.
    pub fn hits(mut self, sound: &str) -> BlockSounds {
        self.hits = Some(sound.to_string());
        self
    }
    /// When somebody walks on it. (Java players hear their own steps as those on the vanilla block
    /// their game shows it as.)
    pub fn steps(mut self, sound: &str) -> BlockSounds {
        self.steps = Some(sound.to_string());
        self
    }
    /// When somebody falls onto it and is hurt.
    pub fn falls(mut self, sound: &str) -> BlockSounds {
        self.falls = Some(sound.to_string());
        self
    }
    /// How loud all of them are, 0 to 4: 1 is as recorded.
    pub fn volume(mut self, volume: f32) -> BlockSounds {
        self.volume = volume;
        self
    }
    /// How high all of them are, 0.5 to 2.
    pub fn pitch(mut self, pitch: f32) -> BlockSounds {
        self.pitch = pitch;
        self
    }
}

impl Default for BlockSounds {
    fn default() -> BlockSounds {
        BlockSounds::new()
    }
}

impl Tree {
    /// A feature of the game's or of a data pack's: `minecraft:cherry`, `gems:ruby_tree`.
    pub fn feature(id: &str) -> Tree {
        Tree::Feature(id.to_string())
    }
    /// A template: one of a plugin's own ([`template::save`]) or a file of a data pack's.
    pub fn template(id: &str) -> Tree {
        Tree::Template(id.to_string())
    }
}

/// A plain yes or no works for damage too (`Outcome::Cancel.into()`).
impl From<Outcome> for DamageOutcome {
    fn from(o: Outcome) -> DamageOutcome {
        match o {
            Outcome::Unhandled => DamageOutcome::Unhandled,
            Outcome::Allow => DamageOutcome::Allow,
            Outcome::Cancel => DamageOutcome::Cancel,
        }
    }
}

/// `Ok` is an answer, `Err` a refusal.
impl From<Result<String, String>> for Reply {
    fn from(r: Result<String, String>) -> Reply {
        r.map_or_else(Reply::Refuse, Reply::Answer)
    }
}

/// Why the server could not do something: [`Error::kind`] for the plugin, the text for people. It goes on as a text
/// wherever one is asked for: `?` in a function with `Result<_, String>`, `{error}`, `error.contains("...")`.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub kind: ErrorKind,
    /// What was wrong, in words for a log or for whoever ran the command.
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl std::ops::Deref for Error {
    type Target = str;
    fn deref(&self) -> &str {
        &self.message
    }
}

impl From<Error> for String {
    fn from(e: Error) -> String {
        e.message
    }
}

impl From<String> for Error {
    fn from(message: String) -> Error {
        Error { kind: ErrorKind::Other, message }
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Error {
        message.to_string().into()
    }
}

impl PartialEq<str> for Error {
    fn eq(&self, text: &str) -> bool {
        self.message == text
    }
}

impl Error {
    /// The player is not online any more, or the entity, block or world is gone.
    pub fn is_gone(&self) -> bool {
        self.kind == ErrorKind::Gone
    }
    /// The chunk is not loaded.
    pub fn is_not_loaded(&self) -> bool {
        self.kind == ErrorKind::NotLoaded
    }
    /// The plugin may not do this ([`permission`]).
    pub fn is_not_allowed(&self) -> bool {
        self.kind == ErrorKind::NotAllowed
    }
}

/// What a plugin can ask of the server.
pub mod server {
    pub use crate::bindings::flint::plugin::server::*;
    use crate::Error;

    // What these were called before 0.157.
    #[deprecated(note = "it is called `absorption` now")]
    pub fn get_absorption(entity: i32) -> f32 {
        absorption(entity)
    }
    #[deprecated(note = "it is called `block` now")]
    pub fn get_block(pos: BlockPos) -> String {
        block(pos)
    }
    #[deprecated(note = "it is called `camera` now")]
    pub fn get_camera(player: i32) -> Option<Location> {
        camera(player)
    }
    #[deprecated(note = "it is called `client` now")]
    pub fn get_client(player: i32) -> Option<PlayerClient> {
        client(player)
    }
    #[deprecated(note = "it is called `data` now")]
    pub fn get_data(on: DataHolder, key: &str) -> Option<String> {
        data(on, key)
    }
    #[deprecated(note = "it is called `member` now")]
    pub fn get_member(uuid: &str) -> GroupMember {
        member(uuid)
    }
    #[deprecated(note = "it is called `mob` now")]
    pub fn get_mob(id: i32) -> Option<MobState> {
        mob(id)
    }
    #[deprecated(note = "it is called `pose` now")]
    pub fn get_pose(player: i32) -> Option<BodyPose> {
        pose(player)
    }
    #[deprecated(note = "it is called `skin` now")]
    pub fn get_skin(player: i32) -> Option<NpcSkin> {
        skin(player)
    }
    #[deprecated(note = "it is called `task` now")]
    pub fn get_task(id: i32) -> Option<MobTask> {
        task(id)
    }
    #[deprecated(note = "it is called `value` now")]
    pub fn get_value(uuid: &str, name: &str) -> Option<String> {
        value(uuid, name)
    }

    /// Hear of every block of these kinds in the land that is in play, wherever it is and whatever
    /// put it there or took it away ([`Plugin::on_followed_blocks`](crate::Plugin::on_followed_blocks)).
    /// `kinds`: ids of blocks and block tags (`"#minecraft:beds"`). `turns`: hear of a block whose
    /// state changes, too. This takes the place of what the plugin followed before.
    pub fn follow_blocks(kinds: &[&str], turns: bool) -> Result<(), Error> {
        let kinds: Vec<String> = kinds.iter().map(|k| k.to_string()).collect();
        crate::bindings::flint::plugin::server::follow_blocks(&kinds, turns)
    }

    /// Hear of an event only when a player has one of these items in their hand, from now on:
    /// ids (`"minecraft:stick"`) and all items of a plugin's (`"gems:*"`). For `on_interact`, `on_item_release`
    /// and `on_consume` it is the item that is used, for `on_block_break`, `on_block_hit` and `on_swing`
    /// the one in the main hand. An empty list brings all of them back.
    ///
    /// ```ignore
    /// server::hear_with("on_interact", &["gems:*"])?;
    /// ```
    pub fn hear_with(event: &str, items: &[&str]) -> Result<(), Error> {
        let items: Vec<String> = items.iter().map(|i| i.to_string()).collect();
        crate::bindings::flint::plugin::server::hear_with(event, &items)
    }

    /// Hear of an event only when it is about one of these blocks, from now on: ids
    /// (`"minecraft:bell"`), tags (`"#minecraft:beds"`) and all blocks of a plugin's (`"gems:*"`). For
    /// `on_interact` (clicks on no block are left out too), `on_block_hit` and `on_block_break`. With
    /// [`hear_with`] for the same event it comes when the item or the block fits. An empty list takes
    /// it back.
    ///
    /// ```ignore
    /// server::hear_on("on_interact", &["gems:*"])?;
    /// ```
    pub fn hear_on(event: &str, blocks: &[&str]) -> Result<(), Error> {
        let blocks: Vec<String> = blocks.iter().map(|b| b.to_string()).collect();
        crate::bindings::flint::plugin::server::hear_on(event, &blocks)
    }

    /// Say which changes of blocks [`Plugin::on_block_change`](crate::Plugin::on_block_change) is to come for,
    /// from now on and instead of all of them. Whoever uses that event should do so in
    /// `on_enable`: a plugin that hears of every block holds the game up dozens of times a tick.
    ///
    /// ```ignore
    /// server::hear_changes(&[
    ///     // Fluids that turn into stone, wherever.
    ///     ChangeRule::after(["minecraft:stone", "minecraft:cobblestone"]).caused_by([BlockCause::Fluid]),
    ///     // All that happens to blocks of this plugin's, also that they are lit or go out.
    ///     // It is enough to know of them afterwards.
    ///     ChangeRule::before(["gems:*"]).with_turns().afterwards(),
    /// ])?;
    /// ```
    pub fn hear_changes(rules: &[ChangeRule]) -> Result<(), Error> {
        crate::bindings::flint::plugin::server::hear_changes(rules)
    }

    /// Say which statistics [`Plugin::on_statistics`](crate::Plugin::on_statistics) is to come for, from
    /// now on and instead of all of them: a whole kind (`"mined"`) or one (`"killed:zombie"`,
    /// `"custom:jump"`).
    pub fn hear_statistics(names: &[&str]) -> Result<(), Error> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        crate::bindings::flint::plugin::server::hear_statistics(&names)
    }

    /// Have [`Plugin::on_timer`](crate::Plugin::on_timer) come whenever the clock on the wall shows one of
    /// these times: `"20:00"`, `"8 pm"`, `"sat 20:00"`, `"mon-fri 17:00"`, `"*:30"` (every hour) or
    /// `"2027-01-01 00:00"` (once). Give it what the server's owner wrote into a setting: the error says
    /// which of them is no time. Returns the task's number, for [`cancel_task`].
    ///
    /// <!-- code: self.party: u32 -->
    /// ```ignore
    /// self.party = server::schedule_at(&["fri 20:00", "sat 20:00"])?;
    /// ```
    pub fn schedule_at<T: AsRef<str>>(times: &[T]) -> Result<u32, Error> {
        let times: Vec<String> = times.iter().map(|t| t.as_ref().to_string()).collect();
        crate::bindings::flint::plugin::server::schedule_at(&times)
    }

    /// When one of these times comes next, written as for [`schedule_at`], in seconds since 1970
    /// ([`ClockTime::at`](crate::ClockTime::at) makes a date of that). None: they are all over.
    pub fn next_time<T: AsRef<str>>(times: &[T]) -> Result<Option<u64>, Error> {
        let times: Vec<String> = times.iter().map(|t| t.as_ref().to_string()).collect();
        crate::bindings::flint::plugin::server::next_time(&times)
    }
}

/// Which changes of blocks to hear of ([`server::hear_changes`]): all that is said of one has to be so.
/// Blocks are given by id (`"minecraft:stone"`), by tag (`"#minecraft:beds"`) or all of a plugin's
/// (`"gems:*"`).
impl ChangeRule {
    /// Every change of a block into another.
    pub fn any() -> ChangeRule {
        ChangeRule { before: Vec::new(), after: Vec::new(), causes: Vec::new(), within: Vec::new(), turns: false, afterwards: false }
    }
    /// One of these goes or turns into another block.
    pub fn before<K: Into<String>>(kinds: impl IntoIterator<Item = K>) -> ChangeRule {
        ChangeRule { before: kinds.into_iter().map(Into::into).collect(), ..ChangeRule::any() }
    }
    /// One of these comes to be.
    pub fn after<K: Into<String>>(kinds: impl IntoIterator<Item = K>) -> ChangeRule {
        ChangeRule::any().into_one_of(kinds)
    }
    /// It turns into one of these.
    pub fn into_one_of<K: Into<String>>(mut self, kinds: impl IntoIterator<Item = K>) -> ChangeRule {
        self.after = kinds.into_iter().map(Into::into).collect();
        self
    }
    /// For one of these reasons.
    pub fn caused_by(mut self, causes: impl IntoIterator<Item = BlockCause>) -> ChangeRule {
        self.causes = causes.into_iter().collect();
        self
    }
    /// Between these two corners, both included. Call it again for more places: it is enough to be
    /// in one of them.
    pub fn within(mut self, from: BlockPos, to: BlockPos) -> ChangeRule {
        self.within.push(BlockRange { from, to });
        self
    }
    /// Also when only the state changes: a lamp that is lit, a crop that grows.
    pub fn with_turns(mut self) -> ChangeRule {
        self.turns = true;
        self
    }
    /// It is enough to hear of it at the end of the tick, when it has happened. It cannot be stopped then,
    /// but nothing in the world waits for the plugin: right for everything that only keeps count.
    pub fn afterwards(mut self) -> ChangeRule {
        self.afterwards = true;
        self
    }
}

/// Everything a plugin usually needs.
pub mod prelude {
    pub use crate::{Call, server, tasks};
    pub use crate::{
        AmountOutcome, AreaPlacing, ArmMotionKind, AttributeBonus, AttributeChange, AvoidTask, BlockArea, BlockClick, Blow, BoltCause, Border, Breath, Building,
        BuildingFormat, CameraShot, Click, CustomEnchantment, DamageOutcome, DataHolder, Disguise, Drops, DropsOutcome, DyingOutcome, Ease, EnchantOffer,
        EnchantOutcome, EnchantmentFound, ExperienceOutcome, FightWay, Fighter, FireCause, FishOutcome, FishWaitOutcome, FollowTask, FoundPlace, HealCause,
        HealOutcome, HeldPose, HeldSpec, ItemTraits, ItemUse, KnockbackCause, KnockbackOutcome, KnownTrade, LeadEnd, Leftover, LootCondition, LootLine,
        MachineOutcome, Made, MadeOutcome, Mark, MarkPlace, MenuItem, MessagePart, MobTask, NameTag, Named, NewWorld, Npc, NpcPose, NpcSkin, Objective,
        Onlookers, OreBed, Origin, PatrolTask, Picked, PictureChange, PictureMoves, PlainMove, PlayerDrops, PlayerDropsOutcome, PortalWay, PressedBy, Product, DragonState, FoundWay, SpawnGroup, Spawning, Raid, RaidState, RaidStep, Rarity,
        RecipeInfo, RecipePlace, Reply, ScorePlace, ScreenSlot, ServerList, Shot, SkinParts, SlotChange, StayTask, StructureClick, StructureClicks,
        StructureHit, StructurePos, Suspicion, SuspicionOutcome, TagKind, Team, TeamSide, TeleportCause, TemplateMirror, TemplatePlacing, TemplateTurn, TextColour, TradeOffer, Tree,
    };
    pub use crate::{
        Announcement, ArmourLook, ArmourPiece, ArmourSpec, AwayPlayer, Ban, BarColor, BarStyle, BlockBoxesKind, BlockCause, BlockDrops, BlockHolds, BlockInfo,
        BlockLook, BlockMaterial, BlockPos, BlockShape, BlockSounds, BlockTurn, BlockValue, BodyPose, Book, BossBar, ChangeRule, ChatOutcome, ChunkBlocks, ChunkPos, Command,
        CommandGiven, CommandPart, CommandSender, CommandTakes, CommandValue, Content, CookingStation, CustomBlock, CustomHorn, CustomIcon, CustomItem,
        CustomMob, CustomModel, CustomPainting, CustomParticle, CustomRecipe, CustomSong, CustomSound, DbRows, DbValue, Dimension, DimensionInfo, Direction,
        Edition, Effect, Enchantment, Entity, EquipmentSlot, ExplodeOutcome, Flight, Fluid, FoodSpec, Form, FormResponse, FormValue, FullPicture, GameMode, Given, Hand,
        HttpRequest, HttpResponse, ItemMenu, ItemStack, KnownCommand, KnownPlayer, LandAddition, Location, LoginOutcome, LootChange, LootOutcome, LootPool, MapMarker, MenuClick,
        MobChange, MobShape, MobState, ModelAxis, ModelPose, Operator, Outcome, Player, PlayerItems, PlayerTime, Plugin, PluginEnd, PluginInfo, PluginStanding,
        PluginState, ProjectileHit, RayBlock, RayHit, RayStops, RayTarget, ScreenCorner, ScreenPicture, ShieldSpec, ShownBlock, ShownLight, ShownSea, CoveredSea, SignOutcome, SocketEnd, SocketEvent,
        SocketMessage, SoundCategory, StructureBlock, StructureMotion, TcpCaller, TcpEvent, TcpInbox, TcpLine, Toast, ToolKind, ToolLevel, ToolSpec, ToolTier,
        Turn, Vec3, Weather, WeatherArea, WebSocket, Workstation, WornLook,
    };
    pub use crate::{BlockEffect, BlockNews, Controls, Dice, Drawing, DrawingShape, DrawnPiece, DrawnText, FollowedBlock, Grant, GroupMember, ItemBoard, LandChunk, MenuEntry, MenuPicture, Noise, PlayerClient, PointOfInterest, PlayerGroup, ScreenEffect, Setting, SettingValue, StructureHere};
    pub use crate::{ClockTime, Counted, InventoryChange, OffersOutcome, Splash, SplashOutcome, Splashed};
    pub use crate::{Difficulty, Error, ErrorKind, Viewers};
    pub use crate::{Hunger, ItemFood};
    pub use crate::{WornModel, WornOn};
    pub use crate::{HeardAs, HeardSound, Hearer, PlayedSound, SoundsOutcome};
    pub use crate::{block_property, color, db, http, part, permission, settings, stash, tcp, template, words};
}

/// Formatting codes for messages (both editions show them).
pub mod color {
    pub const BLACK: &str = "§0";
    pub const DARK_BLUE: &str = "§1";
    pub const DARK_GREEN: &str = "§2";
    pub const DARK_AQUA: &str = "§3";
    pub const DARK_RED: &str = "§4";
    pub const DARK_PURPLE: &str = "§5";
    pub const GOLD: &str = "§6";
    pub const GRAY: &str = "§7";
    pub const DARK_GRAY: &str = "§8";
    pub const BLUE: &str = "§9";
    pub const GREEN: &str = "§a";
    pub const AQUA: &str = "§b";
    pub const RED: &str = "§c";
    pub const LIGHT_PURPLE: &str = "§d";
    pub const YELLOW: &str = "§e";
    pub const WHITE: &str = "§f";
    pub const OBFUSCATED: &str = "§k";
    pub const BOLD: &str = "§l";
    pub const STRIKETHROUGH: &str = "§m";
    pub const UNDERLINE: &str = "§n";
    pub const ITALIC: &str = "§o";
    pub const RESET: &str = "§r";

    /// Any colour: `format!("{}Hello", color::rgb(0xff8800))` is `"§#ff8800Hello"`. Bedrock players see the
    /// nearest of the sixteen above.
    pub fn rgb(color: u32) -> String {
        format!("§#{:06x}", color & 0xffffff)
    }

    /// A text whose letters go from one colour to the next: `color::gradient("Welcome", &[0xff0000, 0xffff00])`.
    pub fn gradient(text: &str, colors: &[u32]) -> String {
        let Some(last) = colors.len().checked_sub(1) else { return text.to_string() };
        let step = last as f64 / text.chars().count().saturating_sub(1).max(1) as f64;
        let mut out = String::with_capacity(text.len() * 10);
        for (i, letter) in text.chars().enumerate() {
            if letter != ' ' {
                let at = ((i as f64 * step) as usize).min(last);
                let (from, to, part) = (colors[at], colors[(at + 1).min(last)], i as f64 * step - at as f64);
                let mixed = |shift: u32| {
                    let [a, b] = [from, to].map(|c| (c >> shift & 255) as f64);
                    ((a + (b - a) * part).round() as u32) << shift
                };
                out.push_str(&rgb(mixed(16) | mixed(8) | mixed(0)));
            }
            out.push(letter);
        }
        out
    }

    /// A text as people type it, with `&6` or `&#ff8800` for a colour and `&l` for a style (Java's chat takes no
    /// `§`): the same with `§`. An `&` that is no such code stays.
    pub fn codes(text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 4);
        for (i, c) in text.char_indices() {
            let code = c == '&'
                && match text.as_bytes().get(i + 1) {
                    Some(b'#') => text.as_bytes().get(i + 2..i + 8).is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)),
                    Some(n) => matches!(n, b'0'..=b'9' | b'a'..=b'f' | b'k'..=b'o' | b'r'),
                    None => false,
                };
            out.push(if code { '§' } else { c });
        }
        out
    }
}

/// What the events do that a plugin leaves out: Flint need not tell it of them again.
fn unheard() {
    rt::UNHEARD.set(true);
}

/// A Flint plugin. Implement the events you need; the rest are left out for you.
///
/// Flint calls a plugin from its game loop, one call at a time, so a plugin needs no locks.
/// Keep each call short: a call that runs too long is stopped and the plugin is disabled.
#[allow(unused_variables)]
pub trait Plugin: std::any::Any {
    /// Start up: register commands, schedule tasks, read the config. An error stops the
    /// plugin from loading.
    fn enable() -> Result<Self, String>
    where
        Self: Sized;
    /// The server is stopping or the plugin is being reloaded.
    fn disable(&mut self) {}
    /// Who the plugin is and how it goes together with others. What is known from its
    /// `Cargo.toml` is filled in already; add what it needs, what it can use, what it does
    /// not go with and whether it is asked before or after the others. Flint works out the
    /// order all plugins start in from this, and says what is missing.
    ///
    /// ```ignore
    /// fn info(info: PluginInfo) -> PluginInfo {
    ///     info.needs("bank", "1.2").can_use("maps", "*")
    /// }
    /// ```
    fn info(info: PluginInfo) -> PluginInfo
    where
        Self: Sized,
    {
        info
    }
    /// The items, blocks and recipes this plugin adds to the game. Flint asks once while
    /// it starts, before `enable` and before the world is open (calls into the server do
    /// nothing here), and builds each edition's resource pack from the answer.
    ///
    /// ```ignore
    /// fn content() -> Content {
    ///     Content::new()
    ///         .item(CustomItem::new("ruby", "Ruby", include_bytes!("ruby.png")))
    ///         .block(CustomBlock::new("ruby_block", "Block of Ruby", include_bytes!("ruby_block.png")).material(BlockMaterial::Metal))
    ///         .recipe(CustomRecipe::shaped("ruby_block", &["###", "###", "###"]).key('#', "gems:ruby").makes("gems:ruby_block", 1))
    /// }
    /// ```
    fn content() -> Content
    where
        Self: Sized,
    {
        Content::new()
    }

    /// Someone is logging in (not in the world yet). Can be denied with a reason.
    fn on_login(&mut self, name: String, uuid: String, edition: Edition, address: Option<String>) -> LoginOutcome {
        LoginOutcome::Unhandled
    }
    /// A player finished joining.
    fn on_join(&mut self, player: Player) {
        unheard()
    }
    /// A player left (still listed online during this call).
    fn on_quit(&mut self, player: Player) {
        unheard()
    }
    /// The server is about to tell everyone that a player joined, left or died: allow the
    /// line, cancel it, or rewrite it. A join comes before anyone sees the player and
    /// before [`Plugin::on_join`], so a player hidden here never shows.
    fn on_announce(&mut self, player: Player, kind: Announcement, message: String) -> ChatOutcome {
        ChatOutcome::Unhandled
    }
    /// A chat message: allow it, cancel it, or rewrite it.
    fn on_chat(&mut self, player: Player, message: String) -> ChatOutcome {
        ChatOutcome::Unhandled
    }
    /// One of this plugin's commands was used. Return `Allow` when handled, `Cancel` to
    /// show the sender the command's usage.
    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        Outcome::Unhandled
    }
    /// Java tab completion: candidates for the last word of `args`. The server shows those that
    /// go on from what is typed (`sadd` finds `minecraft:saddle`).
    fn on_complete(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
        None
    }
    /// A player is running any command, before it runs (`line` has no `/`; cancellable).
    fn on_player_command(&mut self, player: Player, line: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is breaking a block (cancellable).
    fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is placing a block (cancellable). `face` is the side of the clicked block
    /// it goes against: `Up` for one put on the floor. A bucket that is poured out comes here too, with
    /// water or lava for `block`. A bed is asked about at its foot: [`server::other_half`] is its head.
    /// Of a block that takes several places ([`CustomBlock::takes`]) each is asked about.
    fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
        Outcome::Unhandled
    }
    /// A player used an item or right-clicked a block (cancellable).
    fn on_interact(&mut self, player: Player, hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        Outcome::Unhandled
    }
    /// A player right-clicked an entity (cancellable).
    fn on_interact_entity(&mut self, player: Player, entity: Entity, hand: Hand) -> Outcome {
        Outcome::Unhandled
    }
    /// A player moved (cancellable: they are put back). Called very often.
    fn on_move(&mut self, player: Player, from: Location, to: Location) -> Outcome {
        Outcome::Unhandled
    }
    /// A player hits a block, which starts to dig it (cancellable: it stays whole).
    fn on_block_hit(&mut self, player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
        Outcome::Unhandled
    }
    /// A player clicked on a block that only they are shown ([`Player::show_block`]): to hit or
    /// dig it (`attack`), or with the button that uses things. `block` is what they see there.
    /// Nothing else comes of the click.
    fn on_shown_block_click(&mut self, player: Player, pos: BlockPos, block: String, attack: bool) {
        unheard()
    }
    /// A player started or stopped sneaking.
    fn on_toggle_sneak(&mut self, player: Player, sneaking: bool) {
        unheard()
    }
    /// A player jumped.
    fn on_jump(&mut self, player: Player) {
        unheard()
    }
    /// A player started or stopped sprinting.
    fn on_toggle_sprint(&mut self, player: Player, sprinting: bool) {
        unheard()
    }
    /// A player who may fly takes off, or stops flying (cancellable: they go on as they were).
    fn on_toggle_flight(&mut self, player: Player, flying: bool) -> Outcome {
        Outcome::Unhandled
    }
    /// A player whom a plugin had lie down or crawl ([`Player::set_pose`]) got up by themselves: they
    /// sneaked, took off, got on or into something.
    fn on_get_up(&mut self, player: Player, pose: BodyPose) {
        unheard()
    }
    /// A player starts to glide with an elytra (cancellable), or has stopped.
    fn on_toggle_glide(&mut self, player: Player, gliding: bool) -> Outcome {
        Outcome::Unhandled
    }
    /// A player's armour or off hand is another item than before.
    fn on_wear(&mut self, player: Player, slot: EquipmentSlot, item: Option<ItemStack>, was: Option<ItemStack>) {
        unheard()
    }
    /// Something a player held or wore is worn out and gone.
    fn on_item_break(&mut self, player: Player, item: ItemStack) {
        unheard()
    }
    /// Something a player holds or wears is about to wear by `amount`, and breaks if that is
    /// `left` or more. Can be cancelled, or changed ([`AmountOutcome::Change`]).
    ///
    /// ```ignore
    /// /// Nothing breaks: the last bit of it stays.
    /// fn on_item_wear(&mut self, _: Player, _: ItemStack, amount: u32, left: u32) -> AmountOutcome {
    ///     if amount < left { AmountOutcome::Allow } else { AmountOutcome::Change(left.saturating_sub(1)) }
    /// }
    /// ```
    fn on_item_wear(&mut self, player: Player, item: ItemStack, amount: u32, left: u32) -> AmountOutcome {
        AmountOutcome::Unhandled
    }
    /// A player is about to get an effect, or a stronger one than they have (cancellable).
    /// `source` is the entity that gives it, if one does.
    fn on_effect(&mut self, player: Player, effect: Effect, source: Option<i32>) -> Outcome {
        Outcome::Unhandled
    }
    /// An effect of a player's ran out or was taken away.
    fn on_effect_end(&mut self, player: Player, effect: String) {
        unheard()
    }
    /// A player is about to get `amount` half hearts back (cancellable, and the amount can be
    /// changed).
    fn on_heal(&mut self, player: Player, amount: f32, cause: HealCause) -> HealOutcome {
        HealOutcome::Unhandled
    }
    /// A player is about to get the experience of an orb they picked up (cancellable, and the
    /// number can be changed).
    fn on_experience(&mut self, player: Player, points: u32) -> ExperienceOutcome {
        ExperienceOutcome::Unhandled
    }
    /// A player pressed the swap-hands key (cancellable).
    fn on_swap_hands(&mut self, player: Player) -> Outcome {
        Outcome::Unhandled
    }
    /// A Bedrock player does an emote, by its id, a UUID (cancellable: others do not see it).
    fn on_emote(&mut self, player: Player, emote: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is dropping an item (cancellable: they keep it).
    fn on_drop_item(&mut self, player: Player, item: ItemStack) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is picking up the dropped item `entity` (cancellable: it stays there).
    fn on_pickup_item(&mut self, player: Player, item: ItemStack, entity: i32) -> Outcome {
        Outcome::Unhandled
    }
    /// A player wants the item of the block or the entity they point at in their hand, with the middle
    /// mouse button or the key for it (cancellable: they go on holding what they hold). `data`: they
    /// held the control key too, which copies a chest with what is in it.
    fn on_pick_item(&mut self, player: Player, what: Picked, data: bool) -> Outcome {
        Outcome::Unhandled
    }
    /// A mob is about to pick up the dropped item `entity` (cancellable: it leaves it, and asks again
    /// after five seconds at the soonest).
    fn on_mob_pickup(&mut self, mob: Entity, item: ItemStack, entity: i32) -> Outcome {
        Outcome::Unhandled
    }
    /// A mob is about to get an effect it does not have, or a stronger one, from a potion, an arrow, a
    /// cloud, another mob or a command (cancellable). `source` is who gives it, if somebody does.
    fn on_mob_effect(&mut self, mob: Entity, effect: Effect, source: Option<i32>) -> Outcome {
        Outcome::Unhandled
    }
    /// A mob is about to be somewhere else at once: an enderman, a shulker, a dog that follows its owner
    /// (cancellable: it stays, and tries again after a second at the soonest).
    fn on_mob_teleport(&mut self, mob: Entity, to: Location) -> Outcome {
        Outcome::Unhandled
    }
    /// A villager is about to take up a job (`"farmer"`), or to lose the one it had (`None`), as its
    /// block is gone and it never sold anything (cancellable: it stays what it was).
    fn on_villager_job(&mut self, villager: Entity, job: Option<String>, was: Option<String>) -> Outcome {
        Outcome::Unhandled
    }
    /// A villager has these new offers besides those it had, or a wandering trader comes to know what
    /// they sell. Answer [`OffersOutcome::Change`] to have them sell something else.
    fn on_offers(&mut self, villager: Entity, offers: Vec<TradeOffer>) -> OffersOutcome {
        OffersOutcome::Unhandled
    }
    /// A thrown potion broke, or a cloud of one does its work, and reaches these players and mobs. Answer
    /// [`SplashOutcome::Change`] to spare some of them, which is what [`Splash::sparing`] does.
    fn on_splash(&mut self, splash: Splash) -> SplashOutcome {
        SplashOutcome::Unhandled
    }
    /// A beacon is about to give a player its effect, as it does every four seconds (cancellable).
    fn on_beacon(&mut self, beacon: BlockPos, player: Player, effect: Effect) -> Outcome {
        Outcome::Unhandled
    }
    /// Something is about to use a piece of its fuel: a furnace, a smoker, a blast furnace, a brewing
    /// stand. `lasts`: how many ticks it burns, or how many times the stand brews with it. Answer
    /// [`AmountOutcome::Change`] to have it last longer, or cancel to keep the machine cold.
    fn on_fuel(&mut self, pos: BlockPos, block: String, fuel: ItemStack, lasts: u32) -> AmountOutcome {
        AmountOutcome::Unhandled
    }
    /// A piglin is about to throw `items` for the gold it was given, to `player`. Answer
    /// [`LootOutcome::Change`] to have it throw something else, or cancel: it keeps the gold for nothing.
    fn on_barter(&mut self, piglin: Entity, player: Option<Player>, paid: ItemStack, items: Vec<ItemStack>) -> LootOutcome {
        LootOutcome::Unhandled
    }
    /// A player is about to learn a recipe (cancellable; [`Player::learn_recipe`] gives it to them another
    /// time).
    fn on_recipe_unlock(&mut self, player: Player, recipe: String) -> Outcome {
        Outcome::Unhandled
    }
    /// Experience is about to repair something a player wears or holds (Mending), by so many points.
    fn on_mend(&mut self, player: Player, item: ItemStack, points: u32) -> AmountOutcome {
        AmountOutcome::Unhandled
    }
    /// A slime, a magma cube or a sulfur cube is about to leave so many smaller ones.
    fn on_split(&mut self, mob: Entity, young: u32) -> AmountOutcome {
        AmountOutcome::Unhandled
    }
    /// A thrown egg broke, and so many chicks are about to come out of it (mostly none). `thrower` is the
    /// id of who threw it.
    fn on_hatch(&mut self, egg: ItemStack, at: Location, thrower: Option<i32>, chicks: u32) -> AmountOutcome {
        AmountOutcome::Unhandled
    }
    /// The game of a player who joined shows the world now: the moment for a title, a scene or a sound that
    /// is to be seen from its beginning. Once for each time they join.
    fn on_ready(&mut self, player: Player) {
        unheard()
    }
    /// The server's console, or somebody by RCON (`remote`), is about to run a command (cancellable). `line`
    /// has no `/`.
    fn on_console_command(&mut self, line: String, remote: bool) -> Outcome {
        Outcome::Unhandled
    }
    /// A game rule is about to be another, by a command or in an operator's settings (cancellable).
    fn on_game_rule(&mut self, rule: String, value: String, was: String) -> Outcome {
        Outcome::Unhandled
    }
    /// What a player did was counted: blocks they mined, mobs they killed, items they made. Told after
    /// the tick, all of it at once; ways and times once a second. Say in `on_enable` which statistics
    /// you need, with [`server::hear_statistics`].
    fn on_statistics(&mut self, player: Player, counted: Vec<Counted>) {
        unheard()
    }
    /// There is something else in some of a player's slots than before, whatever the reason. Told after
    /// the tick, for all of the tick.
    fn on_inventory_change(&mut self, player: Player, changes: Vec<InventoryChange>) {
        unheard()
    }
    /// What the players named with [`Player::shape_sounds`] are about to hear of this tick: once a tick,
    /// for all of them. Answer [`SoundsOutcome::Change`] with what somebody hears in place of a sound
    /// (`sound` is its place in `sounds`); all others are heard as they are.
    fn on_sounds(&mut self, sounds: Vec<HeardSound>, hearers: Vec<Hearer>) -> SoundsOutcome {
        SoundsOutcome::Unhandled
    }
    /// A chest, a barrel, a cart or another container that came with a loot table is looked into for the
    /// first time, or broken, or reached into by a hopper: `items` are what the table gives this time,
    /// and `player` is who opened it. Answer [`LootOutcome::Change`] to have something else in it.
    fn on_loot(&mut self, table: String, at: Location, player: Option<Player>, items: Vec<ItemStack>) -> LootOutcome {
        LootOutcome::Unhandled
    }
    /// A player finished eating or drinking (cancellable: no effect, they keep it).
    fn on_consume(&mut self, player: Player, item: ItemStack) -> Outcome {
        Outcome::Unhandled
    }
    /// A player let go of an item they held in use after `ticks` ticks: a plugin's own that is
    /// held ([`CustomItem::held`]), or a bow, a trident, a shield, a meal they did not finish.
    /// `finished`: it ended by itself. Not told when they turn to another item instead.
    fn on_item_release(&mut self, player: Player, item: ItemStack, hand: Hand, ticks: u32, finished: bool) {
        unheard()
    }
    /// A player's game mode is changing (cancellable).
    fn on_game_mode_change(&mut self, player: Player, mode: GameMode) -> Outcome {
        Outcome::Unhandled
    }
    /// A player arrived in another dimension.
    fn on_change_dimension(&mut self, player: Player, from: Dimension) {
        unheard()
    }
    /// A player is lying down in a bed (cancellable: they stay up).
    fn on_sleep(&mut self, player: Player, bed: BlockPos) -> Outcome {
        Outcome::Unhandled
    }
    /// Enough players have slept long enough in this dimension, and its morning is about to come
    /// (cancellable: the night goes on, they sleep on, and it asks again after five seconds at the
    /// soonest).
    fn on_night_skip(&mut self, dimension: Dimension, sleepers: Vec<Player>) -> Outcome {
        Outcome::Unhandled
    }
    /// A bed or a respawn anchor is about to be the place where a player comes back when they die
    /// (cancellable: that place stays where it was).
    fn on_set_spawn(&mut self, player: Player, pos: BlockPos) -> Outcome {
        Outcome::Unhandled
    }
    /// A player got up from a bed.
    fn on_wake(&mut self, player: Player, bed: BlockPos) {
        unheard()
    }
    /// A player is about to be teleported by a command, an ender pearl or a chorus fruit
    /// (cancellable: they stay).
    fn on_teleport(&mut self, player: Player, to: Location, cause: TeleportCause) -> Outcome {
        Outcome::Unhandled
    }
    /// A player swung their arm at nothing: no block, no entity and no moving structure was in
    /// reach. `item` is what they hold. For wands and tools that work at a distance
    /// ([`Player::looking_at`] finds what they look at).
    fn on_swing(&mut self, player: Player, item: Option<ItemStack>) {
        unheard()
    }
    /// A player turned to another slot of their hotbar (0 to 8).
    fn on_hold_slot(&mut self, player: Player, slot: u32, was: u32) {
        unheard()
    }
    /// A player swung their arm at somebody or at nothing (not for digging or using something).
    /// What the blow did is done by then.
    fn on_blow(&mut self, player: Player, swing: Blow) {
        unheard()
    }
    /// A player's experience level changed.
    fn on_level_change(&mut self, player: Player, level: u32, was: u32) {
        unheard()
    }
    /// A player is about to get hungrier, with `food` left (cancellable).
    fn on_hunger(&mut self, player: Player, food: u32) -> Outcome {
        Outcome::Unhandled
    }
    /// A player crafted something with the recipe `recipe` (once for each time it was used).
    fn on_craft(&mut self, player: Player, item: ItemStack, recipe: String) {
        unheard()
    }
    /// A player enchanted an item at an enchanting table for `levels` levels.
    fn on_enchant(&mut self, player: Player, item: ItemStack, levels: u32) {
        unheard()
    }
    /// An enchanting table with so many `bookshelves` round it is about to offer something for
    /// `item`. Can be cancelled (nothing is offered) or changed, also for things the game does not
    /// enchant ([`EnchantOffer::new`] makes one; the upper button comes first).
    fn on_prepare_enchant(&mut self, player: Player, pos: Option<BlockPos>, item: ItemStack, bookshelves: u32, offers: Vec<EnchantOffer>) -> EnchantOutcome {
        EnchantOutcome::Unhandled
    }
    /// A machine made something: a furnace, a smoker, a blast furnace or a campfire cooked, a
    /// brewing stand brewed, a crafter crafted. `used` is what it took for that, without the
    /// fuel, and `made` what came of it.
    fn on_make(&mut self, pos: BlockPos, block: String, used: Vec<ItemStack>, made: Vec<ItemStack>) {
        unheard()
    }
    /// A machine is about to make something: [`Plugin::on_make`] comes after it. Can be cancelled
    /// (nothing is made or used up), or changed: a furnace takes the first of the list, a brewing
    /// stand fills its bottles in that order, a campfire and a crafter throw out all of it.
    fn on_prepare_make(&mut self, pos: BlockPos, block: String, used: Vec<ItemStack>, made: Vec<ItemStack>) -> MachineOutcome {
        MachineOutcome::Unhandled
    }
    /// A player bought something from a villager or a wandering trader.
    fn on_trade(&mut self, player: Player, trader: Entity, item: ItemStack) {
        unheard()
    }
    /// A player finished an advancement. `title`: what the screen calls it, if it is there.
    fn on_advancement(&mut self, player: Player, advancement: String, title: Option<String>) {
        unheard()
    }
    /// A player is about to open the screen of a block or an entity: a chest, a furnace, a
    /// villager's trades (cancellable: it stays shut).
    fn on_open_container(&mut self, player: Player, screen: String, block: Option<BlockPos>, entity: Option<i32>) -> Outcome {
        Outcome::Unhandled
    }
    /// A player closed the screen of a block or an entity.
    fn on_close_container(&mut self, player: Player, screen: String, block: Option<BlockPos>, entity: Option<i32>) {
        unheard()
    }
    /// A player is about to move items on a screen of the game's (their inventory is one too:
    /// `minecraft:inventory`): `changes` are the slots that will hold something else, `dropped`
    /// is what they throw out of it. Can be cancelled: nothing moves.
    ///
    /// <!-- code: impl Shown { fn owner(&self, chest: BlockPos) -> Option<String> { any() } } -->
    /// ```ignore
    /// /// Nobody but its owner takes anything out of a chest.
    /// fn on_move_items(&mut self, player: Player, _: String, block: Option<BlockPos>, _: Option<i32>, changes: Vec<SlotChange>, _: Vec<ItemStack>) -> Outcome {
    ///     let theirs = block.is_none_or(|b| self.owner(b) == Some(player.uuid));
    ///     Outcome::allow_if(theirs || !changes.iter().any(SlotChange::takes_out))
    /// }
    /// ```
    #[allow(clippy::too_many_arguments)]
    fn on_move_items(
        &mut self,
        player: Player,
        screen: String,
        block: Option<BlockPos>,
        entity: Option<i32>,
        changes: Vec<SlotChange>,
        dropped: Vec<ItemStack>,
    ) -> Outcome {
        Outcome::Unhandled
    }
    /// `made` is about to come out of a crafting grid, an anvil or another work block, of these
    /// `inputs`. Can be cancelled (nothing comes out) or changed ([`MadeOutcome::Change`]). A
    /// Bedrock player sees the game's own result until they take it, and then gets yours.
    fn on_prepare_result(&mut self, player: Player, screen: String, block: Option<BlockPos>, inputs: Vec<Option<ItemStack>>, made: Made) -> MadeOutcome {
        MadeOutcome::Unhandled
    }
    /// A hopper, a cart with a hopper or a dropper is about to move an item. Can be cancelled: it
    /// stays where it is.
    fn on_hopper_move(&mut self, from: DataHolder, to: DataHolder, item: ItemStack) -> Outcome {
        Outcome::Unhandled
    }
    /// A player finished writing on a sign (`front` or back; the four lines). Cancel to
    /// keep the sign's text, or rewrite the lines.
    fn on_sign_change(&mut self, player: Player, pos: BlockPos, front: bool, lines: Vec<String>) -> SignOutcome {
        SignOutcome::Unhandled
    }
    /// A player is signing a book and quill (cancellable: it stays unsigned).
    fn on_book_sign(&mut self, player: Player, title: String, pages: Vec<String>) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is about to take damage (cancellable). `amount` is before armor, shields
    /// and effects; [`DamageOutcome::Change`] hurts them that much instead.
    fn on_damage(&mut self, player: Player, amount: f32, cause: String, attacker: Option<i32>) -> DamageOutcome {
        DamageOutcome::Unhandled
    }
    /// A player's raised shield (vanilla's or a plugin's own) is about to stop `amount` of
    /// damage; [`Plugin::on_damage`] came before. Cancel, and the hit goes past the shield,
    /// which takes no harm.
    fn on_shield_block(&mut self, player: Player, shield: ItemStack, amount: f32, cause: String, attacker: Option<i32>) -> Outcome {
        Outcome::Unhandled
    }
    /// A player reels in a catch (`at`: where the bobber floats). Cancel for an empty hook,
    /// or put something else on it.
    fn on_fish(&mut self, player: Player, at: Location, item: ItemStack) -> FishOutcome {
        FishOutcome::Unhandled
    }
    /// A player's bobber starts to wait for a fish, which comes near in about `ticks`.
    /// Answer with fewer for faster fishing.
    fn on_fish_wait(&mut self, player: Player, at: Location, ticks: u32) -> FishWaitOutcome {
        FishWaitOutcome::Unhandled
    }
    /// A block that goes drops this, broken by `player` or by nobody. A block that a player breaks
    /// in survival mode is told even when it drops nothing. Cancel for nothing at all, or answer
    /// with what drops instead ([`Drops`]).
    fn on_block_drops(&mut self, player: Option<Player>, pos: BlockPos, block: String, drops: Drops) -> DropsOutcome {
        DropsOutcome::Unhandled
    }
    /// A mob dies and drops this, its experience too.
    fn on_entity_drops(&mut self, entity: Entity, killer: Option<i32>, drops: Drops) -> DropsOutcome {
        DropsOutcome::Unhandled
    }
    /// A player dies and leaves this behind. Cancel, and they keep it all; or move what they shall
    /// keep from `items` to `keep` and answer [`PlayerDropsOutcome::Change`]
    /// ([`PlayerDrops::keep_if`]). Comes before [`Plugin::on_death`].
    fn on_player_drops(&mut self, player: Player, drops: PlayerDrops) -> PlayerDropsOutcome {
        PlayerDropsOutcome::Unhandled
    }
    /// A player or mob is about to die. Save them ([`DyingOutcome::Save`], with so many half hearts):
    /// nobody dies, and no death screen comes up. `totem` is the totem of undying in their hand, if it
    /// would save them; with [`DyingOutcome::Die`] it does not.
    ///
    /// ```no_run
    /// # use flint_plugin::prelude::*;
    /// # struct P;
    /// # impl P {
    /// fn on_dying(&mut self, entity: Entity, _: String, _: Option<i32>, _: Option<ItemStack>) -> DyingOutcome {
    ///     if entity.kind != "minecraft:player" {
    ///         return DyingOutcome::Allow;
    ///     }
    ///     server::send_title(entity.id, "Knocked out", "", 10, 40, 10);
    ///     DyingOutcome::Save(entity.max_health)
    /// }
    /// # }
    /// ```
    fn on_dying(&mut self, entity: Entity, cause: String, attacker: Option<i32>, totem: Option<ItemStack>) -> DyingOutcome {
        DyingOutcome::Unhandled
    }
    /// A player died.
    fn on_death(&mut self, player: Player, message: String) {
        unheard()
    }
    /// A player respawned.
    fn on_respawn(&mut self, player: Player) {
        unheard()
    }
    /// A mob or other entity is entering the world (cancellable: it never appears).
    fn on_entity_spawn(&mut self, entity: Entity) -> Outcome {
        Outcome::Unhandled
    }
    /// A mob is about to take damage from anything, falls, fire and drowning included
    /// (cancellable, and the amount can be changed). Players have [`Plugin::on_damage`].
    fn on_entity_damage(&mut self, entity: Entity, amount: f32, cause: String, attacker: Option<i32>) -> DamageOutcome {
        DamageOutcome::Unhandled
    }
    /// A mob died. Players have [`Plugin::on_death`].
    fn on_entity_death(&mut self, entity: Entity, killer: Option<i32>) {
        unheard()
    }
    /// A player tamed an animal.
    fn on_tame(&mut self, player: Player, entity: Entity) {
        unheard()
    }
    /// A mob is about to turn into another: `into` is `minecraft:drowned`, `minecraft:villager`,
    /// `minecraft:witch`... Can be cancelled: it stays what it is, and is asked about again five
    /// seconds later at the soonest.
    fn on_transform(&mut self, mob: Entity, into: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A dropped item is about to vanish after five minutes. Can be cancelled: it stays for
    /// another five.
    fn on_item_despawn(&mut self, item: Entity) -> Outcome {
        Outcome::Unhandled
    }
    /// Two animals had a young one (or laid eggs: no `child`).
    fn on_breed(&mut self, player: Option<Player>, parent: Entity, other: Entity, child: Option<Entity>) {
        unheard()
    }
    /// Someone is about to get on something (cancellable).
    fn on_mount(&mut self, rider: Entity, vehicle: Entity) -> Outcome {
        Outcome::Unhandled
    }
    /// Someone got off what they sat on (none: that is gone).
    fn on_dismount(&mut self, rider: Entity, vehicle: Option<Entity>) {
        unheard()
    }
    /// A mob goes after someone (cancellable: it leaves them alone for five seconds).
    fn on_target(&mut self, mob: Entity, target: Entity) -> Outcome {
        Outcome::Unhandled
    }
    /// Somebody, a player or a mob, shot or threw a projectile, which is on its way
    /// (cancellable: it is gone).
    fn on_launch(&mut self, projectile: Entity, shooter: Entity) -> Outcome {
        Outcome::Unhandled
    }
    /// A projectile hit a block or an entity (`shooter`: who shot or threw it). Cancellable: it
    /// flies on through the entity, or the block does nothing (a target gives no signal, a pot
    /// does not break) but still stops it. (Moving structures: [`Plugin::on_structure_shot`].)
    fn on_projectile_hit(&mut self, projectile: Entity, shooter: Option<i32>, hit: ProjectileHit) -> Outcome {
        Outcome::Unhandled
    }
    /// A player (a `minecraft:player` entity with their player id) or another entity is
    /// about to go through a portal to `to` (cancellable: they stay).
    fn on_portal(&mut self, entity: Entity, to: Dimension) -> Outcome {
        Outcome::Unhandled
    }
    /// Something is about to explode: allow it, cancel it, or keep it from breaking blocks.
    fn on_explode(&mut self, at: Location, power: f32, source: Option<Entity>) -> ExplodeOutcome {
        ExplodeOutcome::Unhandled
    }
    /// Somebody is about to press a pressure plate, vanilla's or a plugin's own (a player comes as
    /// a `minecraft:player` entity with their player id). Cancellable: it stays up, and asks
    /// about the same one again after a second.
    fn on_plate_press(&mut self, pos: BlockPos, block: String, by: Entity) -> Outcome {
        Outcome::Unhandled
    }
    /// Somebody or something is in the plugin liquid `fluid` ([`CustomBlock::fluid`]): told within
    /// half a second of getting in, and every half second while they stay. `pos` is the block of it
    /// they stand in, `eyes` whether they are in over their head. A player comes as a
    /// `minecraft:player` entity with their player id.
    ///
    /// ```ignore
    /// fn on_fluid_touch(&mut self, entity: Entity, _pos: BlockPos, fluid: String, _eyes: bool) {
    ///     if fluid == "vats:acid" {
    ///         entity.damage(2.0);
    ///     }
    /// }
    /// ```
    fn on_fluid_touch(&mut self, entity: Entity, pos: BlockPos, fluid: String, eyes: bool) {
        unheard()
    }
    /// Somebody was banned, or their ban was `lifted`: by a command, a plugin or a tool that manages
    /// the server.
    fn on_ban(&mut self, ban: Ban, lifted: bool) {
        unheard()
    }
    /// Somebody was put on the allow list (whitelist), or taken off it.
    fn on_allow(&mut self, who: KnownPlayer, allowed: bool) {
        unheard()
    }
    /// Somebody is an operator of another level now; with level 0 they are none any more. `was` is the
    /// level they had, 0 for none.
    fn on_operator(&mut self, who: Operator, was: u8) {
        unheard()
    }
    /// A mob or a person is where they were sent ([`Entity::walk_to`]), or at a place of their
    /// rounds ([`PatrolTask`]). `there` is false when they gave up on the way.
    fn on_arrive(&mut self, mob: Entity, place: Vec3, there: bool) {
        unheard()
    }
    /// A bell is about to ring (cancellable). `by` clicked on it or shot at it, or is a villager who
    /// warns of a raid; None: redstone.
    fn on_bell(&mut self, bell: BlockPos, by: Option<Entity>) -> Outcome {
        Outcome::Unhandled
    }
    /// A note block is about to play (cancellable): `note` is 0 to 24, half a tone each, `instrument`
    /// what the block says (`harp`, `bass`, `bell`...). No `player`: redstone.
    fn on_note(&mut self, block: BlockPos, instrument: String, note: u32, player: Option<Player>) -> Outcome {
        Outcome::Unhandled
    }
    /// A portal is about to be made (cancellable): `blocks` are all that change for it, frame and
    /// empty room included, where it will be. [`server::get_origin`] says who lit it or is on the
    /// way.
    fn on_portal_open(&mut self, way: PortalWay, blocks: Vec<BlockPos>) -> Outcome {
        Outcome::Unhandled
    }
    /// A blast or a mace's smash is about to push somebody or something (cancellable), hurt or not:
    /// `push` is what is added to their speed. [`server::get_origin`] says who is behind it.
    fn on_push(&mut self, entity: Entity, push: Vec3, blast: Location) -> Outcome {
        Outcome::Unhandled
    }
    /// A blow or a shot is about to throw a player or mob back: `push` is what is added to their speed,
    /// sprinting, Knockback and Punch included. Can be cancelled or changed
    /// ([`KnockbackOutcome::Change`]).
    fn on_knockback(&mut self, entity: Entity, push: Vec3, cause: KnockbackCause, by: Option<i32>) -> KnockbackOutcome {
        KnockbackOutcome::Unhandled
    }
    /// A player or mob that did not burn is about to, for so many ticks (cancellable, or shorter or
    /// longer with [`AmountOutcome::Change`]).
    fn on_ignite(&mut self, entity: Entity, ticks: u32, cause: FireCause, by: Option<i32>) -> AmountOutcome {
        AmountOutcome::Unhandled
    }
    /// A player is about to put something on a lead (`to` is that player), to tie what they lead to
    /// a fence or another mob, or to take the lead off (None), with shears too (cancellable).
    fn on_lead(&mut self, player: Player, entity: Entity, to: Option<LeadEnd>) -> Outcome {
        Outcome::Unhandled
    }
    /// Lightning is about to strike (cancellable: no bolt, no fire). `by` is whose trident called it.
    fn on_lightning(&mut self, at: Location, cause: BoltCause, by: Option<Entity>) -> Outcome {
        Outcome::Unhandled
    }
    /// A raid begins, sends a wave or ends. That it starts can be cancelled; `player` is whose omen
    /// brings it.
    fn on_raid(&mut self, raid: Raid, step: RaidStep, player: Option<Player>) -> Outcome {
        Outcome::Unhandled
    }
    /// The server's anti-cheat finds something wrong with a player, maybe many times a second: `times`
    /// is how often within a minute, `prevents` whether it is kept from happening. The answer may be
    /// another than the owner's rules have it (`Allow`): `LetThrough` or `Cancel`.
    fn on_suspicion(&mut self, player: Player, what: Suspicion, details: String, times: u32, prevents: bool) -> SuspicionOutcome {
        SuspicionOutcome::Unhandled
    }
    /// The weather is about to turn (cancellable).
    fn on_weather_change(&mut self, weather: Weather) -> Outcome {
        Outcome::Unhandled
    }
    /// A block is about to change without a player placing or breaking it (cancellable
    /// unless the cause is a piston or `Other`). Called very often in busy worlds.
    fn on_block_change(&mut self, pos: BlockPos, old: String, new: String, cause: BlockCause) -> Outcome {
        Outcome::Unhandled
    }
    /// A piston is about to push (`extending`) or pull back `blocks` (cancellable:
    /// nothing moves).
    fn on_piston(&mut self, pos: BlockPos, direction: Direction, extending: bool, blocks: Vec<BlockPos>) -> Outcome {
        Outcome::Unhandled
    }
    /// A sapling, a mushroom or a fungus at `pos` is about to turn into a tree of these `blocks`
    /// (cancellable: it stays as it is). `player` used bone meal on it.
    fn on_tree_grow(&mut self, player: Option<Player>, pos: BlockPos, block: String, blocks: Vec<BlockPos>) -> Outcome {
        Outcome::Unhandled
    }
    /// A dispenser or dropper is about to fire `item` (cancellable: it stays inside).
    fn on_dispense(&mut self, pos: BlockPos, item: ItemStack) -> Outcome {
        Outcome::Unhandled
    }
    /// A chunk came into play near a player (`new`: just generated).
    fn on_chunk_load(&mut self, chunk: ChunkPos, new: bool) {
        unheard()
    }
    /// A chunk left play: no player is near it any more.
    fn on_chunk_unload(&mut self, chunk: ChunkPos) {
        unheard()
    }
    /// The redstone signal one of this server's plugin blocks (`block`, its id and state)
    /// receives changed from `was` to `power` (0 to 15). Heard when something next to it
    /// changes, as vanilla's blocks hear it.
    fn on_redstone(&mut self, pos: BlockPos, block: String, power: u8, was: u8) {
        unheard()
    }
    /// The items in one of this server's plugin blocks (`block`, its id and state) changed: a
    /// hopper, a player or a command put something in or took something out. Told once a tick
    /// for each block; [`server::container`] says what it holds now. What plugins change
    /// themselves is not told. It also comes when a block with items in it comes into play
    /// with its chunk (after a restart too), so that a machine can go on with its work.
    fn on_contents_change(&mut self, pos: BlockPos, block: String) {
        unheard()
    }
    /// A moving structure got to where [`server::move_structure`] sent it: the moment to put
    /// it down ([`server::land_structure`]). It comes after a restart on the way too.
    fn on_structure_arrive(&mut self, id: i32) {
        unheard()
    }
    /// A player clicked on a block of a moving structure, one of those that
    /// [`server::set_structure_clicks`] made to take clicks. Every plugin hears of every
    /// structure's: `click.target.pos.structure` says which one it is.
    fn on_structure_click(&mut self, player: Player, click: StructureClick) {
        unheard()
    }
    /// Something shot or thrown hit a block of a solid moving structure
    /// ([`server::set_structure_solid`]; cancellable: it flies on through that structure).
    /// `shooter`: who shot or threw it. An arrow sticks in the structure and goes along.
    fn on_structure_shot(&mut self, projectile: Entity, shooter: Option<i32>, hit: StructureHit) -> Outcome {
        Outcome::Unhandled
    }
    /// Chunks this plugin asked for with [`server::hold_chunks`] are all there (the same list
    /// comes back), with the creatures in them: now blocks can be read and changed there.
    fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) {
        unheard()
    }
    /// Land this plugin wanted back as it was ([`server::renew_land`], which gave the number) is
    /// there, and so many of its blocks changed; or it is not, and why.
    fn on_land_renewed(&mut self, number: u32, changed: Result<u32, String>) {
        unheard()
    }
    /// Blocks this plugin follows ([`server::follow_blocks`]) came, went or turned, or the land
    /// they are in came into play or left it: before the timers of the next tick, as things are then.
    fn on_followed_blocks(&mut self, blocks: Vec<FollowedBlock>) {
        unheard()
    }
    /// The owner changed settings of this plugin while it runs, in the game or in the file: the
    /// names of those that are not what they were. For a plugin that did something with them when
    /// it started; whoever asks [`settings`] each time needs none of this.
    fn on_settings_change(&mut self, settings: Vec<String>) {
        unheard()
    }
    /// A task from [`server::schedule`] is due.
    fn on_timer(&mut self, task: u32) {
        unheard()
    }
    /// Another plugin published a message with [`server::publish`].
    fn on_message(&mut self, from: String, topic: String, payload: String) {
        unheard()
    }
    /// Another plugin stopped while this one goes on: let go of what it told this one. If it
    /// [`PluginEnd::Restarts`], this comes before it does. (A plugin that needs the other one is
    /// stopped and started with it, and hears this of it only when it [`PluginEnd::Failed`].)
    fn on_plugin_stop(&mut self, id: String, why: PluginEnd) {
        unheard()
    }
    /// A mod in a Java player's game says something on a channel this plugin opened
    /// (`server::open_mod_channel`). It is whatever that game sent, so check it.
    fn on_mod_message(&mut self, player: Player, channel: String, data: Vec<u8>) {
        unheard()
    }
    /// Another plugin asks this one something with [`server::ask`] and waits for the answer:
    /// `Ok("25".into()).into()`, `Err("too poor".into()).into()`, or [`Reply::Pass`] when it is
    /// not a question for this plugin.
    fn on_ask(&mut self, from: String, question: String, details: String) -> Reply {
        Reply::Unhandled
    }
    /// What to put into a text for one of this plugin's words ([`words::register`]): `word` is its
    /// name, `detail` what stood behind a colon (`{bank.richest:3}`; mostly empty), `about` the
    /// player the text is about, if any. None: there is nothing to say. Somebody waits for the
    /// answer, so be quick.
    fn on_word(&mut self, word: String, detail: String, about: Option<Player>) -> Option<String> {
        None
    }
    /// A player answered a form this plugin showed them: `form` is the number
    /// [`Player::show_form`] returned.
    fn on_form_response(&mut self, player: Player, form: u32, response: FormResponse) {
        unheard()
    }
    /// A player picked something of this plugin's in the server's menu: `entry` is the
    /// [`MenuEntry`]'s id.
    fn on_menu_entry(&mut self, player: Player, entry: String) {
        unheard()
    }
    /// A player clicked a slot of an item menu this plugin showed them: `menu` is the
    /// number [`Player::show_menu`] returned, `slot` counts from 0 at the top left.
    /// Nothing moves by itself: what a click does is up to the plugin.
    fn on_menu_click(&mut self, player: Player, menu: u32, slot: u32, click: MenuClick) {
        unheard()
    }
    /// A player is about to take what is in a [`ItemMenu::take_only`] slot of a menu this
    /// plugin showed them: the moment to use up what it costs. `Cancel` keeps it from them.
    fn on_menu_take(&mut self, player: Player, menu: u32, slot: u32, item: ItemStack) -> Outcome {
        Outcome::Unhandled
    }
    /// A player changed what is in these open slots of a menu this plugin showed them
    /// ([`Player::menu_items`] says what is there now).
    fn on_menu_change(&mut self, player: Player, menu: u32, slots: Vec<u32>) {
        unheard()
    }
    /// An item menu this plugin showed is gone from the player's screen. `items` is what its
    /// open slots held: the plugin's now if the menu said [`ItemMenu::hand_over`].
    fn on_menu_close(&mut self, player: Player, menu: u32, items: Vec<MenuItem>) {
        unheard()
    }
    /// A web request sent with [`HttpRequest::send`] is over: `request` is the number
    /// `send` returned. An answer with an error status (404, 500) is still `Ok`; `Err`
    /// says why there is no answer at all.
    fn on_http_response(&mut self, request: u32, response: Result<HttpResponse, String>) {
        unheard()
    }
    /// News from a [`WebSocket`] this plugin opened: it is open, a message came, or it is over
    /// (also if it never came about). One that broke off is not opened again by itself.
    fn on_socket(&mut self, socket: WebSocket, event: SocketEvent) {
        unheard()
    }
    /// News from a [`TcpLine`]: one this plugin opened, or one that somebody opened to a port it
    /// listens on ([`tcp::listen`]).
    fn on_tcp(&mut self, line: TcpLine, event: TcpEvent) {
        unheard()
    }
    /// A player took offer number `offer` (from 0) of the trade screen this plugin opened with
    /// [`Player::open_trades`]; `menu` is the number that call returned. They have paid and have
    /// what they bought.
    fn on_offer_taken(&mut self, player: Player, menu: u32, offer: u32) {
        unheard()
    }
    /// A skin this plugin gave a player with [`Player::set_skin`] is on them now, or cannot be had:
    /// `problem` says why, and they look as before.
    fn on_skin(&mut self, player: Player, skin: NpcSkin, problem: Option<String>) {
        unheard()
    }
    /// The nearest structure or biome this plugin looked for ([`BlockPos::find_structure`],
    /// [`BlockPos::find_biome`]): `request` is the number that call returned. None: there is no
    /// such place near enough.
    fn on_place_found(&mut self, request: u32, found: Option<FoundPlace>) {
        unheard()
    }

    /// Do a piece of work that `server::start_job` was called for, on another core of the machine
    /// while the game goes on. This runs in a fresh copy of the plugin made for this job alone, so
    /// there is no `self` and nothing in a `static`: `input` has to say all it needs to know. It
    /// can read the world (`server::read_chunk`), the database, the plugin's folder and what is
    /// known of items and recipes, but there are no players and nothing can be changed.
    fn run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String>
    where
        Self: Sized,
    {
        Err(format!("the plugin has no job \"{name}\""))
    }
    /// A job is over: what it came to (`job` is the number `server::start_job` returned), or why it
    /// failed.
    fn on_job_done(&mut self, job: u32, name: String, end: Result<Vec<u8>, String>) {
        unheard()
    }
    /// Make a chunk of a world whose land is the plugin's own ([`NewWorld::own`]): put blocks into
    /// `chunk`, which says where it is. It runs in one of several copies of the plugin on other
    /// cores, so there is no `self`, and the game is not there. A chunk has to be the same whenever
    /// it is made and whatever was made before it; what is worked out for all of them (a [`Noise`],
    /// a file that was read) may be kept in a `static` or a `thread_local!`.
    ///
    /// It has ten seconds, and should take a few milliseconds: players walk into new land.
    fn make_chunk(chunk: &mut LandChunk) -> Result<(), String>
    where
        Self: Sized,
    {
        chunk.nobody = true;
        Ok(())
    }
    /// A job says how far it is (`server::job_progress`).
    fn on_job_progress(&mut self, job: u32, name: String, data: Vec<u8>) {
        unheard()
    }
}

impl Form {
    /// A text with buttons under it; add them with [`Form::button`]. The answer is
    /// [`FormResponse::Button`] with the button's place, counted from 0.
    pub fn menu(title: &str, body: &str) -> Form {
        Form::Buttons(ButtonForm { title: title.to_string(), body: body.to_string(), buttons: Vec::new(), pictures: Vec::new(), drawn: None })
    }
    /// A question with two answers. The answer is [`FormResponse::Confirmed`].
    pub fn confirm(title: &str, body: &str, yes: &str, no: &str) -> Form {
        Form::Confirm(ConfirmForm { title: title.to_string(), body: body.to_string(), yes: yes.to_string(), no: no.to_string() })
    }
    /// Fields to fill in, added with [`Form::text`], [`Form::toggle`], [`Form::dropdown`],
    /// [`Form::slider`] and [`Form::label`]. The answer is [`FormResponse::Values`], one
    /// value for each field in the order they were added. The button that sends them
    /// reads "Submit" unless [`Form::submit`] names it.
    pub fn input(title: &str) -> Form {
        Form::Input(InputForm { title: title.to_string(), fields: Vec::new(), submit: "Submit".to_string() })
    }
    /// Add a button (to a [`Form::menu`]). A second line of `text`, if it has one, says what the
    /// button is for: Java shows it when the button is pointed at, Bedrock below the first.
    pub fn button(mut self, text: &str) -> Form {
        if let Form::Buttons(b) = &mut self {
            b.buttons.push(text.to_string());
        }
        self
    }
    /// Java players with the server's pack see this in place of a [`Form::menu`]'s text and
    /// buttons; its pieces press them ([`DrawnPiece::presses`]).
    pub fn drawn(mut self, drawn: DrawnText) -> Form {
        if let Form::Buttons(b) = &mut self {
            b.drawn = Some(drawn);
        }
        self
    }
    fn picture(mut self, p: ButtonPicture) -> Form {
        if let Form::Buttons(b) = &mut self {
            if let Some(last) = b.buttons.len().checked_sub(1) {
                b.pictures.resize(last, None);
                b.pictures.push(Some(p));
            }
        }
        self
    }
    /// The button added last shows this item beside its words: one of the game's
    /// (`minecraft:diamond`) or a plugin's (`gems:ruby`), blocks among them.
    pub fn with_item(self, id: &str) -> Form {
        self.picture(ButtonPicture::Item(id.to_string()))
    }
    /// The button added last shows this icon of a plugin's (`gems:coin`, see
    /// [`Content::icon`]) beside its words.
    pub fn with_icon(self, id: &str) -> Form {
        self.picture(ButtonPicture::Icon(id.to_string()))
    }
    fn field(mut self, f: FormField) -> Form {
        if let Form::Input(i) = &mut self {
            i.fields.push(f);
        }
        self
    }
    /// Add a line of text (to a [`Form::input`]).
    pub fn label(self, text: &str) -> Form {
        self.field(FormField::Label(text.to_string()))
    }
    /// Add a line to type into, up to 64 characters, starting out with `initial`.
    pub fn text(self, label: &str, placeholder: &str, initial: &str) -> Form {
        self.field(FormField::Text(TextField { label: label.to_string(), placeholder: placeholder.to_string(), initial: initial.to_string(), max_length: 64 }))
    }
    /// The same with room for a sentence or two: up to 256 characters.
    pub fn long_text(self, label: &str, placeholder: &str, initial: &str) -> Form {
        self.field(FormField::Text(TextField { label: label.to_string(), placeholder: placeholder.to_string(), initial: initial.to_string(), max_length: 256 }))
    }
    /// Add a switch.
    pub fn toggle(self, label: &str, initial: bool) -> Form {
        self.field(FormField::Toggle(ToggleField { label: label.to_string(), initial }))
    }
    /// Add a choice of one among `options`; `initial` is the place of the one chosen
    /// at first, counted from 0.
    pub fn dropdown(self, label: &str, options: &[&str], initial: u32) -> Form {
        self.field(FormField::Dropdown(DropdownField { label: label.to_string(), options: options.iter().map(|o| o.to_string()).collect(), initial }))
    }
    /// Add a number between `min` and `max` in steps of `step`.
    pub fn slider(self, label: &str, min: f32, max: f32, step: f32, initial: f32) -> Form {
        self.field(FormField::Slider(SliderField { label: label.to_string(), min, max, step, initial }))
    }
    /// Name the button that sends an input form.
    pub fn submit(mut self, text: &str) -> Form {
        if let Form::Input(i) = &mut self {
            i.submit = text.to_string();
        }
        self
    }
}

impl MenuEntry {
    /// Something for the server's menu (`server::set_menu_entry`), which players open with `/menu`,
    /// from Java's pause screen or from Bedrock's settings. `id` is the plugin's own name for it
    /// (a-z, 0-9, `_`, `-`, `.`), `title` what its button says, or the key of one of the plugin's
    /// texts ([`Content::language`]). Who picks it comes to [`Plugin::on_menu_entry`].
    pub fn new(id: &str, title: &str) -> MenuEntry {
        MenuEntry { id: id.to_string(), title: title.to_string(), about: String::new(), picture: None, permission: None }
    }
    /// A line on what it is for, or the key of one.
    pub fn about(mut self, line: &str) -> MenuEntry {
        self.about = line.to_string();
        self
    }
    /// Show an item beside its title, the game's or a plugin's.
    pub fn with_item(mut self, id: &str) -> MenuEntry {
        self.picture = Some(ButtonPicture::Item(id.to_string()));
        self
    }
    /// Show an icon of a plugin's beside its title ([`Content::icon`]).
    pub fn with_icon(mut self, id: &str) -> MenuEntry {
        self.picture = Some(ButtonPicture::Icon(id.to_string()));
        self
    }
    /// Only players with this permission of the plugin's find it.
    pub fn permission(mut self, node: &str) -> MenuEntry {
        self.permission = Some(node.to_string());
        self
    }
}

impl ItemMenu {
    /// A screen like a chest's with `rows` rows (1 to 6) of nine slots. Fill it with
    /// [`ItemMenu::item`] and show it with [`Player::show_menu`]. Players cannot take
    /// what it shows; their clicks come to [`Plugin::on_menu_click`]. Slots they can put
    /// things into are made with [`ItemMenu::open`].
    pub fn new(title: &str, rows: u8) -> ItemMenu {
        ItemMenu { title: title.to_string(), rows, items: Vec::new(), open: Vec::new(), keeping: MenuKeeping::GiveBack, pictures: Vec::new() }
    }
    /// Put an item in a slot, counted from 0 at the top left, nine to a row.
    pub fn item(mut self, slot: u32, item: ItemStack) -> ItemMenu {
        self.items.push(MenuItem { slot, item });
        self
    }
    /// Let players put items into these slots and take them out again, as in a chest. What
    /// is in there when the menu closes goes back to the player, unless
    /// [`hand_over`](ItemMenu::hand_over) or [`stash`](ItemMenu::stash) says otherwise.
    pub fn open(self, slots: impl IntoIterator<Item = u32>) -> ItemMenu {
        self.open_for(slots, &[], 0)
    }
    /// The same for certain items: ids (`minecraft:emerald`, a plugin's `gems:ruby`) or item
    /// tags (`#minecraft:swords`), and at most so many in a slot (0: a whole stack).
    pub fn open_for(mut self, slots: impl IntoIterator<Item = u32>, only: &[&str], most: u8) -> ItemMenu {
        let only: Vec<String> = only.iter().map(|o| o.to_string()).collect();
        self.open.extend(slots.into_iter().map(|slot| OpenSlot { slot, what: SlotUse::PutAndTake, only: only.clone(), most }));
        self
    }
    /// Let players take what is in these slots, a whole stack at a time, but put nothing in:
    /// the result of a workbench, a reward. [`Plugin::on_menu_take`] is asked first.
    pub fn take_only(mut self, slots: impl IntoIterator<Item = u32>) -> ItemMenu {
        self.open.extend(slots.into_iter().map(|slot| OpenSlot { slot, what: SlotUse::Take, only: Vec::new(), most: 0 }));
        self
    }
    /// What is in the open slots when the menu closes is the plugin's: it comes with
    /// [`Plugin::on_menu_close`], and the player has it no more.
    pub fn hand_over(mut self) -> ItemMenu {
        self.keeping = MenuKeeping::HandOver;
        self
    }
    /// The open slots show the slots of the same numbers of a [`stash`]: what players put
    /// there stays there, and everybody who looks at it sees the same.
    pub fn stash(mut self, name: &str) -> ItemMenu {
        self.keeping = MenuKeeping::Stash(name.to_string());
        self
    }
    /// Show a picture behind its items, by id: one of the plugin's own ([`MenuPicture`],
    /// `gems:shop`). At most 8, one over the other in the order of their layers.
    pub fn picture(mut self, id: &str) -> ItemMenu {
        self.pictures.push(id.to_string());
        self
    }
    /// Put the same item in every slot that is still empty (a frame of glass panes, say),
    /// except open ones. Do this last.
    pub fn fill(mut self, item: ItemStack) -> ItemMenu {
        for slot in 0..self.rows as u32 * 9 {
            if !self.items.iter().any(|i| i.slot == slot) && !self.open.iter().any(|o| o.slot == slot) {
                self.items.push(MenuItem { slot, item: item.clone() });
            }
        }
        self
    }
}

impl Toast {
    /// A notice that slides in at the top of the screen and leaves by itself. Show it
    /// with [`Player::show_toast`].
    pub fn new(title: &str) -> Toast {
        Toast { title: title.to_string(), message: String::new(), icon: None }
    }
    /// A second line.
    pub fn message(mut self, message: &str) -> Toast {
        self.message = message.to_string();
        self
    }
    /// The item pictured beside the text, by id: `minecraft:emerald`, or an item of a
    /// plugin's own. Java shows it; a Bedrock toast is text only.
    pub fn icon(mut self, item: &str) -> Toast {
        self.icon = Some(item.to_string());
        self
    }
}

impl MessagePart {
    /// A piece of a message: words that are only read, unless [`MessagePart::hover`] and the
    /// others say more. Send several with [`Player::send_parts`].
    pub fn new(text: &str) -> MessagePart {
        MessagePart { text: text.to_string(), hover: None, click: None }
    }
    /// What Java shows while the mouse is on it.
    pub fn hover(mut self, text: &str) -> MessagePart {
        self.hover = Some(text.to_string());
        self
    }
    /// A click on it runs this command as the player who clicks. Bedrock, whose chat cannot
    /// be clicked on, shows the command behind the text.
    pub fn runs(mut self, command: &str) -> MessagePart {
        self.click = Some(Click::RunCommand(command.to_string()));
        self
    }
    /// A click on it puts this into the player's chat line, for them to finish.
    pub fn suggests(mut self, command: &str) -> MessagePart {
        self.click = Some(Click::SuggestCommand(command.to_string()));
        self
    }
    /// A click on it offers to open this page (`https://...`).
    pub fn opens(mut self, url: &str) -> MessagePart {
        self.click = Some(Click::OpenUrl(url.to_string()));
        self
    }
    /// A click on it copies this.
    pub fn copies(mut self, text: &str) -> MessagePart {
        self.click = Some(Click::Copy(text.to_string()));
        self
    }
}

impl TextColour {
    /// The colour of this name, as commands write it (`dark_red`).
    pub fn named(name: &str) -> Option<TextColour> {
        use TextColour::*;
        Some(match name {
            "black" => Black,
            "dark_blue" => DarkBlue,
            "dark_green" => DarkGreen,
            "dark_aqua" => DarkAqua,
            "dark_red" => DarkRed,
            "dark_purple" => DarkPurple,
            "gold" => Gold,
            "gray" => Gray,
            "dark_gray" => DarkGray,
            "blue" => Blue,
            "green" => Green,
            "aqua" => Aqua,
            "red" => Red,
            "light_purple" => LightPurple,
            "yellow" => Yellow,
            "white" => White,
            _ => return None,
        })
    }
}

impl NameTag {
    /// The name as it is; say what is different with the others, and give it to somebody
    /// with [`Player::set_name_tag`].
    pub fn new() -> NameTag {
        NameTag { prefix: String::new(), suffix: String::new(), colour: None, hidden: false }
    }
    /// What stands before the name, with the space between them.
    pub fn prefix(mut self, text: &str) -> NameTag {
        self.prefix = text.to_string();
        self
    }
    /// What stands behind it.
    pub fn suffix(mut self, text: &str) -> NameTag {
        self.suffix = text.to_string();
        self
    }
    /// The colour of the name.
    pub fn colour(mut self, colour: TextColour) -> NameTag {
        self.colour = Some(colour);
        self
    }
    /// Nothing at all above the head.
    pub fn hidden(mut self) -> NameTag {
        self.hidden = true;
        self
    }
}

impl Default for NameTag {
    fn default() -> NameTag {
        NameTag::new()
    }
}

/// A score the game keeps for everybody, as `/scoreboard` has it:
///
/// ```ignore
/// Objective::new("arena.points", "§6Points").show(ScorePlace::Sidebar)?;
/// player.add_score("arena.points", 1)?;
/// ```
impl Objective {
    /// One that only plugins and commands count. (`name` is what commands know it by,
    /// `display` what players see.)
    pub fn new(name: &str, display: &str) -> Objective {
        Objective { name: name.into(), display: display.into(), criteria: "dummy".into(), hearts: false }
    }
    /// One the game counts by itself: `playerKillCount`, `deathCount`, `health`...
    pub fn counting(mut self, criteria: &str) -> Objective {
        self.criteria = criteria.into();
        self
    }
    /// Java: as hearts in the player list.
    pub fn hearts(mut self) -> Objective {
        self.hearts = true;
        self
    }
    /// Make it, or change how the one there is looks.
    pub fn set(&self) -> Result<(), Error> {
        server::set_objective(self)
    }
    /// Make it if need be, and show everybody its scores.
    pub fn show(&self, place: ScorePlace) -> Result<(), Error> {
        self.set()?;
        server::show_objective(place, Some(&self.name))
    }
}

/// A team, as `/team` has it:
///
/// ```ignore
/// Team::new("arena.red", "Red").colour(TextColour::Red).no_friendly_fire().set()?;
/// player.join_team("arena.red")?;
/// ```
impl Team {
    /// A team like a fresh one of `/team add`: `name` is what commands know it by, `display`
    /// what players see.
    pub fn new(name: &str, display: &str) -> Team {
        Team {
            name: name.into(),
            display: display.into(),
            colour: None,
            prefix: String::new(),
            suffix: String::new(),
            friendly_fire: true,
            see_invisible: true,
            name_tags: TeamSide::Everyone,
            death_messages: TeamSide::Everyone,
            pushes: TeamSide::Everyone,
        }
    }
    /// The colour of its players' names and of the glow around them.
    pub fn colour(mut self, colour: TextColour) -> Team {
        self.colour = Some(colour);
        self
    }
    /// What stands before its players' names, with the space between them.
    pub fn prefix(mut self, text: &str) -> Team {
        self.prefix = text.into();
        self
    }
    /// What stands behind them.
    pub fn suffix(mut self, text: &str) -> Team {
        self.suffix = text.into();
        self
    }
    /// Its players cannot hurt each other.
    pub fn no_friendly_fire(mut self) -> Team {
        self.friendly_fire = false;
        self
    }
    /// Who sees the names above its players' heads.
    pub fn name_tags(mut self, seen_by: TeamSide) -> Team {
        self.name_tags = seen_by;
        self
    }
    /// Whom its players push when they walk into them.
    pub fn pushes(mut self, whom: TeamSide) -> Team {
        self.pushes = whom;
        self
    }
    /// Make it, or change the one there is: its members stay.
    pub fn set(&self) -> Result<(), Error> {
        server::set_team(self)
    }
}

impl ServerList {
    /// The entry as the owner set it; say what is different with the others, and show it
    /// with [`server::set_server_list`].
    pub fn new() -> ServerList {
        ServerList { motd: None, online: None, max_players: None, hover: Vec::new(), icon: None }
    }
    /// The text below the server's name, up to two lines (`\n` between them).
    pub fn motd(mut self, text: &str) -> ServerList {
        self.motd = Some(text.to_string());
        self
    }
    /// How many are said to be online.
    pub fn online(mut self, players: u32) -> ServerList {
        self.online = Some(players);
        self
    }
    /// How many are said to have room.
    pub fn max_players(mut self, players: u32) -> ServerList {
        self.max_players = Some(players);
        self
    }
    /// Add a line that Java shows while the mouse is on the number of players.
    pub fn line(mut self, text: &str) -> ServerList {
        self.hover.push(text.to_string());
        self
    }
    /// The picture Java shows beside it: a PNG of 64 by 64 pixels.
    pub fn icon(mut self, png: &[u8]) -> ServerList {
        self.icon = Some(png.to_vec());
        self
    }
}

impl Default for ServerList {
    fn default() -> ServerList {
        ServerList::new()
    }
}

impl Book {
    /// A book to read. Add pages with [`Book::page`] and open it for a player with
    /// [`Player::show_book`].
    pub fn new(title: &str, author: &str) -> Book {
        Book { title: title.to_string(), author: author.to_string(), pages: Vec::new() }
    }
    /// Add a page (up to 100, of at most 1024 characters each; `\n` starts a new line).
    pub fn page(mut self, text: &str) -> Book {
        self.pages.push(text.to_string());
        self
    }
}

impl Disguise {
    /// A creature of the game (`minecraft:fox`) or of a plugin's (`knight`, `hollow:knight`).
    pub fn of(kind: &str) -> Disguise {
        Disguise { kind: kind.to_string(), data: String::new(), skin: None, name: None }
    }
    /// A person with this skin.
    pub fn person(skin: NpcSkin) -> Disguise {
        Disguise { skin: Some(skin), ..Disguise::of("minecraft:mannequin") }
    }
    /// More about it, as `/summon` takes it: `{Color:14b}`.
    pub fn data(mut self, snbt: &str) -> Disguise {
        self.data = snbt.to_string();
        self
    }
    /// The name over their head (without this, their own).
    pub fn name(mut self, name: &str) -> Disguise {
        self.name = Some(name.to_string());
        self
    }
    /// No name over their head.
    pub fn nameless(self) -> Disguise {
        self.name("")
    }
}

impl CameraShot {
    /// The camera is here at once.
    pub fn cut(at: &Location) -> CameraShot {
        CameraShot { at: *at, ticks: 0, ease: Ease::Linear, stay: 0 }
    }
    /// It flies here in so many ticks, slowly at first and at the end.
    pub fn fly(at: &Location, ticks: u32) -> CameraShot {
        CameraShot { at: *at, ticks, ease: Ease::Smooth, stay: 0 }
    }
    /// How the flight gathers speed and slows down.
    pub fn ease(mut self, ease: Ease) -> CameraShot {
        self.ease = ease;
        self
    }
    /// How many ticks it stays before the next shot.
    pub fn stay(mut self, ticks: u32) -> CameraShot {
        self.stay = ticks;
        self
    }
}

impl Mark {
    /// A mark that points to a block.
    pub fn at(pos: BlockPos) -> Mark {
        Mark { at: MarkPlace::Block(pos), color: None, icon: None }
    }
    /// A mark that points to an entity or a player, by id, wherever they go.
    pub fn on(entity: i32) -> Mark {
        Mark { at: MarkPlace::Entity(entity), color: None, icon: None }
    }
    /// Its colour, 0xRRGGBB.
    pub fn color(mut self, rgb: u32) -> Mark {
        self.color = Some(rgb);
        self
    }
    /// A picture of a plugin's own (`gems:coin`, a [`CustomIcon`]) in place of the game's dot.
    pub fn icon(mut self, id: &str) -> Mark {
        self.icon = Some(id.to_string());
        self
    }
}

impl BossBar {
    /// A purple bar, `progress` full (0 to 1).
    pub fn new(title: &str, progress: f32) -> BossBar {
        BossBar { title: title.to_string(), progress, color: BarColor::Purple, style: BarStyle::Solid }
    }
    pub fn color(mut self, color: BarColor) -> BossBar {
        self.color = color;
        self
    }
    pub fn style(mut self, style: BarStyle) -> BossBar {
        self.style = style;
        self
    }
}

/// Whether it is the same player, however they were when each of the two was made: `playing.contains(&player)`.
impl PartialEq for Player {
    fn eq(&self, other: &Player) -> bool {
        self.uuid == other.uuid
    }
}
impl Eq for Player {}
impl std::hash::Hash for Player {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.uuid.hash(state);
    }
}

/// Whether it is the same mob or thing, however it was when each of the two was made.
impl PartialEq for Entity {
    fn eq(&self, other: &Entity) -> bool {
        self.uuid == other.uuid
    }
}
impl Eq for Entity {}
impl std::hash::Hash for Entity {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.uuid.hash(state);
    }
}

impl Player {
    /// Ask the player something: a form on Bedrock, a dialog on Java. The answer comes
    /// to [`Plugin::on_form_response`] with the number this returns.
    pub fn show_form(&self, form: &Form) -> Result<u32, Error> {
        server::show_form(self.id, form)
    }
    /// Close the form this plugin is showing the player.
    pub fn close_form(&self) {
        _ = server::close_form(self.id);
    }
    /// Open the server's menu for them, as `/menu` does ([`MenuEntry`]). False: there is nothing in
    /// it for them.
    pub fn show_server_menu(&self) -> bool {
        server::show_server_menu(self.id)
    }
    /// Show the player an item menu: a chest-like screen of items to click. Clicks come
    /// to [`Plugin::on_menu_click`] with the number this returns.
    pub fn show_menu(&self, menu: &ItemMenu) -> Result<u32, Error> {
        server::show_menu(self.id, menu)
    }
    /// Open a trade screen, as a villager's, with offers of the plugin's own. The game takes the
    /// payment and hands over the item; each time comes to [`Plugin::on_offer_taken`] with the
    /// number this returns, and the end to [`Plugin::on_menu_close`]. [`Player::close_menu`]
    /// closes it.
    pub fn open_trades(&self, title: &str, offers: &[TradeOffer]) -> Result<u32, Error> {
        server::open_trades(self.id, title, offers)
    }
    /// Change the offers of the trade screen this plugin has open for the player.
    pub fn set_trades(&self, offers: &[TradeOffer]) -> Result<(), Error> {
        server::set_trades(self.id, offers)
    }
    /// Change one slot of the menu this plugin is showing the player (`None` empties
    /// it). The menu stays open.
    pub fn set_menu_item(&self, slot: u32, item: Option<&ItemStack>) {
        _ = server::set_menu_item(self.id, slot, item);
    }
    /// Change the title of the menu this plugin is showing the player, and the pictures behind it
    /// (all of them: none for an empty list). It stays the same menu. Java shows it at once, a
    /// Bedrock game closes the screen and opens it anew, which takes about a second.
    pub fn set_menu_title(&self, title: &str, pictures: &[&str]) -> Result<(), Error> {
        let pictures: Vec<String> = pictures.iter().map(|p| p.to_string()).collect();
        server::set_menu_title(self.id, title, &pictures)
    }
    /// What is in the open slots of the menu this plugin is showing the player.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        server::menu_items(self.id)
    }
    /// What is in one open slot of that menu.
    pub fn menu_item(&self, slot: u32) -> Option<ItemStack> {
        self.menu_items().into_iter().find(|i| i.slot == slot).map(|i| i.item)
    }
    /// Close the menu this plugin is showing the player.
    pub fn close_menu(&self) {
        _ = server::close_menu(self.id);
    }
    /// Say something to the mod in their game that listens on this channel
    /// (`server::open_mod_channel` first).
    pub fn send_to_mod(&self, channel: &str, data: &[u8]) -> Result<(), Error> {
        server::send_to_mod(self.id, channel, data)
    }
    /// Whether a mod in their game listens on this channel.
    pub fn has_mod(&self, channel: &str) -> bool {
        server::mod_channels(self.id).iter().any(|c| c == channel)
    }
    /// Whether the player has a permission (see [`permission`]).
    pub fn has_permission(&self, node: &str) -> bool {
        server::has_permission(self.id, node)
    }
    /// What the server's owner says about them under a name such as `prefix`, or else about their
    /// groups (`/perm group vip set prefix "§6[VIP] "`).
    pub fn value(&self, name: &str) -> Option<String> {
        server::value(&self.uuid, name)
    }
    /// Say something about them under a name, or nothing any more.
    pub fn set_value(&self, name: &str, value: Option<&str>) -> Result<(), Error> {
        server::set_value(&self.uuid, name, value)
    }
    /// The groups they are in, the most important one first, `default` last.
    pub fn groups(&self) -> Vec<String> {
        let mut groups = server::member(&self.uuid).groups;
        groups.push("default".into());
        groups
    }
    /// Put them into a group, as its last or (`first`) before their others: whose prefix they have
    /// is decided in that order.
    pub fn join_group(&self, group: &str, first: bool) -> Result<(), Error> {
        let mut member = server::member(&self.uuid);
        member.groups.retain(|g| g != group);
        member.groups.insert(if first { 0 } else { member.groups.len() }, group.into());
        server::set_member(&member)
    }
    /// Put them into a group for a while, a rank for 30 days say. If they are in it for a while
    /// already, this is added to it; one who is in it for good stays so.
    pub fn join_group_for(&self, group: &str, first: bool, time: std::time::Duration) -> Result<(), Error> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let from = match self.group_ends(group) {
            Some(end) => end.max(now),
            None if server::member(&self.uuid).groups.iter().any(|g| g == group) => return Ok(()),
            None => {
                self.join_group(group, first)?;
                now
            }
        };
        server::set_ending(&self.uuid, &Grant::Group(group.into()), Some(from + time.as_secs()))
    }
    /// When they leave a group by themselves, in seconds since 1970. None: they are not in it, or
    /// for good.
    pub fn group_ends(&self, group: &str) -> Option<u64> {
        server::endings(&self.uuid).into_iter().find(|(what, _)| matches!(what, Grant::Group(g) if g == group)).map(|(_, at)| at)
    }
    /// Take them out of a group: whether they were in it.
    pub fn leave_group(&self, group: &str) -> Result<bool, Error> {
        let mut member = server::member(&self.uuid);
        let had = member.groups.len();
        member.groups.retain(|g| g != group);
        if member.groups.len() == had {
            return Ok(false);
        }
        server::set_member(&member).map(|()| true)
    }
    /// Show the player a toast: a notice at the top of the screen that leaves by itself.
    pub fn show_toast(&self, toast: &Toast) -> Result<(), Error> {
        server::show_toast(self.id, toast)
    }
    /// Open a book on the player's screen, with pages to turn. They are given nothing.
    pub fn show_book(&self, book: &Book) -> Result<(), Error> {
        server::show_book(self.id, book)
    }
    /// Show a boss bar, or change the one shown under this `id` (the plugin's own name
    /// for the bar).
    pub fn set_boss_bar(&self, id: &str, bar: &BossBar) {
        _ = server::set_boss_bar(self.id, id, bar);
    }
    pub fn remove_boss_bar(&self, id: &str) {
        _ = server::remove_boss_bar(self.id, id);
    }
    /// Put a mark on their locator bar, which points the way to a place or somebody, or change
    /// the one of this `name` (the plugin's own name for it).
    pub fn set_mark(&self, name: &str, mark: &Mark) -> Result<(), Error> {
        server::set_mark(self.id, name, mark)
    }
    pub fn remove_mark(&self, name: &str) {
        _ = server::remove_mark(self.id, name);
    }
    /// Show them the world through a camera that goes from shot to shot, until
    /// [`Player::release_camera`]. Their body stays where it is and does nothing meanwhile.
    pub fn move_camera(&self, shots: &[CameraShot]) -> Result<(), Error> {
        server::move_camera(self.id, shots)
    }
    /// Give them their own eyes back.
    pub fn release_camera(&self) {
        _ = server::release_camera(self.id);
    }
    /// Where their camera is, while a plugin has it.
    pub fn camera(&self) -> Option<Location> {
        server::camera(self.id)
    }
    /// Cover their screen with a colour (0xRRGGBB): ticks until it is all there, ticks it stays,
    /// ticks until it is gone. False when their game draws none.
    pub fn fade_screen(&self, color: u32, fade_in: u32, stay: u32, fade_out: u32) -> bool {
        server::fade_screen(self.id, color, fade_in, stay, fade_out)
    }
    /// Let their view shake for some ticks: `strength` up to 4 (0.5 trembles). 0 ticks: it is still
    /// again. Java's game knows no such thing: there it jerks as from blows.
    pub fn shake_camera(&self, strength: f32, ticks: u32) {
        _ = server::shake_camera(self.id, strength, ticks);
    }
    /// Bring what they see nearer: 2.0 twice as near, up to 10.0 (on Bedrock about 2.0 is the most);
    /// 1.0 as ever. `ticks`: how long the view takes to get there on Bedrock.
    pub fn set_zoom(&self, times: f32, ticks: u32) {
        _ = server::set_zoom(self.id, times, ticks);
    }
    /// How much nearer a spyglass brings things for them, 1.0 to 10.0; none: as the game has it (10.0).
    /// Java only.
    pub fn set_spyglass(&self, times: Option<f32>) {
        _ = server::set_spyglass(self.id, times);
    }
    /// Show them something of the game's own over everything else, for a moment: the ghost of an
    /// elder guardian, a totem of undying. It does nothing to them.
    pub fn show_screen_effect(&self, what: ScreenEffect) {
        _ = server::show_screen_effect(self.id, what);
    }
    /// Show a title and up to 15 lines at the right edge of the screen.
    pub fn set_sidebar(&self, title: &str, lines: &[&str]) {
        _ = server::set_sidebar(self.id, title, &lines.iter().map(|l| l.to_string()).collect::<Vec<_>>());
    }
    pub fn clear_sidebar(&self) {
        _ = server::clear_sidebar(self.id);
    }
    /// Text above and below the player list (Java only).
    pub fn set_tab_list(&self, header: &str, footer: &str) {
        _ = server::set_tab_list(self.id, header, footer);
    }
    /// The name the player list shows for them; none: their own.
    pub fn set_list_name(&self, name: Option<&str>) {
        _ = server::set_list_name(self.id, name);
    }
    /// Where they stand in Java's player list: higher numbers come first (0 at first).
    pub fn set_list_order(&self, order: i32) {
        _ = server::set_list_order(self.id, order);
    }
    /// How the name above their head looks to everyone else; none: as it was.
    pub fn set_name_tag(&self, tag: Option<&NameTag>) -> Result<(), Error> {
        server::set_name_tag(self.id, tag)
    }
    /// The name tag a plugin gave them.
    pub fn name_tag(&self) -> Option<NameTag> {
        server::name_tag(self.id)
    }
    /// Their score in an objective ([`Objective`]).
    pub fn score(&self, objective: &str) -> Option<i32> {
        server::score(&self.name, objective)
    }
    pub fn set_score(&self, objective: &str, value: i32) -> Result<(), Error> {
        server::set_score(&self.name, objective, value)
    }
    /// Add to their score (from 0 if they have none): what it is then.
    pub fn add_score(&self, objective: &str, by: i32) -> Result<i32, Error> {
        server::add_score(&self.name, objective, by)
    }
    /// Give them one of the game's own tags (`@a[tag=red]`). Whether they did not have it yet.
    pub fn add_tag(&self, tag: &str) -> Result<bool, Error> {
        server::add_entity_tag(self.id, tag)
    }
    /// Whether they had it.
    pub fn remove_tag(&self, tag: &str) -> bool {
        server::remove_entity_tag(self.id, tag)
    }
    pub fn has_tag(&self, tag: &str) -> bool {
        server::has_entity_tag(self.id, tag)
    }
    /// All of the game's tags they have.
    pub fn tags(&self) -> Vec<String> {
        server::entity_tags(self.id)
    }
    /// Put them on a team ([`Team`]), off the one they were on.
    pub fn join_team(&self, team: &str) -> Result<(), Error> {
        server::join_team(&self.name, team)
    }
    pub fn leave_team(&self) -> bool {
        server::leave_team(&self.name)
    }
    /// The team they are on.
    pub fn team(&self) -> Option<String> {
        server::team_of(&self.name)
    }
    /// Let them fly in any game mode, or take it back.
    pub fn allow_flight(&self, allowed: bool) {
        let now = self.flight();
        _ = server::set_flight(self.id, Flight { allowed, ..now });
    }
    /// Set how they may fly, whether they fly now, and how fast.
    pub fn set_flight(&self, flight: Flight) {
        _ = server::set_flight(self.id, flight);
    }
    pub fn flight(&self) -> Flight {
        server::get_flight(self.id).unwrap_or(Flight { allowed: false, flying: false, speed: 1.0 })
    }
    /// Hold them where they stand (`true`), or let them go again. Their walking keys and the
    /// jump key do nothing meanwhile, but [`server::held_keys`] still tells which they hold: for
    /// working a control, watching a scene, waiting for a start.
    pub fn hold_still(&self, still: bool) {
        _ = server::hold_still(self.id, still);
    }
    /// Have them lie down or crawl where they are, or (`None`) get up again. They get up by
    /// sneaking, too, which [`Plugin::on_get_up`] tells of. See [`server::set_pose`].
    ///
    /// ```ignore
    /// player.set_pose(BodyPose::Lying)?;
    /// ```
    pub fn set_pose(&self, pose: impl Into<Option<BodyPose>>) -> Result<(), Error> {
        server::set_pose(self.id, pose.into())
    }
    /// How a plugin has them hold their body, if one does.
    pub fn pose(&self) -> Option<BodyPose> {
        server::pose(self.id)
    }
    /// Sit them down on this point, looking the way it does: see [`server::sit_at`].
    pub fn sit_at(&self, at: Location) -> Result<(), Error> {
        server::sit_at(self.id, at)
    }
    /// Have them break a block as if they had just dug it with what they hold: see
    /// [`server::break_block_as`].
    pub fn break_block(&self, pos: BlockPos) -> Result<(), Error> {
        server::break_block_as(self.id, pos)
    }
    /// Take them out of the sight of everyone without a permission (none: of everybody).
    pub fn hide(&self, seen_by: Option<&str>) {
        let seen_by = seen_by.map(|permission| Viewers::WithPermission(permission.to_string()));
        _ = server::hide_player(self.id, seen_by.as_ref());
    }
    /// Take them out of the sight of everyone but these players, now and when they come again.
    pub fn hide_but_for<'a>(&self, viewers: impl IntoIterator<Item = &'a Player>) {
        let viewers = Viewers::Only(viewers.into_iter().map(|p| p.uuid.clone()).collect());
        _ = server::hide_player(self.id, Some(&viewers));
    }
    pub fn show(&self) {
        _ = server::show_player(self.id);
    }
    /// Leave their body, and nothing else, out of what these others see, by their UUIDs (empty:
    /// everybody sees them): see [`server::keep_out_of_view`].
    pub fn keep_out_of_view<S: ToString>(&self, of: &[S]) -> Result<(), Error> {
        let uuids: Vec<String> = of.iter().map(|u| u.to_string()).collect();
        server::keep_out_of_view(self.id, &uuids)
    }
    /// Whether they see their own body when they look down, where the plugin's content has it
    /// ([`Content::own_body`]). They do until they are told otherwise, on every join anew.
    pub fn show_own_body(&self, shown: bool) {
        _ = server::show_own_body(self.id, shown);
    }
    /// Lay fogs over those of the biome, for a Bedrock player: each by the identifier in its file
    /// ([`Content::bedrock_file`]), the later ones on top; none: the biome's again. It takes the
    /// place of what this plugin laid before, and lasts until they leave or the plugin stops. What
    /// other plugins laid stays. Java players notice nothing.
    pub fn set_fogs(&self, fogs: &[&str]) -> Result<(), Error> {
        server::set_fogs(self.id, &fogs.iter().map(|f| f.to_string()).collect::<Vec<_>>())
    }
    /// Where their compass points, instead of to the world spawn; none: there again. Until they
    /// leave or the plugin stops.
    pub fn set_compass(&self, target: Option<BlockPos>) {
        _ = server::set_compass(self.id, target);
    }
    /// How many chunks far they are shown the world at most (2 to 32), instead of what the server
    /// says; none: as the server says. Until they leave or the plugin stops.
    pub fn set_view_distance(&self, chunks: Option<u32>) {
        _ = server::set_view_distance(self.id, chunks);
    }
    /// What the button says with which others click on this player on a phone or tablet
    /// ([`Entity::set_touch_button`]).
    pub fn set_touch_button(&self, text: Option<&str>) -> Result<(), Error> {
        server::set_touch_button(self.id, text)
    }
    /// Make them look like something else to everybody but themself:
    /// `p.disguise(&Disguise::of("minecraft:fox").nameless())?`.
    pub fn disguise(&self, disguise: &Disguise) -> Result<(), Error> {
        server::set_disguise(self.id, Some(disguise))
    }
    /// They look like themself again.
    pub fn undisguise(&self) {
        let _ = server::set_disguise(self.id, None);
    }
    /// Have them wear one of your models under a name of your own, for everybody and themself:
    /// `p.wear_model("pack", &WornModel::new("leather_pack"))?`. It is a look alone, and lasts until
    /// they leave: put it on again when they join.
    pub fn wear_model(&self, name: &str, worn: &WornModel) -> Result<(), Error> {
        server::wear_model(self.id, name, Some(worn))
    }
    /// Take off what they wear under that name.
    pub fn take_off_model(&self, name: &str) {
        let _ = server::wear_model(self.id, name, None);
    }
    /// What they wear of your models, by your names.
    pub fn worn_models(&self) -> Vec<(String, WornModel)> {
        server::worn_models(self.id)
    }
    /// What they are disguised as.
    pub fn disguised_as(&self) -> Option<Disguise> {
        server::get_disguise(self.id)
    }
    /// Give them another skin, for everybody and themself:
    /// `p.set_skin(NpcSkin::Player("Notch".into()))?`. [`Plugin::on_skin`] says when it is on them.
    pub fn set_skin(&self, skin: NpcSkin) -> Result<(), Error> {
        server::set_skin(self.id, Some(&skin))
    }
    /// Their own skin again.
    pub fn reset_skin(&self) {
        let _ = server::set_skin(self.id, None);
    }
    /// The skin a plugin gave them.
    pub fn skin(&self) -> Option<NpcSkin> {
        server::skin(self.id)
    }
    /// The skin they wear now, as one that can be given to a person or another player; none if it is
    /// one of the game's own or was never signed.
    pub fn signed_skin(&self) -> Option<NpcSkin> {
        server::skin_textures(self.id).map(NpcSkin::Textures)
    }
    /// Say who and what takes no notice of them (`Onlookers::empty()`: all do, as at first).
    pub fn set_unnoticed_by(&self, by: Onlookers) {
        _ = server::set_unnoticed_by(self.id, by);
    }
    pub fn unnoticed_by(&self) -> Onlookers {
        server::unnoticed_by(self.id)
    }
    /// Gone for everyone without a permission (none: for everybody): nobody sees them, mobs,
    /// blocks and commands take no notice of them, and nothing they do is heard.
    pub fn vanish(&self, seen_by: Option<&str>) {
        self.set_unnoticed_by(Onlookers::all());
        self.hide(seen_by)
    }
    /// The end of [`Player::vanish`].
    pub fn appear(&self) {
        self.show();
        self.set_unnoticed_by(Onlookers::empty())
    }
    pub fn can_see(&self, other: &Player) -> bool {
        server::can_see(self.id, other.id)
    }
    /// Whether they stay connected while Flint moves on to a newer version of itself (`upgrade`), or
    /// to a backup of its world. All plugins stop and start again then: the old ones see
    /// [`Plugin::on_quit`] of everybody, the new ones [`Plugin::on_join`], though nobody leaves or
    /// comes. Ask before you greet somebody, or tell others that they came or went: true in that
    /// `on_quit`, and from that `on_join` until the player really leaves.
    pub fn carried_over(&self) -> bool {
        server::carried_over(self.id)
    }
    /// Show them, and nobody else, another block than the one at `pos` (none: the real one
    /// again). Nothing in the world changes. A click on it comes as
    /// [`Plugin::on_shown_block_click`].
    pub fn show_block(&self, pos: BlockPos, block: Option<&str>) -> Result<(), Error> {
        server::show_blocks(self.id, &[ShownBlock { pos, block: block.map(Into::into) }])
    }
    /// The same block at many places at once.
    pub fn show_blocks(&self, places: impl IntoIterator<Item = BlockPos>, block: Option<&str>) -> Result<(), Error> {
        let list: Vec<ShownBlock> = places.into_iter().map(|pos| ShownBlock { pos, block: block.map(Into::into) }).collect();
        server::show_blocks(self.id, &list)
    }
    /// Blocks that have to be on their screen at once, whatever it costs their game, such as a view through a
    /// portal that follows each of their steps. For a few hundred that change, and rarely: see `show-blocks-now`.
    pub fn show_blocks_now(&self, blocks: &[ShownBlock]) -> Result<(), Error> {
        server::show_blocks_now(self.id, blocks)
    }
    /// The sea higher and lower than it is, chunk by chunk (`ShownSea`), for waves: as far as they see,
    /// at little cost.
    pub fn show_sea(&self, chunks: &[ShownSea]) -> Result<(), Error> {
        server::show_sea(self.id, chunks)
    }
    /// The same with something on top of the water, as foam on the crests: `CoveredSea::cover` says for each
    /// column which of the `covers` it is (0: nothing, 1: the first).
    pub fn show_covered_sea(&self, covers: &[&str], chunks: &[CoveredSea]) -> Result<(), Error> {
        server::show_covered_sea(self.id, &covers.iter().map(|c| c.to_string()).collect::<Vec<_>>(), chunks)
    }
    /// The chunks whose leaves they see shake as in a storm from now on, and no others. (Your
    /// [`Content::leaves_in_wind`] says that leaves move at all.)
    pub fn show_storm_leaves(&self, chunks: &[ChunkPos]) -> Result<(), Error> {
        server::show_storm_leaves(self.id, chunks)
    }
    /// The lights your plugin shows them from now on, and nobody else, each with its brightness from 1 to
    /// 15, in place of those it showed them before: a torch in a hand, a burning mob. A light
    /// is only there where they see air or still water. Nothing in the world changes.
    pub fn show_lights(&self, lights: impl IntoIterator<Item = (BlockPos, u8)>) -> Result<(), Error> {
        let list: Vec<ShownLight> = lights.into_iter().map(|(pos, level)| ShownLight { pos, level }).collect();
        server::show_lights(self.id, &list)
    }
    /// Another time on one of the world's clocks than there is, for them alone (none: the world's
    /// again), to fade in whatever a timeline ties to it: fog, the colours of the sky. For Java
    /// players from 26.1 on.
    pub fn set_clock(&self, clock: &str, time: Option<PlayerTime>) -> Result<(), Error> {
        server::set_player_clock(self.id, clock, time)
    }
    /// Draw into the world for them alone: lines, arrows, the edges of boxes, circles, words. A drawing
    /// takes the place of the one of the same name; the others stay until they are erased, their time
    /// is over ([`Drawing::lasts`]), the player leaves or the plugin stops.
    ///
    /// `p.draw(&[Drawing::blocks("claim", low, high).color(0x55ff55).lasts(200)])?;`
    pub fn draw(&self, drawings: &[Drawing]) -> Result<(), Error> {
        server::draw(self.id, drawings)
    }
    /// Take away what your plugin has drawn for them under these names.
    pub fn erase(&self, names: &[&str]) {
        _ = server::erase(self.id, Some(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>()));
    }
    /// Take away all that your plugin has drawn for them.
    pub fn erase_all(&self) {
        _ = server::erase(self.id, None);
    }
    /// They see every block as it is again.
    pub fn show_real_blocks(&self) {
        _ = server::show_real_blocks(self.id);
    }
    /// What the server's anti-cheat found wrong with them since they joined, and how often.
    pub fn suspicions(&self) -> Vec<(Suspicion, u32)> {
        server::suspicions(self.id)
    }
    /// Milliseconds a message takes to them and back.
    pub fn ping(&self) -> Option<u32> {
        server::ping(self.id)
    }
    /// Open a work block's screen for them without the block.
    pub fn open_workstation(&self, station: Workstation) -> Result<(), Error> {
        server::open_workstation(self.id, station)
    }
    /// Show them another player's items, to change or only to look at.
    pub fn open_inventory(&self, owner: &Player, items: PlayerItems, can_change: bool) -> Result<(), Error> {
        server::open_inventory(self.id, owner.id, items, can_change)
    }
    /// The same with somebody who may be away: what is changed they find when they come back.
    pub fn open_items_of(&self, owner: &KnownPlayer, items: PlayerItems, can_change: bool) -> Result<(), Error> {
        match owner.player() {
            Some(p) => server::open_inventory(self.id, p.id, items, can_change),
            None => server::open_away_items(self.id, &owner.uuid, items, can_change),
        }
    }
    pub fn send_message(&self, message: &str) {
        _ = server::send_message(self.id, message);
    }
    /// What they play with: the game's version, the device, a keyboard or a touch screen. None if
    /// they are gone.
    pub fn client(&self) -> Option<PlayerClient> {
        server::client(self.id)
    }
    /// Whether they were on this server before they joined this time.
    pub fn has_played_before(&self) -> bool {
        server::has_played_before(self.id)
    }
    /// For how long they have done nothing: no step, no click, no word, no look around.
    pub fn idle(&self) -> std::time::Duration {
        std::time::Duration::from_secs(server::idle_time(self.id).into())
    }
    /// Whom a selector of the game's means for them, where they are: `@e[type=zombie,distance=..8]`,
    /// `@p`, `@s`, a name (`server::select` reads one anywhere). Fails if it is not a right one.
    pub fn select(&self, selector: &str) -> Result<Vec<Entity>, Error> {
        let here = server::get_player(self.id).map_or(self.location, |p| p.location);
        server::select(selector, here, Some(self.id))
    }
    /// The language of their game as Minecraft Java names it: `en_us`, `de_de`.
    pub fn language(&self) -> String {
        server::player_language(self.id)
    }
    /// One of the plugin's texts ([`Content::language`]) or the game's in their language, with
    /// what stands for its `%s`. The key itself if there is no such text.
    pub fn translate(&self, key: &str, args: &[&str]) -> String {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        server::translate(key, &args, &self.language()).unwrap_or_else(|| key.to_string())
    }
    /// Send them such a text.
    pub fn send_translated(&self, key: &str, args: &[&str]) {
        self.send_message(&self.translate(key, args))
    }
    /// Send them a chat line of several pieces, some of which can be clicked on.
    pub fn send_parts(&self, parts: &[MessagePart]) -> Result<(), Error> {
        server::send_parts(self.id, parts)
    }
    pub fn send_action_bar(&self, message: &str) {
        _ = server::send_action_bar(self.id, message);
    }
    pub fn send_title(&self, title: &str, subtitle: &str) {
        _ = server::send_title(self.id, title, subtitle, 10, 70, 20);
    }
    pub fn teleport(&self, to: Location) {
        _ = server::teleport(self.id, to);
    }
    pub fn kick(&self, reason: &str) {
        _ = server::kick(self.id, reason);
    }
    /// Why the server sent them away, in `on_quit`: `/kick`, a ban, a plugin, too long without a move.
    /// None: they left by themselves, or their connection broke.
    pub fn kicked(&self) -> Option<String> {
        server::kicked(self.id)
    }
    /// Ban them, for so many seconds or for good, and disconnect them. `by` is who does it, as
    /// `/banlist` shows it.
    pub fn ban(&self, reason: &str, seconds: Option<u64>, by: &str) -> Result<Ban, Error> {
        server::add_ban(&self.uuid, Some(reason), seconds, Some(by))
    }
    /// The address they play from.
    pub fn address(&self) -> Option<String> {
        server::player_address(self.id)
    }
    /// Send them to another server: their game leaves this one and joins that one. (A Java server
    /// has to accept transfers.) False when they are not here any more.
    pub fn transfer(&self, host: &str, port: u16) -> bool {
        server::transfer(self.id, host, port)
    }
    pub fn give(&self, item: &str, count: u8) -> Result<(), Error> {
        server::give_item(self.id, &ItemStack::new(item, count))
    }
    pub fn give_stack(&self, item: &ItemStack) -> Result<(), Error> {
        server::give_item(self.id, item)
    }
    /// Play one of the plugin's animations for players (`Content::player_animations`), by the
    /// last word of its name.
    pub fn play(&self, animation: &str) -> Result<(), Error> {
        server::play_animation(self.id, animation)
    }
    /// Stop what [`Player::play`] began.
    pub fn stop_playing(&self) -> Result<(), Error> {
        server::stop_animation(self.id)
    }
    /// Teach them a recipe (`gems:wand`); true when it was new to them.
    pub fn learn_recipe(&self, recipe: &str) -> Result<bool, Error> {
        server::learn_recipe(self.id, recipe)
    }
    /// Take a recipe out of their recipe book; true when they knew it.
    pub fn forget_recipe(&self, recipe: &str) -> Result<bool, Error> {
        server::forget_recipe(self.id, recipe)
    }
    pub fn knows_recipe(&self, recipe: &str) -> bool {
        server::knows_recipe(self.id, recipe)
    }
    /// Shoot or throw something from their eyes, as [`Entity::shoot`].
    pub fn shoot(&self, shot: &Shot) -> Result<i32, Error> {
        server::shoot(self.id, shot)
    }
    /// Play a sound only this player hears, where they stand.
    pub fn play_sound(&self, sound: &str) {
        _ = server::play_sound(sound, self.location, 1.0, 1.0, Some(&[self.id]));
    }
    /// Have a say in what they hear from now on, or no more: [`Plugin::on_sounds`](crate::Plugin::on_sounds)
    /// comes for it. Call it when they join; it ends when they leave.
    pub fn shape_sounds(&self, on: bool) -> Result<(), Error> {
        server::shape_sounds(self.id, on)
    }
    /// Stop a sound for this player, wherever it came from.
    pub fn stop_sound(&self, sound: &str) {
        _ = server::stop_sound(self.id, Some(sound));
    }
    /// Stop all sounds this player hears.
    pub fn stop_sounds(&self) {
        _ = server::stop_sound(self.id, None);
    }
    /// Give a status effect (`minecraft:speed`) for some seconds; amplifier 0 is level I.
    pub fn add_effect(&self, effect: &str, seconds: u32, amplifier: u8) -> bool {
        server::add_effect(self.id, &Effect::new(effect, seconds, amplifier))
    }
    pub fn dimension(&self) -> Dimension {
        self.location.dimension
    }
    pub fn set_game_mode(&self, mode: GameMode) {
        _ = server::set_game_mode(self.id, mode);
    }
    /// Whether the player has at least this operator level.
    pub fn is_op(&self, level: u8) -> bool {
        self.op_level >= level
    }
    /// The block position the player stands in.
    pub fn block_pos(&self) -> BlockPos {
        self.location.block()
    }
}

impl Player {
    /// Health in half hearts, at most what they can have; 0 kills (what they have: [`Player::health`]).
    pub fn set_health(&self, half_hearts: f32) {
        _ = server::set_health(self.id, half_hearts);
    }
    /// How much breath they have left, or None for what does not breathe.
    pub fn breath(&self) -> Option<Breath> {
        server::get_breath(self.id)
    }
    /// Give them breath, in ticks, or take it away with 0.
    pub fn set_breath(&self, ticks: u32) -> Result<(), Error> {
        server::set_breath(self.id, ticks)
    }
    /// Their golden hearts, in half hearts.
    pub fn absorption(&self) -> f32 {
        server::absorption(self.id)
    }
    /// Give them golden hearts, which last until harm has used them up, or take them away.
    pub fn set_absorption(&self, half_hearts: f32) -> Result<(), Error> {
        server::set_absorption(self.id, half_hearts)
    }
    /// For how many ticks after a blow another one does nothing to them unless it is stronger (10).
    pub fn rest_after_hurt(&self) -> Option<u32> {
        server::rest_after_hurt(self.id)
    }
    /// Make that time shorter (0: every blow counts) or longer; None: as the game has it.
    pub fn set_rest_after_hurt(&self, ticks: Option<u32>) -> Result<(), Error> {
        server::set_rest_after_hurt(self.id, ticks)
    }
    /// Where their eyes are, and the way they look.
    pub fn eyes(&self) -> Location {
        server::eye_location(self.id).unwrap_or(Location { y: self.location.y + 1.62, ..self.location })
    }
    /// The slot of the hotbar they have turned to (0 to 8), where their `held_item` is.
    pub fn held_slot(&self) -> u32 {
        server::held_slot(self.id).unwrap_or(0)
    }
    /// What hangs on their mouse pointer (or finger) while a screen is open.
    pub fn cursor_item(&self) -> Option<ItemStack> {
        server::cursor_item(self.id)
    }
    /// Hang something else there, or nothing. What was there is gone.
    pub fn set_cursor_item(&self, item: Option<&ItemStack>) -> Result<(), Error> {
        server::set_cursor_item(self.id, item)
    }
    /// How far what they hit with has recharged since their last blow, from 0 to 1.
    pub fn attack_strength(&self) -> f32 {
        server::attack_strength(self.id)
    }
    /// Push them as a firework rocket does while they glide; an error if they do not. With
    /// `None` it is a plain rocket.
    pub fn boost_glide(&self, rocket: Option<&ItemStack>) -> Result<i32, Error> {
        server::boost_glide(self.id, rocket)
    }
    /// Turn them to another slot of their hotbar (0 to 8).
    pub fn hold_slot(&self, slot: u32) -> Result<(), Error> {
        server::set_held_slot(self.id, slot)
    }
    /// Who gets the credit if they die now: the player who hurt them in the last five seconds, or
    /// else the mob that did. In [`Plugin::on_death`] that is the killer.
    pub fn killer(&self) -> Option<i32> {
        server::killer(self.id)
    }
    /// What they look at, up to `range` blocks away (a player reaches 4.5): a block or an
    /// entity, whichever is nearer.
    pub fn looking_at(&self, range: f64) -> Option<RayHit> {
        self.look(range, RayStops::BLOCKS | RayStops::ENTITIES)
    }
    /// The way they face, of the four level ones.
    pub fn facing(&self) -> Direction {
        match (self.location.yaw / 90.0).round().rem_euclid(4.0) as i32 {
            0 => Direction::South,
            1 => Direction::West,
            2 => Direction::North,
            _ => Direction::East,
        }
    }
    /// The block they look at, through whatever stands in between.
    pub fn target_block(&self, range: f64) -> Option<RayBlock> {
        match self.look(range, RayStops::BLOCKS)?.target {
            RayTarget::Block(b) => Some(b),
            RayTarget::Entity(_) => None,
        }
    }
    /// The entity they look at, unless a block is in the way.
    pub fn target_entity(&self, range: f64) -> Option<Entity> {
        match self.looking_at(range)?.target {
            RayTarget::Entity(e) => Some(e),
            RayTarget::Block(_) => None,
        }
    }
    fn look(&self, range: f64, stops: RayStops) -> Option<RayHit> {
        let eyes = self.eyes();
        server::raycast(eyes, eyes.direction(), range, stops, Some(self.id))
    }
    /// The block of a moving structure they look at, unless a block of the world is in the
    /// way.
    pub fn target_structure(&self, range: f64) -> Option<StructureHit> {
        let eyes = self.eyes();
        let hit = server::raycast_structures(eyes, eyes.direction(), range)?;
        server::raycast(eyes, eyes.direction(), hit.distance, RayStops::BLOCKS, Some(self.id)).is_none().then_some(hit)
    }
}

/// What the game keeps count of for a player.
impl Player {
    /// The highest level of an enchantment (`runes:ember`) on what they hold and wear, where it
    /// works. 0: none.
    pub fn enchantment(&self, id: &str) -> u8 {
        server::enchantment_level(self.id, id)
    }
    /// Add to an attribute the player has, or take from it, until [`remove_bonus`](Player::remove_bonus) or until your plugin
    /// stops: `add_bonus("block_interaction_range", "grip", AttributeChange::Add, 3.0)`. The name is your own; what
    /// others add stays as it is.
    pub fn add_bonus(&self, attribute: &str, name: &str, change: AttributeChange, amount: f64) -> Result<(), Error> {
        server::add_bonus(self.id, attribute, &AttributeBonus { id: name.to_string(), change, amount })
    }
    /// Whether they had one of that name from your plugin.
    pub fn remove_bonus(&self, attribute: &str, name: &str) -> Result<bool, Error> {
        server::remove_bonus(self.id, attribute, name)
    }
    /// One of their statistics: `player.statistic("mined", "minecraft:stone")`,
    /// `("killed", "minecraft:zombie")`, `("play_time", "")`, `("mined", "")` for every block. 0 if there
    /// is no such statistic.
    pub fn statistic(&self, kind: &str, what: &str) -> i32 {
        server::statistic(self.id, kind, what).unwrap_or(0)
    }
    pub fn set_statistic(&self, kind: &str, what: &str, value: i32) -> Result<(), Error> {
        server::set_statistic(self.id, kind, what, value)
    }
    /// How far they are with an advancement (`minecraft:story/mine_stone`).
    pub fn advancement(&self, id: &str) -> Result<AdvancementProgress, Error> {
        server::get_advancement(self.id, id)
    }
    /// Whether they have an advancement.
    pub fn has_advancement(&self, id: &str) -> bool {
        self.advancement(id).is_ok_and(|a| a.done)
    }
    /// Give them an advancement, with its toast and rewards. False: they had it.
    pub fn grant_advancement(&self, id: &str) -> Result<bool, Error> {
        server::grant_advancement(self.id, id, None)
    }
    /// Give them one step of an advancement; the last one that is missing completes it.
    pub fn grant_step(&self, id: &str, criterion: &str) -> Result<bool, Error> {
        server::grant_advancement(self.id, id, Some(criterion))
    }
    /// Take an advancement away, with all its steps. False: they had none of them.
    pub fn revoke_advancement(&self, id: &str) -> Result<bool, Error> {
        server::revoke_advancement(self.id, id, None)
    }
    pub fn revoke_step(&self, id: &str, criterion: &str) -> Result<bool, Error> {
        server::revoke_advancement(self.id, id, Some(criterion))
    }
    /// Where they come back after a death; none: at the world's spawn.
    pub fn respawn_point(&self) -> Option<Location> {
        server::respawn_point(self.id)
    }
    /// Have them come back at this place (or, with none, at the world's spawn).
    pub fn set_respawn_point(&self, to: Option<Location>) -> Result<(), Error> {
        server::set_respawn_point(self.id, to)
    }
    /// The border they have for themself, if any.
    pub fn border(&self) -> Option<Border> {
        server::player_border(self.id)
    }
    /// Give them a border of their own in the dimension they are in, which only they see and
    /// are stopped by ([`Border::around`]); none gives them the dimension's again.
    pub fn set_border(&self, border: Option<Border>) -> Result<(), Error> {
        server::set_player_border(self.id, border)
    }
}

/// `Border::around(x, z, 100.0).closing_in(20.0, 60 * 20)`.
impl Border {
    /// A border with its middle there, this many blocks from one side to the other, which else is
    /// as a new world's: it warns 5 blocks (or 15 seconds) ahead, and harms from 5 blocks past it.
    pub fn around(x: f64, z: f64, size: f64) -> Border {
        Border { center_x: x, center_z: z, size, moves: None, warning_blocks: 5, warning_ticks: 300, safe_blocks: 5.0, damage_per_block: 0.2 }
    }
    /// It goes to another size, for this many ticks.
    pub fn moving_to(mut self, size: f64, ticks: u32) -> Border {
        self.moves = Some(BorderMove { to: size, ticks });
        self
    }
    /// Screens turn red this many blocks from it, or this many ticks before it comes.
    pub fn warning(mut self, blocks: u32, ticks: u32) -> Border {
        (self.warning_blocks, self.warning_ticks) = (blocks, ticks);
        self
    }
    /// The harm for each block somebody is further out than `safe` blocks.
    pub fn harm(mut self, per_block: f64, safe: f64) -> Border {
        (self.damage_per_block, self.safe_blocks) = (per_block, safe);
        self
    }
    /// Whether a place is inside it.
    pub fn holds(&self, x: f64, z: f64) -> bool {
        (x - self.center_x).abs() < self.size / 2.0 && (z - self.center_z).abs() < self.size / 2.0
    }
}

/// What the clocks show where the server stands. As text: `2026-12-24 18:00`.
impl ClockTime {
    pub fn now() -> ClockTime {
        server::local_time(None)
    }

    /// So many seconds after 1970, as [`Ban::until`] and [`server::next_time`] have it.
    pub fn at(seconds: u64) -> ClockTime {
        server::local_time(Some(seconds))
    }

    /// Hours and minutes: `18:00`.
    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// `Monday` to `Sunday`.
    pub fn day_name(&self) -> &'static str {
        ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][(self.weekday as usize + 6) % 7]
    }
}

impl std::fmt::Display for ClockTime {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02} {:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }
}

impl Ban {
    /// For how many seconds it goes on. None: for good.
    pub fn left(&self) -> Option<u64> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Some((self.until? as u64).saturating_sub(now))
    }
}

/// Whether they are here or away, it is the same to these.
impl Raid {
    /// The raids that go on in a dimension.
    pub fn all(dimension: Dimension) -> Vec<Raid> {
        server::raids(dimension)
    }
    /// Bring a raid on the village at a place, as a player's omen of this level (1 to 5) does.
    pub fn start(at: BlockPos, omen: u32) -> Result<Raid, Error> {
        server::start_raid(at, omen)
    }
    /// Call it off. The raiders stay.
    pub fn stop(&self) -> bool {
        server::stop_raid(self.center.dimension, self.id)
    }
}

impl KnownPlayer {
    /// Somebody who has been on this server, by name (any letter case) or UUID.
    pub fn find(who: &str) -> Option<KnownPlayer> {
        server::get_known_player(who)
    }
    /// The player, if they are online now.
    pub fn player(&self) -> Option<Player> {
        server::player_by_uuid(&self.uuid)
    }
    /// Ban them, for so many seconds or for good. `by` is who does it, as `/banlist` shows it.
    pub fn ban(&self, reason: &str, seconds: Option<u64>, by: &str) -> Result<Ban, Error> {
        server::add_ban(&self.uuid, Some(reason), seconds, Some(by))
    }
    /// Their ban, if they are banned.
    pub fn banned(&self) -> Option<Ban> {
        server::get_ban(&self.uuid)
    }
    /// What they were like when they left, if they are away.
    pub fn away(&self) -> Option<AwayPlayer> {
        server::get_away_player(&self.uuid)
    }
    /// What they carry (slots 0 to 40, as `server::inventory` has them), or what is in their
    /// ender chest.
    pub fn items(&self, items: PlayerItems) -> Result<Vec<Option<ItemStack>>, Error> {
        match (self.player(), items) {
            (Some(p), PlayerItems::Inventory) => Ok(server::inventory(p.id)),
            (Some(p), PlayerItems::EnderChest) => Ok(server::ender_chest(p.id)),
            (None, _) => server::away_items(&self.uuid, items),
        }
    }
    /// Replace the item in one of those slots; none empties it.
    pub fn set_item(&self, items: PlayerItems, slot: u8, item: Option<&ItemStack>) -> Result<(), Error> {
        match (self.player(), items) {
            (Some(p), PlayerItems::Inventory) => server::set_slot(p.id, slot, item),
            (Some(p), PlayerItems::EnderChest) => server::set_ender_slot(p.id, slot, item),
            (None, _) => server::set_away_slot(&self.uuid, items, slot, item),
        }
    }
    /// Where they are, or where they come back.
    pub fn location(&self) -> Option<Location> {
        self.player().map(|p| p.location).or_else(|| Some(self.away()?.location))
    }
    /// Take them to another place, or have them come back there.
    pub fn move_to(&self, to: Location) -> Result<(), Error> {
        match self.player() {
            Some(p) => {
                _ = server::teleport(p.id, to);
                Ok(())
            }
            None => server::move_away_player(&self.uuid, to),
        }
    }
}

impl Entity {
    /// Give it one of the game's own tags (`@e[tag=boss]`). Whether it did not have it yet.
    pub fn add_tag(&self, tag: &str) -> Result<bool, Error> {
        server::add_entity_tag(self.id, tag)
    }
    /// Whether it had it.
    pub fn remove_tag(&self, tag: &str) -> bool {
        server::remove_entity_tag(self.id, tag)
    }
    pub fn has_tag(&self, tag: &str) -> bool {
        server::has_entity_tag(self.id, tag)
    }
    /// All of the game's tags it has.
    pub fn tags(&self) -> Vec<String> {
        server::entity_tags(self.id)
    }
    pub fn is_player(&self) -> bool {
        self.kind == "minecraft:player"
    }
    /// The highest level of an enchantment (`runes:ember`) on what it holds and wears, where it
    /// works. 0: none.
    pub fn enchantment(&self, id: &str) -> u8 {
        server::enchantment_level(self.id, id)
    }
    /// Add to an attribute a mob has, or take from it, until [`remove_bonus`](Entity::remove_bonus) or until your plugin
    /// stops: `add_bonus("block_interaction_range", "grip", AttributeChange::Add, 3.0)`. The name is your own; what
    /// others add stays as it is.
    pub fn add_bonus(&self, attribute: &str, name: &str, change: AttributeChange, amount: f64) -> Result<(), Error> {
        server::add_bonus(self.id, attribute, &AttributeBonus { id: name.to_string(), change, amount })
    }
    /// Whether it had one of that name from your plugin.
    pub fn remove_bonus(&self, attribute: &str, name: &str) -> Result<bool, Error> {
        server::remove_bonus(self.id, attribute, name)
    }
    /// What a person who is no player is like ([`Npc::spawn`]). None for anybody else.
    pub fn npc(&self) -> Option<Npc> {
        server::get_npc(self.id)
    }
    /// Change what a person is like, while they stay where they are.
    pub fn set_npc(&self, npc: &Npc) -> Result<(), Error> {
        server::set_npc(self.id, npc)
    }
    /// Send a mob or a person somewhere, at `speed` times their usual speed. True when there is
    /// a way there, false when they only get closer.
    pub fn walk_to(&self, to: impl Into<Vec3>, speed: f64) -> Result<bool, Error> {
        server::walk_to(self.id, to.into(), speed)
    }
    /// The way they would take there, up to 96 blocks of it, without going it.
    pub fn find_way(&self, to: impl Into<Vec3>) -> Result<FoundWay, Error> {
        server::find_way(self.id, to.into())
    }
    pub fn is_walking(&self) -> bool {
        server::is_walking(self.id)
    }
    pub fn stop_walking(&self) {
        _ = server::stop_walking(self.id);
    }
    /// Have a mob or a person follow somebody ([`FollowTask`]), stay near a place ([`StayTask`]), walk
    /// their rounds ([`PatrolTask`]) or keep away from others ([`AvoidTask`]) until told otherwise. It
    /// is saved with them.
    ///
    /// <!-- code: let wolf: Entity; let guard: Entity; let gate: Location; let tower: Location; let well: Location
    /// -->
    /// ```ignore
    /// wolf.set_task(FollowTask::after(&player.uuid).jumping(12.0))?;
    /// guard.set_task(PatrolTask::round([gate, tower, well]).resting(100))?;
    /// ```
    pub fn set_task(&self, task: impl Into<MobTask>) -> Result<(), Error> {
        server::set_task(self.id, Some(&task.into()))
    }
    /// They do as they like again.
    pub fn end_task(&self) -> Result<(), Error> {
        server::set_task(self.id, None)
    }
    pub fn task(&self) -> Option<MobTask> {
        server::task(self.id)
    }
    /// Say whom a mob or a person fights, and how, until told otherwise (None: as their kind does).
    /// It is saved with them.
    ///
    /// <!-- code: let guard: Entity -->
    /// ```ignore
    /// guard.set_fighter(Some(&Fighter::against(["#flint:monsters"]).striking_back().blows(6.0)))?;
    /// ```
    pub fn set_fighter(&self, fighter: Option<&Fighter>) -> Result<(), Error> {
        server::set_fighter(self.id, fighter)
    }
    pub fn fighter(&self) -> Option<Fighter> {
        server::get_fighter(self.id)
    }
    /// Put something into a mob's or a person's hand, or on them (None: nothing). They never drop
    /// it.
    pub fn set_equipment(&self, slot: EquipmentSlot, item: Option<&ItemStack>) -> Result<(), Error> {
        server::set_equipment(self.id, slot, item, Some(0.0))
    }
    /// Whom they are after.
    pub fn attack_target(&self) -> Option<i32> {
        server::attack_target(self.id)
    }
    /// Set them on somebody, or have them let go.
    pub fn set_attack_target(&self, target: Option<i32>) -> Result<(), Error> {
        server::set_attack_target(self.id, target)
    }
    /// Turn a mob's or a person's head to a place.
    pub fn look_at(&self, at: impl Into<Vec3>) -> Result<(), Error> {
        server::look_at(self.id, at.into())
    }
    /// They swing an arm. Nobody is hit.
    pub fn swing_arm(&self, hand: Hand) -> Result<(), Error> {
        server::swing_arm(self.id, hand)
    }
    /// What a mob is like: whose it is, how old, on which lead, saddled or not. None for players and
    /// for what is no mob.
    pub fn mob(&self) -> Option<MobState> {
        server::mob(self.id)
    }
    /// Whether it is this player's pet or horse.
    pub fn belongs_to(&self, player: &Player) -> bool {
        self.mob().is_some_and(|m| m.owner.as_deref() == Some(player.uuid.as_str()))
    }
    /// Give a pet or a horse to a player, by UUID, who need not be here (None: it is wild again).
    pub fn set_owner(&self, uuid: Option<&str>) -> Result<(), Error> {
        server::set_owner(self.id, uuid)
    }
    /// Have a pet sit or get up, as its owner's click does.
    pub fn set_sitting(&self, sitting: bool) -> Result<(), Error> {
        server::set_sitting(self.id, sitting)
    }
    /// Make a mob a baby that is grown up in so many ticks, or grown up (None).
    pub fn set_baby(&self, grows_in: Option<u32>) -> Result<(), Error> {
        server::set_baby(self.id, grows_in)
    }
    /// Have an animal look for a mate for so many ticks (0: no longer). `by` gets the credit.
    pub fn set_in_love(&self, ticks: u32, by: Option<&Player>) -> Result<(), Error> {
        server::set_in_love(self.id, ticks, by.map(|p| p.id))
    }
    /// Put it on a lead that somebody holds or that is tied to a fence (None: off it). Boats and
    /// minecarts too.
    pub fn set_lead(&self, to: Option<LeadEnd>) -> Result<(), Error> {
        server::set_lead(self.id, to)
    }
    /// Whether a mob moves, looks about and fights by itself.
    pub fn set_thinks(&self, thinks: bool) -> Result<(), Error> {
        server::set_thinks(self.id, thinks)
    }
    /// Keep a mob from vanishing when nobody is near, or let it.
    pub fn set_stays(&self, stays: bool) -> Result<(), Error> {
        server::set_stays(self.id, stays)
    }
    /// Saddle it, or take the saddle off.
    pub fn set_saddle(&self, item: Option<&ItemStack>) -> Result<(), Error> {
        server::set_saddle(self.id, item)
    }
    /// Health in half hearts, at most what it can have; 0 kills (what it has: [`Entity::health`]).
    pub fn set_health(&self, half_hearts: f32) {
        _ = server::set_health(self.id, half_hearts);
    }
    /// How much breath it has left, or None for what does not breathe.
    pub fn breath(&self) -> Option<Breath> {
        server::get_breath(self.id)
    }
    /// Give it breath, in ticks, or take it away with 0.
    pub fn set_breath(&self, ticks: u32) -> Result<(), Error> {
        server::set_breath(self.id, ticks)
    }
    /// Its golden hearts, in half hearts.
    pub fn absorption(&self) -> f32 {
        server::absorption(self.id)
    }
    /// Give it golden hearts, which last until harm has used them up, or take them away.
    pub fn set_absorption(&self, half_hearts: f32) -> Result<(), Error> {
        server::set_absorption(self.id, half_hearts)
    }
    /// For how many ticks after a blow another one does nothing to it unless it is stronger (10).
    pub fn rest_after_hurt(&self) -> Option<u32> {
        server::rest_after_hurt(self.id)
    }
    /// Make that time shorter (0: every blow counts) or longer; None: as the game has it.
    pub fn set_rest_after_hurt(&self, ticks: Option<u32>) -> Result<(), Error> {
        server::set_rest_after_hurt(self.id, ticks)
    }
    /// Horse or wolf armour, a llama's carpet, a happy ghast's harness; None takes it off.
    pub fn set_body_gear(&self, item: Option<&ItemStack>) -> Result<(), Error> {
        server::set_body_gear(self.id, item)
    }
    /// What the button says with which players on a phone or tablet use them: there a tap on somebody
    /// is a blow, and `on_interact_entity` needs a button. A short text, or a key of Bedrock's own
    /// texts, which everybody reads in their language (`action.interact.talk`). An empty text: no
    /// button, None: as the game has it.
    ///
    /// ```ignore
    /// let guide = Npc::new("Otto").spawn(at)?;
    /// guide.set_touch_button(Some("Ask the way"))?;
    /// ```
    pub fn set_touch_button(&self, text: Option<&str>) -> Result<(), Error> {
        server::set_touch_button(self.id, text)
    }
    /// What a villager or a wandering trader sells.
    pub fn trades(&self) -> Result<Vec<TradeOffer>, Error> {
        server::villager_trades(self.id)
    }
    /// Give a villager or a wandering trader other things to sell. They keep them until they take
    /// up another profession; with each new level a villager learns the offers of that level too.
    pub fn set_trades(&self, offers: &[TradeOffer]) -> Result<(), Error> {
        server::set_villager_trades(self.id, offers)
    }
    /// Its id from then on: one that goes into another dimension is a new entity there. None: it is gone, or
    /// could not go there.
    pub fn teleport(&self, to: Location) -> Option<i32> {
        server::teleport(self.id, to).ok()
    }
    /// Let only these players see it, by their UUIDs: for everybody else it is not on the
    /// screen. Say so in the same call that spawns it and nobody else sees it at all.
    pub fn show_only_to<S: ToString>(&self, uuids: &[S]) -> Result<(), Error> {
        let uuids: Vec<String> = uuids.iter().map(|u| u.to_string()).collect();
        server::set_seen_by(self.id, Some(&uuids))
    }
    /// Whether the world keeps it when its chunk goes out of play. One that is not saved is gone
    /// then, and when the plugin stops: right for what is only there for the moment.
    pub fn set_saved(&self, saved: bool) -> Result<(), Error> {
        server::set_saved(self.id, saved)
    }
    /// Everybody sees it.
    pub fn show_to_all(&self) -> Result<(), Error> {
        server::set_seen_by(self.id, None)
    }
    /// Shoot or throw something from its eyes ([`Shot::new`]). Returns what flies, by its
    /// entity id: `server::set_data(DataHolder::Entity(id), ..)` marks it for
    /// [`Plugin::on_projectile_hit`].
    pub fn shoot(&self, shot: &Shot) -> Result<i32, Error> {
        server::shoot(self.id, shot)
    }
    /// What this plugin keeps on the entity under a key.
    pub fn data(&self, key: &str) -> Option<String> {
        server::data(DataHolder::Entity(self.id), key)
    }
    /// Keep something on the entity for as long as it lives, saved with the world. (Not on
    /// a player: keep that with `server::storage_set`, under the player's uuid.)
    pub fn set_data(&self, key: &str, value: &str) -> Result<(), Error> {
        server::set_data(DataHolder::Entity(self.id), key, Some(value))
    }
    /// Take away what this plugin keeps on the entity under a key.
    pub fn remove_data(&self, key: &str) -> Result<(), Error> {
        server::set_data(DataHolder::Entity(self.id), key, None)
    }
    /// Take it out of the world without drops (not for players).
    pub fn remove(&self) -> bool {
        server::remove_entity(self.id)
    }
    /// Have a mob with a shape of its own ([`CustomMob::shape`]) play one of its animations
    /// from the start: `"roar"` for `animation.beetle.roar`.
    pub fn play(&self, animation: &str) -> Result<(), Error> {
        server::play_animation(self.id, animation)
    }
    /// Stop what [`Entity::play`] began.
    pub fn stop_playing(&self) -> Result<(), Error> {
        server::stop_animation(self.id)
    }
    /// Whether it was hurt. (It may be out of harm's way for the moment, or gone.)
    pub fn damage(&self, amount: f32) -> bool {
        server::damage(self.id, amount, None, None).unwrap_or(false)
    }
    /// Hurt it in a way of its own: `kind` is a damage type of the game's (`"magic"`, `"fall"`) or of a data
    /// pack's (`"arena:laser"`), and `by` whoever did it. See [`server::damage`].
    pub fn damage_with(&self, amount: f32, kind: &str, by: Option<i32>) -> Result<bool, Error> {
        server::damage(self.id, amount, by, Some(kind))
    }
}

impl Content {
    /// Nothing yet: add to it with `item`, `block`, `icon`, `menu_picture`, `recipe`, `loot`, `model`, `land`,
    /// `world_file`, `tag`, `sound`, `mob`, `enchantment`, `java_file`, `bedrock_file`, `look`,
    /// `player_animations`, `skin`, `song`, `horn`, `painting`, `particle` and `language`.
    pub fn new() -> Content {
        Content {
            items: Vec::new(),
            blocks: Vec::new(),
            icons: Vec::new(),
            menu_pictures: Vec::new(),
            item_boards: Vec::new(),
            recipes: Vec::new(),
            loot: Vec::new(),
            models: Vec::new(),
            pictures: false,
            land: Vec::new(),
            world_files: Vec::new(),
            sounds: Vec::new(),
            mobs: Vec::new(),
            mob_changes: Vec::new(),
            picture_changes: Vec::new(),
            pack_files: Vec::new(),
            look: Vec::new(),
            player_animations: Vec::new(),
            own_body: false,
            skins: Vec::new(),
            songs: Vec::new(),
            horns: Vec::new(),
            paintings: Vec::new(),
            particles: Vec::new(),
            enchantments: Vec::new(),
            languages: Vec::new(),
            leaves_in_wind: None,
            plants_in_wind: None,
            glowing_pictures: Vec::new(),
        }
    }
    /// A file in the resource pack of Java players, by its path below `assets/`
    /// (`minecraft/textures/block/stone.png`).
    pub fn java_file(mut self, path: &str, contents: impl Into<Vec<u8>>) -> Content {
        self.pack_files.push(PackFile { edition: PackEdition::Java, path: path.into(), contents: contents.into() });
        self
    }
    /// A file in the resource pack of Bedrock players, by its path there
    /// (`textures/blocks/stone.png`).
    pub fn bedrock_file(mut self, path: &str, contents: impl Into<Vec<u8>>) -> Content {
        self.pack_files.push(PackFile { edition: PackEdition::Bedrock, path: path.into(), contents: contents.into() });
        self
    }
    /// Something about how the world looks, for Java players with the companion mod.
    pub fn look(mut self, name: &str, value: impl std::fmt::Display) -> Content {
        self.look.push(LookSetting { name: name.into(), value: value.to_string() });
        self
    }
    /// Animations for players' bodies, to play with `server::play_animation`: the text of a file
    /// as Blockbench exports it for a Bedrock entity (`include_str!`), and what a Java player
    /// without the companion mod sees in place of some of them, by name.
    pub fn player_animations(mut self, file: &str, instead: &[(&str, PlainMove)]) -> Content {
        self.player_animations.push(PlayerAnimations { file: file.into(), instead: instead.iter().map(|(n, m)| (n.to_string(), *m)).collect() });
        self
    }
    /// Players see their own body when they look down ([`Player::show_own_body`] turns it off for
    /// one of them): on Bedrock with nothing installed, on Java with the companion mod.
    pub fn own_body(mut self) -> Content {
        self.own_body = true;
        self
    }
    /// The game's own leaves move in the wind, on both editions with nothing installed: gently, and
    /// as in a storm in the chunks that [`Player::show_storm_leaves`] says. `calm` and `storm` say how far
    /// they are pushed (1 is what looks right for most) and how many seconds one round takes.
    pub fn leaves_in_wind(mut self, calm: (f32, f32), storm: (f32, f32)) -> Content {
        let sway = |(reach, seconds)| LeafSway { reach, seconds };
        self.leaves_in_wind = Some(LeavesInWind { calm: sway(calm), storm: sway(storm) });
        self
    }
    /// Grass, flowers, saplings, bushes and crops bend in the wind, on both editions with nothing installed:
    /// the game's own, and plugins' ([`CustomBlock::plant`]) that are not drawn with a model and don't move in
    /// a way of their own. `reach` says how far (1 is what looks right for most), and `seconds` how long one
    /// round takes (8 is), with one gust in it.
    pub fn plants_in_wind(mut self, reach: f32, seconds: f32) -> Content {
        self.plants_in_wind = Some(PlantSway { reach, seconds });
        self
    }
    /// One of the game's own pictures glows for Bedrock players with Vibrant Visuals, where Mojang left that
    /// out, and looks as before otherwise: `blocks/lava_still`. `dark` and `bright` say how much its darkest and
    /// its brightest parts do (Mojang's maps give magma blocks 6 and glowstone 40, of 255).
    pub fn glowing_picture(mut self, picture: &str, dark: u8, bright: u8) -> Content {
        self.glowing_pictures.push(GlowingPicture { picture: picture.into(), dark, bright });
        self
    }
    /// A skin for people ([`Npc`]): a player's skin as a PNG (`include_bytes!`), by which name
    /// they have it (`NpcSkin::Custom`), and whether it is drawn for thin arms.
    pub fn skin(mut self, name: &str, picture: impl Into<Vec<u8>>, slim: bool) -> Content {
        self.skins.push(CustomSkin { name: name.into(), picture: picture.into(), slim });
        self
    }
    /// A song for jukeboxes, which the disc plays that names it ([`CustomItem::disc`]).
    pub fn song(mut self, song: CustomSong) -> Content {
        self.songs.push(song);
        self
    }
    /// A call for goat horns ([`ItemStack::horn`]).
    pub fn horn(mut self, horn: CustomHorn) -> Content {
        self.horns.push(horn);
        self
    }
    /// A painting for walls ([`ItemStack::painting`]).
    pub fn painting(mut self, painting: CustomPainting) -> Content {
        self.paintings.push(painting);
        self
    }
    /// An enchantment for items, the game's and plugins'.
    pub fn enchantment(mut self, enchantment: CustomEnchantment) -> Content {
        self.enchantments.push(enchantment);
        self
    }
    /// Names of what the plugin adds and texts of its own in a language (`de_de`): a JSON object
    /// with a text for each key, best a file of its own (`include_str!("../lang/de_de.json")`).
    /// The names have the keys `item.<name>`, `block.<name>`, `entity.<name>` and
    /// `enchantment.<name>`; [`Player::translate`] finds the others.
    pub fn language(mut self, language: &str, texts: &str) -> Content {
        self.languages.push(LanguageTexts { language: language.into(), texts: texts.into() });
        self
    }
    /// A data pack file, by its path below `data/` (`gems/worldgen/biome/cave.json`). It
    /// takes the place of the game's own file there, if there is one.
    pub fn world_file(mut self, path: &str, contents: impl Into<Vec<u8>>) -> Content {
        self.world_files.push(WorldFile { path: path.into(), contents: contents.into(), mode: WorldFileMode::Replace });
        self
    }
    /// Change a part of one of the game's data pack files: objects are merged key by key,
    /// `null` takes a key out, anything else takes the old value's place.
    pub fn merge_world_file(mut self, path: &str, json: impl Into<Vec<u8>>) -> Content {
        self.world_files.push(WorldFile { path: path.into(), contents: json.into(), mode: WorldFileMode::Merge });
        self
    }
    /// Players walk into the Nether and back out with no loading screen, by any portal or teleport: on
    /// Java those of the newest version without mods, or with Flint's companion mod. From the next start
    /// of the server on. (`<plugin>/dimension_crossing/nether.json`; an older Flint takes no notice.)
    pub fn no_nether_loading_screen(self, plugin: &str) -> Content {
        let file = r#"{"between":["minecraft:overworld","minecraft:the_nether"],"loading_screen":false}"#;
        self.world_file(&format!("{plugin}/dimension_crossing/nether.json"), file)
    }

    /// A look that a biome can take on for a time ([`server::set_biome_looks`]), as the file
    /// `<plugin>/worldgen/biome_look/<name>.json`: `changes` is a JSON merge patch for the biome's
    /// own file, such as `{"temperature": 0.0, "effects": {"grass_color": "#90814d"}}`. Its whole
    /// name is `<plugin>:<name>`.
    pub fn biome_look(self, plugin: &str, name: &str, biome: &str, changes: &str) -> Content {
        self.world_file(&format!("{plugin}/worldgen/biome_look/{name}.json"), format!("{{\"of\":\"{biome}\",\"changes\":{changes}}}"))
    }
    /// Put things into a tag, the game's (`minecraft:logs`) or one of your own: blocks, items,
    /// kinds of entities and so on, vanilla's, yours and whole tags (`#minecraft:planks`). What
    /// the tag had stays in it. The game's own rules go by its tags: leaves hold on to blocks in
    /// `minecraft:logs`, and mobs walk around those in others.
    pub fn tag(mut self, kind: TagKind, tag: &str, members: &[&str]) -> Content {
        let folder = match kind {
            TagKind::Block => "block",
            TagKind::Item => "item",
            TagKind::EntityType => "entity_type",
            TagKind::Fluid => "fluid",
            TagKind::Biome => "worldgen/biome",
            TagKind::DamageType => "damage_type",
            TagKind::Structure => "worldgen/structure",
        };
        let tag = tag.trim_start_matches('#');
        let (namespace, name) = tag.split_once(':').unwrap_or(("minecraft", tag));
        let path = format!("{namespace}/tags/{folder}/{name}.json");
        // (No name of a thing has a character that JSON would want escaped.)
        let members = members.iter().map(|m| format!("\"{m}\"")).collect::<Vec<_>>().join(",");
        match self.world_files.iter_mut().find(|f| f.path == path && f.contents.starts_with(b"{\"values\":[\"")) {
            _ if members.is_empty() => {}
            Some(file) => {
                file.contents.truncate(file.contents.len() - 2);
                file.contents.extend(format!(",{members}]}}").into_bytes());
            }
            None => return self.world_file(&path, format!("{{\"values\":[{members}]}}")),
        }
        self
    }
    /// The plugin shows pictures on players' screens (`server::show_picture`).
    pub fn pictures(mut self) -> Content {
        self.pictures = true;
        self
    }
    /// A model to put into the world with `server::spawn_model`.
    pub fn model(mut self, model: CustomModel) -> Content {
        self.models.push(model);
        self
    }
    /// A sound to play with `server::play_sound`.
    pub fn sound(mut self, sound: CustomSound) -> Content {
        self.sounds.push(sound);
        self
    }
    /// A particle to show with `server::spawn_particle`.
    pub fn particle(mut self, particle: CustomParticle) -> Content {
        self.particles.push(particle);
        self
    }
    /// A mob of the plugin's own, to spawn with `server::spawn_entity`.
    pub fn mob(mut self, mob: CustomMob) -> Content {
        self.mobs.push(mob);
        self
    }
    /// A change to one of the game's own mobs: `MobChange::new("minecraft:zombie").health(40.0)`.
    pub fn mob_change(mut self, change: MobChange) -> Content {
        self.mob_changes.push(change);
        self
    }
    /// Another picture for one of the game's own blocks, items or mobs, for players of both
    /// editions: `PictureChange::new("block/stone", include_bytes!("../assets/stone.png"))`.
    pub fn picture_change(mut self, change: PictureChange) -> Content {
        self.picture_changes.push(change);
        self
    }
    /// Something to put into newly made land: ore, flowers and the like.
    pub fn land(mut self, addition: LandAddition) -> Content {
        self.land.push(addition);
        self
    }
    /// A change to one of the game's loot tables (or every table in a folder).
    pub fn loot(mut self, change: LootChange) -> Content {
        self.loot.push(change);
        self
    }
    pub fn recipe(mut self, recipe: CustomRecipe) -> Content {
        self.recipes.push(recipe);
        self
    }
    pub fn icon(mut self, icon: CustomIcon) -> Content {
        self.icons.push(icon);
        self
    }
    /// A picture to show behind the items of menus ([`ItemMenu::picture`]).
    pub fn menu_picture(mut self, picture: MenuPicture) -> Content {
        self.menu_pictures.push(picture);
        self
    }
    /// Add places for items to lie in on a screen that the plugin draws ([`DrawnText::items`]).
    pub fn item_board(mut self, board: ItemBoard) -> Content {
        self.item_boards.push(board);
        self
    }
    pub fn item(mut self, item: CustomItem) -> Content {
        self.items.push(item);
        self
    }
    pub fn block(mut self, block: CustomBlock) -> Content {
        self.blocks.push(block);
        self
    }
    /// A block with stairs and a slab of the same make, and the recipes that craft them from it
    /// as vanilla's are crafted. It wants the plugin's id, the block, and what the two are called
    /// before their "stairs" and "slab":
    ///
    /// <!-- code: let bricks: CustomBlock -->
    /// ```ignore
    /// // `gems:ruby_bricks`, `gems:ruby_brick_stairs` and `gems:ruby_brick_slab`
    /// .block_with_cuts("gems", bricks, "ruby_brick", "Ruby Brick")
    /// ```
    ///
    /// See [`CustomBlock::stairs`] for what they are like.
    pub fn block_with_cuts(self, plugin: &str, block: CustomBlock, name: &str, display_name: &str) -> Content {
        let [whole, stairs, slab] = [block.name.clone(), format!("{name}_stairs"), format!("{name}_slab")];
        let id = |name: &str| format!("{plugin}:{name}");
        let made = |name: &str, pattern: &[&str], count| CustomRecipe::shaped(name, pattern).key('#', &id(&whole)).makes(&id(name), count);
        let recipes = [made(&stairs, &["#  ", "## ", "###"], 4), made(&slab, &["###"], 6)];
        let cuts = [block.stairs(&stairs, &format!("{display_name} Stairs")), block.slab(&slab, &format!("{display_name} Slab"))];
        let all = std::iter::once(block).chain(cuts).fold(self, Content::block);
        recipes.into_iter().fold(all, Content::recipe)
    }
}

impl ChunkBlocks {
    /// The place in `palette` of the block at `x`, `z` (0 to 15) and height `y`; none above
    /// and below what the chunk holds, where all is air.
    pub fn at(&self, x: usize, y: i32, z: usize) -> Option<u16> {
        let layer = usize::try_from(y - self.min_y).ok()?;
        self.blocks.get(x + z * 16 + layer * 256).copied()
    }
    /// The block state there, as `server::get_block` names it.
    pub fn block(&self, x: usize, y: i32, z: usize) -> &str {
        self.at(x, y, z).and_then(|i| self.palette.get(i as usize)).map_or("minecraft:air", String::as_str)
    }
}

impl CustomIcon {
    /// A small picture to put in text. `texture` is a PNG file (`include_bytes!`), at
    /// most 64x64 and no wider than it is tall; it is shown as tall as a line of text.
    /// [`icon`] gives the text that shows it.
    pub fn new(name: &str, texture: &[u8]) -> CustomIcon {
        CustomIcon { name: name.to_string(), texture: texture.to_vec() }
    }
}

impl Drawing {
    /// Something to draw ([`Player::draw`]), in white: its name, where it is, and its shape.
    pub fn new(name: &str, at: Location, shape: DrawingShape) -> Drawing {
        Drawing { name: name.to_string(), dimension: at.dimension, at: at.point(), shape, color: 0xff_ffff, through_blocks: false, lasts: None }
    }
    pub fn line(name: &str, from: Location, to: impl Into<Vec3>) -> Drawing {
        Drawing::new(name, from, DrawingShape::Line(to.into()))
    }
    /// A line with a tip at its end.
    pub fn arrow(name: &str, from: Location, to: impl Into<Vec3>) -> Drawing {
        Drawing::new(name, from, DrawingShape::Arrow(to.into()))
    }
    /// The edges of a box, by two of its corners.
    pub fn edges(name: &str, corner: Location, across: impl Into<Vec3>) -> Drawing {
        Drawing::new(name, corner, DrawingShape::Box(across.into()))
    }
    /// The edges of the box around all blocks from the one to the other.
    pub fn blocks(name: &str, a: BlockPos, b: BlockPos) -> Drawing {
        let low = Location::in_dimension(a.dimension, a.x.min(b.x).into(), a.y.min(b.y).into(), a.z.min(b.z).into());
        let high = |a: i32, b: i32| f64::from(a.max(b)) + 1.0;
        Drawing::edges(name, low, Vec3::new(high(a.x, b.x), high(a.y, b.y), high(a.z, b.z)))
    }
    /// A level circle.
    pub fn circle(name: &str, middle: Location, radius: f32) -> Drawing {
        Drawing::new(name, middle, DrawingShape::Circle(radius))
    }
    /// A ball, as three circles.
    pub fn ball(name: &str, middle: Location, radius: f32) -> Drawing {
        Drawing::new(name, middle, DrawingShape::Ball(radius))
    }
    /// Words that stand above a place and turn to whoever looks, with `§` codes and line breaks.
    pub fn text(name: &str, at: Location, words: &str) -> Drawing {
        Drawing::new(name, at, DrawingShape::Text(words.to_string()))
    }
    /// `0xRRGGBB`. Java players see the lines in the colour of the block that comes closest to it.
    pub fn color(mut self, color: u32) -> Drawing {
        self.color = color;
        self
    }
    /// It is seen through blocks (on Bedrock only words are).
    pub fn through_blocks(mut self) -> Drawing {
        self.through_blocks = true;
        self
    }
    /// It is gone after so many ticks.
    pub fn lasts(mut self, ticks: u32) -> Drawing {
        self.lasts = Some(ticks);
        self
    }
}

impl MenuPicture {
    /// A picture to show behind the items of menus. `texture` is a PNG file (`include_bytes!`), at
    /// most 256x256, drawn as large as the game draws its own screens; it begins where the menu
    /// does, unless said otherwise ([`MenuPicture::at`]). One of 176 by `114 + 18 * rows` covers
    /// the whole menu.
    pub fn new(name: &str, texture: &[u8]) -> MenuPicture {
        MenuPicture { name: name.to_string(), texture: texture.to_vec(), left: 0, top: 0, layer: 0 }
    }
    /// How far its upper left corner lies to the right of the menu's and below it, -128 to 255.
    pub fn at(mut self, left: i32, top: i32) -> MenuPicture {
        (self.left, self.top) = (left, top);
        self
    }
    /// Where the cell of a slot begins, for a picture that marks one: slot 0 is at 7, 17.
    pub fn at_slot(self, slot: u32) -> MenuPicture {
        self.at(7 + slot as i32 % 9 * 18, 17 + slot as i32 / 9 * 18)
    }
    /// Which of a menu's pictures lies over which: 0 (at the bottom) to 7.
    pub fn layer(mut self, layer: u8) -> MenuPicture {
        self.layer = layer;
        self
    }
}

impl ItemBoard {
    /// Places for items over a text `width` wide and `height` high (9 for each line), added with
    /// [`ItemBoard::place`].
    pub fn new(name: &str, width: u32, height: u32) -> ItemBoard {
        ItemBoard { name: name.to_string(), width, height, places: Vec::new() }
    }
    /// A place `size` wide and high (16 in an inventory), with its upper left corner here.
    pub fn place(mut self, x: i32, y: i32, size: f32) -> ItemBoard {
        self.places.push(ItemPlace { x, y, size });
        self
    }
}

impl DrawnText {
    /// A screen for Java players drawn with letters, its lines `width` wide.
    pub fn new(width: u32) -> DrawnText {
        DrawnText { width, pieces: Vec::new(), close: Vec::new(), close_width: 150, over: None }
    }
    /// Something more on it, behind what is there.
    pub fn piece(mut self, piece: DrawnPiece) -> DrawnText {
        self.pieces.push(piece);
        self
    }
    /// The next line. Each is 9 high.
    pub fn line(self) -> DrawnText {
        self.piece(DrawnPiece::new("\n"))
    }
    /// What the button below is like that leaves the screen.
    pub fn close(mut self, width: u32, pieces: Vec<DrawnPiece>) -> DrawnText {
        (self.close, self.close_width) = (pieces, width);
        self
    }
    /// A look for items lies over it, which can move and have depth.
    pub fn model(mut self, id: &str) -> DrawnText {
        self.over = Some(DrawnOver::Model(id.to_string()));
        self
    }
    /// These items lie over it, in the places of a board ([`Content::item_board`]).
    pub fn items(mut self, board: &str, items: Vec<String>) -> DrawnText {
        self.over = Some(DrawnOver::Items(BoardItems { board: board.to_string(), items }));
        self
    }
}

impl DrawnPiece {
    /// White words in the game's own font.
    pub fn new(text: &str) -> DrawnPiece {
        DrawnPiece { text: text.to_string(), font: None, color: None, button: None, hint: None }
    }
    /// In a font of the packs (`gems:signs`).
    pub fn font(mut self, id: &str) -> DrawnPiece {
        self.font = Some(id.to_string());
        self
    }
    /// `#rrggbb` or one of the game's 16 (`gold`).
    pub fn color(mut self, color: &str) -> DrawnPiece {
        self.color = Some(color.to_string());
        self
    }
    /// A click here presses the form's button with this number, counted from 0.
    pub fn presses(mut self, button: u32) -> DrawnPiece {
        self.button = Some(button);
        self
    }
    /// Shown when it is pointed at.
    pub fn hint(mut self, hint: &str) -> DrawnPiece {
        self.hint = Some(hint.to_string());
        self
    }
}

impl CustomSound {
    /// A sound of this plugin's own: its name within the plugin (`chime` makes
    /// `<plugin id>:chime`) and a recording, an Ogg Vorbis file with one channel
    /// (`include_bytes!("chime.ogg")`). It is heard 16 blocks away and goes by the volume
    /// slider for blocks, unless said otherwise.
    pub fn new(name: &str, ogg: &[u8]) -> CustomSound {
        CustomSound { name: name.to_string(), files: vec![ogg.to_vec()], subtitle: None, range: None, category: SoundCategory::Block, long: false }
    }
    /// Another recording of it: one of them is picked at random each time.
    pub fn or(mut self, ogg: &[u8]) -> CustomSound {
        self.files.push(ogg.to_vec());
        self
    }
    /// What Java players with subtitles on read: `A gem rings`.
    pub fn subtitle(mut self, text: &str) -> CustomSound {
        self.subtitle = Some(text.to_string());
        self
    }
    /// How many blocks away it can be heard at volume 1, up to 256.
    pub fn range(mut self, blocks: u32) -> CustomSound {
        self.range = Some(blocks);
        self
    }
    /// The volume slider it goes by.
    pub fn category(mut self, category: SoundCategory) -> CustomSound {
        self.category = category;
        self
    }
    /// It takes longer than a few seconds, as music does.
    pub fn long(mut self) -> CustomSound {
        self.long = true;
        self
    }
}

impl BlockEffect {
    /// Particles that blocks give off (`server::set_block_effects`): `minecraft:flame`, or one of a
    /// plugin's own. One that hardly moves, from the middle of the block and about once a second,
    /// until something else is said here.
    pub fn particles(particle: &str) -> BlockEffect {
        let what = GivenParticles { particle: particle.to_string(), count: 1, spread: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, speed: 0.0 };
        BlockEffect { what: GivenOff::Particles(what), at: Vec3 { x: 0.5, y: 0.5, z: 0.5 }, every: 20 }
    }

    /// A sound that blocks make, about every five seconds until something else is said here.
    pub fn sound(sound: &str) -> BlockEffect {
        let what = GivenSound { sound: sound.to_string(), volume: 1.0, pitch: 1.0 };
        BlockEffect { what: GivenOff::Sound(what), at: Vec3 { x: 0.5, y: 0.5, z: 0.5 }, every: 100 }
    }

    /// The flame and the smoke of the game's own torches, for a block that looks like one
    /// (`CustomBlock::torch`).
    pub fn torch() -> Vec<BlockEffect> {
        ["minecraft:smoke", "minecraft:flame"].map(|p| BlockEffect::particles(p).at(0.5, 0.7, 0.5).every(12)).to_vec()
    }

    /// Where, in blocks from the lower corner of the block as its model stands as made (its front
    /// to the north). It turns with the block.
    pub fn at(mut self, x: f64, y: f64, z: f64) -> BlockEffect {
        self.at = Vec3 { x, y, z };
        self
    }

    /// Once in so many ticks, by chance.
    pub fn every(mut self, ticks: u32) -> BlockEffect {
        self.every = ticks;
        self
    }

    /// So many particles at once, this far from each other.
    pub fn many(mut self, count: u32, spread: [f64; 3]) -> BlockEffect {
        if let GivenOff::Particles(p) = &mut self.what {
            (p.count, p.spread) = (count, Vec3 { x: spread[0], y: spread[1], z: spread[2] });
        }
        self
    }

    /// The particles fly any way, about so many blocks a tick.
    pub fn speed(mut self, speed: f32) -> BlockEffect {
        if let GivenOff::Particles(p) = &mut self.what {
            p.speed = speed;
        }
        self
    }

    /// One particle at a time that flies this way, so many blocks a tick: `[0.0, 0.0, -0.1]` is out
    /// of the block's front, whichever way it faces.
    pub fn flies(mut self, way: [f64; 3]) -> BlockEffect {
        if let GivenOff::Particles(p) = &mut self.what {
            (p.count, p.speed, p.spread) = (0, 1.0, Vec3 { x: way[0], y: way[1], z: way[2] });
        }
        self
    }

    /// How loud a sound is, 1 as the game's own.
    pub fn volume(mut self, volume: f32) -> BlockEffect {
        if let GivenOff::Sound(s) = &mut self.what {
            s.volume = volume;
        }
        self
    }

    /// How high a sound is, 0.5 to 2.
    pub fn pitch(mut self, pitch: f32) -> BlockEffect {
        if let GivenOff::Sound(s) = &mut self.what {
            s.pitch = pitch;
        }
        self
    }
}

impl CustomParticle {
    /// A particle of this plugin's own: its name within the plugin (`spark` makes
    /// `<plugin id>:spark`) and its picture, a PNG file as wide as it is high
    /// (`include_bytes!`), at most 64x64, or up to 32 such pictures one below the other. It is
    /// 0.2 blocks wide, lives for about a second and hovers, until something else is said here.
    pub fn new(name: &str, texture: &[u8]) -> CustomParticle {
        CustomParticle {
            name: name.to_string(),
            texture: texture.to_vec(),
            size: 0.2,
            end_size: None,
            min_life: 16,
            max_life: 24,
            gravity: 0.0,
            drag: 0.0,
            spin: 0.0,
            glows: false,
            fades: false,
            file: None,
        }
    }
    /// A whole effect from a file, `include_bytes!("magic.particle.json")`, as Bedrock's resource packs have them and the
    /// free editor Snowstorm makes them, and the picture that goes with it (at most 512x512). Players of both editions see
    /// it. The file says how many particles come and how they fly: spawn it with a count of 1.
    pub fn from_file(name: &str, texture: &[u8], file: &[u8]) -> CustomParticle {
        CustomParticle { file: Some(file.to_vec()), ..CustomParticle::new(name, texture) }
    }
    /// How wide and high it is, in blocks.
    pub fn size(mut self, blocks: f32) -> CustomParticle {
        self.size = blocks;
        self
    }
    /// How large it is at the end of its life: it grows or shrinks on the way there.
    pub fn end_size(mut self, blocks: f32) -> CustomParticle {
        self.end_size = Some(blocks);
        self
    }
    /// How many ticks it lives, each one as long as chance has it between these two (at most 200).
    pub fn life(mut self, min: u32, max: u32) -> CustomParticle {
        (self.min_life, self.max_life) = (min, max);
        self
    }
    /// How much its fall gains each tick: 0.04 falls like a dropped item, less than 0 rises.
    pub fn gravity(mut self, blocks: f32) -> CustomParticle {
        self.gravity = blocks;
        self
    }
    /// How much of its speed the air takes each tick, from 0 to 1.
    pub fn drag(mut self, part: f32) -> CustomParticle {
        self.drag = part;
        self
    }
    /// How many degrees it turns each tick, to either side; such particles start at any angle.
    pub fn spin(mut self, degrees: f32) -> CustomParticle {
        self.spin = degrees;
        self
    }
    /// As bright at night as by day.
    pub fn glows(mut self) -> CustomParticle {
        self.glows = true;
        self
    }
    /// It fades away during its life.
    pub fn fades(mut self) -> CustomParticle {
        self.fades = true;
        self
    }
}

impl CustomSong {
    /// A song of this plugin's own: its name within the plugin (`waltz` makes
    /// `<plugin id>:waltz`), the sound it is (one of the plugin's by its name, or any other by its
    /// id, `minecraft:music_disc.cat`) and what players read as it starts: `Ruby - Waltz`. It
    /// plays as long as its recording is, and a comparator reads 15 from it.
    pub fn new(name: &str, sound: &str, title: &str) -> CustomSong {
        CustomSong { name: name.into(), sound: sound.into(), title: title.into(), seconds: None, comparator: 15 }
    }
    /// How long it plays. Flint can tell of this plugin's own sounds only.
    pub fn seconds(mut self, seconds: f32) -> CustomSong {
        self.seconds = Some(seconds);
        self
    }
    /// What a comparator reads from a jukebox with its disc in, 0 to 15.
    pub fn comparator(mut self, signal: u8) -> CustomSong {
        self.comparator = signal;
        self
    }
}

impl CustomHorn {
    /// A call for goat horns: its name within the plugin, the sound it is (one of the plugin's
    /// by its name, or any other by its id) and what the horn's tooltip says. It is heard 256
    /// blocks away and takes 7 seconds, as the game's do.
    pub fn new(name: &str, sound: &str, title: &str) -> CustomHorn {
        CustomHorn { name: name.into(), sound: sound.into(), title: title.into(), seconds: 7.0, range: 256.0 }
    }
    /// How long a player holds it up, and until any horn sounds for them again.
    pub fn seconds(mut self, seconds: f32) -> CustomHorn {
        self.seconds = seconds;
        self
    }
    /// How far away it is heard, in blocks.
    pub fn range(mut self, blocks: f32) -> CustomHorn {
        self.range = blocks;
        self
    }
}

impl CustomPainting {
    /// A painting: its name within the plugin, its picture (a PNG with the painting's
    /// proportions, 16 pixels to a block like the game's or more) and how many blocks wide and
    /// high it is. Only its own item becomes it ([`ItemStack::painting`]), unless you say
    /// [`CustomPainting::common`].
    pub fn new(name: &str, picture: &[u8], width: u8, height: u8) -> CustomPainting {
        CustomPainting { name: name.into(), picture: picture.into(), width, height, title: None, author: None, common: false }
    }
    /// What its item's tooltip says it is called.
    pub fn title(mut self, title: &str) -> CustomPainting {
        self.title = Some(title.into());
        self
    }
    /// Who painted it, for the tooltip.
    pub fn author(mut self, author: &str) -> CustomPainting {
        self.author = Some(author.into());
        self
    }
    /// The game's own painting items turn into it by chance too.
    pub fn common(mut self) -> CustomPainting {
        self.common = true;
        self
    }
}

impl CustomMob {
    /// A mob of this plugin's own: its name within the plugin (`ruby_knight` makes
    /// `<plugin id>:ruby_knight`), what players read, and the game's mob it moves, thinks and
    /// is hit as (`"minecraft:zombie"`). It is that mob in every way until you say otherwise.
    pub fn new(name: &str, display_name: &str, made_like: &str) -> CustomMob {
        CustomMob {
            name: name.to_string(),
            display_name: display_name.to_string(),
            made_like: made_like.to_string(),
            look: MobLook::Same,
            attributes: Vec::new(),
            data: None,
            drops: None,
            experience: None,
            fireproof: false,
            burns_in_daylight: None,
            sounds: MobSounds { ambient: None, hurt: None, death: None },
            spawns: Vec::new(),
            egg: None,
        }
    }
    /// It looks like a person with this skin: PNG file bytes laid out as a player's skin
    /// (64x64, with arms four pixels wide).
    pub fn person(mut self, skin: &[u8]) -> CustomMob {
        self.look = MobLook::Person(skin.to_vec());
        self
    }
    /// The same with arms three pixels wide.
    pub fn slim_person(mut self, skin: &[u8]) -> CustomMob {
        self.look = MobLook::SlimPerson(skin.to_vec());
        self
    }
    /// It has a shape and movements of its own ([`MobShape::new`]).
    pub fn shape(mut self, shape: MobShape) -> CustomMob {
        self.look = MobLook::Shape(shape);
        self
    }
    /// The base value of any attribute (`"minecraft:follow_range"`).
    pub fn attribute(mut self, name: &str, base: f64) -> CustomMob {
        self.attributes.push((name.to_string(), base));
        self
    }
    /// How much it takes to kill it, in half hearts (a zombie has 20).
    pub fn health(self, half_hearts: f64) -> CustomMob {
        self.attribute("minecraft:max_health", half_hearts)
    }
    /// How fast it walks (a zombie 0.23, an iron golem 0.25, a horse about 0.225).
    pub fn speed(self, speed: f64) -> CustomMob {
        self.attribute("minecraft:movement_speed", speed)
    }
    /// How hard it hits with its bare hands, in half hearts, for a mob that does (a zombie 3).
    pub fn damage(self, half_hearts: f64) -> CustomMob {
        self.attribute("minecraft:attack_damage", half_hearts)
    }
    /// How big it is, times its usual size (0.0625 to 16).
    pub fn size(self, times: f64) -> CustomMob {
        self.attribute("minecraft:scale", times)
    }
    /// More that every new one is given, as `/summon` takes it:
    /// `{equipment:{mainhand:{id:"minecraft:iron_sword"}}}`.
    pub fn data(mut self, snbt: &str) -> CustomMob {
        self.data = Some(snbt.to_string());
        self
    }
    /// It drops between `min` and `max` of this item, in place of what the mob it is made
    /// like drops. Say it once for each item.
    pub fn drops(mut self, item: &str, min: u8, max: u8) -> CustomMob {
        self.drops.get_or_insert_default().push(BlockDrop { item: item.to_string(), min, max, chance: None });
        self
    }
    /// Sometimes it drops one of this item, at a chance from 0 to 1, whatever else it drops.
    pub fn may_drop(mut self, item: &str, chance: f32) -> CustomMob {
        self.drops.get_or_insert_default().push(BlockDrop { item: item.to_string(), min: 1, max: 1, chance: Some(chance) });
        self
    }
    /// It drops nothing but what it holds and wears.
    pub fn drops_nothing(mut self) -> CustomMob {
        self.drops = Some(Vec::new());
        self
    }
    /// The experience a player gets for killing it.
    pub fn experience(mut self, points: u32) -> CustomMob {
        self.experience = Some(points);
        self
    }
    /// Neither fire nor lava hurts it, and daylight does not set it on fire.
    pub fn fireproof(mut self) -> CustomMob {
        self.fireproof = true;
        self
    }
    /// Whether daylight sets it on fire, as it does zombies.
    pub fn burns_in_daylight(mut self, burns: bool) -> CustomMob {
        self.burns_in_daylight = Some(burns);
        self
    }
    /// The sounds it makes now and then, when it is hurt and when it dies: the game's
    /// (`"minecraft:entity.villager.ambient"`) or your own (`"gems:growl"`); `""` is silence.
    pub fn sounds(mut self, ambient: &str, hurt: &str, death: &str) -> CustomMob {
        self.sounds = MobSounds { ambient: Some(ambient.to_string()), hurt: Some(hurt.to_string()), death: Some(death.to_string()) };
        self
    }
    /// It turns up by itself in these biomes (`"minecraft:plains"`, `"#minecraft:is_forest"`),
    /// `min` to `max` at once, when and where the game lets the mob it is made like. `weight`
    /// is how often it is picked among the others there (a zombie has 90, an enderman 10).
    pub fn spawns(mut self, biomes: &[&str], weight: u16, min: u8, max: u8) -> CustomMob {
        self.spawns.push(MobSpawn { biomes: biomes.iter().map(|b| b.to_string()).collect(), weight, min, max });
        self
    }
    /// It has a spawn egg with this picture (PNG file bytes, square, 16x16 to 64x64): an item
    /// `<plugin id>:<name>_spawn_egg`.
    pub fn egg(mut self, texture: &[u8]) -> CustomMob {
        self.egg = Some(texture.to_vec());
        self
    }
}

impl MobChange {
    /// A change to all of one of the game's own mobs (`"minecraft:zombie"`). Whatever you do not
    /// name stays as it is. What they drop is changed by a [`LootChange`].
    pub fn new(mob: &str) -> MobChange {
        MobChange {
            mob: mob.to_string(),
            attributes: Vec::new(),
            experience: None,
            fireproof: None,
            burns_in_daylight: None,
            sounds: MobSounds { ambient: None, hurt: None, death: None },
            spawns: Vec::new(),
        }
    }
    /// They turn up by themselves in these biomes (`"minecraft:plains"`, `"#minecraft:is_forest"`,
    /// `"*"` for all) so often and so many at once, instead of as the game has it there. `weight`
    /// is how often they are picked among the others there (a zombie has 90, an enderman 10).
    /// Other biomes stay as they are; where you name one twice, the last counts.
    pub fn spawns(mut self, biomes: &[&str], weight: u16, min: u8, max: u8) -> MobChange {
        self.spawns.push(MobSpawn { biomes: biomes.iter().map(|b| b.to_string()).collect(), weight, min, max });
        self
    }
    /// They do not turn up by themselves in these biomes (`"*"`: nowhere). Spawners, structures,
    /// eggs and commands still bring them.
    pub fn never_spawns(self, biomes: &[&str]) -> MobChange {
        self.spawns(biomes, 0, 1, 1)
    }
    /// The base value of any attribute (`"minecraft:follow_range"`).
    pub fn attribute(mut self, name: &str, base: f64) -> MobChange {
        self.attributes.push((name.to_string(), base));
        self
    }
    /// How much it takes to kill one, in half hearts (a zombie has 20).
    pub fn health(self, half_hearts: f64) -> MobChange {
        self.attribute("minecraft:max_health", half_hearts)
    }
    /// How fast they walk (a zombie 0.23, an iron golem 0.25).
    pub fn speed(self, speed: f64) -> MobChange {
        self.attribute("minecraft:movement_speed", speed)
    }
    /// How hard they hit with their bare hands, in half hearts, if they do (a zombie 3).
    pub fn damage(self, half_hearts: f64) -> MobChange {
        self.attribute("minecraft:attack_damage", half_hearts)
    }
    /// How big they are, times their usual size (0.0625 to 16).
    pub fn size(self, times: f64) -> MobChange {
        self.attribute("minecraft:scale", times)
    }
    /// The experience a player gets for killing one.
    pub fn experience(mut self, points: u32) -> MobChange {
        self.experience = Some(points);
        self
    }
    /// Whether fire and lava cannot hurt them.
    pub fn fireproof(mut self, fireproof: bool) -> MobChange {
        self.fireproof = Some(fireproof);
        self
    }
    /// Whether daylight sets them on fire, as it does zombies.
    pub fn burns_in_daylight(mut self, burns: bool) -> MobChange {
        self.burns_in_daylight = Some(burns);
        self
    }
    /// The sounds they make now and then, when they are hurt and when they die: the game's
    /// (`"minecraft:entity.villager.ambient"`) or your own (`"gems:growl"`); `""` is silence.
    pub fn sounds(mut self, ambient: &str, hurt: &str, death: &str) -> MobChange {
        self.sounds = MobSounds { ambient: Some(ambient.to_string()), hurt: Some(hurt.to_string()), death: Some(death.to_string()) };
        self
    }
}

impl PictureChange {
    /// Another picture (PNG) for something of the game's own, by its name in Java's resource
    /// packs, without `textures/` and `.png`: `block/stone`, `item/apple`,
    /// `entity/pig/pig_temperate`. Things lie in it where they lie in the game's own.
    pub fn new(picture: &str, texture: impl Into<Vec<u8>>) -> PictureChange {
        PictureChange { picture: picture.to_string(), texture: texture.into(), moves: None }
    }
    /// It is a column of pictures, one below the other: `PictureMoves::every(4)`.
    pub fn moves(mut self, how: PictureMoves) -> PictureChange {
        self.moves = Some(how);
        self
    }
}

impl MobShape {
    /// A shape for a mob, as Blockbench exports a "Bedrock Entity": its geometry
    /// (`include_str!("beetle.geo.json")`) and its picture (`include_bytes!("beetle.png")`,
    /// each side 16 to 512 pixels).
    pub fn new(geometry_json: &str, png: &[u8]) -> MobShape {
        MobShape { geometry: geometry_json.to_string(), texture: png.to_vec(), animations: None, head: None, armour: false }
    }
    /// Its movements (`include_str!("beetle.animation.json")`). `idle`, `walk`, `attack`,
    /// `hurt` and `death` play by themselves, others with [`Entity::play`].
    /// One that sleeps is laid on its back in its bed, which takes no animation.
    pub fn animations(mut self, animations_json: &str) -> MobShape {
        self.animations = Some(animations_json.to_string());
        self
    }
    /// The bone that turns to where the mob looks.
    pub fn head(mut self, bone: &str) -> MobShape {
        self.head = Some(bone.to_string());
        self
    }
    /// The armour it wears is drawn on it: on its bones `head`, `body`, `rightArm`, `leftArm`,
    /// `rightLeg` and `leftLeg`, which are best about as large as a person's.
    pub fn armour(mut self) -> MobShape {
        self.armour = true;
        self
    }
}

impl CustomModel {
    /// A model of this plugin's own: its name within the plugin (`cog` makes
    /// `<plugin id>:cog`) and its shape as a Java block model's JSON
    /// (`include_str!("cog.json")`, as Blockbench exports it). Add the pictures its
    /// faces name with `texture`.
    pub fn new(name: &str, model_json: &str) -> CustomModel {
        CustomModel { name: name.to_string(), model: model_json.to_string(), textures: Vec::new(), moves: None }
    }
    /// The picture a face names as `#key`: PNG file bytes, square, 16x16 to 256x256.
    pub fn texture(mut self, key: &str, png: &[u8]) -> CustomModel {
        self.textures.push((key.to_string(), png.to_vec()));
        self
    }
    /// Its pictures that are taller than wide move, as those of a block do (`CustomBlock::moves`).
    pub fn moves(mut self, how: PictureMoves) -> CustomModel {
        self.moves = Some(how);
        self
    }
}

impl PictureMoves {
    /// Each picture of the column is seen for so many ticks, from top to bottom and again.
    pub fn every(ticks: u16) -> PictureMoves {
        PictureMoves { ticks, blend: false, order: Vec::new() }
    }
    /// Each goes over into the next, in place of jumping to it.
    pub fn blend(mut self) -> PictureMoves {
        self.blend = true;
        self
    }
    /// In this order, counted from 0 at the top; one may come more than once.
    pub fn order(mut self, pictures: &[u16]) -> PictureMoves {
        self.order = pictures.to_vec();
        self
    }
}

impl WornModel {
    /// One of your models as it is made, on the trunk of a player: `WornModel::new("pack")`.
    pub fn new(model: &str) -> WornModel {
        WornModel { model: model.into(), part: WornOn::Body, offset: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, pose: ModelPose::UPRIGHT, scale: 1.0 }
    }
    /// So many blocks to the wearer's right, up and behind them.
    pub fn moved(mut self, right: f64, up: f64, behind: f64) -> WornModel {
        self.offset = Vec3 { x: right, y: up, z: behind };
        self
    }
    /// Turned round its middle.
    pub fn posed(mut self, pose: ModelPose) -> WornModel {
        self.pose = pose;
        self
    }
    /// So large, where 1 is as made.
    pub fn scaled(mut self, scale: f32) -> WornModel {
        self.scale = scale;
        self
    }
}

impl ModelPose {
    /// Standing as it was made.
    pub const UPRIGHT: ModelPose = ModelPose { x: 0.0, y: 0.0 };
    /// Turned `x` degrees round the east-west line, then `y` round the vertical, as a
    /// block state's model is.
    pub fn new(x: f32, y: f32) -> ModelPose {
        ModelPose { x, y }
    }
    /// A model made lying along y (a shaft standing up) turned to lie along `axis`, as a
    /// log is.
    pub fn along(axis: ModelAxis) -> ModelPose {
        match axis {
            ModelAxis::X => ModelPose { x: 90.0, y: 90.0 },
            ModelAxis::Y => ModelPose::UPRIGHT,
            ModelAxis::Z => ModelPose { x: 90.0, y: 0.0 },
        }
    }
    /// A model made facing north turned to face `direction`, as a dispenser is.
    pub fn facing(direction: Direction) -> ModelPose {
        match direction {
            Direction::North => ModelPose::UPRIGHT,
            Direction::East => ModelPose { x: 0.0, y: 90.0 },
            Direction::South => ModelPose { x: 0.0, y: 180.0 },
            Direction::West => ModelPose { x: 0.0, y: 270.0 },
            Direction::Up => ModelPose { x: 270.0, y: 0.0 },
            Direction::Down => ModelPose { x: 90.0, y: 0.0 },
        }
    }
}

impl BlockHolds {
    /// Room for items in `slots` places (1 to 54) that players do not see: only the plugin,
    /// hoppers and commands reach them.
    pub fn new(slots: u8) -> BlockHolds {
        BlockHolds { slots, opens: false, takes: None, gives: None }
    }
    /// `rows` rows of nine slots (1 to 6) in a chest screen for whoever uses the block. (A
    /// Bedrock screen always has three rows or six; items stay only in the ones there are.)
    pub fn chest(rows: u8) -> BlockHolds {
        BlockHolds { slots: rows.saturating_mul(9), opens: true, takes: None, gives: None }
    }
    /// The slots hoppers (and [`server::insert_item`]) put items in, counted from 0; all of
    /// them unless you say. An empty list keeps hoppers from filling the block.
    pub fn takes(mut self, slots: impl IntoIterator<Item = u8>) -> BlockHolds {
        self.takes = Some(slots.into_iter().collect());
        self
    }
    /// The slots hoppers (and [`server::extract_item`]) take items from; all of them unless
    /// you say.
    pub fn gives(mut self, slots: impl IntoIterator<Item = u8>) -> BlockHolds {
        self.gives = Some(slots.into_iter().collect());
        self
    }
}

impl BlockValue {
    /// A value of a block's own property ([`CustomBlock::property`]). The block looks and
    /// shines as it does by itself, but for what you give here.
    pub fn new(name: &str) -> BlockValue {
        BlockValue {
            name: name.to_string(),
            texture: None,
            top: None,
            bottom: None,
            front: None,
            back: None,
            left: None,
            right: None,
            model: None,
            light: None,
            drops: None,
        }
    }
    /// Another picture for the sides then (PNG file bytes).
    pub fn texture(mut self, texture: &[u8]) -> BlockValue {
        self.texture = Some(texture.to_vec());
        self
    }
    /// Another picture for the top then.
    pub fn top(mut self, texture: &[u8]) -> BlockValue {
        self.top = Some(texture.to_vec());
        self
    }
    /// Another picture for the underside then.
    pub fn bottom(mut self, texture: &[u8]) -> BlockValue {
        self.bottom = Some(texture.to_vec());
        self
    }
    /// Another picture for the front then.
    pub fn front(mut self, texture: &[u8]) -> BlockValue {
        self.front = Some(texture.to_vec());
        self
    }
    /// Another picture for the side across from the front then.
    pub fn back(mut self, texture: &[u8]) -> BlockValue {
        self.back = Some(texture.to_vec());
        self
    }
    /// Another picture for the side to the left of who looks at the front then.
    pub fn left(mut self, texture: &[u8]) -> BlockValue {
        self.left = Some(texture.to_vec());
        self
    }
    /// Another picture for the side to the right then.
    pub fn right(mut self, texture: &[u8]) -> BlockValue {
        self.right = Some(texture.to_vec());
        self
    }
    /// The model it is drawn with then.
    pub fn model(mut self, name: &str) -> BlockValue {
        self.model = Some(name.to_string());
        self
    }
    /// The light it gives off then, 0 to 15.
    pub fn light(mut self, level: u8) -> BlockValue {
        self.light = Some(level);
        self
    }
    /// What the block drops then in place of its own drops: between `min` and `max` of an item
    /// (the block's own id is its item). Call it again for more items.
    pub fn drops(mut self, item: &str, min: u8, max: u8) -> BlockValue {
        self.drops.get_or_insert_default().push(BlockDrop { item: item.to_string(), min, max, chance: None });
        self
    }
    /// Sometimes the block drops one of this item then, at a chance from 0 to 1.
    pub fn may_drop(mut self, item: &str, chance: f32) -> BlockValue {
        self.drops.get_or_insert_default().push(BlockDrop { item: item.to_string(), min: 1, max: 1, chance: Some(chance) });
        self
    }
    /// The block drops nothing then.
    pub fn drops_nothing(mut self) -> BlockValue {
        self.drops = Some(Vec::new());
        self
    }
}

/// The value one property of a block has, from its id as events and
/// [`server::get_block`] give it: `block_property("gems:crusher[lit=true]", "lit")` is
/// `Some("true")`.
pub fn block_property<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let states = block.split_once('[')?.1.strip_suffix(']')?;
    states.split(',').find_map(|s| s.split_once('=').filter(|(k, _)| *k == name)).map(|(_, v)| v)
}

/// What presses a pressure plate of a plugin's own ([`CustomBlock::pressure_plate`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressedBy {
    /// Everything that gets onto it, dropped items and arrows too, as one of wood.
    Anything,
    /// Players and mobs, as one of stone.
    Mobs,
    /// Everything, and the more there is on it the stronger its signal, as one of gold.
    Weight,
}

impl CustomBlock {
    /// A block of this plugin's own: its name within the plugin (`ruby_block` makes
    /// `<plugin id>:ruby_block`, the id of the block and of the item that places it),
    /// the name players see, and the picture on its sides as PNG file bytes
    /// (`include_bytes!("ruby_block.png")`, square, 16x16 like the game's own).
    ///
    /// It starts out like stone (hardness 1.5, a pickaxe digs it quickly), gives off no
    /// light, and drops itself whatever breaks it.
    pub fn new(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock {
            name: name.to_string(),
            display_name: display_name.to_string(),
            texture: texture.to_vec(),
            top: None,
            bottom: None,
            front: None,
            back: None,
            left: None,
            right: None,
            material: BlockMaterial::Stone,
            hardness: 1.5,
            blast_resistance: 6.0,
            light: 0,
            needs: ToolLevel::Hand,
            drops: BlockDrops::Itself,
            turns: BlockTurn::Fixed,
            emits_redstone: false,
            fireproof: false,
            look: BlockLook::Solid,
            model: None,
            shape: BlockShape::Cube,
            holds: None,
            properties: Vec::new(),
            waterlogs: false,
            keeps_data: false,
            plant: None,
            growth: None,
            item_texture: None,
            redstone_only: false,
            moves: None,
            sapling: None,
            decays: false,
            item_traits: None,
            fluid: None,
            climbable: false,
            sounds: None,
            places: Vec::new(),
            seats: Vec::new(),
        }
    }
    /// Stairs that go with this block: made of the same, as hard, with its pictures. They are
    /// placed, turned upside down, joined at corners and filled with water as vanilla's are, and
    /// join vanilla's too. `Content::block_with_cuts` adds them with their recipe.
    ///
    /// Java's game has room for four kinds of stairs and four of slabs, all plugins of a server
    /// together. Entities show Java players any more ("Room for more blocks" in the guide).
    pub fn stairs(&self, name: &str, display_name: &str) -> CustomBlock {
        self.cut(name, display_name, BlockShape::Stairs)
    }
    /// A slab that goes with this block, which lies in the lower half of its place or the
    /// upper, and two of which fill it.
    pub fn slab(&self, name: &str, display_name: &str) -> CustomBlock {
        self.cut(name, display_name, BlockShape::Halves)
    }
    /// A wall that goes with this block, which joins walls, panes, fence gates and full blocks as
    /// vanilla's do. It has this block's picture for its sides on all of it.
    ///
    /// <!-- code: let content: Content; let bricks: CustomBlock -->
    /// ```ignore
    /// content.block(bricks.wall("ruby_brick_wall", "Ruby Brick Wall"))
    /// ```
    ///
    /// Java's game has room for 16 fences and walls, all plugins of a server together. Entities
    /// show Java players any more.
    pub fn wall(&self, name: &str, display_name: &str) -> CustomBlock {
        CustomBlock { top: None, bottom: None, ..self.cut(name, display_name, BlockShape::Wall) }
    }
    /// A fence of this plugin's own, with the picture of what it is made of (planks). It starts
    /// out like one of oak: it joins the game's wooden fences, all fence gates and full blocks.
    /// One of another material ([`CustomBlock::material`]) joins those of nether bricks
    /// instead. Things on a lead can be tied to it. The room for its look on Java is that of
    /// [`CustomBlock::wall`].
    pub fn fence(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { waterlogs: true, ..CustomBlock::swinging(name, display_name, texture, BlockShape::Fence) }.hardness(2.0)
    }
    /// A pane of this plugin's own, as of glass or iron bars. The picture lies across all of it
    /// and may have holes; `edge` is the one its narrow sides have the middle of. It breaks as
    /// easily as glass until [`CustomBlock::hardness`] says otherwise. Java's game has room for
    /// four, all plugins of a server together; entities show Java players any more.
    pub fn pane(name: &str, display_name: &str, texture: &[u8], edge: &[u8]) -> CustomBlock {
        CustomBlock { waterlogs: true, top: Some(edge.to_vec()), ..CustomBlock::swinging(name, display_name, texture, BlockShape::Pane) }
            .material(BlockMaterial::Stone)
            .hardness(0.3)
    }
    /// A sheet on the ground, a sixteenth of a block high, that nobody bumps into: a pad, a cloth,
    /// a carpet. It lies on anything but air and drops when that goes. It starts out like wool, and
    /// can have a model, turns and properties like any other block.
    ///
    /// Java's game has room for 76 looks of sheets, plates and rails, all plugins of a server
    /// together: a sheet takes one for each way it turns and each value of its properties, a plate
    /// two, a plain rail ten and any other rail twelve. Entities show Java players any more.
    pub fn thin(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { shape: BlockShape::Thin, look: BlockLook::SeeThrough, ..CustomBlock::new(name, display_name, texture) }
            .material(BlockMaterial::Wool)
            .hardness(0.1)
    }
    /// A pressure plate of this plugin's own, which works as one of vanilla's does. Its picture
    /// covers it (the outer pixels are its sides); [`CustomBlock::pressed`] gives it another one
    /// while it is pressed. [`Plugin::on_plate_press`] tells of who gets onto it.
    ///
    /// <!-- code: let bricks: &'static [u8]; let glowing: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::pressure_plate("ruby_plate", "Ruby Plate", bricks, PressedBy::Mobs).pressed(glowing)
    /// ```
    pub fn pressure_plate(name: &str, display_name: &str, texture: &[u8], by: PressedBy) -> CustomBlock {
        let (shape, material) = match by {
            PressedBy::Anything => (BlockShape::Plate, BlockMaterial::Wood),
            PressedBy::Mobs => (BlockShape::MobPlate, BlockMaterial::Stone),
            PressedBy::Weight => (BlockShape::CountingPlate, BlockMaterial::Metal),
        };
        CustomBlock::swinging(name, display_name, texture, shape).material(material).hardness(0.5)
    }
    /// The picture of a pressure plate while it is pressed.
    pub fn pressed(self, texture: &[u8]) -> CustomBlock {
        self.top(texture)
    }
    /// A rail of this plugin's own, which joins vanilla's and carries carts as they do. The
    /// pictures are seen from above with the north at the top: one that runs from the north to the
    /// south, and one that goes round the corner from the south to the east.
    pub fn rail(name: &str, display_name: &str, straight: &[u8], corner: &[u8]) -> CustomBlock {
        CustomBlock::on_rails(name, display_name, straight, corner, BlockShape::Rail)
    }
    /// A rail that speeds carts up while it has redstone power and stops them while it has none.
    /// It has a picture without power and one with it, and hands its power on to others of its
    /// own kind only.
    pub fn powered_rail(name: &str, display_name: &str, off: &[u8], on: &[u8]) -> CustomBlock {
        CustomBlock::on_rails(name, display_name, off, on, BlockShape::PoweredRail)
    }
    /// A rail that sets carts off while it has power, as vanilla's activator rail does.
    pub fn activator_rail(name: &str, display_name: &str, off: &[u8], on: &[u8]) -> CustomBlock {
        CustomBlock::on_rails(name, display_name, off, on, BlockShape::ActivatorRail)
    }
    /// A rail that gives off redstone while a cart is on it, as vanilla's detector rail does.
    pub fn detector_rail(name: &str, display_name: &str, off: &[u8], on: &[u8]) -> CustomBlock {
        CustomBlock::on_rails(name, display_name, off, on, BlockShape::DetectorRail)
    }
    fn on_rails(name: &str, display_name: &str, texture: &[u8], other: &[u8], shape: BlockShape) -> CustomBlock {
        CustomBlock { waterlogs: true, top: Some(other.to_vec()), ..CustomBlock::swinging(name, display_name, texture, shape) }
            .material(BlockMaterial::Metal)
            .hardness(0.7)
    }
    /// A door of this plugin's own, which is placed, opened by hand and by redstone, and used by
    /// villagers as vanilla's are. It wants a picture for its lower half and one for its upper,
    /// as they are with the hinge on the left; they may have holes.
    ///
    /// <!-- code: let lower: &'static [u8]; let upper: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::door("ruby_door", "Ruby Door", lower, upper).material(BlockMaterial::Metal)
    /// ```
    ///
    /// It starts out like oak. What it is made of ([`CustomBlock::material`]) says how it
    /// sounds: metal and stone like copper, the rest like oak, and one that only redstone opens
    /// ([`CustomBlock::redstone_only`]) like iron. Its item has a picture made of the two, or
    /// its own ([`CustomBlock::item_texture`]).
    ///
    /// Java's game has room for eight plugin doors that sound like oak, eight like copper and one
    /// like iron, all plugins of a server together, and for as many trapdoors. Entities show Java
    /// players any more.
    pub fn door(name: &str, display_name: &str, lower: &[u8], upper: &[u8]) -> CustomBlock {
        CustomBlock { top: Some(upper.to_vec()), ..CustomBlock::swinging(name, display_name, lower, BlockShape::Door) }
    }
    /// A trapdoor of this plugin's own, with one picture for all of it. The picture's first row
    /// lies at the hinge. For the rest it is as [`CustomBlock::door`] is, and water can stand
    /// in it.
    pub fn trapdoor(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { waterlogs: true, ..CustomBlock::swinging(name, display_name, texture, BlockShape::Trapdoor) }
    }
    /// A fence gate of this plugin's own, with the picture of what it is made of (planks). It
    /// always opens by hand and sounds like oak. Java's game has room for eight; entities show Java players any more.
    pub fn gate(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock::swinging(name, display_name, texture, BlockShape::Gate)
    }
    fn swinging(name: &str, display_name: &str, texture: &[u8], shape: BlockShape) -> CustomBlock {
        CustomBlock { look: BlockLook::SeeThrough, shape, ..CustomBlock::new(name, display_name, texture) }.material(BlockMaterial::Wood).hardness(3.0)
    }
    /// Only redstone opens this door or trapdoor, no hand, as with those of iron.
    pub fn redstone_only(mut self) -> CustomBlock {
        self.redstone_only = true;
        self
    }
    /// Its pictures that are taller than wide move: `PictureMoves::every(4)`. Such a picture is a
    /// column of square ones, one below the other in the same PNG.
    pub fn moves(mut self, how: PictureMoves) -> CustomBlock {
        self.moves = Some(how);
        self
    }
    /// A ladder of this plugin's own, with one picture that has holes between its rungs. It hangs on
    /// the sides of full blocks, and everybody climbs on it. It starts out like vanilla's.
    ///
    /// Java's game has room for 16 of them, all plugins of a server together: they share 67 looks with
    /// plants one climbs in ([`CustomBlock::climbable`]) and take 4 each. Entities show Java players
    /// any more.
    pub fn ladder(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { waterlogs: true, ..CustomBlock::swinging(name, display_name, texture, BlockShape::Ladder) }.hardness(0.4)
    }
    /// A chain of this plugin's own, or a rope: it runs along the axis it is placed on and needs
    /// nothing to hold on to. Its picture is laid out as vanilla's: the first three columns of pixels
    /// are the links seen from one side, the next three those from the other. It is of metal unless
    /// [`CustomBlock::material`] says otherwise, and nobody climbs on it unless it is
    /// [`CustomBlock::climbable`]. Java's game has room for 4, all plugins of a server together;
    /// entities show Java players any more, who do not climb on those.
    pub fn chain(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { waterlogs: true, ..CustomBlock::swinging(name, display_name, texture, BlockShape::Chain) }.material(BlockMaterial::Metal).hardness(5.0)
    }
    /// A lantern of this plugin's own, which stands or hangs. Its picture is laid out as vanilla's: its
    /// lid and its glass from the side in the upper left corner, their ends below them, the chain on
    /// the right. It is as bright as vanilla's unless [`CustomBlock::light`] says otherwise. Java's
    /// game has room for 4, all plugins of a server together; entities show Java players any more.
    pub fn lantern(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { waterlogs: true, ..CustomBlock::swinging(name, display_name, texture, BlockShape::Lantern) }
            .material(BlockMaterial::Metal)
            .hardness(3.5)
            .light(15)
    }
    /// A board that hangs on a wall: a gauge, a picture, a switch. It is three sixteenths of a block
    /// deep and shows whoever placed it its front ([`CustomBlock::front`]). It may have a model, whose
    /// back is to the south, and properties, as any block:
    ///
    /// <!-- code: let frame: &'static [u8]; let empty: &'static [u8]; let full: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::panel("gauge", "Gauge", frame).property("full", [
    ///     BlockValue::new("no").front(empty),
    ///     BlockValue::new("yes").front(full),
    /// ])
    /// ```
    ///
    /// Java's game has room for 39 looks each way it faces, all plugins of a server together: each
    /// way to combine the values of its properties is one. Entities show Java players any more.
    pub fn panel(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { turns: BlockTurn::Horizontal, ..CustomBlock::swinging(name, display_name, texture, BlockShape::Panel) }.hardness(1.0)
    }
    /// A button of this plugin's own: on a floor, a wall or a ceiling, and it gives redstone power for a
    /// moment when somebody presses it. It works and sounds as one of oak, unless
    /// [`CustomBlock::material`] says that it is of stone or metal: then as one of stone, which arrows do
    /// not press. Its picture is that of what it is made of, of which it shows the middle.
    ///
    /// There is no end to those Java players can see: past the first nine of wood and two of stone, and
    /// on walls, entities show them.
    pub fn button(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock::swinging(name, display_name, texture, BlockShape::Button).hardness(0.5)
    }
    /// A lever of this plugin's own, which stays on until somebody uses it again. The picture `stick` is
    /// laid out as the game's: the stick is the two columns of pixels in the middle, from the seventh
    /// row down. `foot` is the picture its foot is cut from (the game's has cobblestone).
    ///
    /// There is no end to those Java players can see: past the first two, and on walls, entities show
    /// them.
    pub fn lever(name: &str, display_name: &str, stick: &[u8], foot: &[u8]) -> CustomBlock {
        CustomBlock::swinging(name, display_name, stick, BlockShape::Lever).hardness(0.5).top(foot)
    }
    /// A torch of this plugin's own: it stands on the ground or leans from a wall, and breaks at a touch.
    /// Its picture is laid out as the game's: the two columns of pixels in the middle, from the seventh
    /// row down. It is as bright as vanilla's unless [`CustomBlock::light`] says otherwise, and has no
    /// flame that flickers and no smoke. It may have properties:
    ///
    /// <!-- code: let burning: &'static [u8]; let out: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::torch("lamp", "Lamp", burning).property("lit", [
    ///     BlockValue::new("true"),
    ///     BlockValue::new("false").texture(out).light(0),
    /// ])
    /// ```
    ///
    /// There is no end to those Java players can see: past the first one, entities show those on walls.
    pub fn torch(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock::swinging(name, display_name, texture, BlockShape::Torch).hardness(0.0).light(14)
    }
    /// A bed of this plugin's own, to sleep in as in the game's: the night passes, one comes back to it,
    /// and villagers take it for theirs. `foot` is its foot half from above, with the foot of the bed at
    /// the bottom, and `head` its head half, with the pillow at the top. From those Flint makes a bed of
    /// the form of the game's, with a frame of wood.
    ///
    /// For any other form, a hammock or a cot, give it a [`CustomBlock::model`] whose foot half is in its
    /// own block and whose head half is in the one to the north:
    ///
    /// <!-- code: let cloth: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::bed("hammock", "Hammock", cloth, cloth).model("hammock")
    /// ```
    ///
    /// While somebody is in it, Bedrock players see one of the game's beds in its place, of the colour
    /// that is nearest to `foot`. Java's game has room for 16, all plugins of a server together; entities
    /// show Java players any more.
    pub fn bed(name: &str, display_name: &str, foot: &[u8], head: &[u8]) -> CustomBlock {
        CustomBlock::swinging(name, display_name, foot, BlockShape::Bed).hardness(0.2).top(head)
    }
    /// Everybody climbs up and down in this chain or plant, as on a ladder: a rope, a vine. (On a
    /// [`CustomBlock::ladder`] they do so anyway.)
    pub fn climbable(mut self) -> CustomBlock {
        self.climbable = true;
        self
    }
    /// It takes more than one place: a table two blocks long, a wardrobe, a statue. The places are
    /// told as how far each is from the one it is put at, -1 to 1 to the east, up and to the south, as
    /// its model stands as made: with its front to the north, so that the east is to the left of who
    /// looks at it. The model goes over all of them.
    ///
    /// <!-- code: let cloth: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::new("sofa", "Sofa", cloth)
    ///     .model("sofa")
    ///     .turns(BlockTurn::Horizontal)
    ///     .takes(&[(1, 0, 0)])
    ///     .seat(0.5, 0.5, 0.5)
    ///     .seat(1.5, 0.5, 0.5)
    /// ```
    ///
    /// It is placed where there is room for all of it, breaks as a whole and drops once. Events
    /// tell of its first place, whichever a player clicked, and [`server::whole_block`] tells all
    /// of them.
    pub fn takes(mut self, places: &[(i8, i8, i8)]) -> CustomBlock {
        self.places.extend_from_slice(places);
        self
    }
    /// One can sit on it, there: a point in blocks from the lower corner of its own place, as its
    /// model stands as made. Whoever right-clicks the block sits down, looking to where its front is,
    /// and gets up by sneaking. Call it again for more seats, up to 16. See [`server::sit_down`] too.
    pub fn seat(self, x: f64, y: f64, z: f64) -> CustomBlock {
        self.seat_turned(x, y, z, 0.0)
    }
    /// A [`seat`](CustomBlock::seat) that looks another way than the block's front: so many degrees
    /// clockwise from there, seen from above. (180 for the bench on the far side of a table.)
    pub fn seat_turned(mut self, x: f64, y: f64, z: f64, turned: f32) -> CustomBlock {
        self.seats.push(BlockSeat { at: Vec3 { x, y, z }, turned });
        self
    }
    /// What it sounds like, where that is not like what it is made of.
    ///
    /// <!-- code: let texture: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::new("bell_stone", "Bell Stone", texture)
    ///     .sounds(BlockSounds::new().breaks("minecraft:block.bell.use").steps("gems:clink"))
    /// ```
    pub fn sounds(mut self, sounds: BlockSounds) -> CustomBlock {
        self.sounds = Some(sounds);
        self
    }
    fn cut(&self, name: &str, display_name: &str, shape: BlockShape) -> CustomBlock {
        CustomBlock {
            top: self.top.clone(),
            bottom: self.bottom.clone(),
            material: self.material,
            hardness: self.hardness,
            blast_resistance: self.blast_resistance,
            light: self.light,
            needs: self.needs,
            fireproof: self.fireproof,
            moves: self.moves.clone(),
            look: if self.look == BlockLook::Unseen { BlockLook::Solid } else { self.look },
            shape,
            waterlogs: true,
            ..CustomBlock::new(name, display_name, &self.texture)
        }
    }
    /// A plant of this plugin's own: a flower, a sapling, a crop. It is drawn as two crossed
    /// sheets with the picture, which has holes around the plant. Nobody bumps into it, it
    /// breaks at a touch and drops itself, and it stands where vanilla's flowers do until
    /// [`CustomBlock::grows_on`] says otherwise.
    ///
    /// A crop has a property `age` with a picture for each value, and grows through them:
    ///
    /// <!-- code: let small: &'static [u8]; let seeds: &'static [u8]; let big: &'static [u8]; let ripe: &'static [u8]
    /// -->
    /// ```ignore
    /// CustomBlock::plant("ruby_wheat", "Ruby Seeds", small)
    ///     .item_texture(seeds)
    ///     .grows_on(["minecraft:farmland"])
    ///     .property("age", [
    ///         BlockValue::new("0"),
    ///         BlockValue::new("1").texture(big),
    ///         BlockValue::new("2").texture(ripe).drops("gems:ruby_wheat", 1, 2).drops("gems:ruby", 1, 1),
    ///     ])
    ///     .grows("age", 10)
    ///     .least_light(9)
    ///     .bone_meal();
    /// ```
    pub fn plant(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock {
            hardness: 0.0,
            blast_resistance: 0.0,
            look: BlockLook::SeeThrough,
            plant: Some(PlantSpec { grows_on: Vec::new(), replaceable: false, tall: false, bone_meal: None }),
            ..CustomBlock::new(name, display_name, texture)
        }
    }
    /// A liquid of this plugin's own: honey, oil, acid. The picture is that of the liquid itself, and
    /// has no see-through places; [`CustomBlock::top`] gives its surface another one. Its item is a
    /// bucket of it, with a picture Flint makes from the liquid's colour or
    /// [`CustomBlock::item_texture`]. It starts out like water: it flows on every 5 ticks, 7 blocks
    /// far, but a place between two sources stays as it is.
    ///
    /// ```ignore
    /// CustomBlock::fluid("honey", "Honey", include_bytes!("honey.png"))
    ///     .pace(25)
    ///     .reach(3)
    ///     .hardens("minecraft:water", "minecraft:honey_block")
    /// ```
    ///
    /// Players swim in it where it is deep. What else it does to them is for
    /// [`Plugin::on_fluid_touch`] to say. Java players can see 12 liquids with a look of their own,
    /// all plugins of a server together; the rest look like water to them.
    pub fn fluid(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock {
            hardness: 100.0,
            blast_resistance: 100.0,
            look: BlockLook::SeeThrough,
            drops: BlockDrops::Nothing,
            fluid: Some(FluidSpec { pace: 5, reach: 7, renews: false, hardens: Vec::new(), bucket_name: None }),
            ..CustomBlock::new(name, display_name, texture)
        }
    }
    fn flows(mut self, change: impl FnOnce(&mut FluidSpec)) -> CustomBlock {
        if let Some(f) = &mut self.fluid {
            change(f);
        }
        self
    }
    /// How many ticks pass before a liquid flows on by a block: 5 for water, 30 for lava.
    pub fn pace(self, ticks: u16) -> CustomBlock {
        self.flows(|f| f.pace = ticks)
    }
    /// How many blocks a liquid flows away from its source on level ground, 0 to 7.
    pub fn reach(self, blocks: u8) -> CustomBlock {
        self.flows(|f| f.reach = blocks)
    }
    /// A place between two sources of a liquid becomes one too, as with water: two buckets of it
    /// are then enough for any number.
    pub fn renews(self) -> CustomBlock {
        self.flows(|f| f.renews = true)
    }
    /// What a liquid turns into next to another fluid (`minecraft:water`, `minecraft:lava`, a
    /// plugin's): a block's id. May be given several times.
    pub fn hardens(self, with: &str, makes: &str) -> CustomBlock {
        self.flows(|f| f.hardens.push(FluidMeeting { with: with.to_string(), makes: makes.to_string() }))
    }
    /// The name of a liquid's bucket, where it is not "<the liquid's name> Bucket".
    pub fn bucket_name(self, name: &str) -> CustomBlock {
        self.flows(|f| f.bucket_name = Some(name.to_string()))
    }
    /// A plant two blocks high, as vanilla's rose bush is: the pictures of its lower block and of
    /// its upper one, which is also its item's. The game keeps the two together. It has no
    /// properties but `half` (`lower` or `upper`), no model, and does not grow.
    pub fn tall_plant(name: &str, display_name: &str, lower: &[u8], upper: &[u8]) -> CustomBlock {
        let mut plant = CustomBlock::plant(name, display_name, lower).top(upper);
        if let Some(p) = &mut plant.plant {
            p.tall = true;
        }
        plant
    }
    /// Bone meal makes a plant drop its item once more, as it does with vanilla's rose bush.
    pub fn bone_meal_multiplies(mut self) -> CustomBlock {
        if let Some(p) = &mut self.plant {
            p.bone_meal = Some(PlantBoneMeal::Another);
        }
        self
    }
    /// Bone meal turns a plant into another one, vanilla's or a plugin's, as it turns short grass
    /// into tall grass: `"gems:ruby_rose_bush"`. That one has to have room, and ground it can stand on.
    pub fn bone_meal_turns_into(mut self, plant: &str) -> CustomBlock {
        if let Some(p) = &mut self.plant {
            p.bone_meal = Some(PlantBoneMeal::Into(plant.to_string()));
        }
        self
    }
    /// The blocks a plant can stand on (`"minecraft:sand"`, `"gems:ruby_soil"`) and tags of
    /// blocks (`"#minecraft:supports_vegetation"`: grass, dirt and farmland). Only for a [`CustomBlock::plant`].
    pub fn grows_on<S: Into<String>>(mut self, blocks: impl IntoIterator<Item = S>) -> CustomBlock {
        if let Some(p) = &mut self.plant {
            p.grows_on = blocks.into_iter().map(Into::into).collect();
        }
        self
    }
    /// Another block can be put right in a plant's place, as with vanilla's short grass.
    pub fn replaceable(mut self) -> CustomBlock {
        if let Some(p) = &mut self.plant {
            p.replaceable = true;
        }
        self
    }
    /// What its item is good for besides placing it, and what its tooltip says:
    /// `.item_traits(ItemTraits::new().burns(300))` for planks that burn as vanilla's do.
    pub fn item_traits(mut self, traits: ItemTraits) -> CustomBlock {
        self.item_traits = Some(traits);
        self
    }
    /// A flat picture for its item, which otherwise looks like the block: the seeds of a
    /// crop, a door as one carries it.
    pub fn item_texture(mut self, texture: &[u8]) -> CustomBlock {
        self.item_texture = Some(texture.to_vec());
        self
    }
    /// It grows by itself: the property ([`CustomBlock::property`]) goes from one of its
    /// values to the next until it has the last, at one in `one_in` random ticks. A block gets
    /// a random tick every 68 seconds on average. Any block may grow, not only a plant.
    pub fn grows(mut self, property: &str, one_in: u32) -> CustomBlock {
        self.growth = Some(BlockGrowth { property: property.to_string(), one_in, light: 0, bone_meal: false });
        self
    }
    /// The least light it grows in (vanilla's crops and saplings want 9). Call it after `grows`.
    pub fn least_light(mut self, light: u8) -> CustomBlock {
        if let Some(g) = &mut self.growth {
            g.light = light;
        }
        if let Some(s) = &mut self.sapling {
            s.light = light;
        }
        self
    }
    /// A sapling of this plugin's own: a plant that turns into a tree by itself or with bone
    /// meal, as fast as vanilla's do, when there is room for that tree. The tree is a feature or a
    /// template; [`CustomBlock::or_tree`] adds others it can become, and [`CustomBlock::big_tree`]
    /// one that four saplings in a square become.
    ///
    /// <!-- code: let png: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::sapling("ruby_sapling", "Ruby Sapling", png, Tree::template("gems:ruby_tree"))
    ///     .or_tree(Tree::template("gems:tall_ruby_tree"), 3)
    ///     .big_tree(Tree::feature("minecraft:mega_spruce"), 1);
    /// ```
    ///
    /// One that also [`grows`](CustomBlock::grows) goes through the values of its property first.
    pub fn sapling(name: &str, display_name: &str, texture: &[u8], tree: Tree) -> CustomBlock {
        CustomBlock {
            sapling: Some(SaplingSpec { trees: vec![(tree, 1)], big_trees: Vec::new(), one_in: 14, light: 9, bone_meal: true }),
            ..CustomBlock::plant(name, display_name, texture)
        }
    }
    /// Another tree a sapling can turn into, `weight` times as often as the first.
    pub fn or_tree(mut self, tree: Tree, weight: u32) -> CustomBlock {
        if let Some(s) = &mut self.sapling {
            s.trees.push((tree, weight));
        }
        self
    }
    /// A tree that four of the saplings in a square turn into, `weight` times as often as one of
    /// weight 1. Without any, each of the four is a tree of its own.
    pub fn big_tree(mut self, tree: Tree, weight: u32) -> CustomBlock {
        if let Some(s) = &mut self.sapling {
            s.big_trees.push((tree, weight));
        }
        self
    }
    /// How soon a sapling turns into its tree: at one in `one_in` random ticks, of which a block
    /// gets one every 68 seconds on average. It is 14 without this, as for vanilla's.
    pub fn turns_into_tree(mut self, one_in: u32) -> CustomBlock {
        if let Some(s) = &mut self.sapling {
            s.one_in = one_in;
        }
        self
    }
    /// Leaves of this plugin's own: see-through where the picture is, they go away by themselves
    /// when no trunk is within six blocks. A trunk is a block in the tag `#minecraft:logs`, one of
    /// the game's or one of yours ([`Content::tag`]). Those a player places stay: their property
    /// `persistent` is `true`. They drop nothing but what you say ([`CustomBlock::may_drop`]);
    /// shears and Silk Touch take them whole.
    pub fn leaves(name: &str, display_name: &str, texture: &[u8]) -> CustomBlock {
        CustomBlock { look: BlockLook::SeeThrough, drops: BlockDrops::Nothing, decays: true, ..CustomBlock::new(name, display_name, texture) }
            .material(BlockMaterial::Leaves)
            .property("persistent", [BlockValue::new("false"), BlockValue::new("true")])
    }
    /// Bone meal makes it grow too. Call it after `grows`.
    pub fn bone_meal(mut self) -> CustomBlock {
        if let Some(g) = &mut self.growth {
            g.bone_meal = true;
        }
        self
    }
    /// What it is made of, which also sets how hard it is to that material's usual
    /// (stone 1.5, wood 2, metal 5, dirt 0.5, wool 0.8, leaves 0.2). Call `hardness` after this to
    /// say otherwise.
    pub fn material(mut self, material: BlockMaterial) -> CustomBlock {
        let (hardness, blast) = match material {
            BlockMaterial::Stone => (1.5, 6.0),
            BlockMaterial::Wood => (2.0, 3.0),
            BlockMaterial::Metal => (5.0, 6.0),
            BlockMaterial::Dirt => (0.5, 0.5),
            BlockMaterial::Wool => (0.8, 0.8),
            BlockMaterial::Leaves => (0.2, 0.2),
        };
        self.material = material;
        self.hardness = hardness;
        self.blast_resistance = blast;
        self
    }
    /// Another picture for the top (PNG file bytes).
    pub fn top(mut self, texture: &[u8]) -> CustomBlock {
        self.top = Some(texture.to_vec());
        self
    }
    /// Another picture for the underside.
    pub fn bottom(mut self, texture: &[u8]) -> CustomBlock {
        self.bottom = Some(texture.to_vec());
        self
    }
    /// Another picture for the front, the side that faces the player who placed it (for a
    /// block that turns `Horizontal` or `Facing`), and the north side of a block that does
    /// not turn.
    pub fn front(mut self, texture: &[u8]) -> CustomBlock {
        self.front = Some(texture.to_vec());
        self
    }
    /// Another picture for the side across from the front.
    pub fn back(mut self, texture: &[u8]) -> CustomBlock {
        self.back = Some(texture.to_vec());
        self
    }
    /// Another picture for the side to the left of who looks at the front: the east side of
    /// a block that does not turn.
    pub fn left(mut self, texture: &[u8]) -> CustomBlock {
        self.left = Some(texture.to_vec());
        self
    }
    /// Another picture for the side to the right of who looks at the front: the west side of
    /// a block that does not turn.
    pub fn right(mut self, texture: &[u8]) -> CustomBlock {
        self.right = Some(texture.to_vec());
        self
    }
    /// It turns to face a way when placed: like a log (`BlockTurn::Axis`), a furnace
    /// (`Horizontal`) or a dispenser (`Facing`).
    pub fn turns(mut self, turn: BlockTurn) -> CustomBlock {
        self.turns = turn;
        self
    }
    /// It can give off redstone, as much as the plugin says with
    /// [`server::set_redstone_output`], and redstone dust leads to it.
    pub fn emits_redstone(mut self) -> CustomBlock {
        self.emits_redstone = true;
        self
    }
    /// Fire and lava never set it alight, whatever its material: a wooden machine that
    /// should not burn down beside the fire it works with.
    pub fn fireproof(mut self) -> CustomBlock {
        self.fireproof = true;
        self
    }
    /// One can see through it where its pictures have holes or are tinted (a grate, a
    /// cage, a window). Light goes through it, so what is beside it and models in it show
    /// and are lit, and the game treats it like glass.
    pub fn see_through(mut self) -> CustomBlock {
        self.look = BlockLook::SeeThrough;
        self
    }
    /// Nothing is drawn where it stands, and light goes through it: for a block whose look
    /// is a model of the plugin's that stands in it ([`server::spawn_model`]), such as a
    /// turning shaft. Its pictures show on its item and in the bits that fly when it breaks.
    pub fn unseen(mut self) -> CustomBlock {
        self.look = BlockLook::Unseen;
        self
    }
    /// It is drawn with one of this plugin's models ([`Content::model`], by its name), in
    /// place of a cube with its pictures. The model turns with the block, its north to the
    /// front and its top up. Light goes through the block. Its picture is then only for the
    /// bits that fly when it breaks.
    pub fn model(mut self, name: &str) -> CustomBlock {
        self.model = Some(name.to_string());
        self
    }
    /// What players walk against and point at: a full cube unless you say otherwise. Light
    /// goes through a block of another shape.
    pub fn shape(mut self, shape: BlockShape) -> CustomBlock {
        self.shape = shape;
        self
    }
    /// Water can fill the rest of its place, as it does with a vanilla slab or fence. For any
    /// block but a solid cube.
    pub fn waterlogs(mut self) -> CustomBlock {
        self.waterlogs = true;
        self
    }
    /// Plugins can keep data on it ([`BlockPos::set_data`]): how fast it runs, whose it is.
    /// The data goes where the block goes and is gone when it breaks. (A block that holds
    /// items can keep data without this.) Pistons cannot push such a block.
    pub fn keeps_data(mut self) -> CustomBlock {
        self.keeps_data = true;
        self
    }
    /// It holds items, as a chest or a furnace does: `.holds(BlockHolds::chest(3))`. The
    /// world keeps them, hoppers fill and empty it, comparators read it, it drops them when it
    /// breaks, and [`Plugin::on_contents_change`] tells when they change.
    pub fn holds(mut self, holds: BlockHolds) -> CustomBlock {
        self.holds = Some(holds);
        self
    }
    /// It has a property of its own, with a state for each value. The block is placed with
    /// the first, and [`server::set_block_property`] changes it. Say it again for another
    /// property (up to 6, whose values can be combined in up to 64 ways): where two of them
    /// give the block a picture for the same side, a model or a light, the later one has the
    /// say.
    ///
    /// <!-- code: let bricks: &'static [u8]; let fire: &'static [u8] -->
    /// ```ignore
    /// CustomBlock::new("oven", "Oven", bricks)
    ///     .property("lit", [BlockValue::new("false"), BlockValue::new("true").front(fire).light(13)])
    /// ```
    ///
    /// In events and in [`server::get_block`] the block's id says which it has;
    /// [`block_property`] reads it.
    pub fn property(mut self, name: &str, values: impl IntoIterator<Item = BlockValue>) -> CustomBlock {
        self.properties.push(BlockProperty { name: name.to_string(), values: values.into_iter().collect() });
        self
    }
    /// How long it takes to dig: 0.5 is dirt, 1.5 stone, 3 an ore, 50 obsidian. Below 0
    /// only a creative player breaks it.
    pub fn hardness(mut self, hardness: f32) -> CustomBlock {
        self.hardness = hardness;
        self
    }
    /// How well it stands up to explosions: 3 is planks, 6 stone, 1200 obsidian.
    pub fn blast_resistance(mut self, resistance: f32) -> CustomBlock {
        self.blast_resistance = resistance;
        self
    }
    /// The light it gives off, 0 to 15.
    pub fn light(mut self, level: u8) -> CustomBlock {
        self.light = level;
        self
    }
    /// The least tool that gets its drops (`ToolLevel::Iron`: an iron pickaxe or better
    /// for stone and metal, an iron axe for wood, an iron shovel for dirt).
    pub fn needs(mut self, level: ToolLevel) -> CustomBlock {
        self.needs = level;
        self
    }
    /// It drops between `min` and `max` of an item instead of itself, as an ore does:
    /// `.drops("gems:ruby", 1, 3)`.
    pub fn drops(mut self, item: &str, min: u8, max: u8) -> CustomBlock {
        self.drops = BlockDrops::Items(BlockDrop { item: item.to_string(), min, max, chance: None });
        self
    }
    /// Sometimes it drops one of this item, at a chance from 0 to 1. Call it after `drops`, once
    /// for each such item: what it drops already stays, but it does not drop itself any more.
    pub fn may_drop(mut self, item: &str, chance: f32) -> CustomBlock {
        let mut all = match self.drops {
            BlockDrops::Itself | BlockDrops::Nothing => Vec::new(),
            BlockDrops::Items(one) => vec![one],
            BlockDrops::Several(all) => all,
        };
        all.push(BlockDrop { item: item.to_string(), min: 1, max: 1, chance: Some(chance) });
        self.drops = BlockDrops::Several(all);
        self
    }
    /// It drops nothing.
    pub fn drops_nothing(mut self) -> CustomBlock {
        self.drops = BlockDrops::Nothing;
        self
    }
}

impl LandAddition {
    fn new(name: &str, part: LandPart) -> LandAddition {
        LandAddition { name: name.to_string(), dimension: Dimension::Overworld.id(), biomes: Vec::new(), part }
    }
    /// Ore in newly made land: 8 veins of size 9 in a chunk, at heights from 0 to 64 and in
    /// the overworld, unless the other methods say otherwise. Say what it takes the place of
    /// with `replaces`:
    /// `LandAddition::ore("ruby_ore").replaces("#minecraft:stone_ore_replaceables", "gems:ruby_ore")`.
    /// The places it lies at depend on the name, so a new name means new places.
    pub fn ore(name: &str) -> LandAddition {
        LandAddition::new(name, LandPart::Ore(Ore { targets: Vec::new(), size: 9, veins: 8.0, lowest: 0, highest: 64, spread: OreSpread::Even, hidden: 0.0 }))
    }
    /// Anything else under the ground, as a data pack writes a placed feature (JSON), or the
    /// name of one of the game's own (`"minecraft:ore_diamond"`).
    pub fn underground(name: &str, feature: &str) -> LandAddition {
        LandAddition::new(name, LandPart::Underground(feature.to_string()))
    }
    /// The same for what stands on the ground: flowers, trees, boulders.
    pub fn surface(name: &str, feature: &str) -> LandAddition {
        LandAddition::new(name, LandPart::Surface(feature.to_string()))
    }
    /// Lumps of layered stone in newly made land, as big as a house and rare: beds of several
    /// stones and ores, one on another. One lump of 24 blocks in every ten chunks, at heights
    /// from 0 to 64, in the overworld's stone and deepslate, unless the other methods say
    /// otherwise. Say what it is made of with `bed`.
    pub fn layers(name: &str) -> LandAddition {
        let replaces = ["#minecraft:stone_ore_replaceables", "#minecraft:deepslate_ore_replaceables"].map(String::from).to_vec();
        LandAddition::new(
            name,
            LandPart::Layers(LayeredOre { replaces, beds: Vec::new(), size: 24, lumps: 0.1, lowest: 0, highest: 64, spread: OreSpread::Even }),
        )
    }
    /// One more bed of a layered lump.
    pub fn bed(mut self, bed: OreBed) -> LandAddition {
        if let LandPart::Layers(l) = &mut self.part {
            l.beds.push(bed);
        }
        self
    }
    /// The blocks and `#tags` a layered lump takes the place of, instead of the overworld's stone
    /// and deepslate.
    pub fn within(mut self, stones: &[&str]) -> LandAddition {
        if let LandPart::Layers(l) = &mut self.part {
            l.replaces = stones.iter().map(|s| s.to_string()).collect();
        }
        self
    }
    /// The ore takes the place of this block, or of the blocks in this `#tag`. Call it again
    /// for another kind of stone; the first that fits is used. (Beds: see [`OreBed::ore`].)
    pub fn replaces(mut self, what: &str, block: &str) -> LandAddition {
        if let LandPart::Ore(o) = &mut self.part {
            o.targets.push(OreTarget { replaces: what.to_string(), block: block.to_string() });
        }
        self
    }
    /// How big a vein is, 1 to 64, counted like vanilla's (iron has 9). A layered lump: how many
    /// blocks from end to end, 4 to 32.
    pub fn size(mut self, size: u32) -> LandAddition {
        match &mut self.part {
            LandPart::Ore(o) => o.size = size,
            LandPart::Layers(l) => l.size = size,
            _ => {}
        }
        self
    }
    /// How many veins or lumps a chunk gets; 0.25 is one in every four chunks.
    pub fn veins(mut self, veins: f32) -> LandAddition {
        match &mut self.part {
            LandPart::Ore(o) => o.veins = veins,
            LandPart::Layers(l) => l.lumps = veins,
            _ => {}
        }
        self
    }
    fn lies(mut self, lowest: i32, highest: i32, spread: OreSpread) -> LandAddition {
        match &mut self.part {
            LandPart::Ore(o) => (o.lowest, o.highest, o.spread) = (lowest, highest, spread),
            LandPart::Layers(l) => (l.lowest, l.highest, l.spread) = (lowest, highest, spread),
            _ => {}
        }
        self
    }
    /// The heights the veins lie at, every height as likely.
    pub fn heights(self, lowest: i32, highest: i32) -> LandAddition {
        self.lies(lowest, highest, OreSpread::Even)
    }
    /// The heights the veins lie at, most in the middle and fewer towards both ends.
    pub fn heights_around_middle(self, lowest: i32, highest: i32) -> LandAddition {
        self.lies(lowest, highest, OreSpread::Middle)
    }
    /// The chance, 0 to 1, that a block of ore open to the air is left out.
    pub fn hidden(mut self, chance: f32) -> LandAddition {
        if let LandPart::Ore(o) = &mut self.part {
            o.hidden = chance;
        }
        self
    }
    /// Which of vanilla's dimensions it is in.
    pub fn dimension(self, dimension: Dimension) -> LandAddition {
        self.in_dimension(&dimension.id())
    }
    /// The dimension it is in, by its id: also one that a data pack adds (`mypack:moon`). In
    /// a world without that dimension it does nothing.
    pub fn in_dimension(mut self, id: &str) -> LandAddition {
        self.dimension = id.to_string();
        self
    }
    /// Only in these biomes (`minecraft:plains`, `#minecraft:is_forest`).
    pub fn biomes(mut self, biomes: &[&str]) -> LandAddition {
        self.biomes = biomes.iter().map(|b| b.to_string()).collect();
        self
    }
}

impl OreBed {
    /// A bed between `thinnest` and `thickest` blocks thick (1 to 16), as likely as any other.
    /// Say what it is made of with the other methods; of several blocks each place gets one by
    /// chance.
    pub fn new(thinnest: u32, thickest: u32) -> OreBed {
        OreBed { blocks: Vec::new(), thinnest, thickest, weight: 1 }
    }
    /// How often it comes, next to the other beds.
    pub fn weight(mut self, weight: u32) -> OreBed {
        self.weight = weight;
        self
    }
    /// It has this block in it. Call it again for another one, or for more of the same.
    pub fn block(self, block: &str) -> OreBed {
        self.ore(block, &[])
    }
    /// The same with another block where the stone is of a certain kind:
    /// `.ore("gems:ruby_ore", &[("#minecraft:deepslate_ore_replaceables", "gems:deep_ruby_ore")])`.
    pub fn ore(mut self, block: &str, instead: &[(&str, &str)]) -> OreBed {
        let instead = instead.iter().map(|(stone, block)| OreTarget { replaces: stone.to_string(), block: block.to_string() }).collect();
        self.blocks.push(BedBlock { block: Some(block.to_string()), instead });
        self
    }
    /// Here and there (or everywhere, as the only one) the stone stays as it is.
    pub fn stone(mut self) -> OreBed {
        self.blocks.push(BedBlock { block: None, instead: Vec::new() });
        self
    }
}

impl LootChange {
    /// Changes to one loot table (`minecraft:entities/zombie`), or to every table in a
    /// folder (`minecraft:chests/*`). Add them with `clear`, `remove`, `add` and
    /// `add_json`; they are made in that order.
    pub fn table(table: &str) -> LootChange {
        LootChange { table: table.to_string(), edits: Vec::new() }
    }
    /// Take out all the table gives, to put pools of your own in its place.
    pub fn clear(mut self) -> LootChange {
        self.edits.push(LootEdit::Clear);
        self
    }
    /// Take out every entry that gives one of these vanilla items (`minecraft:rotten_flesh`).
    pub fn remove(mut self, items: &[&str]) -> LootChange {
        self.edits.push(LootEdit::RemoveItems(items.iter().map(|i| i.to_string()).collect()));
        self
    }
    /// Add a pool.
    pub fn add(mut self, pool: LootPool) -> LootChange {
        self.edits.push(LootEdit::AddPool(pool));
        self
    }
    /// Add a pool written as a data pack writes one, for conditions and functions a
    /// [`LootPool`] has no word for:
    /// `r#"{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "gems:ruby"}], "conditions": [{"condition": "minecraft:weather_check", "raining": true}]}"#`.
    pub fn add_json(mut self, pool: &str) -> LootChange {
        self.edits.push(LootEdit::AddJson(pool.to_string()));
        self
    }
}

impl LootPool {
    /// A pool rolled once, every time the table is rolled. Give it entries with `item`.
    pub fn new() -> LootPool {
        LootPool { min_rolls: 1, max_rolls: 1, entries: Vec::new(), chance: 1.0, killed_by_player: false }
    }
    /// An entry: `count` of an item (`1..=3`, or `2..=2` for always two), as likely as its
    /// `weight` next to the pool's other entries.
    pub fn item(mut self, item: &str, count: std::ops::RangeInclusive<u8>, weight: u32) -> LootPool {
        self.entries.push(LootEntry { item: item.to_string(), weight, min_count: *count.start(), max_count: *count.end() });
        self
    }
    /// How many times it is rolled: a number from `min` to `max`.
    pub fn rolls(mut self, min: u32, max: u32) -> LootPool {
        self.min_rolls = min;
        self.max_rolls = max;
        self
    }
    /// The chance that it is rolled at all, 0 to 1.
    pub fn chance(mut self, chance: f32) -> LootPool {
        self.chance = chance;
        self
    }
    /// Only when a player killed the mob.
    pub fn killed_by_player(mut self) -> LootPool {
        self.killed_by_player = true;
        self
    }
}

impl Default for LootPool {
    fn default() -> LootPool {
        LootPool::new()
    }
}

impl CustomRecipe {
    fn new(name: &str, input: RecipeInput) -> CustomRecipe {
        CustomRecipe { name: name.to_string(), input, output: String::new(), count: 1 }
    }
    /// A crafting recipe in a shape: rows as drawn, one to three of one to three
    /// characters, all as wide, a space for an empty cell. Say what each other character
    /// stands for with `key`, and what it makes with `makes`:
    /// `CustomRecipe::shaped("wand", &[" #", "/ "]).key('#', "gems:ruby").key('/', "minecraft:stick").makes("gems:wand", 1)`.
    /// Its name within the plugin works like an item's (`wand` makes `<plugin id>:wand`).
    pub fn shaped(name: &str, pattern: &[&str]) -> CustomRecipe {
        CustomRecipe::new(name, RecipeInput::Shaped(ShapedInput { pattern: pattern.iter().map(|r| r.to_string()).collect(), key: Vec::new() }))
    }
    /// A crafting recipe of one to nine ingredients, anywhere in the grid.
    pub fn shapeless(name: &str, ingredients: &[&str]) -> CustomRecipe {
        CustomRecipe::new(name, RecipeInput::Shapeless(ingredients.iter().map(|i| i.to_string()).collect()))
    }
    /// One ingredient cooked: in a furnace, taking 200 ticks (ten seconds) and giving 0.1
    /// experience, unless `stations`, `cook_ticks` and `experience` say otherwise.
    pub fn cooking(name: &str, ingredient: &str) -> CustomRecipe {
        CustomRecipe::new(
            name,
            RecipeInput::Cooking(CookingInput {
                ingredient: ingredient.to_string(),
                stations: vec![CookingStation::Furnace],
                cook_ticks: 200,
                experience: 0.1,
            }),
        )
    }
    /// One ingredient cut in a stonecutter: a vanilla item or item tag.
    pub fn stonecutting(name: &str, ingredient: &str) -> CustomRecipe {
        CustomRecipe::new(name, RecipeInput::Stonecutting(ingredient.to_string()))
    }
    /// A smithing table recipe: the `base` item becomes what the recipe makes and keeps
    /// its enchantments, name and damage. `template` and `addition` are what goes in the
    /// other two slots (`None` for an empty slot):
    /// `CustomRecipe::smithing("ruby_pickaxe_upgrade", Some("gems:ruby_upgrade"), "minecraft:diamond_pickaxe", Some("gems:ruby")).makes("gems:ruby_pickaxe", 1)`.
    pub fn smithing(name: &str, template: Option<&str>, base: &str, addition: Option<&str>) -> CustomRecipe {
        CustomRecipe::new(
            name,
            RecipeInput::Smithing(SmithingInput { template: template.map(str::to_string), base: base.to_string(), addition: addition.map(str::to_string) }),
        )
    }
    /// A brewing stand recipe: `reagent` brewed into a `bottle` (a vanilla item such as
    /// `minecraft:potion`, or a plugin's) that holds `potion` (`None` for any, and for a plugin's bottle):
    /// `CustomRecipe::brewing("tonic", "minecraft:potion", Some("minecraft:awkward"), "gems:ruby").makes("gems:ruby_tonic", 1)`.
    /// For a potion, say which with `makes_potion`.
    pub fn brewing(name: &str, bottle: &str, potion: Option<&str>, reagent: &str) -> CustomRecipe {
        CustomRecipe::new(
            name,
            RecipeInput::Brewing(BrewingInput {
                bottle: bottle.to_string(),
                potion: potion.map(str::to_string),
                reagent: reagent.to_string(),
                makes_potion: None,
            }),
        )
    }
    /// What a brewing recipe makes when it makes a potion: the bottle's item and the
    /// potion in it (`.makes_potion("minecraft:splash_potion", "minecraft:strength")`).
    pub fn makes_potion(mut self, item: &str, potion: &str) -> CustomRecipe {
        if let RecipeInput::Brewing(b) = &mut self.input {
            b.makes_potion = Some(potion.to_string());
        }
        self.output = item.to_string();
        self.count = 1;
        self
    }
    /// What a character of a shaped recipe's pattern stands for: a vanilla item
    /// (`minecraft:stick`), an item tag (`#minecraft:planks`) or a plugin item (`gems:ruby`).
    pub fn key(mut self, ch: char, ingredient: &str) -> CustomRecipe {
        if let RecipeInput::Shaped(s) = &mut self.input {
            s.key.push((ch, ingredient.to_string()));
        }
        self
    }
    /// Where a cooking recipe cooks: `&[CookingStation::Furnace, CookingStation::BlastFurnace]`.
    pub fn stations(mut self, stations: &[CookingStation]) -> CustomRecipe {
        if let RecipeInput::Cooking(c) = &mut self.input {
            c.stations = stations.to_vec();
        }
        self
    }
    /// How long a cooking recipe takes in a furnace, in ticks; a blast furnace or a smoker
    /// takes half as long, a campfire three times.
    pub fn cook_ticks(mut self, ticks: u32) -> CustomRecipe {
        if let RecipeInput::Cooking(c) = &mut self.input {
            c.cook_ticks = ticks;
        }
        self
    }
    /// The experience a cooking recipe gives for each item taken out.
    pub fn experience(mut self, experience: f32) -> CustomRecipe {
        if let RecipeInput::Cooking(c) = &mut self.input {
            c.experience = experience;
        }
        self
    }
    /// What it makes and how many: a vanilla item or a plugin item.
    pub fn makes(mut self, item: &str, count: u8) -> CustomRecipe {
        self.output = item.to_string();
        self.count = count;
        self
    }
}

impl Default for Content {
    fn default() -> Content {
        Content::new()
    }
}

impl Default for ItemTraits {
    fn default() -> ItemTraits {
        ItemTraits::new()
    }
}

impl ItemTraits {
    /// Nothing yet: `ItemTraits::new().burns(300).composts(0.3)`.
    pub fn new() -> ItemTraits {
        ItemTraits { description: Vec::new(), rarity: Rarity::Common, burns: 0, composts: 0.0, leaves: Leftover::Nothing, leaves_eaten: None, fireproof: false }
    }
    /// See [`CustomItem::description`].
    pub fn description(mut self, text: &str) -> ItemTraits {
        self.description.extend(text.lines().map(String::from));
        self
    }
    /// See [`CustomItem::rarity`].
    pub fn rarity(mut self, rarity: Rarity) -> ItemTraits {
        self.rarity = rarity;
        self
    }
    /// See [`CustomItem::burns`].
    pub fn burns(mut self, ticks: u16) -> ItemTraits {
        self.burns = ticks;
        self
    }
    /// See [`CustomItem::composts`].
    pub fn composts(mut self, chance: f32) -> ItemTraits {
        self.composts = chance;
        self
    }
    /// See [`CustomItem::leaves`].
    pub fn leaves(mut self, leftover: Leftover) -> ItemTraits {
        self.leaves = leftover;
        self
    }
    /// See [`CustomItem::leaves_eaten`].
    pub fn leaves_eaten(mut self, item: &str) -> ItemTraits {
        self.leaves_eaten = Some(item.to_string());
        self
    }
    /// See [`CustomItem::fireproof`].
    pub fn fireproof(mut self) -> ItemTraits {
        self.fireproof = true;
        self
    }
}

impl CustomItem {
    /// An item of this plugin's own: its name within the plugin (`ruby` makes
    /// `<plugin id>:ruby`), the name players see, and its picture as PNG file bytes
    /// (`include_bytes!("ruby.png")`, square, 16x16 like the game's own). It stacks to 64.
    pub fn new(name: &str, display_name: &str, texture: &[u8]) -> CustomItem {
        CustomItem {
            name: name.to_string(),
            display_name: display_name.to_string(),
            texture: texture.to_vec(),
            max_stack: 64,
            handheld: false,
            glint: false,
            behaviour: ItemBehaviour::Plain,
            repaired_by: None,
            enchanting: None,
            in_hand: None,
            traits: None,
            song: None,
        }
    }
    /// It is a music disc that plays a song: one of this plugin's by its name (`waltz`), or any
    /// other by its id (`minecraft:cat`). It stacks to 1.
    pub fn disc(mut self, song: &str) -> CustomItem {
        self.song = Some(song.to_string());
        self.max_stack = 1;
        self
    }
    /// What it is good for and what its tooltip says, all at once: the same as the methods
    /// from [`CustomItem::description`] to [`CustomItem::fireproof`] one by one.
    pub fn traits(mut self, traits: ItemTraits) -> CustomItem {
        self.traits = Some(traits);
        self
    }
    fn with(mut self, set: impl FnOnce(ItemTraits) -> ItemTraits) -> CustomItem {
        self.traits = Some(set(self.traits.take().unwrap_or_default()));
        self
    }
    /// Lines under its name in the tooltip, one for each line of the text. They are grey unless
    /// `§` codes in them say otherwise.
    pub fn description(self, text: &str) -> CustomItem {
        self.with(|t| t.description(text))
    }
    /// How rare it is: the colour of its name.
    pub fn rarity(self, rarity: Rarity) -> CustomItem {
        self.with(|t| t.rarity(rarity))
    }
    /// It is fuel: for how many ticks one burns in a furnace (a stick 100, planks 300, coal
    /// 1600).
    pub fn burns(self, ticks: u16) -> CustomItem {
        self.with(|t| t.burns(ticks))
    }
    /// A composter takes it: the chance that one fills it by a layer (seeds 0.3, a crop 0.65,
    /// a cake 1.0).
    pub fn composts(self, chance: f32) -> CustomItem {
        self.with(|t| t.composts(chance))
    }
    /// What stays of it where it is used up to make something: `Leftover::Worn(1)` for a hammer,
    /// `Leftover::Itself` for a mould, `Leftover::Item("minecraft:bucket".into())` for something
    /// in a bucket.
    pub fn leaves(self, leftover: Leftover) -> CustomItem {
        self.with(|t| t.leaves(leftover))
    }
    /// What is left in the hand of who eats or drinks one: `minecraft:bowl` of a stew.
    pub fn leaves_eaten(self, item: &str) -> CustomItem {
        self.with(|t| t.leaves_eaten(item))
    }
    /// Fire and lava do not destroy it where it lies on the ground.
    pub fn fireproof(self) -> CustomItem {
        self.with(|t| t.fireproof())
    }
    /// Food or drink: `.food(FoodSpec::new(5, 6.0))` eats like bread.
    pub fn food(mut self, food: FoodSpec) -> CustomItem {
        self.behaviour = ItemBehaviour::Food(food);
        self
    }
    /// A tool or a weapon: `.tool(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron))`
    /// digs like an iron pickaxe. It stacks to 1 and is held like a tool.
    pub fn tool(mut self, tool: ToolSpec) -> CustomItem {
        self.behaviour = ItemBehaviour::Tool(tool);
        self
    }
    /// An armour piece: `.armour(ArmourSpec::new(ArmourPiece::Helmet, ArmourLook::Iron))`
    /// is worn and protects like an iron helmet and looks like one when worn. It stacks
    /// to 1.
    pub fn armour(mut self, armour: ArmourSpec) -> CustomItem {
        self.behaviour = ItemBehaviour::Armour(armour);
        self
    }
    /// A shield: `.shield(ShieldSpec::new(include_bytes!("ruby_shield_worn.png")))` is raised
    /// and stops hits as vanilla's does, with a picture of its own on the arm. It stacks to 1.
    pub fn shield(mut self, shield: ShieldSpec) -> CustomItem {
        self.behaviour = ItemBehaviour::Shield(shield);
        self
    }
    /// An item held in use until the player lets go, which [`Plugin::on_item_release`] hears:
    /// `.held(HeldSpec::bow())`.
    pub fn held(mut self, held: HeldSpec) -> CustomItem {
        self.behaviour = ItemBehaviour::Held(held);
        self
    }
    /// How many fit in one slot (1 to 64).
    pub fn max_stack(mut self, n: u8) -> CustomItem {
        self.max_stack = n;
        self
    }
    /// Held like a tool or a sword.
    pub fn handheld(mut self) -> CustomItem {
        self.handheld = true;
        self
    }
    /// How large it is in the hand next to one of the game's swords (0.25 to 4), as for a
    /// greatsword or a pole.
    pub fn size_in_hand(mut self, size: f32) -> CustomItem {
        self.in_hand_look().size = size;
        self
    }
    /// Where the hand holds it, from the picture's lower left corner (0) to its upper right one
    /// (1). A sword is held at 0.2, unless you say so.
    pub fn grip(mut self, grip: f32) -> CustomItem {
        self.in_hand_look().grip = grip;
        self
    }
    /// How far it leans forward, 0 to 90 degrees: 0 as a sword does, 80 as a lance that goes on
    /// where the arm ends.
    pub fn lean(mut self, degrees: f32) -> CustomItem {
        self.in_hand_look().lean = degrees;
        self
    }
    /// Another picture in the hand than in a slot, a PNG as the item's own is.
    pub fn texture_in_hand(mut self, texture: &[u8]) -> CustomItem {
        self.in_hand_look().texture = Some(texture.to_vec());
        self
    }
    fn in_hand_look(&mut self) -> &mut InHand {
        self.in_hand.get_or_insert(InHand { texture: None, size: 1.0, grip: 0.2, lean: 0.0 })
    }
    /// Shimmers like an enchanted item.
    pub fn glint(mut self) -> CustomItem {
        self.glint = true;
        self
    }
    /// What an anvil repairs it with, a quarter of its durability each:
    /// `.repaired_by(&["gems:ruby", "#minecraft:planks"])`. Unless you say so, a tool or armour
    /// is repaired with what vanilla's is (iron ingots for an iron one). `&[]`: with nothing.
    pub fn repaired_by(mut self, items: &[&str]) -> CustomItem {
        self.repaired_by = Some(items.iter().map(|s| s.to_string()).collect());
        self
    }
    /// It takes the enchantments the vanilla item `like` takes, from books and, at a `value`
    /// above 0, from an enchanting table, where a higher one gives better ones (a bow 1,
    /// diamond 10, iron 14, gold 22): `.enchanting("minecraft:bow", 1)`. A tool or armour
    /// already takes those of vanilla's.
    pub fn enchanting(mut self, like: &str, value: u8) -> CustomItem {
        self.enchanting = Some(Enchanting { like: like.to_string(), value });
        self
    }
}

impl FoodSpec {
    /// Food that fills `nutrition` hunger (half drumsticks, 0 to 20) and gives
    /// `saturation` (bread: 5 and 6.0). It takes 32 ticks to eat, like most food.
    pub fn new(nutrition: u8, saturation: f32) -> FoodSpec {
        FoodSpec { nutrition, saturation, eat_ticks: 32, always_edible: false, drink: false, effects: Vec::new() }
    }
    /// Ticks it takes to eat (1 to 1200).
    pub fn eat_ticks(mut self, ticks: u16) -> FoodSpec {
        self.eat_ticks = ticks;
        self
    }
    /// Can be eaten with a full hunger bar.
    pub fn always_edible(mut self) -> FoodSpec {
        self.always_edible = true;
        self
    }
    /// Drunk rather than eaten.
    pub fn drink(mut self) -> FoodSpec {
        self.drink = true;
        self
    }
    /// An effect it gives, with its chance from 0.0 to 1.0:
    /// `.effect(Effect::new("minecraft:speed", 10, 0), 1.0)`.
    pub fn effect(mut self, effect: Effect, chance: f32) -> FoodSpec {
        self.effects.push((effect, chance));
        self
    }
}

impl ToolSpec {
    /// A tool of this kind like vanilla's of this tier: how fast it digs, what it gets
    /// drops from, its durability, damage and enchantability.
    pub fn new(kind: ToolKind, tier: ToolTier) -> ToolSpec {
        ToolSpec { kind, tier, durability: None, attack_damage: None, attack_speed: None, swing: None }
    }
    /// Uses before it breaks (1 to 65535).
    pub fn durability(mut self, uses: u16) -> ToolSpec {
        self.durability = Some(uses);
        self
    }
    /// Damage of a hit in half hearts (an iron sword does 6).
    pub fn attack_damage(mut self, damage: f32) -> ToolSpec {
        self.attack_damage = Some(damage);
        self
    }
    /// Full-strength hits per second (a sword: 1.6).
    pub fn attack_speed(mut self, per_second: f32) -> ToolSpec {
        self.attack_speed = Some(per_second);
        self
    }
    /// How the arm moves for a blow with it, and for how many ticks (1 to 100).
    pub fn swing(mut self, kind: ArmMotionKind, ticks: u8) -> ToolSpec {
        self.swing = Some(ArmMotion { kind, ticks });
        self
    }
}

impl ArmourSpec {
    /// An armour piece worn where `piece` says, with the look and numbers of vanilla's
    /// piece of that `look`.
    pub fn new(piece: ArmourPiece, look: ArmourLook) -> ArmourSpec {
        ArmourSpec { piece, look, protection: None, toughness: None, knockback_resistance: None, durability: None, worn: None, view: None, shades: true, glides: false, wings: None }
    }
    /// Armour points (0 to 30).
    pub fn protection(mut self, points: u8) -> ArmourSpec {
        self.protection = Some(points);
        self
    }
    /// Armour toughness (0 to 20).
    pub fn toughness(mut self, toughness: f32) -> ArmourSpec {
        self.toughness = Some(toughness);
        self
    }
    /// Knockback resistance (0.0 to 1.0).
    pub fn knockback_resistance(mut self, resistance: f32) -> ArmourSpec {
        self.knockback_resistance = Some(resistance);
        self
    }
    /// Hits it takes before it breaks (1 to 65535).
    pub fn durability(mut self, hits: u16) -> ArmourSpec {
        self.durability = Some(hits);
        self
    }
    /// A look of your own when worn, in place of the vanilla look's: a PNG laid out as the
    /// game's armour pictures are (64x32). `include_bytes!("ruby_helmet_worn.png")`.
    pub fn worn(mut self, texture: &[u8]) -> ArmourSpec {
        let baby = self.worn.take().and_then(|w| w.baby);
        self.worn = Some(WornLook { texture: texture.to_vec(), baby });
        self
    }
    /// The same for baby mobs on Java, whose armour has a layout of its own (64x64). Goes
    /// with `worn`.
    pub fn worn_by_babies(mut self, texture: &[u8]) -> ArmourSpec {
        match &mut self.worn {
            Some(w) => w.baby = Some(texture.to_vec()),
            None => self.worn = Some(WornLook { texture: Vec::new(), baby: Some(texture.to_vec()) }),
        }
        self
    }
    /// What the wearer of this helmet sees round them, as with a carved pumpkin on the head: a
    /// PNG over the whole screen with a see-through hole, 16 wide for 9 tall (640x360).
    pub fn view(mut self, picture: &[u8]) -> ArmourSpec {
        self.view = Some(picture.to_vec());
        self
    }
    /// A mask or a hairstyle rather than a helmet: an undead mob that wears it on its head
    /// still burns in daylight.
    pub fn no_shade(mut self) -> ArmourSpec {
        self.shades = false;
        self
    }
    /// For a chestplate: its wearer glides with it as with elytra, whose wings it has on the back
    /// unless [`wings`](Self::wings) says otherwise.
    pub fn glides(mut self) -> ArmourSpec {
        self.glides = true;
        self
    }
    /// For a chestplate: wings on the wearer's back, a PNG laid out as the game's elytra are
    /// (64x32). With an empty picture for [`worn`](Self::worn) they are all that is seen of it.
    pub fn wings(mut self, picture: &[u8]) -> ArmourSpec {
        self.wings = Some(picture.to_vec());
        self
    }
}

impl CustomEnchantment {
    /// An enchantment of this plugin's own: its name within the plugin (`ember` makes
    /// `<plugin id>:ember`), what players read, and what takes it: items (`"minecraft:bow"`,
    /// `"gems:ruby_wand"`) and item tags (`"#minecraft:enchantable/mining"`).
    ///
    /// It has one level, comes as often as Unbreaking and is found wherever the game's ordinary
    /// enchantments are, until you say otherwise. Alone it does nothing: say what the game does
    /// with [`attribute`](Self::attribute) and [`effects`](Self::effects), and do the rest in
    /// your events, by [`Player::enchantment`] or [`ItemStack::enchantment`].
    pub fn new(name: &str, display_name: &str, fits: &[&str]) -> CustomEnchantment {
        CustomEnchantment {
            name: name.to_string(),
            display_name: display_name.to_string(),
            max_level: 1,
            fits: fits.iter().map(|s| s.to_string()).collect(),
            at_table: None,
            found: EnchantmentFound::all(),
            weight: 5,
            cost: 10,
            cost_per_level: 10,
            cost_span: 40,
            anvil_cost: 2,
            curse: false,
            excludes: Vec::new(),
            works_in: Vec::new(),
            attributes: Vec::new(),
            effects: None,
        }
    }
    /// The highest level that comes by itself.
    pub fn levels(mut self, highest: u8) -> CustomEnchantment {
        self.max_level = highest;
        self
    }
    /// How often it comes next to others: 10 as Sharpness, 5 as Unbreaking, 2 as Looting, 1 as
    /// Silk Touch.
    pub fn weight(mut self, weight: u16) -> CustomEnchantment {
        self.weight = weight;
        self
    }
    /// How strong an enchantment is at a table to be this one: from `first` for level 1 and
    /// `per_level` more for every further one, over a range of `span`. (Sharpness: 1, 11, 20;
    /// Silk Touch: 15, 0, 50. The best table reaches about 45.)
    pub fn cost(mut self, first: u16, per_level: u16, span: u16) -> CustomEnchantment {
        (self.cost, self.cost_per_level, self.cost_span) = (first, per_level, span);
        self
    }
    /// What each level adds to the price at an anvil: 1 as Sharpness, 8 as Silk Touch.
    pub fn anvil_cost(mut self, levels: u8) -> CustomEnchantment {
        self.anvil_cost = levels;
        self
    }
    /// Where it turns up: `EnchantmentFound::LOOT | EnchantmentFound::TRADES` for a treasure such
    /// as Mending, `EnchantmentFound::empty()` for one that only commands and plugins give.
    pub fn found(mut self, found: EnchantmentFound) -> CustomEnchantment {
        self.found = found;
        self
    }
    /// The items an enchanting table gives it to, where that is not every item that takes it.
    pub fn at_table(mut self, items: &[&str]) -> CustomEnchantment {
        self.at_table = Some(items.iter().map(|s| s.to_string()).collect());
        self
    }
    /// A curse: red, and no grindstone takes it off.
    pub fn curse(mut self) -> CustomEnchantment {
        self.curse = true;
        self
    }
    /// Enchantments that cannot be on one item with it (`"minecraft:silk_touch"`), and tags of
    /// them (`"#minecraft:exclusive_set/mining"`).
    pub fn excludes(mut self, enchantments: &[&str]) -> CustomEnchantment {
        self.excludes = enchantments.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Where the item has to be for the enchantment to work; anywhere unless you say.
    pub fn works_in(mut self, slots: &[EquipmentSlot]) -> CustomEnchantment {
        self.works_in = slots.to_vec();
        self
    }
    /// Changes an attribute of whoever has the item where it works, by `amount` at level 1 and
    /// `per_level` more for every further level:
    /// `.attribute("minecraft:jump_strength", AttributeChange::AddShare, 0.2, 0.2)`.
    pub fn attribute(mut self, name: &str, change: AttributeChange, amount: f32, per_level: f32) -> CustomEnchantment {
        self.attributes.push(EnchantmentAttribute { attribute: name.to_string(), change, amount, per_level });
        self
    }
    /// More for the game to do by itself: what a data pack's enchantment has under `effects`, as
    /// JSON.
    pub fn effects(mut self, json: &str) -> CustomEnchantment {
        self.effects = Some(json.to_string());
        self
    }
}

impl ShieldSpec {
    /// A shield that works as vanilla's does. `texture` is the picture on the arm, a PNG laid
    /// out as the game's `textures/entity/shield/shield_base_nopattern.png` (64x64, or 2, 4 or
    /// 8 times as large).
    pub fn new(texture: &[u8]) -> ShieldSpec {
        ShieldSpec { texture: texture.to_vec(), durability: None, delay: 5, arc: 180, stops: 1.0, disabled: 100 }
    }
    /// How much it takes before it breaks (1 to 65535; vanilla: 336).
    pub fn durability(mut self, hits: u16) -> ShieldSpec {
        self.durability = Some(hits);
        self
    }
    /// Ticks from raising it until it stops anything (vanilla: 5).
    pub fn delay(mut self, ticks: u16) -> ShieldSpec {
        self.delay = ticks;
        self
    }
    /// How wide it covers its holder, in degrees (vanilla: 180, all that comes from ahead).
    pub fn arc(mut self, degrees: u16) -> ShieldSpec {
        self.arc = degrees;
        self
    }
    /// How much of the damage it stops (vanilla: 1.0, all of it).
    pub fn stops(mut self, share: f32) -> ShieldSpec {
        self.stops = share;
        self
    }
    /// How many ticks an axe's hit puts it out of use (vanilla: 100; 0: never).
    pub fn disabled_for(mut self, ticks: u16) -> ShieldSpec {
        self.disabled = ticks;
        self
    }
}

impl HeldSpec {
    /// Held in this pose for as long as the player likes, who walks slowly meanwhile (as
    /// with a drawn bow).
    pub fn new(pose: HeldPose) -> HeldSpec {
        HeldSpec { pose, lasts: None, speed: 0.2, stages: Vec::new(), durability: None }
    }
    /// Drawn as a bow is.
    pub fn bow() -> HeldSpec {
        HeldSpec::new(HeldPose::Bow)
    }
    /// It ends by itself after this many ticks (1 to 72000).
    pub fn lasts(mut self, ticks: u32) -> HeldSpec {
        self.lasts = Some(ticks);
        self
    }
    /// How fast they walk meanwhile: 0.2 as with a drawn bow, 1.0 as ever.
    pub fn speed(mut self, share: f32) -> HeldSpec {
        self.speed = share;
        self
    }
    /// Another picture from this many ticks on, for Java players: `.stage(0,
    /// include_bytes!("bow_0.png"))`. The earliest comes first; at most 8.
    pub fn stage(mut self, after: u32, texture: &[u8]) -> HeldSpec {
        self.stages.push(HeldStage { after, texture: texture.to_vec() });
        self
    }
    /// Uses before it breaks (1 to 65535): [`Player::wear_item`] wears it down.
    pub fn durability(mut self, uses: u16) -> HeldSpec {
        self.durability = Some(uses);
        self
    }
}

impl Shot {
    /// Something shot at this speed (blocks a tick) the way the shooter looks:
    /// `Shot::new("minecraft:arrow", 3.0)` flies like an arrow from a drawn bow.
    pub fn new(kind: &str, speed: f32) -> Shot {
        Shot { kind: kind.to_string(), speed, spread: 1.0, direction: None, damage: None, critical: false, item: None, pickup: true }
    }
    /// How far it may go astray: 0.0 straight on, 1.0 as from a bow.
    pub fn spread(mut self, spread: f32) -> Shot {
        self.spread = spread;
        self
    }
    /// Where to, instead of where the shooter looks.
    pub fn towards(mut self, direction: Vec3) -> Shot {
        self.direction = Some(direction);
        self
    }
    /// What an arrow does to what it hits, in half hearts.
    pub fn damage(mut self, damage: f32) -> Shot {
        self.damage = Some(damage);
        self
    }
    /// An arrow that leaves sparks and does up to half as much again.
    pub fn critical(mut self) -> Shot {
        self.critical = true;
        self
    }
    /// The item it is: what is picked up, or what a thrown one looks like.
    pub fn item(mut self, item: ItemStack) -> Shot {
        self.item = Some(item);
        self
    }
    /// An arrow nobody can pick up.
    pub fn no_pickup(mut self) -> Shot {
        self.pickup = false;
        self
    }
}

/// Somebody without a name, with one of the game's own skins, who stands there and can be
/// neither hurt nor pushed.
impl Default for Npc {
    fn default() -> Npc {
        Npc {
            name: None,
            description: None,
            skin: NpcSkin::Default,
            slim: None,
            hidden: SkinParts::empty(),
            pose: NpcPose::Standing,
            left_handed: false,
            immovable: true,
            invulnerable: true,
            watches: 0.0,
        }
    }
}

impl Npc {
    /// `Npc::new("Otto").skin(NpcSkin::Custom("keeper".into())).watching(8.0).spawn(at)?`: Otto
    /// stands there, looks at who comes near, and can be neither hurt nor pushed.
    pub fn new(name: &str) -> Npc {
        Npc { name: Some(name.to_string()), ..Default::default() }
    }
    pub fn skin(mut self, skin: NpcSkin) -> Npc {
        self.skin = skin;
        self
    }
    /// A line under the name.
    pub fn described(mut self, line: &str) -> Npc {
        self.description = Some(line.to_string());
        self
    }
    pub fn posed(mut self, pose: NpcPose) -> Npc {
        self.pose = pose;
        self
    }
    /// They look at the nearest player within so many blocks.
    pub fn watching(mut self, blocks: f32) -> Npc {
        self.watches = blocks;
        self
    }
    /// They can walk (`Entity::walk_to`), fall and be pushed.
    pub fn movable(mut self) -> Npc {
        self.immovable = false;
        self
    }
    /// They can be hurt and killed.
    pub fn vulnerable(mut self) -> Npc {
        self.invulnerable = false;
        self
    }
    /// Parts of the skin that are not shown: `SkinParts::HAT | SkinParts::CAPE`.
    pub fn without(mut self, parts: SkinParts) -> Npc {
        self.hidden |= parts;
        self
    }
    /// Put them into the world; `at` says where they look, too.
    pub fn spawn(&self, at: Location) -> Result<Entity, String> {
        let id = server::spawn_npc(at, self)?;
        server::get_entity(id).ok_or_else(|| "they are gone already".into())
    }
}

impl FollowTask {
    /// After a player, a mob or a person, by UUID: they set out when they are 6 blocks behind.
    pub fn after(uuid: &str) -> FollowTask {
        FollowTask { whom: uuid.to_string(), near: 3.0, far: 6.0, jumps_after: None, speed: 1.0 }
    }
    /// They set out when farther off than `far` blocks, and stand when within `near`.
    pub fn between(mut self, near: f32, far: f32) -> FollowTask {
        (self.near, self.far) = (near, far);
        self
    }
    /// Farther off than so many blocks they appear next to them, as pets do (12.0).
    pub fn jumping(mut self, blocks: f32) -> FollowTask {
        self.jumps_after = Some(blocks);
        self
    }
    /// Times their usual speed.
    pub fn at_speed(mut self, speed: f64) -> FollowTask {
        self.speed = speed;
        self
    }
}

impl StayTask {
    /// Within so many blocks of a place. Less than 1.0: they stand there.
    pub fn near(at: impl Into<Vec3>, radius: f32) -> StayTask {
        StayTask { at: at.into(), radius, speed: 1.0 }
    }
    /// Times their usual speed.
    pub fn at_speed(mut self, speed: f64) -> StayTask {
        self.speed = speed;
        self
    }
}

impl PatrolTask {
    /// From place to place, and from the last to the first again.
    pub fn round<P: Into<Vec3>>(places: impl IntoIterator<Item = P>) -> PatrolTask {
        PatrolTask { places: places.into_iter().map(Into::into).collect(), rest: 0, back_and_forth: false, speed: 1.0 }
    }
    /// From place to place, and from the last one back the way they came.
    pub fn back_and_forth<P: Into<Vec3>>(places: impl IntoIterator<Item = P>) -> PatrolTask {
        PatrolTask { back_and_forth: true, ..PatrolTask::round(places) }
    }
    /// For how many ticks they stand at each place.
    pub fn resting(mut self, ticks: u32) -> PatrolTask {
        self.rest = ticks;
        self
    }
    /// Times their usual speed.
    pub fn at_speed(mut self, speed: f64) -> PatrolTask {
        self.speed = speed;
        self
    }
}

impl AvoidTask {
    /// They run when one of these (`minecraft:creeper`, `#flint:monsters`) comes nearer than so
    /// many blocks.
    pub fn from<S: Into<String>>(kinds: impl IntoIterator<Item = S>, distance: f32) -> AvoidTask {
        AvoidTask { kinds: kinds.into_iter().map(Into::into).collect(), distance, speed: 1.25 }
    }
    /// Times their usual speed.
    pub fn at_speed(mut self, speed: f64) -> AvoidTask {
        self.speed = speed;
        self
    }
}

impl From<FollowTask> for MobTask {
    fn from(t: FollowTask) -> MobTask {
        MobTask::Follow(t)
    }
}
impl From<StayTask> for MobTask {
    fn from(t: StayTask) -> MobTask {
        MobTask::StayNear(t)
    }
}
impl From<PatrolTask> for MobTask {
    fn from(t: PatrolTask) -> MobTask {
        MobTask::Patrol(t)
    }
}
impl From<AvoidTask> for MobTask {
    fn from(t: AvoidTask) -> MobTask {
        MobTask::Avoid(t)
    }
}

/// One that leaves everybody alone.
impl Default for Fighter {
    fn default() -> Fighter {
        Fighter { foes: vec![], sight: 16.0, strikes_back: false, defends: None, natural_foes: false, way: FightWay::OwnWay, every: 20, speed: 1.0 }
    }
}

impl Fighter {
    /// `Fighter::against(["#flint:monsters"]).guarding(&player.uuid).blows(6.0)`: they go after
    /// monsters that come within 16 blocks and after whoever hurts that player, and hit them
    /// for three hearts a second. Kinds of creatures are ids and tags
    /// (`#minecraft:raiders`), `#flint:monsters` and `#flint:animals`.
    pub fn against<S: Into<String>>(foes: impl IntoIterator<Item = S>) -> Fighter {
        Fighter { foes: foes.into_iter().map(Into::into).collect(), ..Default::default() }
    }
    /// How far off they see them, in blocks.
    pub fn seeing(mut self, blocks: f32) -> Fighter {
        self.sight = blocks;
        self
    }
    /// They go after whoever hurts them.
    pub fn striking_back(mut self) -> Fighter {
        self.strikes_back = true;
        self
    }
    /// They go after those who hurt this one, by UUID, and those this one hurts.
    pub fn guarding(mut self, uuid: &str) -> Fighter {
        self.defends = Some(uuid.to_string());
        self
    }
    /// They also go after those their kind goes after.
    pub fn and_natural_foes(mut self) -> Fighter {
        self.natural_foes = true;
        self
    }
    /// They hit for so much damage (2.0 is a heart), whatever their kind does.
    pub fn blows(mut self, damage: f32) -> Fighter {
        self.way = FightWay::Blows(damage);
        self
    }
    /// They shoot arrows that do about so much damage. Give them a bow to be seen with
    /// (`Entity::set_equipment`).
    pub fn arrows(mut self, damage: f32) -> Fighter {
        self.way = FightWay::Arrows(damage);
        self
    }
    /// Ticks between two blows or arrows (20).
    pub fn every(mut self, ticks: u32) -> Fighter {
        self.every = ticks;
        self
    }
    /// How fast they go at them, times their usual speed.
    pub fn at_speed(mut self, speed: f64) -> Fighter {
        self.speed = speed;
        self
    }
}

impl PlayerDrops {
    /// They keep what this says yes to, and drop the rest.
    ///
    /// ```ignore
    /// fn on_player_drops(&mut self, _player: Player, drops: PlayerDrops) -> PlayerDropsOutcome {
    ///     PlayerDropsOutcome::Change(drops.keep_if(|item| item.id == "minecraft:compass"))
    /// }
    /// ```
    pub fn keep_if(mut self, mut keeps: impl FnMut(&ItemStack) -> bool) -> PlayerDrops {
        let (keep, items) = std::mem::take(&mut self.items).into_iter().partition(|item| keeps(item));
        self.items = items;
        self.keep.extend::<Vec<_>>(keep);
        self
    }
}

impl Outcome {
    /// `Allow` if this holds, `Cancel` if not.
    pub fn allow_if(fine: bool) -> Outcome {
        if fine { Outcome::Allow } else { Outcome::Cancel }
    }
}

impl SlotChange {
    /// The slot of the screen (a chest's, say) this is about, if it is one.
    pub fn on_screen(&self) -> Option<u32> {
        if let ScreenSlot::Screen(n) = self.slot { Some(n) } else { None }
    }
    /// Something leaves a slot of the screen: all of it, some of it, or for something else.
    pub fn takes_out(&self) -> bool {
        self.on_screen().is_some() && less(&self.before, &self.after)
    }
    /// Something comes into a slot of the screen.
    pub fn puts_in(&self) -> bool {
        self.on_screen().is_some() && less(&self.after, &self.before)
    }
}

/// Whether some of `a` is not in `b`.
fn less(a: &Option<ItemStack>, b: &Option<ItemStack>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if ItemStack { count: 1, ..a.clone() } == ItemStack { count: 1, ..b.clone() } => a.count > b.count,
        (a, _) => a.is_some(),
    }
}

impl Made {
    /// This comes out, for no levels.
    pub fn new(item: ItemStack) -> Made {
        Made { item, levels: 0 }
    }
    /// What an anvil takes for it.
    pub fn for_levels(mut self, levels: u32) -> Made {
        self.levels = levels;
        self
    }
}

impl EnchantOffer {
    /// `EnchantOffer::new(5, [("minecraft:knockback", 2)])`: for players of this level.
    pub fn new<'a>(level: u32, enchantments: impl IntoIterator<Item = (&'a str, u8)>) -> EnchantOffer {
        EnchantOffer { level, enchantments: enchantments.into_iter().map(|(id, level)| Enchantment { id: id.to_string(), level }).collect() }
    }
    /// A button that offers nothing.
    pub fn nothing() -> EnchantOffer {
        EnchantOffer { level: 0, enchantments: Vec::new() }
    }
}

impl Splash {
    /// Everybody it reaches gets as much of it as they would, but for those `spared` says yes to (it is
    /// given their ids):
    ///
    /// <!-- code: impl Shown { fn friends_of(&self, who: Option<i32>) -> Vec<i32> { any() } } -->
    /// ```ignore
    /// fn on_splash(&mut self, splash: Splash) -> SplashOutcome {
    ///     let friends = self.friends_of(splash.thrower);
    ///     splash.sparing(|id| friends.contains(&id))
    /// }
    /// ```
    pub fn sparing(mut self, mut spared: impl FnMut(i32) -> bool) -> SplashOutcome {
        let all = self.reached.len();
        self.reached.retain(|r| !spared(r.target));
        if self.reached.len() == all { SplashOutcome::Allow } else { SplashOutcome::Change(self.reached) }
    }
}

impl TradeOffer {
    /// So many of one item for so many of another, as often as one likes:
    /// `TradeOffer::new(ItemStack::new("minecraft:emerald", 1), ItemStack::new("minecraft:bread", 6))`.
    pub fn new(wants: ItemStack, gives: ItemStack) -> TradeOffer {
        TradeOffer { wants, also: None, gives, uses: 0, max_uses: None, experience: false, villager_experience: 0, price_multiplier: 0.0 }
    }
    /// It costs this too.
    pub fn and(mut self, also: ItemStack) -> TradeOffer {
        self.also = Some(also);
        self
    }
    /// It can be taken so often; `uses` counts.
    pub fn times(mut self, most: u32) -> TradeOffer {
        self.max_uses = Some(most);
        self
    }
    /// The player gets experience for it, as from a villager.
    pub fn experience(mut self) -> TradeOffer {
        self.experience = true;
        self
    }
    /// For a villager: how much they learn from it, and how much the price changes with demand
    /// and with what they think of the player (the game's own trades have 0.05 or 0.2).
    pub fn villager(mut self, experience: u32, price_multiplier: f32) -> TradeOffer {
        (self.villager_experience, self.price_multiplier) = (experience, price_multiplier);
        self
    }
    pub fn sold_out(&self) -> bool {
        self.max_uses.is_some_and(|most| self.uses >= most)
    }
}

/// All of it, as it was saved.
impl Default for TemplatePlacing {
    fn default() -> TemplatePlacing {
        TemplatePlacing { turn: TemplateTurn::None, mirror: TemplateMirror::None, integrity: 1.0, entities: true }
    }
}

impl TemplatePlacing {
    pub fn turned(turn: TemplateTurn) -> TemplatePlacing {
        TemplatePlacing { turn, ..Default::default() }
    }
    pub fn mirrored(mut self, mirror: TemplateMirror) -> TemplatePlacing {
        self.mirror = mirror;
        self
    }
    /// Only so much of it (0.0 to 1.0): a ruin.
    pub fn integrity(mut self, part: f32) -> TemplatePlacing {
        self.integrity = part;
        self
    }
    pub fn without_entities(mut self) -> TemplatePlacing {
        self.entities = false;
        self
    }
}

impl ItemStack {
    /// A plain stack: `ItemStack::new("minecraft:diamond", 3)`, or one of a plugin's own
    /// items: `ItemStack::new("gems:ruby", 3)`.
    pub fn new(id: &str, count: u8) -> ItemStack {
        ItemStack { id: id.to_string(), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
    }
    /// A painting that shows this picture and no other: `ItemStack::painting("gallery:dawn")`.
    pub fn painting(id: &str) -> ItemStack {
        ItemStack::new("minecraft:painting", 1).components(&format!("{{\"minecraft:painting/variant\":\"{id}\"}}"))
    }
    /// A goat horn with this call: `ItemStack::horn("gallery:muster")`.
    pub fn horn(id: &str) -> ItemStack {
        ItemStack::new("minecraft:goat_horn", 1).components(&format!("{{\"minecraft:instrument\":\"{id}\"}}"))
    }
    /// A custom name (with `§` codes).
    pub fn named(mut self, name: &str) -> ItemStack {
        self.name = Some(name.to_string());
        self
    }
    /// A line under the name.
    pub fn lore(mut self, line: &str) -> ItemStack {
        self.lore.push(line.to_string());
        self
    }
    /// An enchantment: `.enchant("minecraft:sharpness", 5)`.
    pub fn enchant(mut self, id: &str, level: u8) -> ItemStack {
        self.enchantments.push(Enchantment { id: id.to_string(), level });
        self
    }
    /// Other data components as SNBT: `.components("{\"minecraft:unbreakable\":{}}")`.
    pub fn components(mut self, snbt: &str) -> ItemStack {
        self.components = Some(snbt.to_string());
        self
    }
    /// One thing out of its components, as [`server::read_data`] reads it:
    /// `item.component("custom_data.door")`, `item.component("potion_contents.potion")`.
    pub fn component(&self, path: &str) -> Option<String> {
        server::read_data(self.components.as_deref(), path)
    }
    /// What players read as its name in a language: the one it was given, or its item's.
    pub fn name_in(&self, language: &str) -> String {
        server::stack_name(self, language)
    }
    /// The level of an enchantment on this item (0: none).
    pub fn enchantment(&self, id: &str) -> u8 {
        self.enchantments.iter().find(|e| e.id == id).map_or(0, |e| e.level)
    }
}

impl Effect {
    /// `Effect::new("minecraft:speed", 30, 1)`: Speed II for 30 seconds.
    pub fn new(id: &str, seconds: u32, amplifier: u8) -> Effect {
        Effect { id: id.to_string(), amplifier, duration: seconds.saturating_mul(20).min(i32::MAX as u32) as i32, particles: true }
    }
    /// An effect that never runs out.
    pub fn forever(id: &str, amplifier: u8) -> Effect {
        Effect { id: id.to_string(), amplifier, duration: -1, particles: true }
    }
}

impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3 { x, y, z }
    }
}

/// One block that way.
/// The point alone, without its dimension.
impl From<Location> for Vec3 {
    fn from(l: Location) -> Vec3 {
        Vec3 { x: l.x, y: l.y, z: l.z }
    }
}

impl From<Direction> for Vec3 {
    fn from(d: Direction) -> Vec3 {
        let (x, y, z) = d.step();
        Vec3 { x: x as f64, y: y as f64, z: z as f64 }
    }
}

impl Turn {
    /// Not turned at all.
    pub const NONE: Turn = Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    /// `degrees` round a line, anticlockwise for who looks at it from where it points to:
    /// `Turn::about(Direction::Up, 90.0)` turns north to west. The line is a direction or a
    /// [`Vec3`] of any length.
    pub fn about(line: impl Into<Vec3>, degrees: f64) -> Turn {
        let l = line.into();
        let length = (l.x * l.x + l.y * l.y + l.z * l.z).sqrt();
        if length == 0.0 {
            return Turn::NONE;
        }
        let (sin, cos) = (degrees.to_radians() / 2.0).sin_cos();
        Turn { x: l.x / length * sin, y: l.y / length * sin, z: l.z / length * sin, w: cos }
    }
    /// This turn and then `next`, both round lines that stay where they are in the world.
    pub fn then(self, next: Turn) -> Turn {
        let (a, b) = (next, self);
        Turn {
            x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        }
    }
    /// Where the turn takes a point.
    pub fn apply(self, p: Vec3) -> Vec3 {
        let Turn { x, y, z, w } = self;
        Vec3 {
            x: (1.0 - 2.0 * (y * y + z * z)) * p.x + 2.0 * (x * y - z * w) * p.y + 2.0 * (x * z + y * w) * p.z,
            y: 2.0 * (x * y + z * w) * p.x + (1.0 - 2.0 * (x * x + z * z)) * p.y + 2.0 * (y * z - x * w) * p.z,
            z: 2.0 * (x * z - y * w) * p.x + 2.0 * (y * z + x * w) * p.y + (1.0 - 2.0 * (x * x + y * y)) * p.z,
        }
    }
}

impl StructureMotion {
    /// Standing still.
    pub const STILL: StructureMotion = StructureMotion { velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, axis: Vec3 { x: 0.0, y: 1.0, z: 0.0 }, degrees: 0.0 };

    /// Going this way, so many blocks each tick (20 ticks are a second).
    pub fn going(direction: Direction, blocks: f64) -> StructureMotion {
        let (x, y, z) = direction.step();
        StructureMotion { velocity: Vec3 { x: x as f64 * blocks, y: y as f64 * blocks, z: z as f64 * blocks }, ..StructureMotion::STILL }
    }
    /// Turning round a line through its middle, so many degrees each tick, anticlockwise
    /// for who looks at it from where the line points to.
    pub fn turning(line: impl Into<Vec3>, degrees: f64) -> StructureMotion {
        StructureMotion { axis: line.into(), degrees, ..StructureMotion::STILL }
    }
}

impl StructureBlock {
    /// A block (`minecraft:oak_log[axis=x]`) this far from the one the structure turns round.
    pub fn new(x: i32, y: i32, z: i32, block: &str) -> StructureBlock {
        StructureBlock { x, y, z, block: block.to_string() }
    }
}

/// Two places in structures are equal when they name the same block, so they can be keys of a
/// map.
impl Eq for StructurePos {}
impl std::hash::Hash for StructurePos {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self.structure, self.x, self.y, self.z).hash(h)
    }
}

impl StructurePos {
    /// A place in a moving structure (its entity id), this far from the block it turns round.
    pub fn new(structure: i32, x: i32, y: i32, z: i32) -> StructurePos {
        StructurePos { structure, x, y, z }
    }
    /// The same place, moved by this much (before any turn).
    pub fn offset(&self, dx: i32, dy: i32, dz: i32) -> StructurePos {
        StructurePos { x: self.x + dx, y: self.y + dy, z: self.z + dz, ..*self }
    }
    /// The place next to it that way (before any turn).
    pub fn next(&self, to: Direction) -> StructurePos {
        let (x, y, z) = to.step();
        self.offset(x, y, z)
    }
    /// The block there, with its state.
    pub fn block(&self) -> Option<String> {
        server::structure_block_at(*self)
    }
    /// Change the block there, or add one. One of the same kind keeps what it holds.
    pub fn set_block(&self, block: &str) -> Result<(), Error> {
        server::set_structure_block(*self, Some(block))
    }
    /// Take the block out of the structure, with what it holds.
    pub fn remove_block(&self) -> Result<(), Error> {
        server::set_structure_block(*self, None)
    }
    /// The slots of the chest or other block with items that is there.
    pub fn items(&self) -> Option<Vec<Option<ItemStack>>> {
        server::structure_container(*self)
    }
    /// Put items into the block there, wherever they go in. Returns what did not fit.
    pub fn insert(&self, item: &ItemStack) -> Result<Option<ItemStack>, Error> {
        server::structure_insert(*self, item, None)
    }
    /// Take up to `count` items out of the block there: of this kind, or the first there are.
    pub fn extract(&self, id: Option<&str>, count: u8) -> Result<Option<ItemStack>, Error> {
        server::structure_extract(*self, id, count, None)
    }
    /// The middle of the block, where it is in the world right now.
    pub fn center(&self) -> Option<Vec3> {
        server::structure_point(self.structure, Vec3 { x: self.x as f64, y: self.y as f64, z: self.z as f64 })
    }
    /// What this plugin keeps on the block under a key, as with [`BlockPos::data`].
    pub fn data(&self, key: &str) -> Option<String> {
        server::data(DataHolder::Structure(*self), key)
    }
    /// Keep something on the block, as with [`BlockPos::set_data`]. It goes into the world with
    /// the block when the structure is put down.
    pub fn set_data(&self, key: &str, value: &str) -> Result<(), Error> {
        server::set_data(DataHolder::Structure(*self), key, Some(value))
    }
    /// Take away what this plugin keeps on the block under a key.
    pub fn remove_data(&self, key: &str) -> Result<(), Error> {
        server::set_data(DataHolder::Structure(*self), key, None)
    }
}

impl CommandSender {
    /// The player's name, or `Server` for the console.
    pub fn name(&self) -> &str {
        match self {
            CommandSender::Player(p) => &p.name,
            CommandSender::Console => "Server",
        }
    }
    pub fn player(&self) -> Option<&Player> {
        match self {
            CommandSender::Player(p) => Some(p),
            CommandSender::Console => None,
        }
    }
    /// The console may do anything; a player needs this operator level.
    pub fn is_op(&self, level: u8) -> bool {
        self.player().is_none_or(|p| p.op_level >= level)
    }
}

impl WeatherArea {
    /// Rain `radius` blocks round a place, at its full strength in the inner half.
    pub fn rain(x: f64, z: f64, radius: f64) -> WeatherArea {
        WeatherArea { x, z, radius, edge: radius / 2.0, rain: 1.0, thunder: 0.0 }
    }
    /// A thunderstorm.
    pub fn storm(x: f64, z: f64, radius: f64) -> WeatherArea {
        WeatherArea { thunder: 1.0, ..WeatherArea::rain(x, z, radius) }
    }
}

impl Location {
    /// A point in the overworld.
    pub fn new(x: f64, y: f64, z: f64) -> Location {
        Location::in_dimension(Dimension::Overworld, x, y, z)
    }
    pub fn in_dimension(dimension: Dimension, x: f64, y: f64, z: f64) -> Location {
        Location { dimension, x, y, z, yaw: 0.0, pitch: 0.0 }
    }
    /// The same place, moved by this much.
    pub fn offset(&self, dx: f64, dy: f64, dz: f64) -> Location {
        Location { x: self.x + dx, y: self.y + dy, z: self.z + dz, ..*self }
    }
    /// The way its yaw and pitch look, one block long.
    pub fn direction(&self) -> Vec3 {
        let (yaw, pitch) = ((self.yaw as f64).to_radians(), (self.pitch as f64).to_radians());
        Vec3 { x: -yaw.sin() * pitch.cos(), y: -pitch.sin(), z: yaw.cos() * pitch.cos() }
    }
    /// The same place, turned to look at a point (of the same dimension).
    pub fn facing(&self, at: Vec3) -> Location {
        let (dx, dy, dz) = (at.x - self.x, at.y - self.y, at.z - self.z);
        let yaw = (-dx).atan2(dz).to_degrees() as f32;
        let pitch = (-dy).atan2(dx.hypot(dz)).to_degrees() as f32;
        Location { yaw, pitch, ..*self }
    }
    /// The point alone, for calls that know the dimension (`server::walk_to`).
    pub fn point(&self) -> Vec3 {
        Vec3 { x: self.x, y: self.y, z: self.z }
    }
    /// The block this point is in.
    pub fn block(&self) -> BlockPos {
        BlockPos { dimension: self.dimension, x: self.x.floor() as i32, y: self.y.floor() as i32, z: self.z.floor() as i32 }
    }
    /// Distance in blocks (points in different dimensions are infinitely far apart).
    pub fn distance(&self, o: &Location) -> f64 {
        if self.dimension != o.dimension {
            return f64::INFINITY;
        }
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2) + (self.z - o.z).powi(2)).sqrt()
    }
}

impl Dimension {
    fn number(self) -> u32 {
        match self {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::TheEnd => 2,
            Dimension::Other(n) => n,
        }
    }
    /// Its id: `minecraft:overworld`, `mypack:moon`. This is what to write down, not the
    /// number in `Dimension::Other`, which another start of the server may give to another.
    pub fn id(self) -> String {
        match self {
            Dimension::Overworld => "minecraft:overworld".into(),
            Dimension::Nether => "minecraft:the_nether".into(),
            Dimension::TheEnd => "minecraft:the_end".into(),
            Dimension::Other(_) => self.info().map_or_else(|| Dimension::Overworld.id(), |d| d.id),
        }
    }
    /// The dimension with this id, `minecraft:` left out or not, if the world has it.
    pub fn named(id: &str) -> Option<Dimension> {
        server::dimensions().into_iter().find(|d| d.id == id || d.id.strip_prefix("minecraft:") == Some(id)).map(|d| d.dimension)
    }
    /// What it is like: the heights it has room for, whether it has a sky. None for one of
    /// vanilla's that the world was made without.
    pub fn info(self) -> Option<DimensionInfo> {
        server::dimensions().into_iter().find(|d| d.dimension == self)
    }
    /// Remove this world, which the plugin made ([`NewWorld::open`]), with everything in it.
    /// It goes at the end of the tick; who is in it then is put at the world spawn.
    pub fn remove(self) -> Result<(), Error> {
        server::remove_world(self)
    }
    /// Its border.
    pub fn border(self) -> Option<Border> {
        server::get_border(self)
    }
    /// Change its border, for everybody ([`Border::around`]).
    pub fn set_border(self, border: Border) -> Result<(), Error> {
        server::set_border(self, border)
    }
    /// A place in this dimension.
    pub fn at(self, x: f64, y: f64, z: f64) -> Location {
        Location { dimension: self, x, y, z, yaw: 0.0, pitch: 0.0 }
    }
    /// A block of this dimension.
    pub fn block(self, x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { dimension: self, x, y, z }
    }
    /// The chunks a box of blocks reaches into, to have them ready before building there
    /// ([`server::hold_chunks`]): from one corner (x, z) to the other.
    pub fn chunks(self, from: (i32, i32), to: (i32, i32)) -> Vec<ChunkPos> {
        let range = |a: i32, b: i32| a.min(b) >> 4..=a.max(b) >> 4;
        range(from.0, to.0).flat_map(|x| range(from.1, to.1).map(move |z| ChunkPos { dimension: self, x, z })).collect()
    }
}

/// A world of the plugin's own:
///
/// ```ignore
/// let arena = NewWorld::empty("arena").open()?;
/// let plots = NewWorld::flat("plots", &[("bedrock", 1), ("dirt", 3), ("grass_block", 1)]).open()?;
/// let mine = NewWorld::like("mine", Dimension::Overworld).seed(7).structures().open()?;
/// ```
impl NewWorld {
    fn of(name: &str, ground: WorldGround) -> NewWorld {
        NewWorld { name: name.into(), ground, dimension_type: None, biome: None, seed: None, structures: false, structure_sets: Vec::new() }
    }
    /// A world with nothing in it. (Names: a to z, 0 to 9, `_` and `-`.)
    pub fn empty(name: &str) -> NewWorld {
        NewWorld::of(name, WorldGround::Empty)
    }
    /// A world of layers, from the lowest block up: a block's id and how many of it.
    pub fn flat(name: &str, layers: &[(&str, u32)]) -> NewWorld {
        NewWorld::of(name, WorldGround::Flat(layers.iter().map(|&(block, height)| FlatLayer { block: block.into(), height }).collect()))
    }
    /// A world with the terrain of a dimension there is; give it a [`seed`](NewWorld::seed),
    /// or it is the same land once more.
    pub fn like(name: &str, dimension: Dimension) -> NewWorld {
        NewWorld::of(name, WorldGround::Like(dimension))
    }
    /// A world with everything in it that is in another one now: a fresh arena for each
    /// match, made of the one that was built.
    pub fn copy(name: &str, dimension: Dimension) -> NewWorld {
        NewWorld::of(name, WorldGround::Copy(dimension))
    }
    /// A world made by a `generator` as data packs write it in `dimension/<id>.json`.
    pub fn generator(name: &str, json: &str) -> NewWorld {
        NewWorld::of(name, WorldGround::Generator(json.into()))
    }
    /// A world whose land the plugin makes itself, chunk by chunk ([`Plugin::make_chunk`]). `land`
    /// tells it which of its lands this is, and whatever else it has to know.
    pub fn own(name: &str, land: &str) -> NewWorld {
        NewWorld::of(name, WorldGround::Own(OwnLand { land: land.into(), biomes: Vec::new(), features: false, caves: false, sea_level: None }))
    }
    /// The biomes there are in a land of the plugin's own; the first is everywhere where its
    /// chunks say nothing ([`LandChunk::biome`]). An empty or a flat world has only the first.
    pub fn biomes(mut self, ids: &[&str]) -> NewWorld {
        match &mut self.ground {
            WorldGround::Own(l) => l.biomes = ids.iter().map(|b| b.to_string()).collect(),
            _ => self.biome = ids.first().map(|b| b.to_string()),
        }
        self
    }
    /// Trees, flowers, ores and the like, as those biomes have them, in a land of the plugin's own.
    pub fn features(mut self) -> NewWorld {
        if let WorldGround::Own(l) = &mut self.ground {
            l.features = true;
        }
        self
    }
    /// The game's caves go through the ground of a land of the plugin's own.
    pub fn caves(mut self) -> NewWorld {
        if let WorldGround::Own(l) = &mut self.ground {
            l.caves = true;
        }
        self
    }
    /// How high the sea stands in a land of the plugin's own, where that is not y 63. (For one without
    /// a sea, something far below its ground: its caves are dry then.)
    pub fn sea_level(mut self, y: i32) -> NewWorld {
        if let WorldGround::Own(l) = &mut self.ground {
            l.sea_level = Some(y);
        }
        self
    }
    /// What the terrain goes by.
    pub fn seed(mut self, seed: i64) -> NewWorld {
        self.seed = Some(seed);
        self
    }
    /// Villages, temples and the like are built too.
    pub fn structures(mut self) -> NewWorld {
        self.structures = true;
        self
    }
    /// Of all structures, only those of these sets are built: `villages`, or a data pack's `mazes:towers`.
    pub fn only_structures(mut self, sets: &[&str]) -> NewWorld {
        self.structures = true;
        self.structure_sets = sets.iter().map(|s| s.to_string()).collect();
        self
    }
    /// The biome of an empty or flat world, or the only one of a world like another.
    pub fn biome(mut self, id: &str) -> NewWorld {
        self.biome = Some(id.into());
        self
    }
    /// The dimension type (`the_nether`, or a data pack's): sky, height, beds, water.
    pub fn dimension_type(mut self, id: &str) -> NewWorld {
        self.dimension_type = Some(id.into());
        self
    }
    /// The world: the one the plugin has of this name, as it is, or else a new one.
    pub fn open(&self) -> Result<Dimension, Error> {
        server::create_world(self)
    }
}

/// Dimensions can be compared, and be keys of a map.
impl Eq for Dimension {}
impl std::hash::Hash for Dimension {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.number().hash(h)
    }
}

impl Direction {
    pub const ALL: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

    /// One block that way: (x, y, z).
    pub fn step(self) -> (i32, i32, i32) {
        match self {
            Direction::Down => (0, -1, 0),
            Direction::Up => (0, 1, 0),
            Direction::North => (0, 0, -1),
            Direction::South => (0, 0, 1),
            Direction::West => (-1, 0, 0),
            Direction::East => (1, 0, 0),
        }
    }
    pub fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }
    /// As block states name it: `north`.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        }
    }
    /// The way a block faces, from the `facing` of its state
    /// (`gems:gem_cutter[facing=east]`).
    pub fn facing(block: &str) -> Option<Direction> {
        let way = block_property(block, "facing")?;
        Direction::ALL.into_iter().find(|d| d.name() == way)
    }
}

/// Two positions are equal when they name the same block, so they can be keys of a map.
impl Eq for BlockPos {}
impl std::hash::Hash for BlockPos {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self.dimension, self.x, self.y, self.z).hash(h)
    }
}

impl BlockPos {
    /// A block in the overworld.
    pub fn new(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::in_dimension(Dimension::Overworld, x, y, z)
    }
    pub fn in_dimension(dimension: Dimension, x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { dimension, x, y, z }
    }
    /// The same block, moved by this much.
    pub fn offset(&self, dx: i32, dy: i32, dz: i32) -> BlockPos {
        BlockPos { x: self.x + dx, y: self.y + dy, z: self.z + dz, ..*self }
    }
    /// The block next to it that way.
    pub fn next(&self, to: Direction) -> BlockPos {
        let (x, y, z) = to.step();
        self.offset(x, y, z)
    }
    /// How light it is there; none where the world is not loaded.
    pub fn light(&self) -> Option<LightLevel> {
        server::light(*self)
    }
    /// Where a nether portal here leads: a block at the foot of the portal on the other side, or
    /// none if there is none yet. Looks through saved land, so not for every tick.
    pub fn portal_exit(&self) -> Result<Option<BlockPos>, Error> {
        server::portal_exit(*self)
    }
    /// Look for the nearest structure from here: an id (`minecraft:village_plains`) or a tag
    /// (`#minecraft:village`). The answer comes to [`Plugin::on_place_found`] with the number
    /// this returns.
    pub fn find_structure(&self, what: &str) -> Result<u32, Error> {
        server::find_place(*self, PlaceKind::Structure, what)
    }
    /// The structures the land was made with that this place is in ([`StructureHere`]); none where
    /// nothing is loaded.
    pub fn structures(&self) -> Vec<StructureHere> {
        server::structures_at(*self)
    }
    /// Look for the nearest place with this biome, or one of a tag's. The answer comes to
    /// [`Plugin::on_place_found`].
    pub fn find_biome(&self, what: &str) -> Result<u32, Error> {
        server::find_place(*self, PlaceKind::Biome, what)
    }
    /// The beds, bells, workstations, hives, portals and the like up to so many blocks from here (at most
    /// 128), the nearest first ([`PointOfInterest`]): a kind (`minecraft:home`: beds) or a tag
    /// (`#minecraft:village`). Only those in loaded chunks.
    pub fn points_of_interest(&self, radius: u32, what: &str) -> Result<Vec<PointOfInterest>, Error> {
        server::points_of_interest(*self, radius, what)
    }
    /// Look for the nearest point of interest up to 256 blocks away, also where nothing is loaded. The
    /// answer comes to [`Plugin::on_place_found`].
    pub fn find_point_of_interest(&self, what: &str) -> Result<u32, Error> {
        server::find_place(*self, PlaceKind::PointOfInterest, what)
    }
    /// Let something of the land grow or lie here, as `/place feature` does: `minecraft:cherry`.
    pub fn place_feature(&self, id: &str) -> Result<(), Error> {
        server::place_feature(id, *self)
    }
    /// Build a whole structure in this chunk, as `/place structure` does: `minecraft:igloo`.
    pub fn place_structure(&self, id: &str) -> Result<(), Error> {
        server::place_structure(id, *self)
    }
    /// Use bone meal on the block. False: nothing came of it.
    pub fn bone_meal(&self) -> bool {
        server::bone_meal(*self)
    }
    /// What this plugin keeps on the block under a key (see [`BlockPos::set_data`]).
    pub fn data(&self, key: &str) -> Option<String> {
        server::data(DataHolder::Block(*self), key)
    }
    /// Keep something on the block, which is saved with the world, goes where the block goes
    /// and is gone when the block is. Works for plugin blocks with `keeps_data` or `holds`
    /// and for vanilla's chests, signs, furnaces and the like; fails for any other.
    pub fn set_data(&self, key: &str, value: &str) -> Result<(), Error> {
        server::set_data(DataHolder::Block(*self), key, Some(value))
    }
    /// Take away what this plugin keeps on the block under a key.
    pub fn remove_data(&self, key: &str) -> Result<(), Error> {
        server::set_data(DataHolder::Block(*self), key, None)
    }
    /// The middle of the block.
    pub fn center(&self) -> Location {
        Location::in_dimension(self.dimension, self.x as f64 + 0.5, self.y as f64 + 0.5, self.z as f64 + 0.5)
    }
}

/// The plugin's own key-value store, kept by the server in `plugins/<id>/storage.json`.
/// Good for small things that must outlive a restart: homes, balances, settings.
pub mod storage {
    use crate::{Error, server};

    pub fn get(key: &str) -> Option<String> {
        server::storage_get(key)
    }
    /// A stored value parsed as a number or anything else that reads from text.
    pub fn get_as<T: std::str::FromStr>(key: &str) -> Option<T> {
        server::storage_get(key)?.parse().ok()
    }
    /// Store a value (anything that prints as text). Fails when the store is full.
    pub fn set(key: &str, value: impl std::fmt::Display) -> Result<(), Error> {
        server::storage_set(key, &value.to_string())
    }
    pub fn delete(key: &str) {
        server::storage_delete(key)
    }
    /// The keys starting with `prefix`, sorted.
    pub fn keys(prefix: &str) -> Vec<String> {
        server::storage_keys(prefix)
    }
}

/// Items the server keeps for the plugin: named stashes of 54 slots, saved with the world. An
/// item menu lets players use one like a chest ([`ItemMenu::stash`]): a backpack, a guild's
/// vault, a mailbox. A name is up to 64 of a to z, 0 to 9, `_` and `-`; a player's `uuid` is one.
pub mod stash {
    use crate::{Error, ItemStack, MenuItem, server};

    /// What is in a stash (nothing in one that was never used).
    pub fn items(name: &str) -> Result<Vec<MenuItem>, Error> {
        server::stash_items(name)
    }
    /// Put an item into a slot (0 to 53) in place of what is there; `None` empties it.
    pub fn set(name: &str, slot: u32, item: Option<&ItemStack>) -> Result<(), Error> {
        server::set_stash_item(name, slot, item)
    }
    /// Put an item into the first `slots` slots as a hopper would. Returns what found no place.
    pub fn add(name: &str, slots: u32, item: &ItemStack) -> Result<Option<ItemStack>, Error> {
        server::add_to_stash(name, slots, item)
    }
    /// Throw a stash away with everything in it. False when there was nothing in it.
    pub fn remove(name: &str) -> Result<bool, Error> {
        server::remove_stash(name)
    }
    /// The names of the stashes that hold something, in order.
    pub fn names() -> Vec<String> {
        server::stashes()
    }
}

/// Pieces of land to put down as often as one likes: the game's templates, those of data packs and
/// plugins, and those kept in the world with a structure block or with [`template::save`].
pub mod template {
    use crate::{BlockPos, Error, Player, ShownBlock, TemplatePlacing, Vec3, server};

    /// The ids of all there are.
    pub fn ids() -> Vec<String> {
        server::templates()
    }
    /// How large it is before it is turned.
    pub fn size(id: &str) -> Result<Vec3, Error> {
        server::template_size(id)
    }
    /// What it would put where, if placed at `at`.
    pub fn blocks(id: &str, at: BlockPos, how: TemplatePlacing) -> Result<Vec<(BlockPos, String)>, String> {
        let list = server::template_blocks(id, how.turn, how.mirror)?;
        Ok(list.into_iter().map(|(p, block)| (at.offset(p.x, p.y, p.z), block)).collect())
    }
    /// Place it: its corner with the smallest x, y and z goes to `at`, and a turned one lies round
    /// that corner.
    pub fn place(id: &str, at: BlockPos, how: TemplatePlacing) -> Result<(), Error> {
        server::place_template(id, at, how)
    }
    /// Show a player, and nobody else, how it would look, all but its air.
    /// [`Player::show_real_blocks`] takes it away.
    pub fn show(player: &Player, id: &str, at: BlockPos, how: TemplatePlacing) -> Result<(), Error> {
        let there = blocks(id, at, how)?.into_iter().filter(|(_, block)| block != "minecraft:air");
        let list: Vec<ShownBlock> = there.map(|(pos, block)| ShownBlock { pos, block: Some(block) }).collect();
        server::show_blocks(player.id, &list)
    }
    /// Keep the blocks of a box (at most 48 a side) as `<plugin>:<name>`, with what lives in it if
    /// `entities` is true. It stays with the world.
    pub fn save(name: &str, from: BlockPos, to: BlockPos, entities: bool) -> Result<(), Error> {
        server::save_template(name, from, to, entities)
    }
    /// Throw away one this plugin saved. False: there was none.
    pub fn remove(name: &str) -> Result<bool, Error> {
        server::remove_template(name)
    }
}

/// The plugin's own SQL database (SQLite), kept by the server and made the first time it
/// is used. Values for the `?` in a statement are [`DbValue`]s; most Rust values turn into
/// one with `.into()`.
///
/// <!-- code: let uuid: &str; let x: f64; let y: f64; let z: f64 -->
/// ```ignore
/// db::batch("CREATE TABLE IF NOT EXISTS homes (player TEXT PRIMARY KEY, x REAL, y REAL, z REAL)")?;
/// db::execute("INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?)", &[uuid.into(), x.into(), y.into(), z.into()])?;
/// let rows = db::query("SELECT x, y, z FROM homes WHERE player = ?", &[uuid.into()])?;
/// if let Some(row) = rows.rows.first() {
///     let x = row[0].as_f64();
/// }
/// ```
pub mod db {
    use crate::{DbRows, DbValue, Error, server};

    /// Run one statement that changes something; how many rows it changed.
    pub fn execute(sql: &str, params: &[DbValue]) -> Result<u64, Error> {
        server::db_execute(sql, params)
    }
    /// Run one statement and get its rows.
    pub fn query(sql: &str, params: &[DbValue]) -> Result<DbRows, Error> {
        server::db_query(sql, params)
    }
    /// The first value of the first row, if there is one: for `SELECT count(*)` and the like.
    pub fn query_value(sql: &str, params: &[DbValue]) -> Result<Option<DbValue>, String> {
        Ok(server::db_query(sql, params)?.rows.into_iter().next().and_then(|r| r.into_iter().next()))
    }
    /// Run several statements separated by `;`, without values: a schema, a migration.
    pub fn batch(sql: &str) -> Result<(), Error> {
        server::db_batch(sql)
    }
    /// The row id of the last row this plugin inserted.
    pub fn last_insert_id() -> i64 {
        server::db_last_insert_id()
    }
    /// Run `f` in a transaction: committed when it returns `Ok`, undone when it returns
    /// `Err` (or the event returns without either).
    pub fn transaction<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        server::db_execute("BEGIN", &[])?;
        match f() {
            Ok(v) => {
                server::db_execute("COMMIT", &[])?;
                Ok(v)
            }
            Err(e) => {
                let _ = server::db_execute("ROLLBACK", &[]);
                Err(e)
            }
        }
    }
}

impl DbValue {
    pub fn is_null(&self) -> bool {
        matches!(self, DbValue::Null)
    }
    /// A whole number (a real is cut, text is read as a number).
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            DbValue::Integer(n) => Some(*n),
            DbValue::Real(f) => Some(*f as i64),
            DbValue::Text(t) => t.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            DbValue::Integer(n) => Some(*n as f64),
            DbValue::Real(f) => Some(*f),
            DbValue::Text(t) => t.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            DbValue::Text(t) => Some(t),
            _ => None,
        }
    }
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            DbValue::Blob(b) => Some(b),
            DbValue::Text(t) => Some(t.as_bytes()),
            _ => None,
        }
    }
}

macro_rules! db_value_from {
    ($($t:ty => $v:ident as $c:ty),* $(,)?) => {
        $(impl From<$t> for DbValue {
            fn from(x: $t) -> Self {
                DbValue::$v(x as $c)
            }
        })*
    };
}
db_value_from!(i64 => Integer as i64, i32 => Integer as i64, u32 => Integer as i64, i16 => Integer as i64, u16 => Integer as i64, i8 => Integer as i64, u8 => Integer as i64, f64 => Real as f64, f32 => Real as f64);

impl From<bool> for DbValue {
    fn from(b: bool) -> Self {
        DbValue::Integer(b as i64)
    }
}
impl From<&str> for DbValue {
    fn from(s: &str) -> Self {
        DbValue::Text(s.to_string())
    }
}
impl From<String> for DbValue {
    fn from(s: String) -> Self {
        DbValue::Text(s)
    }
}
impl From<&String> for DbValue {
    fn from(s: &String) -> Self {
        DbValue::Text(s.clone())
    }
}
impl From<Vec<u8>> for DbValue {
    fn from(b: Vec<u8>) -> Self {
        DbValue::Blob(b)
    }
}
impl From<&[u8]> for DbValue {
    fn from(b: &[u8]) -> Self {
        DbValue::Blob(b.to_vec())
    }
}
impl<T: Into<DbValue>> From<Option<T>> for DbValue {
    fn from(o: Option<T>) -> Self {
        o.map_or(DbValue::Null, Into::into)
    }
}

/// How the plugin goes together with others: what [`Plugin::info`] adds.
impl PluginInfo {
    /// The name players and the owner see (its id, unless said).
    pub fn named(mut self, name: &str) -> PluginInfo {
        self.name = name.to_string();
        self
    }
    fn with_need(mut self, id: &str, versions: &str, optional: bool) -> PluginInfo {
        self.needs.push(PluginNeed { id: id.to_string(), versions: versions.to_string(), optional });
        self
    }
    /// It cannot run without this plugin (or one that offers this), which starts before it.
    /// `versions` as in a Cargo.toml: `"1.2"` is 1.2 or newer but not 2, `"*"` any.
    pub fn needs(self, id: &str, versions: &str) -> PluginInfo {
        self.with_need(id, versions, false)
    }
    /// It can use this plugin, which starts before it if it is there. Ask
    /// [`server::plugins`] whether it is.
    pub fn can_use(self, id: &str, versions: &str) -> PluginInfo {
        self.with_need(id, versions, true)
    }
    /// It cannot run beside this plugin. `why` tells the owner.
    pub fn clashes_with(mut self, id: &str, versions: &str, why: &str) -> PluginInfo {
        self.clashes.push(PluginClash { id: id.to_string(), versions: versions.to_string(), why: why.to_string() });
        self
    }
    /// It can stand for this in what other plugins need: `economy`, `claims`.
    pub fn offers(mut self, what: &str) -> PluginInfo {
        self.offers.push(what.to_string());
        self
    }
    /// Where newer versions of it are: `github:owner/name`, whose newest release has the
    /// plugin's file, or an https address. The owner gets them with `/plugins update`; nothing
    /// is asked or got without them.
    pub fn updates(mut self, from: &str) -> PluginInfo {
        self.updates = from.to_string();
        self
    }
    /// It forbids things (claims, protected blocks, anti-cheat) and is asked before other
    /// plugins, so that none of them acts on what it does not allow.
    pub fn asked_first(mut self) -> PluginInfo {
        self.asked = Asked::First;
        self
    }
    /// It only watches (logs, statistics, maps) and is asked after the other plugins: it
    /// hears of what none of them cancelled.
    pub fn asked_last(mut self) -> PluginInfo {
        self.asked = Asked::Last;
        self
    }
}

impl DbRows {
    /// Where the column with this name is in each row.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.eq_ignore_ascii_case(name))
    }
    /// The value in `row` under the column `name`.
    pub fn get(&self, row: usize, name: &str) -> Option<&DbValue> {
        self.rows.get(row)?.get(self.column(name)?)
    }
}

/// Web requests, to the hosts the server's owner allowed this plugin in flint.toml
/// (`[plugins.network]`). A request travels while the game goes on; its answer comes to
/// [`Plugin::on_http_response`].
///
/// ```ignore
/// let id = HttpRequest::post("https://discord.com/api/webhooks/…")
///     .json(r#"{"content": "The server is up"}"#)
///     .send()?;
/// ```
pub mod http {
    /// Whether the owner allowed this plugin to send requests to this address.
    pub fn allowed(url: &str) -> bool {
        crate::server::http_allowed(url)
    }
}

/// Permissions: named rights such as `gems.give` that the server's owner hands to players
/// and groups (in `permissions.json`, or with `/perm`). A plugin declares the ones it uses,
/// with who has them when the owner said nothing (a default operator level), and asks
/// with [`Player::has_permission`]. A command can need one: [`Command::permission`].
///
/// ```ignore
/// permission::declare("gems.give", "Hand out gems", 2)?;
/// if player.has_permission("gems.give") { /* … */ }
/// ```
pub mod permission {
    /// Declare a permission: its node (the plugin's id, a dot, then a name), what it
    /// allows, and the operator level that has it by default (0: everyone).
    pub fn declare(node: &str, description: &str, default_level: u8) -> Result<(), crate::Error> {
        crate::server::register_permission(&crate::PermissionSpec { node: node.to_string(), description: description.to_string(), default_level })
    }

    /// Whether somebody has a permission who need not be here, by their UUID: who is logging in
    /// ([`Plugin::on_login`](crate::Plugin::on_login)), the owner of a plot. ([`Player::has_permission`](crate::Player::has_permission)
    /// is for those who are.)
    pub fn of(uuid: &str, node: &str) -> bool {
        crate::server::member_has_permission(uuid, node)
    }
}

/// A web socket: a line to a service that stays open and carries messages both ways, such as
/// the gateway a chat bot listens to. It may go where the plugin's web requests may go
/// ([`http`]). What comes from it is told to [`Plugin::on_socket`].
///
/// <!-- code: self.line: WebSocket -->
/// ```ignore
/// fn enable() -> Result<Self, String> {
///     Ok(Link { line: WebSocket::open("wss://chat.example.org/room")? })
/// }
///
/// fn on_socket(&mut self, socket: WebSocket, event: SocketEvent) {
///     match event {
///         SocketEvent::Open => { let _ = socket.send("hello"); }
///         SocketEvent::Message(SocketMessage::Text(line)) => server::broadcast(&line),
///         SocketEvent::Message(SocketMessage::Data(_)) => {}
///         SocketEvent::Closed(end) => { /* open it again in a while: `server::schedule` */ }
///     }
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WebSocket(pub u32);

impl WebSocket {
    /// Start connecting to a `wss://` or `ws://` address.
    pub fn open(url: &str) -> Result<WebSocket, Error> {
        WebSocket::open_with(url, &[])
    }
    /// The same, with headers of your own (`Authorization`) sent along.
    pub fn open_with(url: &str, headers: &[(String, String)]) -> Result<WebSocket, Error> {
        server::socket_open(url, headers).map(WebSocket)
    }
    /// Send text.
    pub fn send(&self, text: &str) -> Result<(), Error> {
        server::socket_send(self.0, &SocketMessage::Text(text.to_string()))
    }
    pub fn send_data(&self, data: Vec<u8>) -> Result<(), Error> {
        server::socket_send(self.0, &SocketMessage::Data(data))
    }
    /// Say goodbye (a normal end) once what was sent is out.
    pub fn close(&self) {
        let _ = server::socket_close(self.0, 1000, "");
    }
}

impl HttpRequest {
    pub fn new(method: &str, url: &str) -> HttpRequest {
        HttpRequest { method: method.to_string(), url: url.to_string(), headers: Vec::new(), body: None, timeout_ms: None }
    }
    pub fn get(url: &str) -> HttpRequest {
        HttpRequest::new("GET", url)
    }
    pub fn post(url: &str) -> HttpRequest {
        HttpRequest::new("POST", url)
    }
    pub fn put(url: &str) -> HttpRequest {
        HttpRequest::new("PUT", url)
    }
    pub fn delete(url: &str) -> HttpRequest {
        HttpRequest::new("DELETE", url)
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }
    /// A JSON body (and the header that says so).
    pub fn json(self, json: &str) -> Self {
        self.header("Content-Type", "application/json").body(json.as_bytes().to_vec())
    }
    /// Give up after this many milliseconds (10 seconds unless set; at most 60 seconds).
    pub fn timeout_ms(mut self, ms: u32) -> Self {
        self.timeout_ms = Some(ms);
        self
    }
    /// Send it. Returns the request's number, which its answer comes back with.
    pub fn send(&self) -> Result<u32, Error> {
        crate::server::http_send(self)
    }
}

impl HttpResponse {
    /// The body as text (bytes that are not UTF-8 become �).
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// The first header with this name (any case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    /// 200 to 299.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// The plugin's own folder on the server (`plugins/<id>/`), seen from inside the plugin.
/// Read and write files there with `std::fs`; nothing outside it is reachable.
pub fn data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from("/")
}

/// The text of the plugin's `config.toml`, written with `default` first if it is missing. For a
/// plugin that reads the file itself: naming [`settings`] is easier, for the owner, too.
pub fn config_text(default: &str) -> String {
    let path = data_dir().join("config.toml");
    match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(_) => {
            let _ = std::fs::write(&path, default);
            default.to_string()
        }
    }
}

/// The text that shows an icon (`gems:coin`, see [`CustomIcon`]): put it into any text
/// the plugin sends, a chat line, a title, a boss bar, an item's name. Empty when no
/// plugin declared that icon, and in `content`, which runs before there are any.
pub fn icon(id: &str) -> String {
    server::icon(id).unwrap_or_default()
}

/// Write to the server log, labelled with the plugin's id.
pub fn log(level: LogLevel, message: &str) {
    server::log(level, message)
}

/// `info!("...")`: a line in the server log.
#[macro_export]
macro_rules! info {
    ($($t:tt)*) => { $crate::server::log($crate::LogLevel::Info, &format!($($t)*)) };
}

/// `warn!("...")`: a warning in the server log.
#[macro_export]
macro_rules! warn {
    ($($t:tt)*) => { $crate::server::log($crate::LogLevel::Warn, &format!($($t)*)) };
}

/// `error!("...")`: an error in the server log.
#[macro_export]
macro_rules! error {
    ($($t:tt)*) => { $crate::server::log($crate::LogLevel::Error, &format!($($t)*)) };
}

/// Makes a type the plugin: `flint_plugin::export!(MyPlugin);` once, in the plugin crate.
/// The plugin's id, name, version, description and authors come from its `Cargo.toml`;
/// [`Plugin::info`] adds how it goes together with other plugins.
#[macro_export]
macro_rules! export {
    ($ty:ty) => {
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub fn __flint_plugin_enable() -> ::core::result::Result<::std::boxed::Box<dyn $crate::Plugin>, ::std::string::String> {
            <$ty as $crate::Plugin>::enable().map(|p| ::std::boxed::Box::new(p) as ::std::boxed::Box<dyn $crate::Plugin>)
        }
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub fn __flint_plugin_info() -> $crate::PluginInfo {
            <$ty as $crate::Plugin>::info($crate::PluginInfo {
                id: ::core::env!("CARGO_PKG_NAME").to_string(),
                name: ::core::env!("CARGO_PKG_NAME").to_string(),
                version: ::core::env!("CARGO_PKG_VERSION").to_string(),
                description: ::core::env!("CARGO_PKG_DESCRIPTION").to_string(),
                authors: ::core::env!("CARGO_PKG_AUTHORS").split(':').filter(|a| !a.is_empty()).map(|a| a.to_string()).collect(),
                needs: ::std::vec::Vec::new(),
                clashes: ::std::vec::Vec::new(),
                offers: ::std::vec::Vec::new(),
                asked: $crate::Asked::Normally,
                updates: ::std::string::String::new(),
                settings: ::std::vec::Vec::new(),
            })
        }
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub fn __flint_plugin_content() -> $crate::Content {
            <$ty as $crate::Plugin>::content()
        }
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub fn __flint_plugin_run_job(
            name: ::std::string::String,
            input: ::std::vec::Vec<u8>,
        ) -> ::core::result::Result<::std::vec::Vec<u8>, ::std::string::String> {
            <$ty as $crate::Plugin>::run_job(name, input)
        }
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub fn __flint_plugin_make_chunk(chunk: &mut $crate::LandChunk) -> ::core::result::Result<(), ::std::string::String> {
            <$ty as $crate::Plugin>::make_chunk(chunk)
        }
        #[doc(hidden)]
        use $crate::rt::Shim as __FlintPluginShim;
        $crate::bindings::__export_plugin_world!(__FlintPluginShim);
    };
}

/// How heavy the plugin is on a server, for the owner to go by: a number from 1 (next to nothing) to 10
/// (very heavy). `/plugins <plugin>` and `/plugins menu` show it. Once, anywhere in the plugin:
///
/// ```
/// flint_plugin::impact!(4);
/// ```
///
/// So that plugins can be compared, each number is for twice as much as the one before: 1 is for less than
/// 0.05 ms of each tick on a busy server, 2 for less than 0.1 ms, 4 for 0.2 to 0.4 ms, 10 for 12.8 ms and more.
/// Work on other cores (jobs, land) counts a tenth. `plugins times <plugin>` on the server's
/// console tells you what yours takes.
#[macro_export]
macro_rules! impact {
    ($level:literal) => {
        const _: () = {
            assert!(1 <= $level && $level <= 10, "a plugin's impact is a number from 1 to 10");
            // (A part of the file that Flint reads, and nothing the plugin does.)
            #[cfg(target_arch = "wasm32")]
            #[used]
            #[unsafe(link_section = "flint:impact")]
            static IMPACT: [u8; ::core::stringify!($level).len()] = *::core::stringify!($level).as_bytes().first_chunk().unwrap();
        };
    };
}

#[doc(hidden)]
pub mod rt {
    use super::*;
    use crate::bindings::exports::flint::plugin::events::{self, ChunkOutcome, Heard, JobEnd};
    use std::cell::{Cell, RefCell};

    unsafe extern "Rust" {
        safe fn __flint_plugin_enable() -> Result<Box<dyn Plugin>, String>;
        safe fn __flint_plugin_info() -> PluginInfo;
        safe fn __flint_plugin_content() -> Content;
        safe fn __flint_plugin_run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String>;
        safe fn __flint_plugin_make_chunk(chunk: &mut LandChunk) -> Result<(), String>;
    }

    thread_local! {
        static PLUGIN: RefCell<Option<Box<dyn Plugin>>> = const { RefCell::new(None) };
        pub(crate) static UNHEARD: Cell<bool> = const { Cell::new(false) };
    }

    fn with<R>(unhandled: R, f: impl FnOnce(&mut dyn Plugin) -> R) -> R {
        let answer = PLUGIN.with(|p| match p.borrow_mut().as_deref_mut() {
            Some(p) => f(p),
            None => unhandled,
        });
        tasks::turn();
        answer
    }

    /// The same for an event of which nothing comes.
    fn heard(f: impl FnOnce(&mut dyn Plugin)) -> Heard {
        UNHEARD.set(false);
        with((), f);
        if UNHEARD.replace(false) { Heard::Unhandled } else { Heard::Heard }
    }

    /// The plugin, for what it said is to be done later.
    pub(crate) fn lend<R>(f: impl FnOnce(&mut dyn Plugin) -> R) -> R {
        PLUGIN.with(|p| match p.try_borrow_mut().ok().as_mut().and_then(|p| p.as_deref_mut()) {
            Some(p) => f(p),
            None => panic!("`tasks::with` is for tasks: here the plugin is in use already (it is `self`, or what the function was given)"),
        })
    }

    pub struct Shim;

    impl crate::bindings::Guest for Shim {
        fn info() -> PluginInfo {
            __flint_plugin_info()
        }
        fn content() -> Content {
            __flint_plugin_content()
        }
        fn enable() -> Result<(), String> {
            let p = __flint_plugin_enable()?;
            PLUGIN.with(|s| *s.borrow_mut() = Some(p));
            tasks::turn();
            Ok(())
        }
        fn disable() {
            tasks::stop();
            if let Some(mut p) = PLUGIN.with(|s| s.borrow_mut().take()) {
                p.disable();
            }
        }
    }

    impl events::Guest for Shim {
        fn on_login(name: String, uuid: String, edition: Edition, address: Option<String>) -> LoginOutcome {
            with(LoginOutcome::Unhandled, |p| p.on_login(name, uuid, edition, address))
        }
        fn on_join(player: Player) -> Heard {
            heard(|p| p.on_join(player))
        }
        fn on_quit(player: Player) -> Heard {
            let id = player.id;
            let answer = heard(|p| p.on_quit(player));
            // (`Unhandled` would be the last this plugin hears of anybody who leaves.)
            if tasks::left(id) { Heard::Heard } else { answer }
        }
        fn on_announce(player: Player, kind: Announcement, message: String) -> ChatOutcome {
            with(ChatOutcome::Unhandled, |p| p.on_announce(player, kind, message))
        }
        fn on_chat(player: Player, message: String) -> ChatOutcome {
            with(ChatOutcome::Unhandled, |p| p.on_chat(player, message))
        }
        fn on_command(sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
            if command::runs(&command) {
                let answer = with(Outcome::Unhandled, |p| command::run(p, sender, command, args));
                command::over();
                return answer;
            }
            with(Outcome::Unhandled, |p| p.on_command(sender, command, args))
        }
        fn on_complete(sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
            with(None, |p| p.on_complete(sender, command, args))
        }
        fn on_block_break(player: Player, pos: BlockPos, block: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_block_break(player, pos, block))
        }
        fn on_block_place(player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_block_place(player, pos, block, face))
        }
        fn on_interact(player: Player, hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_interact(player, hand, item, block))
        }
        fn on_move(player: Player, from: Location, to: Location) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_move(player, from, to))
        }
        fn on_damage(player: Player, amount: f32, cause: String, attacker: Option<i32>) -> DamageOutcome {
            with(DamageOutcome::Unhandled, |p| p.on_damage(player, amount, cause, attacker))
        }
        fn on_shield_block(player: Player, shield: ItemStack, amount: f32, cause: String, attacker: Option<i32>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_shield_block(player, shield, amount, cause, attacker))
        }
        fn on_dying(entity: Entity, cause: String, attacker: Option<i32>, totem: Option<ItemStack>) -> DyingOutcome {
            with(DyingOutcome::Unhandled, |p| p.on_dying(entity, cause, attacker, totem))
        }
        fn on_death(player: Player, message: String) -> Heard {
            heard(|p| p.on_death(player, message))
        }
        fn on_respawn(player: Player) -> Heard {
            heard(|p| p.on_respawn(player))
        }
        fn on_timer(task: u32) -> Heard {
            if tasks::rings(task) { Heard::Heard } else { heard(|p| p.on_timer(task)) }
        }
        fn on_player_command(player: Player, line: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_player_command(player, line))
        }
        fn on_interact_entity(player: Player, entity: Entity, hand: Hand) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_interact_entity(player, entity, hand))
        }
        fn on_block_hit(player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_block_hit(player, pos, block, face))
        }
        fn on_shown_block_click(player: Player, pos: BlockPos, block: String, attack: bool) -> Heard {
            heard(|p| p.on_shown_block_click(player, pos, block, attack))
        }
        fn on_toggle_sneak(player: Player, sneaking: bool) -> Heard {
            heard(|p| p.on_toggle_sneak(player, sneaking))
        }
        fn on_item_release(player: Player, item: ItemStack, hand: Hand, ticks: u32, finished: bool) -> Heard {
            heard(|p| p.on_item_release(player, item, hand, ticks, finished))
        }
        fn on_jump(player: Player) -> Heard {
            heard(|p| p.on_jump(player))
        }
        fn on_toggle_sprint(player: Player, sprinting: bool) -> Heard {
            heard(|p| p.on_toggle_sprint(player, sprinting))
        }
        fn on_toggle_flight(player: Player, flying: bool) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_toggle_flight(player, flying))
        }
        fn on_get_up(player: Player, pose: BodyPose) -> Heard {
            heard(|p| p.on_get_up(player, pose))
        }
        fn on_toggle_glide(player: Player, gliding: bool) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_toggle_glide(player, gliding))
        }
        fn on_wear(player: Player, slot: EquipmentSlot, item: Option<ItemStack>, was: Option<ItemStack>) -> Heard {
            heard(|p| p.on_wear(player, slot, item, was))
        }
        fn on_item_break(player: Player, item: ItemStack) -> Heard {
            heard(|p| p.on_item_break(player, item))
        }
        fn on_item_wear(player: Player, item: ItemStack, amount: u32, left: u32) -> AmountOutcome {
            with(AmountOutcome::Unhandled, |p| p.on_item_wear(player, item, amount, left))
        }
        fn on_effect(player: Player, effect: Effect, source: Option<i32>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_effect(player, effect, source))
        }
        fn on_effect_end(player: Player, effect: String) -> Heard {
            heard(|p| p.on_effect_end(player, effect))
        }
        fn on_heal(player: Player, amount: f32, cause: HealCause) -> HealOutcome {
            with(HealOutcome::Unhandled, |p| p.on_heal(player, amount, cause))
        }
        fn on_experience(player: Player, points: u32) -> ExperienceOutcome {
            with(ExperienceOutcome::Unhandled, |p| p.on_experience(player, points))
        }
        fn on_launch(projectile: Entity, shooter: Entity) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_launch(projectile, shooter))
        }
        fn on_swap_hands(player: Player) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_swap_hands(player))
        }
        fn on_emote(player: Player, emote: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_emote(player, emote))
        }
        fn on_drop_item(player: Player, item: ItemStack) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_drop_item(player, item))
        }
        fn on_pickup_item(player: Player, item: ItemStack, entity: i32) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_pickup_item(player, item, entity))
        }
        fn on_pick_item(player: Player, what: Picked, data: bool) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_pick_item(player, what, data))
        }
        fn on_mob_pickup(mob: Entity, item: ItemStack, entity: i32) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_mob_pickup(mob, item, entity))
        }
        fn on_mob_effect(mob: Entity, effect: Effect, source: Option<i32>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_mob_effect(mob, effect, source))
        }
        fn on_mob_teleport(mob: Entity, to: Location) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_mob_teleport(mob, to))
        }
        fn on_villager_job(villager: Entity, job: Option<String>, was: Option<String>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_villager_job(villager, job, was))
        }
        fn on_offers(villager: Entity, offers: Vec<TradeOffer>) -> OffersOutcome {
            with(OffersOutcome::Unhandled, |p| p.on_offers(villager, offers))
        }
        fn on_splash(splash: Splash) -> SplashOutcome {
            with(SplashOutcome::Unhandled, |p| p.on_splash(splash))
        }
        fn on_beacon(beacon: BlockPos, player: Player, effect: Effect) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_beacon(beacon, player, effect))
        }
        fn on_fuel(pos: BlockPos, block: String, fuel: ItemStack, lasts: u32) -> AmountOutcome {
            with(AmountOutcome::Unhandled, |p| p.on_fuel(pos, block, fuel, lasts))
        }
        fn on_barter(piglin: Entity, player: Option<Player>, paid: ItemStack, items: Vec<ItemStack>) -> LootOutcome {
            with(LootOutcome::Unhandled, |p| p.on_barter(piglin, player, paid, items))
        }
        fn on_recipe_unlock(player: Player, recipe: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_recipe_unlock(player, recipe))
        }
        fn on_mend(player: Player, item: ItemStack, points: u32) -> AmountOutcome {
            with(AmountOutcome::Unhandled, |p| p.on_mend(player, item, points))
        }
        fn on_split(mob: Entity, young: u32) -> AmountOutcome {
            with(AmountOutcome::Unhandled, |p| p.on_split(mob, young))
        }
        fn on_hatch(egg: ItemStack, at: Location, thrower: Option<i32>, chicks: u32) -> AmountOutcome {
            with(AmountOutcome::Unhandled, |p| p.on_hatch(egg, at, thrower, chicks))
        }
        fn on_ready(player: Player) -> Heard {
            heard(|p| p.on_ready(player))
        }
        fn on_console_command(line: String, remote: bool) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_console_command(line, remote))
        }
        fn on_game_rule(rule: String, value: String, was: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_game_rule(rule, value, was))
        }
        fn on_statistics(player: Player, counted: Vec<Counted>) -> Heard {
            heard(|p| p.on_statistics(player, counted))
        }
        fn on_inventory_change(player: Player, changes: Vec<InventoryChange>) -> Heard {
            heard(|p| p.on_inventory_change(player, changes))
        }
        fn on_sounds(sounds: Vec<HeardSound>, hearers: Vec<Hearer>) -> SoundsOutcome {
            with(SoundsOutcome::Unhandled, |p| p.on_sounds(sounds, hearers))
        }
        fn on_loot(table: String, at: Location, player: Option<Player>, items: Vec<ItemStack>) -> LootOutcome {
            with(LootOutcome::Unhandled, |p| p.on_loot(table, at, player, items))
        }
        fn on_consume(player: Player, item: ItemStack) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_consume(player, item))
        }
        fn on_game_mode_change(player: Player, mode: GameMode) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_game_mode_change(player, mode))
        }
        fn on_change_dimension(player: Player, from: Dimension) -> Heard {
            heard(|p| p.on_change_dimension(player, from))
        }
        fn on_sign_change(player: Player, pos: BlockPos, front: bool, lines: Vec<String>) -> SignOutcome {
            with(SignOutcome::Unhandled, |p| p.on_sign_change(player, pos, front, lines))
        }
        fn on_fish(player: Player, at: Location, item: ItemStack) -> FishOutcome {
            with(FishOutcome::Unhandled, |p| p.on_fish(player, at, item))
        }
        fn on_fish_wait(player: Player, at: Location, ticks: u32) -> FishWaitOutcome {
            with(FishWaitOutcome::Unhandled, |p| p.on_fish_wait(player, at, ticks))
        }
        fn on_block_drops(player: Option<Player>, pos: BlockPos, block: String, drops: Drops) -> DropsOutcome {
            with(DropsOutcome::Unhandled, |p| p.on_block_drops(player, pos, block, drops))
        }
        fn on_entity_drops(entity: Entity, killer: Option<i32>, drops: Drops) -> DropsOutcome {
            with(DropsOutcome::Unhandled, |p| p.on_entity_drops(entity, killer, drops))
        }
        fn on_player_drops(player: Player, drops: PlayerDrops) -> PlayerDropsOutcome {
            with(PlayerDropsOutcome::Unhandled, |p| p.on_player_drops(player, drops))
        }
        fn on_tree_grow(player: Option<Player>, pos: BlockPos, block: String, blocks: Vec<BlockPos>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_tree_grow(player, pos, block, blocks))
        }
        fn on_book_sign(player: Player, title: String, pages: Vec<String>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_book_sign(player, title, pages))
        }
        fn on_projectile_hit(projectile: Entity, shooter: Option<i32>, hit: ProjectileHit) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_projectile_hit(projectile, shooter, hit))
        }
        fn on_portal(entity: Entity, to: Dimension) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_portal(entity, to))
        }
        fn on_piston(pos: BlockPos, direction: Direction, extending: bool, blocks: Vec<BlockPos>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_piston(pos, direction, extending, blocks))
        }
        fn on_dispense(pos: BlockPos, item: ItemStack) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_dispense(pos, item))
        }
        fn on_chunk_load(chunk: ChunkPos, new: bool) -> Heard {
            heard(|p| p.on_chunk_load(chunk, new))
        }
        fn on_chunk_unload(chunk: ChunkPos) -> Heard {
            heard(|p| p.on_chunk_unload(chunk))
        }
        fn on_redstone(pos: BlockPos, block: String, power: u8, was: u8) -> Heard {
            heard(|p| p.on_redstone(pos, block, power, was))
        }
        fn on_contents_change(pos: BlockPos, block: String) -> Heard {
            heard(|p| p.on_contents_change(pos, block))
        }
        fn on_structure_arrive(id: i32) -> Heard {
            heard(|p| p.on_structure_arrive(id))
        }
        fn on_structure_click(player: Player, click: StructureClick) -> Heard {
            heard(|p| p.on_structure_click(player, click))
        }
        fn on_structure_shot(projectile: Entity, shooter: Option<i32>, hit: StructureHit) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_structure_shot(projectile, shooter, hit))
        }
        fn on_chunks_ready(chunks: Vec<ChunkPos>) -> Heard {
            heard(|p| p.on_chunks_ready(chunks))
        }
        fn on_land_renewed(number: u32, changed: Result<u32, String>) -> Heard {
            if tasks::waits(tasks::Kind::Land, number) {
                tasks::answered(tasks::Kind::Land, number, changed);
                return Heard::Heard;
            }
            heard(|p| p.on_land_renewed(number, changed))
        }
        fn on_followed_blocks(blocks: Vec<FollowedBlock>) -> Heard {
            heard(|p| p.on_followed_blocks(blocks))
        }
        fn on_settings_change(settings: Vec<String>) -> Heard {
            heard(|p| p.on_settings_change(settings))
        }
        fn on_entity_spawn(entity: Entity) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_entity_spawn(entity))
        }
        fn on_entity_damage(entity: Entity, amount: f32, cause: String, attacker: Option<i32>) -> DamageOutcome {
            with(DamageOutcome::Unhandled, |p| p.on_entity_damage(entity, amount, cause, attacker))
        }
        fn on_entity_death(entity: Entity, killer: Option<i32>) -> Heard {
            heard(|p| p.on_entity_death(entity, killer))
        }
        fn on_explode(at: Location, power: f32, source: Option<Entity>) -> ExplodeOutcome {
            with(ExplodeOutcome::Unhandled, |p| p.on_explode(at, power, source))
        }
        fn on_block_change(pos: BlockPos, old: String, new: String, cause: BlockCause) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_block_change(pos, old, new, cause))
        }
        fn on_sleep(player: Player, bed: BlockPos) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_sleep(player, bed))
        }
        fn on_night_skip(dimension: Dimension, sleepers: Vec<Player>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_night_skip(dimension, sleepers))
        }
        fn on_set_spawn(player: Player, pos: BlockPos) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_set_spawn(player, pos))
        }
        fn on_wake(player: Player, bed: BlockPos) -> Heard {
            heard(|p| p.on_wake(player, bed))
        }
        fn on_teleport(player: Player, to: Location, cause: TeleportCause) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_teleport(player, to, cause))
        }
        fn on_swing(player: Player, item: Option<ItemStack>) -> Heard {
            heard(|p| p.on_swing(player, item))
        }
        fn on_hold_slot(player: Player, slot: u32, was: u32) -> Heard {
            heard(|p| p.on_hold_slot(player, slot, was))
        }
        fn on_blow(player: Player, swing: Blow) -> Heard {
            heard(|p| p.on_blow(player, swing))
        }
        fn on_level_change(player: Player, level: u32, was: u32) -> Heard {
            heard(|p| p.on_level_change(player, level, was))
        }
        fn on_hunger(player: Player, food: u32) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_hunger(player, food))
        }
        fn on_craft(player: Player, item: ItemStack, recipe: String) -> Heard {
            heard(|p| p.on_craft(player, item, recipe))
        }
        fn on_enchant(player: Player, item: ItemStack, levels: u32) -> Heard {
            heard(|p| p.on_enchant(player, item, levels))
        }
        fn on_prepare_enchant(player: Player, pos: Option<BlockPos>, item: ItemStack, bookshelves: u32, offers: Vec<EnchantOffer>) -> EnchantOutcome {
            with(EnchantOutcome::Unhandled, |p| p.on_prepare_enchant(player, pos, item, bookshelves, offers))
        }
        fn on_prepare_make(pos: BlockPos, block: String, used: Vec<ItemStack>, made: Vec<ItemStack>) -> MachineOutcome {
            with(MachineOutcome::Unhandled, |p| p.on_prepare_make(pos, block, used, made))
        }
        fn on_make(pos: BlockPos, block: String, used: Vec<ItemStack>, made: Vec<ItemStack>) -> Heard {
            heard(|p| p.on_make(pos, block, used, made))
        }
        fn on_trade(player: Player, trader: Entity, item: ItemStack) -> Heard {
            heard(|p| p.on_trade(player, trader, item))
        }
        fn on_advancement(player: Player, advancement: String, title: Option<String>) -> Heard {
            heard(|p| p.on_advancement(player, advancement, title))
        }
        fn on_open_container(player: Player, screen: String, block: Option<BlockPos>, entity: Option<i32>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_open_container(player, screen, block, entity))
        }
        fn on_close_container(player: Player, screen: String, block: Option<BlockPos>, entity: Option<i32>) -> Heard {
            heard(|p| p.on_close_container(player, screen, block, entity))
        }
        fn on_move_items(
            player: Player,
            screen: String,
            block: Option<BlockPos>,
            entity: Option<i32>,
            changes: Vec<SlotChange>,
            dropped: Vec<ItemStack>,
        ) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_move_items(player, screen, block, entity, changes, dropped))
        }
        fn on_prepare_result(player: Player, screen: String, block: Option<BlockPos>, inputs: Vec<Option<ItemStack>>, made: Made) -> MadeOutcome {
            with(MadeOutcome::Unhandled, |p| p.on_prepare_result(player, screen, block, inputs, made))
        }
        fn on_hopper_move(from: DataHolder, to: DataHolder, item: ItemStack) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_hopper_move(from, to, item))
        }
        fn on_tame(player: Player, entity: Entity) -> Heard {
            heard(|p| p.on_tame(player, entity))
        }
        fn on_transform(mob: Entity, into: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_transform(mob, into))
        }
        fn on_item_despawn(item: Entity) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_item_despawn(item))
        }
        fn on_breed(player: Option<Player>, parent: Entity, other: Entity, child: Option<Entity>) -> Heard {
            heard(|p| p.on_breed(player, parent, other, child))
        }
        fn on_mount(rider: Entity, vehicle: Entity) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_mount(rider, vehicle))
        }
        fn on_dismount(rider: Entity, vehicle: Option<Entity>) -> Heard {
            heard(|p| p.on_dismount(rider, vehicle))
        }
        fn on_target(mob: Entity, target: Entity) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_target(mob, target))
        }
        fn on_arrive(mob: Entity, place: Vec3, there: bool) -> Heard {
            heard(|p| p.on_arrive(mob, place, there))
        }
        fn on_plate_press(pos: BlockPos, block: String, by: Entity) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_plate_press(pos, block, by))
        }
        fn on_fluid_touch(entity: Entity, pos: BlockPos, fluid: String, eyes: bool) -> Heard {
            heard(|p| p.on_fluid_touch(entity, pos, fluid, eyes))
        }
        fn on_ban(ban: Ban, lifted: bool) -> Heard {
            heard(|p| p.on_ban(ban, lifted))
        }
        fn on_allow(who: KnownPlayer, allowed: bool) -> Heard {
            heard(|p| p.on_allow(who, allowed))
        }
        fn on_operator(who: Operator, was: u8) -> Heard {
            heard(|p| p.on_operator(who, was))
        }
        fn on_bell(bell: BlockPos, by: Option<Entity>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_bell(bell, by))
        }
        fn on_note(block: BlockPos, instrument: String, note: u32, player: Option<Player>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_note(block, instrument, note, player))
        }
        fn on_suspicion(player: Player, what: Suspicion, details: String, times: u32, prevents: bool) -> SuspicionOutcome {
            with(SuspicionOutcome::Unhandled, |p| p.on_suspicion(player, what, details, times, prevents))
        }
        fn on_raid(raid: Raid, step: RaidStep, player: Option<Player>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_raid(raid, step, player))
        }
        fn on_portal_open(way: PortalWay, blocks: Vec<BlockPos>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_portal_open(way, blocks))
        }
        fn on_push(entity: Entity, push: Vec3, blast: Location) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_push(entity, push, blast))
        }
        fn on_knockback(entity: Entity, push: Vec3, cause: KnockbackCause, by: Option<i32>) -> KnockbackOutcome {
            with(KnockbackOutcome::Unhandled, |p| p.on_knockback(entity, push, cause, by))
        }
        fn on_ignite(entity: Entity, ticks: u32, cause: FireCause, by: Option<i32>) -> AmountOutcome {
            with(AmountOutcome::Unhandled, |p| p.on_ignite(entity, ticks, cause, by))
        }
        fn on_lead(player: Player, entity: Entity, to: Option<LeadEnd>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_lead(player, entity, to))
        }
        fn on_lightning(at: Location, cause: BoltCause, by: Option<Entity>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_lightning(at, cause, by))
        }
        fn on_weather_change(weather: Weather) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_weather_change(weather))
        }
        fn on_message(from: String, topic: String, payload: String) -> Heard {
            heard(|p| p.on_message(from, topic, payload))
        }
        fn on_plugin_stop(id: String, why: PluginEnd) -> Heard {
            heard(|p| p.on_plugin_stop(id, why))
        }
        fn on_mod_message(player: Player, channel: String, data: Vec<u8>) -> Heard {
            heard(|p| p.on_mod_message(player, channel, data))
        }
        fn on_ask(from: String, question: String, details: String) -> Reply {
            with(Reply::Unhandled, |p| p.on_ask(from, question, details))
        }
        fn on_word(word: String, detail: String, about: Option<Player>) -> Option<String> {
            with(None, |p| p.on_word(word, detail, about))
        }
        fn on_form_response(player: Player, form: u32, response: FormResponse) -> Heard {
            if tasks::waits(tasks::Kind::Form, form) {
                tasks::answered(tasks::Kind::Form, form, Ok(response));
                return Heard::Heard;
            }
            heard(|p| p.on_form_response(player, form, response))
        }
        fn on_menu_entry(player: Player, entry: String) -> Heard {
            heard(|p| p.on_menu_entry(player, entry))
        }
        fn on_menu_click(player: Player, menu: u32, slot: u32, click: MenuClick) -> Heard {
            if tasks::menu(menu, Ok(tasks::SlotClick { slot, click })) {
                return Heard::Heard;
            }
            heard(|p| p.on_menu_click(player, menu, slot, click))
        }
        fn on_menu_take(player: Player, menu: u32, slot: u32, item: ItemStack) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_menu_take(player, menu, slot, item))
        }
        fn on_menu_change(player: Player, menu: u32, slots: Vec<u32>) -> Heard {
            heard(|p| p.on_menu_change(player, menu, slots))
        }
        fn on_menu_close(player: Player, menu: u32, items: Vec<MenuItem>) -> Heard {
            if tasks::menu(menu, Err(items.clone())) {
                return Heard::Heard;
            }
            heard(|p| p.on_menu_close(player, menu, items))
        }
        fn on_http_response(request: u32, response: Result<HttpResponse, String>) -> Heard {
            if tasks::waits(tasks::Kind::Http, request) {
                tasks::answered(tasks::Kind::Http, request, response);
                return Heard::Heard;
            }
            heard(|p| p.on_http_response(request, response))
        }
        fn on_socket(socket: u32, event: SocketEvent) -> Heard {
            heard(|p| p.on_socket(WebSocket(socket), event))
        }
        fn on_tcp(line: u32, event: TcpEvent) -> Heard {
            heard(|p| p.on_tcp(TcpLine(line), event))
        }
        fn on_offer_taken(player: Player, menu: u32, offer: u32) -> Heard {
            heard(|p| p.on_offer_taken(player, menu, offer))
        }
        fn on_skin(player: Player, skin: NpcSkin, problem: Option<String>) -> Heard {
            heard(|p| p.on_skin(player, skin, problem))
        }
        fn on_place_found(request: u32, found: Option<FoundPlace>) -> Heard {
            if tasks::waits(tasks::Kind::Place, request) {
                tasks::answered(tasks::Kind::Place, request, Ok(found));
                return Heard::Heard;
            }
            heard(|p| p.on_place_found(request, found))
        }
        fn run_job(name: String, input: Vec<u8>) -> JobEnd {
            match __flint_plugin_run_job(name, input) {
                Ok(data) => JobEnd::Done(data),
                Err(why) => JobEnd::Failed(why),
            }
        }
        fn make_chunk(chunk: WantedChunk) -> ChunkOutcome {
            let mut chunk = LandChunk::new(chunk);
            match __flint_plugin_make_chunk(&mut chunk) {
                Ok(()) if chunk.nobody => ChunkOutcome::Unhandled,
                Ok(()) => ChunkOutcome::Made(chunk.made()),
                Err(why) => ChunkOutcome::Failed(why),
            }
        }
        fn on_job_done(job: u32, name: String, end: Result<Vec<u8>, String>) -> Heard {
            if tasks::waits(tasks::Kind::Job, job) {
                tasks::answered(tasks::Kind::Job, job, end);
                return Heard::Heard;
            }
            heard(|p| p.on_job_done(job, name, end))
        }
        fn on_job_progress(job: u32, name: String, data: Vec<u8>) -> Heard {
            heard(|p| p.on_job_progress(job, name, data))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_of_every_kind() {
        assert_eq!(color::rgb(0xff8800), "§#ff8800");
        assert_eq!(color::gradient("a bc", &[0xff0000, 0x0000ff]), "§#ff0000a §#5500aab§#0000ffc");
        assert_eq!(color::gradient("abc", &[0xff0000, 0x00ff00, 0x0000ff]), "§#ff0000a§#00ff00b§#0000ffc");
        assert_eq!(color::gradient("abc", &[]), "abc");
        assert_eq!(color::codes("&6a &#Ff8800b &#ff88 &zé&"), "§6a §#Ff8800b &#ff88 &zé&");
    }

    #[test]
    fn a_player_is_the_same_one_however_they_were() {
        let location = Location::in_dimension(Dimension::Overworld, 0.5, 64.0, 0.5);
        let steve = Player {
            id: 3,
            uuid: "a".into(),
            name: "Steve".into(),
            edition: Edition::Java,
            location,
            game_mode: GameMode::Survival,
            health: 20.0,
            max_health: 20.0,
            food: 20,
            level: 0,
            op_level: 0,
            held_item: None,
            sneaking: false,
        };
        // (Back with another id, hurt.)
        let back = Player { id: 9, health: 4.0, ..steve.clone() };
        let alex = Player { uuid: "b".into(), ..steve.clone() };
        let playing = std::collections::HashSet::from([steve]);
        assert!(playing.contains(&back) && !playing.contains(&alex));
    }
}
