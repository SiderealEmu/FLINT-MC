//! The game simulation: owns players (position, inventory, health, hunger) and entities,
//! applies what connections ask for, and fans events back out to them.
//!
//! It runs as one task. Requests are handled the moment they arrive; the 20 Hz tick
//! (hunger, healing, item physics, eating, movement fan-out) runs only while someone is
//! online, so an idle server uses no CPU at all.
//!
//! Connections are edition-specific: they turn packets into `ToGame` requests and turn
//! `Event`s back into their own protocol. Movement is batched: each tick produces a single
//! shared `Arc<Event::Moves>` that every connection receives once.

pub mod advancement;
pub mod advancement_format;
pub mod banner;
pub mod be_data;
pub mod block_data;
pub mod blockfx;
pub mod chat;
pub mod codec;
pub mod component_format;
pub mod dialog;
pub mod dialog_format;
pub mod component_tests;
pub mod collide;
pub mod attribute;
pub mod combat;
pub mod combat_log;
pub mod stance;
pub mod container;
pub mod contents;
pub mod crew;
pub mod damage;
pub mod ease;
pub mod effect;
pub mod enchant;
pub mod enchant_fx;
mod enchant_format;
pub mod enchant_provider;
pub mod entry_format;
pub mod land_format;
pub mod env_format;
pub mod envattr;
pub mod features;
pub mod fluid;
pub mod disguise;
pub mod form;
pub mod gameevent;
pub mod guard;
pub mod ids;
pub mod links;
pub mod inventory;
pub mod hashed;
pub mod zoom;
pub mod item;
pub mod item_defaults;
pub mod item_ways;
pub mod kind;
pub mod loot;
pub mod loot_context;
pub mod loot_format;
pub mod predicate;
pub mod predicate_format;
pub mod machine;
pub mod map;
pub mod on_body;
pub mod menu;
pub mod drawing;
pub mod mirage;
pub mod shade;
pub mod mob;
pub mod particle;
pub mod physics;
pub(crate) mod place;
pub mod recipe;
pub mod recipe_format;
pub mod recipe_book;
pub mod recipe_net;
pub mod rules;
pub mod scene;
pub mod sequences;
pub(crate) mod player;
pub(crate) mod sim;
pub use sim::cluster::Shared;
pub use sim::commands::board_told::Told as ScoresTold;
pub use sim::journaled;
pub(crate) use sim::{LISTS_ELSEWHERE, server_list, server_lists};
pub mod command_out;
pub mod skies;
pub mod time;
pub mod trade;
pub mod transform;
pub mod turn;
pub mod spawner;
pub mod stats;
pub mod trial;
pub mod vibration;
pub mod post;
pub(crate) mod wire;
pub use wire::sound_id;

pub use item::ItemStack;
pub(crate) use sim::{api_stack, block_input, game_dim, game_stack, state_string};
pub(crate) use sim::splash_data;
pub(crate) use sim::special_items::{block_predicates, lodestone_target};
pub mod plugin_packs;
pub use sim::plugin_skins::Skins as PluginSkins;
pub use sim::{CmdSettings, JigsawRequest, SbRequest, Settings, TibRequest, bedrock_structure_actor, start_packs};

use crate::bedrock::skin::SkinData;
use crate::text::Text;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use crate::replay::pack::{Known, known};
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Edition {
    Java,
    Bedrock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct PlayerSnapshot {
    pub id: i32,
    pub uuid: Uuid,
    pub name: Arc<str>,
    pub edition: Edition,
    pub pos: Pos,
    /// Survival, creative, adventure, spectator: on the player list (Java) and with the body
    /// (Bedrock).
    pub gamemode: u8,
    /// Profile properties (the signed skin texture in online mode).
    pub properties: Arc<[crate::java::auth::Property]>,
    /// What Bedrock viewers need to draw a Bedrock player (None for Java players).
    pub bedrock: Option<Arc<BedrockProfile>>,
    /// The skin Bedrock viewers see, in the PlayerList wire format, when it is not the one
    /// in `bedrock`: a Java player's skin converted for them, or the skin a Bedrock player
    /// changed to while playing. None: `bedrock`'s, or the built-in one.
    pub skin: Option<SkinData>,
    /// Held item, offhand, then armor feet..head (what others see the player wearing).
    pub equipment: Arc<[ItemStack; 6]>,
    /// What others see of the player's effects (invisible, glowing, particles).
    pub look: Arc<effect::Look>,
    /// The attributes a new Java viewer is told: those that are not a player's defaults.
    pub attrs: Arc<Vec<attribute::Attr>>,
    /// The dimension the player is in (others only see players in their own).
    pub dim: crate::world::dim::Dim,
    /// Parrots riding on the left and right shoulder.
    pub shoulders: [Option<Shoulder>; 2],
    /// Plugins' models on their body.
    #[serde(default)]
    pub on_body: Option<Arc<on_body::OnBody>>,
    /// The name the player list shows instead of the player's own (`§` codes).
    pub list_name: Option<Arc<str>>,
    /// Where the player stands in Java's player list: higher numbers first.
    pub list_order: i32,
    /// The name above their head for clients that know no teams (Bedrock), when it is not
    /// just their name; empty: none shows.
    pub shown_name: Option<Arc<str>>,
    /// An operator (level 2 and up), as Bedrock's list of players shows it.
    #[serde(default)]
    pub op: bool,
    /// The key a Java player's chat messages are signed with.
    #[serde(default, with = "crate::link::wire::only")]
    pub chat_key: Option<Arc<crate::java::signed::ChatKey>>,
}

/// How a plugin lets a player fly; creative and spectator players may fly anyway.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Flight {
    pub allowed: bool,
    pub flying: bool,
    /// Times creative mode's speed.
    pub speed: f32,
    /// What their speed on foot is without anything that hastens or slows it.
    pub walk: f32,
    /// A plugin holds them where they are (`hold-still`).
    pub still: bool,
}

impl Default for Flight {
    fn default() -> Flight {
        Flight { allowed: false, flying: false, speed: 1.0, walk: 0.1, still: false }
    }
}

impl Flight {
    /// Vanilla's `Abilities.flyingSpeed`.
    pub fn wire_speed(&self) -> f32 {
        if self.still { 0.0 } else { 0.05 * self.speed }
    }

    /// Vanilla's `Abilities.walkingSpeed`: how fast a player walks is the attribute's to say; by
    /// this a Java client works out how much wider they see when they are faster than usual. With
    /// 0 it leaves the view alone, or it would zoom in on whoever is held still.
    pub fn wire_walk(&self) -> f32 {
        if self.still { 0.0 } else { self.walk }
    }

    /// The game mode changed: one without flight ends it, unless a plugin allows it.
    pub fn game_mode(&mut self, g: u8) {
        self.flying = match g {
            3 => true,
            1 => self.flying,
            _ => self.flying && self.allowed,
        };
    }
}

/// A parrot on a player's shoulder: its variant, and the entity id Bedrock clients draw it
/// with (Bedrock has no shoulder parrots: they see a parrot actor riding the player).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Shoulder {
    pub variant: u8,
    pub actor: i32,
}

/// A Bedrock player's details as other Bedrock clients see them.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct BedrockProfile {
    pub xuid: String,
    /// The skin, ready to be put into anybody's player list.
    pub skin: SkinData,
    /// BuildPlatform (DeviceOS), -1 when unknown.
    pub platform: i32,
    pub device_id: String,
    /// Split screen: 0 for a console's first player, 1-3 for the others playing on the same
    /// connection (sub-clients).
    pub sub: u8,
}

/// Packets encoded once for every Java connection, one entry per thing to tell (maybe
/// none for an entry). They lie back to back, framed as they go on the wire, so that a
/// connection copies a whole stretch of them at once (`FrameWriter::shared`).
#[derive(Debug, Default)]
pub struct Wire {
    pub bytes: Vec<u8>,
    pub spans: Vec<Span>,
    /// The compression threshold the frames are for.
    pub threshold: Option<usize>,
}

/// Where a packet of a [`Wire`] is: its frame header, its body (id + payload; empty: nothing
/// to send) and its end. No header: the packet is to be compressed.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub frame: u32,
    pub body: u32,
    pub end: u32,
}

impl Wire {
    pub fn new(threshold: Option<usize>, packets: usize, bytes_each: usize) -> Wire {
        Wire { bytes: Vec::with_capacity(packets * bytes_each), spans: Vec::with_capacity(packets), threshold }
    }

    /// The next entry: what `write` adds is the packet's body.
    pub fn add(&mut self, write: impl FnOnce(&mut Vec<u8>)) {
        use crate::net::buf::Put;
        let frame = self.bytes.len();
        write(&mut self.bytes);
        let len = self.bytes.len() - frame;
        let mut body = frame;
        if len > 0 && self.threshold.is_none_or(|t| len < t) {
            // As `FrameWriter::frame`.
            self.bytes.uvar(len as u32 + self.threshold.is_some() as u32);
            if self.threshold.is_some() {
                self.bytes.push(0);
            }
            body = self.bytes.len() - len;
            self.bytes[frame..].rotate_right(body - frame);
        }
        self.spans.push(Span { frame: frame as u32, body: body as u32, end: self.bytes.len() as u32 });
    }
}

/// What changed on mobs in a tick, and its packets for either edition, made once by the first
/// connection that needs them.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct MobUpdates {
    pub list: Vec<mob::track::MobUpdate>,
    #[serde(skip)]
    pub wire: std::sync::OnceLock<Wire>,
    #[serde(skip)]
    pub bedrock: std::sync::OnceLock<crate::bedrock::shared::Shared>,
    /// Those far from a mob need not hear of each move: `MobUpdate::Far` follows for them.
    #[serde(default, with = "crate::link::wire::only")]
    pub far: bool,
}

impl From<Vec<mob::track::MobUpdate>> for MobUpdates {
    fn from(list: Vec<mob::track::MobUpdate>) -> MobUpdates {
        MobUpdates { list, wire: Default::default(), bedrock: Default::default(), far: false }
    }
}

impl std::ops::Deref for MobUpdates {
    type Target = [mob::track::MobUpdate];
    fn deref(&self) -> &Self::Target {
        &self.list
    }
}

#[derive(Clone, Copy, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct MoveUpdate {
    pub id: i32,
    pub pos: Pos,
}

/// A non-player entity Flint simulates.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum EntityKind {
    Item(ItemStack),
    /// An experience orb worth this many points.
    Xp(i16),
    /// A falling block showing this block state, and where it began to fall (`getStartPos`; how
    /// Java turns blocks such as sand hangs on their place). Zeros: nobody knows.
    FallingBlock(u16, [i32; 3]),
    /// Lit TNT: ticks left and the block it shows.
    Tnt { fuse: i32, state: u16 },
}

#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EntitySnapshot {
    pub id: i32,
    pub uuid: Uuid,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// Where Java clients are to have it, from where they are told its moves.
    pub java: EntityToldAt,
    /// Vanilla's NoGravity flag (Java entity data 5, Bedrock's HasGravity flag cleared).
    pub no_gravity: bool,
    /// It rides something, so its own weight does not move it. (Java clients know; for
    /// Bedrock's the HasGravity flag is cleared.)
    pub held: bool,
    /// Shown burning (vanilla's shared flag 0, set from `remainingFireTicks` each tick).
    pub on_fire: bool,
    /// Its name, outline and silence, if it has any of them.
    pub look: Option<Box<EntityLook>>,
    pub kind: EntityKind,
    /// An item a rod pulled out of the water (Bedrock's FromFishing).
    #[serde(default)]
    pub fished: bool,
}

/// Where Java viewers of an item, orb, falling block or lit TNT (sim/light_tracker.rs) or of a
/// player (`PlayerTracker`) were last told it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EntityToldAt {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Where the head points; only players have one.
    pub head: f32,
}

/// A name and the like that commands gave an item, orb, falling block or lit TNT.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EntityLook {
    /// `CustomName`, a text component.
    pub name: Option<Arc<crate::nbt::Tag>>,
    pub name_visible: bool,
    pub silent: bool,
    pub glowing: bool,
}

impl EntitySnapshot {
    /// Whether clients that know the other one know this one too, but for where it is.
    pub fn shows_as(&self, was: &EntitySnapshot) -> bool {
        (self.java_flags(), self.no_gravity, self.held, &self.look, &self.kind) == (was.java_flags(), was.no_gravity, was.held, &was.look, &was.kind)
    }
    /// Java's shared flags (entity data 0): burning and the glowing outline.
    pub fn java_flags(&self) -> u8 {
        self.on_fire as u8 | (self.look.as_ref().is_some_and(|l| l.glowing) as u8) << 6
    }
}

pub use damage::DamageKind;

/// What kind of blast it is (vanilla's damage calculator, particles and sound for each
/// caller of `Level.explode`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Blast {
    /// TNT, creepers, beds: `ExplosionDamageCalculator` with the default particles and sound.
    #[default]
    Normal,
    /// `WindCharge`: no damage, knockback x1.22, `#blocks_wind_charge_explosions` hold.
    WindCharge,
    /// `BreezeWindCharge`: no damage, knockback x1, triggers blocks only with mob griefing.
    BreezeWindCharge,
    /// Someone wind charged died: a breeze's blast that always triggers blocks.
    WindCharged,
    /// Wind Burst (its level): like a wind charge's with more push.
    WindBurst(u8),
    /// The blast of a data pack's enchantment, at this level.
    Own(&'static enchant_fx::OwnBlast, u8),
}

impl Blast {
    pub(crate) fn damages_entities(self) -> bool {
        match self {
            Blast::Own(b, _) => b.damages,
            _ => self == Blast::Normal,
        }
    }
    pub(crate) fn knockback(self) -> f32 {
        match self {
            Blast::WindCharge => 1.22,
            Blast::WindBurst(level) => match level {
                0 | 1 => 1.2,
                2 => 1.75,
                3 => 2.2,
                n => 1.5 + 0.35 * (n - 1) as f32,
            },
            Blast::Own(b, level) => b.knockback.as_ref().map_or(1.0, |k| k.at(level as i32)),
            _ => 1.0,
        }
    }
    /// Whether this is a block the blast cannot pass or touch
    /// (`SimpleExplosionDamageCalculator.immuneBlocks`); None: every block resists as it does
    /// anything else.
    pub(crate) fn immune(self) -> Option<Box<dyn Fn(u16) -> bool>> {
        match self {
            Blast::Normal => None,
            Blast::Own(b, _) => b.immune.as_ref().map(|l| Box::new(|i| l.contains(&i)) as _),
            _ => {
                let tag = crate::data::items::tags().block("blocks_wind_charge_explosions");
                Some(Box::new(move |i| tag.is_some_and(|t| t.contains(i))))
            }
        }
    }
    /// (small particle, large particle, sound, block particles), as `ServerLevel.explode` sends them.
    pub fn look(self) -> (&'static str, &'static str, &'static str, bool) {
        match self {
            Blast::Normal => ("minecraft:explosion", "minecraft:explosion_emitter", "minecraft:entity.generic.explode", true),
            Blast::WindCharge | Blast::WindBurst(_) => ("minecraft:gust_emitter_small", "minecraft:gust_emitter_large", "minecraft:entity.wind_charge.wind_burst", false),
            Blast::BreezeWindCharge | Blast::WindCharged => ("minecraft:gust_emitter_small", "minecraft:gust_emitter_large", "minecraft:entity.breeze.wind_burst", false),
            // Tells it itself (`OwnBlast`).
            Blast::Own(..) => ("", "", "", false),
        }
    }
}

/// What a debug value (`Event::DebugValue`) is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum DebugOf {
    Entity(i32),
    Block([i32; 3]),
    Chunk(i32, i32),
}

/// The blocks of one chunk section that changed since they were last sent.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SectionChange {
    /// Section coordinates (blocks divided by 16).
    pub section: [i32; 3],
    /// Where in the section (x, z and y, four bits each: vanilla's order), the state, and
    /// `Event::BlockChanged::layer`.
    pub blocks: Vec<(u16, u16, bool)>,
    /// The packet for Java clients, made by the first that needs it.
    #[serde(skip)]
    pub java: std::sync::OnceLock<crate::java::sections::Framed>,
}

impl SectionChange {
    pub fn new(section: [i32; 3], blocks: Vec<(u16, u16, bool)>) -> SectionChange {
        SectionChange { section, blocks, java: Default::default() }
    }

    pub fn section_of([x, y, z]: [i32; 3]) -> [i32; 3] {
        [x >> 4, y >> 4, z >> 4]
    }

    pub fn pack([x, y, z]: [i32; 3]) -> u16 {
        ((x & 15) << 8 | (z & 15) << 4 | (y & 15)) as u16
    }

    pub fn pos(&self, at: u16) -> [i32; 3] {
        SectionChange::place(self.section, at)
    }

    /// The place in the world of one in a section.
    pub fn place([x, y, z]: [i32; 3], at: u16) -> [i32; 3] {
        let at = at as i32;
        [x * 16 + (at >> 8), y * 16 + (at & 15), z * 16 + (at >> 4 & 15)]
    }
}

/// A falling block that became a block.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Landing {
    pub id: i32,
    pub at: [i32; 3],
    pub state: u16,
}

/// A block that begins to fall as a thing of its own, or such a thing that has become a block
/// again, for Bedrock clients.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Fall {
    pub id: i32,
    pub at: [i32; 3],
    /// What is there now.
    pub state: u16,
    pub landed: bool,
}

/// Many blocks that changed together.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ManyBlocks {
    pub sections: Vec<SectionChange>,
    /// The packets for Bedrock clients, made by the first that needs them.
    #[serde(skip)]
    pub bedrock: std::sync::OnceLock<crate::bedrock::blocks::Shared>,
}

impl ManyBlocks {
    /// From so many on they go out together.
    pub const FROM: usize = 64;

    /// Whether `is` holds for the place of any of them.
    pub fn any(&self, is: impl Fn([i32; 3]) -> bool) -> bool {
        self.sections.iter().any(|s| s.blocks.iter().any(|b| is(s.pos(b.0))))
    }
}

/// An emote as a Bedrock client tells of it.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Emote {
    /// Which one, by its UUID.
    pub id: Arc<str>,
    pub ticks: u32,
    /// Nothing is said about it in the chat.
    pub quiet: bool,
}

/// The breaker in an `Event::BlockBroken` that Mojang's Bedrock server says nothing of: Java
/// players alone see and hear it.
pub const JAVA_ONLY: i32 = -2;

#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Event {
    /// Someone came online, in whatever dimension: the player list.
    PlayerJoined(PlayerSnapshot),
    PlayerLeft { id: i32, uuid: Uuid },
    /// Players that moved this tick (Bedrock viewers), and what Java viewers are sent about
    /// players this tick (`mob::track::PlayerTracker`: moves relative to a shared base).
    /// `wire` is the Java packets for `java`, made once by the first Java connection and
    /// copied by the rest (every viewer is sent the same bytes). `bedrock` is the Bedrock
    /// packets for `moved`, made by the first Bedrock connection.
    Moves { moved: Vec<MoveUpdate>, java: Vec<mob::track::MobUpdate>, #[serde(skip)] wire: std::sync::OnceLock<Wire>, #[serde(skip)] bedrock: std::sync::OnceLock<crate::net::pieces::Pieces> },
    /// A chat line, already formatted as plain text.
    Chat(Arc<str>),
    /// `layer`: the spot held water before or holds it now inside another block, so a
    /// Bedrock client is also told what its second block layer holds there
    /// (`world::encode::bedrock_water_layer`). Dry changes leave it false and cost one packet.
    BlockChanged { x: i32, y: i32, z: i32, state: u16, layer: bool },
    /// Two or more blocks of one chunk section that changed together.
    BlocksChanged(SectionChange),
    /// So much has changed in these chunks that whoever has them is sent them again, whole.
    ChunksAgain(Arc<[crate::world::ChunkPos]>),
    /// Blocks this player is shown in place of the real ones from now on, whatever becomes of
    /// those (None: no longer; the real one follows), and `Event::BlockChanged::layer`. In the
    /// dimension they are in.
    Mirages(Arc<[([i32; 3], Option<u16>, bool)]>),
    /// The same for a plugin that needs them there at once (`show-blocks-now`). None: the real one, which the
    /// connection tells of itself.
    MiragesNow(Arc<[([i32; 3], Option<u16>, bool)]>),
    /// The sea as this player is shown it from now on in these chunks of their dimension (None: as
    /// it is). The connection finds out what is different.
    Seas(Arc<[(crate::world::ChunkPos, Option<Arc<mirage::Sea>>)]>),
    /// The chunks of their dimension whose leaves this player sees shake as in a storm from now on.
    StormLeaves(Arc<std::collections::HashSet<crate::world::ChunkPos>>),
    /// The lights this player is shown from now on, in the dimension they are in (`show-lights`).
    Lights(Arc<mirage::Lights>),
    /// What plugins draw into the world for this player from now on, in the dimension they are in, and
    /// what no longer (`draw`).
    Drawings(Arc<drawing::News>),
    /// A moving structure as blocks, for those too far away to see its entities.
    Shade(shade::Shade),
    /// Block light as the server worked it out, for clients that cannot work it out
    /// themselves (`Sim::plugin_glow_keep`): chunks, each with the lowest and the highest
    /// block height whose light is to be sent again.
    BlockLight(Vec<(crate::world::ChunkPos, i32, i32)>),
    /// A form for this player to answer (`ToGame::FormAnswer` with the same number).
    Form { id: u32, form: Arc<form::Form> },
    /// What a Java player finds in the server's menu.
    ServerMenu(crate::plugin::server_menu::Menu),
    /// The server's page in a Bedrock game's settings.
    SettingsPage { id: u32, form: Arc<form::Form> },
    /// Close the form the player has open.
    CloseForm,
    /// This player's own flight changed (a plugin's doing).
    Flight(Flight),
    /// The player list shows another name for this player now (`list_name`).
    ListName(PlayerSnapshot),
    /// Where they stand in it (Java).
    ListOrder { uuid: Uuid, order: i32 },
    /// The name above a player's head, for clients that know no teams (`shown_name`).
    ShownName { id: i32, name: Option<Arc<str>> },
    /// Text above and below the player list (Java's Tab key screen).
    TabList { header: crate::text::Text, footer: crate::text::Text },
    /// A notice at the top of the screen that leaves by itself: two lines of text and
    /// the item pictured beside them (Java shows the picture, Bedrock only the text).
    Toast { title: String, message: String, icon: ItemStack },
    /// A written book to read for a client that opens one by itself only from the player's own hand (Bedrock; a Java
    /// player is shown it through the slot they hold instead), and its window.
    Book { window: u8, book: Box<ItemStack> },
    /// A block entity the clients draw changed (food on a campfire): its type and saved data.
    BlockEntityData { x: i32, y: i32, z: i32, state: u16, #[serde(deserialize_with = "known")] ty: Known, data: Arc<crate::nbt::Compound> },
    /// A Java level event (sounds and particles the client works out; 0: none) and its
    /// Bedrock counterpart (0: none).
    LevelEvent { x: i32, y: i32, z: i32, java: i32, bedrock: i32, data: i32 },
    /// A Bedrock level event at an exact position with its own data (the dispenser's smoke).
    BedrockLevelEvent { pos: [f32; 3], id: i32, data: i32 },
    /// A thrown item breaks (a snowball, an egg, an ice ball): its bits fly, for Bedrock
    /// clients. Java clients show them from entity event 3.
    BedrockItemBreak { pos: [f64; 3], item: ItemStack },
    /// A Bedrock `LevelEventGeneric`: a level event whose data is a compound (`body`: its
    /// tags as network NBT, without the root's type and name). Sculk shrieks, charges and
    /// vibration signals; Java clients get those as level events and particles.
    BedrockLevelEventNbt { pos: [f64; 3], id: i32, body: Arc<[u8]> },
    /// How many sleep and how many have to for the night to pass, or that it never does (`able`):
    /// what the screen of a Bedrock player in bed counts by. Java players read it.
    BedrockSleepers { able: bool, needed: u32, sleeping: u32 },
    /// A level event that carries far (vanilla `globalLevelEvent`: the dragon's death roar),
    /// its position already worked out for this player, or (`global` false) an ordinary one
    /// sent to players nearby. Bedrock clients play the named sound instead.
    GlobalLevelEvent { pos: [i32; 3], java: i32, data: i32, #[serde(deserialize_with = "known")] bedrock: Known, global: bool },
    /// Where a dragon's body parts are, for Bedrock clients (which show them as hit boxes
    /// of their own), with its wing flap and growl sounds (Java clients play those).
    DragonParts { id: i32, parts: [[f32; 3]; 8], flap: bool, growl: bool },
    /// `own`: the player's own client is told too (Java; Bedrock's swing by themselves).
    Swing { id: i32, offhand: bool, motion: sim::arm::Motion, own: bool },
    /// A swing with what it was for, as Bedrock names it (`packets::swing_source`; Java players
    /// see a swing). `own`: the player swings on the server's word, so their own Bedrock
    /// client is told too (a tap on an entity that did something).
    SwingFor { id: i32, #[serde(deserialize_with = "known")] source: Known, own: bool },
    /// A Bedrock player's emote, for the other Bedrock players (Java has none).
    Emote { id: i32, emote: Emote },
    /// The emotes a Bedrock player has at hand: the others' clients fetch them ahead.
    Emotes { id: i32, list: Arc<[[u8; 16]]> },
    /// Block break particles and sound, for everyone but the breaker (`by` may be `JAVA_ONLY`).
    BlockBroken { by: i32, x: i32, y: i32, z: i32, state: u16 },
    /// Cracks on a block someone is mining: stage 0 to 9, anything else for none (vanilla
    /// counts on past 9); `ticks` is the expected total break time.
    BreakProgress { by: i32, x: i32, y: i32, z: i32, stage: i8, ticks: u16 },
    /// What `FallsLanded` was in recordings from before it.
    FallLanded { x: i32, y: i32, z: i32, state: u16 },
    /// One tick of mining at a side of a block (the first after the click is 1): splinters, and now and then
    /// the sound of the blow.
    Dug { by: i32, x: i32, y: i32, z: i32, face: u8, tick: u64 },
    /// An item, orb, falling block or lit TNT came within this player's range (sent to
    /// that player only; the rest of these events go to everyone).
    EntitySpawned(EntitySnapshot),
    /// The same for what Java clients hear of where they are and how they move
    /// (sim/light_tracker.rs).
    LightUpdates(MobUpdates),
    /// Those whose motion changed: position and velocity (Bedrock; its clients simulate in
    /// between).
    EntitiesMoved(Vec<(i32, [f64; 3], [f64; 3])>),
    /// Everyone who rides an item, orb, falling block or lit TNT, or what carries one: in
    /// place of who rode it before.
    Riders { vehicle: i32, riders: Vec<i32> },
    /// The player sits on something that came in this very tick (`java/conn/new_mount.rs`).
    SitsOnNew(i32),
    /// Where riders sit now that Bedrock clients cannot seat themselves (nothing rides an
    /// item there). Java clients seat everyone by `Riders`.
    SeatsMoved(Vec<(i32, [f64; 3])>),
    /// What clients are shown of an entity is another. `was`: what it was, None when only its
    /// stack changed.
    EntityChanged { now: EntitySnapshot, was: Option<Box<EntitySnapshot>> },
    /// An entity started or stopped being shown burning (`EntitySnapshot::on_fire`).
    EntityFlags(EntitySnapshot),
    /// It sits on something now, or no longer does (`EntitySnapshot::held`, for Bedrock).
    EntityHeld(EntitySnapshot),
    EntitiesRemoved(Vec<i32>),
    /// `collector` picked up `count` from entity `item` (the pickup animation).
    /// `orb`: it is an experience orb, there (Bedrock gets a sound then, not an animation).
    TakeItem { collector: i32, item: i32, count: u8, orb: Option<[f64; 3]> },
    /// `changed` has a bit for each slot that is another than before.
    Equipment { id: i32, equipment: Arc<[ItemStack; 6]>, changed: u8, swapped: bool },
    /// Player `id`, now at `pos`, was hurt.
    /// `direct` is what hit (the arrow of who is behind it), `from` a place that did (`DamageSource.sourcePositionRaw`).
    /// `deadly`: it is the end of them, of which Bedrock shows the death alone.
    Hurt { id: i32, kind: DamageKind, attacker: Option<i32>, direct: Option<i32>, from: Option<[f64; 3]>, pos: Pos, #[serde(default)] deadly: bool },
    /// A critical hit landed on `id` (sparkles); `magic`: the blue ones of a damage
    /// enchantment (Sharpness...) instead.
    Crit { id: i32, magic: bool },
    /// Java's attack indicator for a Bedrock player whose client has its look (src/looks).
    AttackMeter(combat::Meter),
    /// Death animation for others.
    Died { id: i32 },
    /// A dead player's body goes up in smoke, just before it is removed (Java entity event 60).
    Poof { id: i32 },
    /// A player started (`Some(hand)`) or stopped using an item (eating animation).
    Using { id: i32, hand: Option<u8> },
    /// A player's shield stopped a blow, and rests for so many ticks if that put it down. Bedrock
    /// clients show it from flags; Java clients hear the sound alone.
    Guarded { id: i32, rests: u16 },
    /// A Bedrock player swings an arm: its shield is down for so many ticks, though it sneaks on.
    ShieldDown { id: i32, ticks: u16 },
    /// A player took a bite or a sip of what it is eating or drinking (every fourth tick,
    /// vanilla `Consumable.shouldEmitParticlesAndSounds`). A Bedrock client shows the crumbs
    /// and plays the crunch from it, for its own player too (Mojang's server sends the
    /// eater's ActorEvent back to it); Java clients make their own and get `Sound`.
    Bite { id: i32, stack: ItemStack },
    /// A player started or stopped a riptide spin attack (living entity flag 4; Bedrock
    /// DAMAGE_NEARBY_MOBS, as Geyser maps it).
    SpinAttack { id: i32, on: bool },
    /// A player's body begins one of the plugins' animations, by its place among them
    /// (`plugin::player_moves`), or is done with it (None).
    PlayerMove { id: i32, play: Option<usize> },
    /// A player stands still, by themselves, on a structure that takes them along, or does no more. (For `Bedrock`: its
    /// game has everybody walk who gets from one place to another.)
    StandsAboard { id: i32, on: bool },
    /// Whether this player sees their own body when they look down (`plugin::own_body`).
    OwnBody { shown: bool },
    /// Whether this player's spyglasses are to look like themselves only, and which slot has the one
    /// they look through (`zoom`). Java only.
    Spyglass { other: bool, raised: Option<u8> },
    /// The fogs a plugin lays over the biome's for this player (`set-fogs`). Bedrock only.
    Fogs(Arc<[String]>),
    /// Something for a mod in this player's game (`plugin::mods`). Java only.
    ToMod { channel: Arc<str>, data: Arc<[u8]> },
    /// A held or worn item broke (`slot`: 0 main hand, 1 offhand, 2..=5 feet..head).
    ItemBroke { id: i32, slot: u8 },
    /// Another player came into view, or bodies the client has went out of it
    /// (sim/player_tracking.rs).
    PlayerShown(PlayerSnapshot, EntityToldAt),
    PlayersHidden(Vec<i32>),
    /// A player's skin arrived or changed after they joined. `java`: the profile properties
    /// (what Java clients draw) changed; `bedrock`: the Bedrock skin did. Everyone gets it.
    PlayerSkin { player: PlayerSnapshot, told: EntityToldAt, java: bool, bedrock: bool },
    /// Their own body is to be made anew where it is, as a Java client reads what skin its player
    /// wears just once for each. (Everything about the player goes out again after it.)
    NewBody,
    /// This player goes to another dimension (portal, command or respawn).
    ChangeDimension(Box<DimChange>),
    /// Vanilla `blockEvent`: a chest or shulker lid (action 1, param = viewers), a note...
    /// `block` is the block's registry index.
    BlockAction { x: i32, y: i32, z: i32, action: u8, param: u8, block: u16 },
    /// How a player's effects look to others changed (invisible, glowing, particles).
    Look { id: i32, look: Arc<effect::Look> },
    /// The same, and the flags in any case: something was set and taken back (gliding refused),
    /// which a client may have gone ahead with.
    LookAgain { id: i32, look: Arc<effect::Look> },
    /// The parrots on a player's shoulders changed (sent to everyone, the player too).
    Shoulders { id: i32, shoulders: [Option<Shoulder>; 2] },
    /// Plugins' models on a player's body are others, or lie otherwise (the player hears it too).
    OnBody { id: i32, on: Option<Arc<on_body::OnBody>> },
    /// A totem of undying saved `id` (animation and sound).
    Totem { id: i32 },
    /// Teleport particles where `id` arrived (chorus fruit).
    Teleported { id: i32 },
    /// A sound at a position (Java sound event name, Bedrock level sound name).
    Sound { #[serde(deserialize_with = "known")] java: Known, #[serde(deserialize_with = "known")] bedrock: Known, pos: [f64; 3], volume: f32, pitch: f32 },
    /// A lowered spear hit something: its carrier `id` is jolted (Java entity event 2,
    /// Bedrock's actor event 80).
    KineticHit { id: i32 },
    /// An actor event of a player that only Bedrock has.
    BedrockPlayerEvent { id: i32, event: u8, data: i32 },
    /// `id` landed on a honey block, or slides down its side: drops of honey (Java entity
    /// events 54 and 53).
    HoneyDrops { id: i32, landed: bool },
    /// This player is out of breath: bubbles (Java entity event 67).
    Drowning { id: i32 },
    /// An explosion's effects: its sound and particles, and how many blocks it hit.
    Explosion { center: [f64; 3], radius: f32, blocks: i32, small: bool, #[serde(with = "crate::replay::codec::blast")] blast: Blast, silent: bool },
    /// A game state change for this player (`ClientboundGameEventPacket`), such as 6, an
    /// arrow of theirs hitting a player.
    GameEvent { event: u8, value: f32 },
    /// An item this player can't use for `ticks` (ender pearls, wind charges).
    /// (`ItemStack::cooldown_group`.)
    Cooldown { group: std::borrow::Cow<'static, str>, ticks: i32 },
    /// A push added to the player's own motion (explosion knockback).
    Impulse([f64; 3]),
    /// The same for the vehicle or mount the player steers; `vel` is its motion with the push.
    MountImpulse { id: i32, push: [f64; 3], vel: [f64; 3] },
    /// The motion a plugin gives the vehicle or mount this player steers.
    MountVelocity { id: i32, vel: [f64; 3] },
    /// What an operator's Java client asked to be told (sim/debug_views.rs): how long a tick
    /// took, in nanoseconds (all of it, the tick, what came after it, the rest)...
    DebugSample([i64; 4]),
    /// ...something about an entity, a block or a chunk, by debug subscription id, as the client
    /// reads it (None: there is no such thing any more)...
    DebugValue { of: DebugOf, what: u8, value: Option<Arc<[u8]>> },
    /// ...and something that happened.
    DebugEvent { what: u8, value: Arc<[u8]> },
    /// A Bedrock level sound event (registry name, such as "power.on") with its extra data.
    /// When `state` is not air its Bedrock block runtime id is sent as the extra data (door
    /// and button sounds pick the block's own sound set). `entity` names the entity type
    /// for mob sounds. Java players get nothing (they get `Sound`).
    LevelSound { pos: [f64; 3], #[serde(deserialize_with = "known")] name: Known, extra: i32, state: u16, #[serde(deserialize_with = "known")] entity: Known },
    /// A Bedrock level sound that player `id` makes as an entity (a burp, the swish of a
    /// hit): sent with the player's entity type and id, as Mojang's server does. Java
    /// players get nothing (they get `Sound`).
    PlayerSound { id: i32, pos: [f64; 3], #[serde(deserialize_with = "known")] name: Known, extra: i32 },
    /// A Bedrock level sound that player `id` makes on the block `block` (0: on none), such as
    /// "land". Java players get nothing.
    PlayerBlockSound { id: i32, pos: [f64; 3], #[serde(deserialize_with = "known")] name: Known, block: u16 },
    /// A Bedrock level sound tied to an entity's actor (`id`, of type `entity`), as Mojang's
    /// server sends a cushion's. Java players get nothing (they get `MobSound`).
    ActorSound { id: i32, pos: [f64; 3], #[serde(deserialize_with = "known")] name: Known, #[serde(deserialize_with = "known")] entity: Known },
    /// A piston's arm for Bedrock players, who draw it from the piston's block actor:
    /// `state` 0 retracted, 1 extending, 2 extended, 3 retracting; `progress` and `last`
    /// say how far out the arm is now and was a tick ago. Java clients move pistons
    /// themselves from the block event.
    PistonArm { x: i32, y: i32, z: i32, sticky: bool, state: u8, progress: f32, attached: Vec<[i32; 3]> },
    /// A block on the move for Bedrock players: `moved` on its way to `pos`, pushed (or
    /// pulled) by the piston at `piston`. The client draws it along with the piston's arm.
    BedrockMovingBlock { pos: [i32; 3], moved: u16, piston: [i32; 3], expanding: bool },
    /// The arm of a piston that begins to push, for Bedrock players: its spot is the arm's
    /// at once, and nothing of the block that was there.
    BedrockPistonHead { pos: [i32; 3], state: u16 },
    /// A player lay down in the bed at `bed`, or got up (`None`): the sleeping pose, and the
    /// wake-up animation.
    Sleeping { id: i32, bed: Option<[i32; 3]> },
    /// A Bedrock-only block event (BlockEventPacket), such as a note block's particle
    /// (`kind` = Bedrock instrument, `data` = note).
    BedrockBlockEvent { x: i32, y: i32, z: i32, kind: i32, data: i32 },

    // ----- for one player only -----
    /// Changed inventory slots (internal numbering), the cursor if it changed, and the
    /// inventory state id; `window` is the open screen (0: the inventory).
    Inventory { window: u8, slots: Vec<(u8, ItemStack)>, cursor: Option<ItemStack>, state_id: i32 },
    /// The pictures behind the items of the screen that opens next, a plugin's item menu.
    MenuPictures(crate::plugin::menu_pictures::Shown),
    /// A container screen opened (the inventory screen is never opened by the server).
    /// `title` is a custom name (text component) when the block has one.
    OpenScreen { window: u8, kind: menu::MenuKind, block: Option<[i32; 3]>, title: Option<crate::nbt::Tag>, /// The vehicle whose chest this is (chest boats). The player: a plugin's menu for one who is on the move (`goes_along`).
        entity: Option<i32> },
    /// The offers of the trading screen in `window` (`ClientboundMerchantOffersPacket`):
    /// sent when it opens and when the prices change. `merchant` is the villager and
    /// `title` its name (Bedrock opens its trading screen with the offers).
    MerchantOffers {
        window: u8,
        merchant: i32,
        title: crate::nbt::Tag,
        offers: std::sync::Arc<Vec<trade::Offer>>,
        level: i32,
        xp: i32,
        show_progress: bool,
        can_restock: bool,
    },
    /// The player tapped a command block minecart it may edit. A Java client opens the
    /// editing screen itself; a Bedrock client has to be told to.
    CommandCartScreen { entity: i32 },
    /// What the interact button of a Bedrock touch screen says for the entity the player
    /// points at (`action.interact.*`; empty: no button). Java has no such button.
    InteractText { text: std::borrow::Cow<'static, str> },
    /// Every slot of the open screen (Java slot order) and the cursor, for a full resend.
    ScreenContent { window: u8, state_id: i32, slots: Vec<ItemStack>, cursor: ItemStack },
    /// Changed slots of the open screen that are not player inventory slots.
    ScreenSlots { window: u8, state_id: i32, slots: Vec<(i16, ItemStack)> },
    /// Progress bars of the open screen (a furnace's or brewing stand's data slots, Java
    /// order) and which of them changed (bit per slot).
    /// Data slot values of a screen (progress bars, the anvil's cost, enchanting offers...);
    /// `changed` has a bit per value that changed.
    ScreenData { window: u8, data: [i32; 10], changed: u16 },
    /// The enchanting table's offers for Bedrock: (button, cost in levels, enchantments).
    EnchantOptions(Vec<(u8, i32, Vec<(u16, i32)>)>),
    /// The server closed the screen (too far away, block gone, death).
    ScreenClosed { window: u8 },
    /// The whole recipe book (join): settings and known recipes with their highlight flag.
    RecipeBook { settings: [[bool; 2]; 4], recipes: Vec<(u16, bool)> },
    /// The recipes changed (a data pack reload): Java's item property sets and stonecutter
    /// list again.
    UpdateRecipes,
    /// Recipes just learned.
    RecipesUnlocked(Vec<u16>),
    /// Recipes forgotten (`/recipe take`): Java recipe_book_remove.
    RecipesRemoved(Vec<u16>),
    /// Show a recipe as a ghost in the grid (its items are missing).
    GhostRecipe { window: u8, display: u32 },
    /// The outcome of a Bedrock item stack request and the contents of the slots it changed.
    StackResponse { req: i32, ok: bool, slots: Vec<(inventory::ReqSlot, ItemStack)> },
    SelectSlot(u8),
    /// Health (its maximum too), hunger, and absorption hearts.
    Health { health: f32, max: f32, food: u8, saturation: f32, absorption: f32 },
    /// The player's own breath (0..=300 ticks; below 0 while drowning).
    Air { air: i32 },
    /// One of the player's own effects started (`new`) or changed; `flags` as Java's
    /// `update_mob_effect` has them (ambient 1, particles 2, icon 4).
    EffectSet { effect: u8, amplifier: u8, duration: i32, flags: u8, new: bool },
    EffectRemoved { effect: u8 },
    /// An effect of the mount this Java player rides: amplifier, ticks and flags, or gone.
    MountEffect { mount: i32, effect: u8, now: Option<(u8, i32, u8)> },
    /// Attributes that changed (Java `update_attributes`) and the movement speed now.
    /// Others see them too: a player's scale, or the reach of its sweeps.
    Attributes { id: i32, list: Vec<attribute::Attr>, speed: f32 },
    /// Whether the player list shows a player's hat layer (Java `update_hat`).
    HatShown { uuid: Uuid, on: bool },
    /// The server moved the player.
    Teleport(Pos),
    /// The server moved the player to `pos`, some of it relative to where they are: the parts
    /// named in `rel` (vanilla's `Relative` bits) go to Java clients as `by`, to be added to
    /// their own place, turn and speed, so that a player on the move keeps moving.
    TeleportBy { pos: Pos, by: Pos, rel: u16 },
    /// Events a client is to take all at once: none of them a tick after another.
    Together(Vec<Event>),
    /// The client's own entities with these UUIDs do not shove its player (for `Java`; it is
    /// told once).
    ShoveNobody(Vec<uuid::Uuid>),
    /// Asks the client to say that it has seen everything up to here (`ToGame::Stamp` comes
    /// back with the same number).
    Stamp(u32),
    /// The same for the anti-cheat, of either edition (`ToGame::Fenced`).
    Fence(u32),
    /// The server turned the player to face as `pos` does (Java `player_rotation`; `rel`:
    /// the yaw and the pitch are sent as the turn `by`).
    Turned { pos: Pos, by: [f32; 2], rel: [bool; 2] },
    /// The server made the player look at a spot or an entity (its id, and whether at its
    /// eyes), from the eyes or the feet; they now face as `pos` does (Java `player_look_at`).
    LookAt { pos: Pos, from_eyes: bool, at: [f64; 3], entity: Option<(i32, bool)> },
    /// Block interactions up to this sequence number are processed (Java).
    BlockAck(i32),
    /// Statistics that changed since the player's last request: (stat type, value id,
    /// count) in vanilla's registry ids (Java's statistics screen; Bedrock has none).
    Stats(Vec<(u8, u32, i32)>),
    /// The player's own death: show the death screen with the death message (empty when
    /// the show_death_messages rule is off).
    /// `at`: where, for the recovery compass.
    YouDied { message: Arc<crate::text::Text>, at: DeathPlace },
    /// The player started fighting something living (Java `player_combat_enter`).
    CombatEnter,
    /// The fight ended after `duration` ticks (Java `player_combat_end`).
    CombatEnd { duration: u32 },
    /// The player respawned at `pos`.
    YouRespawned { pos: Pos, own: Box<SpawnInfo>, why: Crossing },
    /// The player went through a portal: the travel sound.
    PortalTravel,
    /// Roll the end credits; the client asks to respawn when they are over.
    ShowCredits,
    /// The player's spawn point is now this bed or respawn anchor (Bedrock SetSpawnPosition;
    /// Java clients are not told).
    SpawnPoint { dim: crate::world::dim::Dim, pos: [i32; 3] },
    /// The player's motion is now this (knockback).
    Velocity([f64; 3]),
    /// The player was hurt from a direction: its view tilts away from there (`yaw`: where
    /// from, against the way it looks). Java `HURT_ANIMATION`; Bedrock has no such thing.
    HurtTilt { yaw: f32 },
    /// Where the server has the vehicle the player steers (its client moved it somewhere
    /// it cannot be): Java `MOVE_VEHICLE`.
    VehicleMove { id: i32, pos: [f64; 3], yaw: f32, pitch: f32 },
    /// `lands`: who flew just above the ground stands on it with that.
    GameMode { mode: u8, lands: bool },
    Experience { progress: f32, level: i32, total: i32 },
    /// Eating or drinking finished: what was consumed, and whether it was a drink.
    UseFinished { stack: ItemStack, drink: bool },
    /// Changes to a map the player carries (picture rectangle and/or markers).
    MapData(Arc<map::Update>),

    // ----- commands (milestone 9) -----
    /// A system message: command feedback, /tellraw (`overlay`: above the hotbar).
    Message { text: Arc<crate::text::Text>, overlay: bool },
    /// A chat message: a player's, or what /say, /me, /msg and /teammsg say (chat.rs).
    ChatLine(Arc<chat::Line>),
    /// The key this player's messages are signed with from now on (Java clients).
    ChatKey { uuid: Uuid, key: Arc<crate::java::signed::ChatKey> },
    /// The commands this player may use: send the command tree for this permission level.
    /// `tree` is vanilla's with plugin commands added (None: vanilla's), `lists` the names of
    /// this world that commands take (None: a Java client, which asks for them).
    Commands { level: u8, #[serde(with = "crate::link::wire::once_if")] tree: Option<Arc<crate::command::tree::Tree>>, lists: Option<Arc<crate::command::live::Lists>> },
    /// Bedrock: some of those names are others now.
    CommandLists(Arc<crate::command::live::Lists>),
    /// The server's view and simulation distances are others now.
    /// `own`: a plugin has a view distance of this player's own instead. `set`: the view distance
    /// somebody has set while the server runs, which surface chunks keep to as well.
    Distances { view: i32, sim: i32, own: Option<i32>, set: Option<i32> },
    /// Java: the tags after a data pack reload (an update_tags packet body).
    Tags(Arc<Vec<u8>>),
    /// Java tab completion: replace `len` characters at `start` with one of `list`.
    Suggestions { transaction: i32, start: u32, len: u32, list: Vec<(String, Option<crate::text::Text>)> },
    /// Disconnect the player with this reason (/kick, /ban, whitelist).
    Kick(Arc<crate::text::Text>),
    /// The player's land goes to another machine of this world, and the player with it. Their connection hears
    /// nothing more from this game: it stops, and waits for that one (`upgrade::rest`).
    StandStill,
    /// Something only commands cause (titles, sounds, scoreboards...), see `command_out`.
    Cmd(#[serde(with = "crate::replay::codec::cmd")] Arc<command_out::CmdEvent>),
    /// The game time, and world clocks that changed (Java SET_TIME; Bedrock SetTime).
    Time(time::TimeSync),
    /// Rain started or stopped, or its strength changed (overworld).
    Weather(time::WeatherUpdate),
    /// What changed on mobs this tick (every player gets the list and keeps the updates
    /// for mobs it was shown).
    MobUpdates(MobUpdates),
    /// A mob's own sound: Java plays the event in the mob's sound source, Bedrock plays
    /// the level sound event `bedrock` for the actor identifier `entity`.
    MobSound { #[serde(deserialize_with = "known")] java: Known, #[serde(deserialize_with = "known")] bedrock: Known, pos: [f64; 3], volume: f32, pitch: f32, source: u8, #[serde(deserialize_with = "known")] entity: Known, baby: bool, block: u16 },

    /// A sound that goes along with an entity, for Java (vanilla's `playSound` with an entity).
    /// Who does not see the entity (yet) hears it at `pos`.
    SoundFrom { id: i32, pos: [f64; 3], #[serde(deserialize_with = "known")] java: Known, volume: f32, pitch: f32, source: u8 },

    // ----- for one player only (mobs) -----
    /// Mobs that came into this player's tracking range.
    MobsShown(Vec<mob::track::MobSpawn>),
    /// Mobs that left this player's range or the world.
    MobsHidden(Vec<i32>),
    /// Of those that `MobsHidden` is about to name the displays that others may soon take over from (for
    /// Java, `mob::decor::stand_in`).
    MobsWait(Vec<i32>),

    // ----- signs, books and other block interactions -----
    /// Something only those features cause (the sign editor, a book screen...), see `blockfx`.
    Fx(blockfx::Fx),

    /// Many blocks that changed in one tick, by chunk section. (Few are told one by one or
    /// section by section, in the order they changed: `BlockChanged`, `BlocksChanged`.)
    ManyBlocks(ManyBlocks),
    /// Which of the blocks told next are where something began to fall or landed. A Bedrock
    /// client changes from the one to the other without a gap if it knows that they belong
    /// together.
    BedrockFalls(Vec<Fall>),
    /// Falling blocks that became blocks: Java draws them until their chunk is built anew, or
    /// there would be nothing for a moment. For those who saw them fall.
    FallsLanded(Vec<Landing>),
    /// The items, orbs, falling blocks and lit TNT that moved within the last `light_tracker::ROUND`
    /// ticks, for Bedrock's players, and how far into such a round this tick is. Each client
    /// hears of the near ones every tick and of the far ones now and then.
    ThingsGo { list: Vec<(i32, [f64; 3], [f64; 3])>, at: u8 },
}

impl Event {
    /// What Bedrock players hear when something breaks in someone's hands or on their body,
    /// the one it belonged to included (Java clients know from `ItemBroke`).
    pub fn break_sound(pos: [f64; 3]) -> Event {
        Event::LevelSound { pos, name: "break", extra: -1, state: 0, entity: "" }
    }

    /// The player is put somewhere else: what its client said before it knew no longer counts.
    pub fn places(&self) -> Option<&Pos> {
        match self {
            Event::Teleport(pos) | Event::TeleportBy { pos, .. } | Event::YouRespawned { pos, .. } => Some(pos),
            Event::ChangeDimension(d) => Some(&d.pos),
            _ => None,
        }
    }
}

pub type EventTx = post::Tx<Arc<Event>>;
pub type EventRx = post::Rx<Arc<Event>>;

/// Where a player died last (vanilla `LastDeathLocation`): recovery compasses point there.
pub type DeathPlace = (crate::world::dim::Dim, [i32; 3]);
/// What a player brings along to where they appear, told with the login and every respawn
/// (vanilla `CommonPlayerSpawnInfo`).
#[derive(Clone, Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SpawnInfo {
    pub previous_gamemode: Option<u8>,
    /// Where the player last died: a dimension's id and a block (the recovery compass).
    pub last_death: Option<(String, [i32; 3])>,
    pub portal_cooldown: i32,
}

impl SpawnInfo {
    /// Where the player last died, if that dimension is still there.
    pub fn death_place(&self) -> Option<DeathPlace> {
        let (dim, pos) = self.last_death.as_ref()?;
        Some((crate::world::dim::Dim::from_key(dim)?, *pos))
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct JoinInfo {
    pub id: i32,
    pub spawn: Pos,
    /// The dimension the player is in, and its world (chunks come from it).
    pub dim: crate::world::dim::Dim,
    #[serde(with = "crate::link::wire::place")]
    pub world: Arc<crate::world::World>,
    pub gamemode: u8,
    /// In the air as when they left (spectators always), and how fast their save lets them be.
    pub flight: Flight,
    pub own: SpawnInfo,
    pub others: Vec<PlayerSnapshot>,
    /// The game time and every world clock.
    pub time: time::TimeSync,
    /// Rain and thunder strengths (0 to 1) when it is raining, else None.
    pub weather: Option<(f32, f32)>,
    /// The difficulty and the game rules as they are now (not as the settings file has them).
    pub difficulty: u8,
    pub difficulty_locked: bool,
    /// The game mode of newcomers.
    pub default_gamemode: u8,
    pub rules: rules::Values,
    /// The game they are in, if that is not the one that was asked: another machine has the land they are in.
    #[serde(skip)]
    pub game: Option<GameHandle>,
}

/// Why somebody cannot join.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Refusal {
    Because(Text),
    /// The land they are in is on this machine.
    Elsewhere(crate::cluster::owners::Machine),
    /// The game has ended before it said anything.
    Gone,
}

impl Refusal {
    pub fn text(self) -> Text {
        match self {
            Refusal::Because(t) => t,
            Refusal::Elsewhere(m) => format!("This place is on machine {m}").into(),
            Refusal::Gone => Text::key("multiplayer.disconnect.server_shutdown"),
        }
    }
}

impl<T: Into<Text>> From<T> for Refusal {
    fn from(t: T) -> Refusal {
        Refusal::Because(t.into())
    }
}

/// What a client asks for by a key or in a menu: `ToGame::Ask`.
#[derive(Debug, Clone, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ClientAsk {
    /// F3 + F4 and F3 + N.
    GameMode(u8),
    Difficulty(u8),
    LockDifficulty(bool),
    /// The game rule screen was opened; and closed with changes (rule by registry id, value).
    RuleValues,
    SetRules(Vec<(u16, String)>),
    /// Bedrock's settings screen: the game mode of newcomers.
    DefaultGameMode(u8),
    /// Bedrock's list of players: make somebody an operator, or no longer.
    Operator { who: i32, op: bool },
    /// A spectator clicked on an entity, or on nothing.
    Spectate(Option<i32>),
    /// A spectator chose somebody from its list.
    TeleportTo(uuid::Uuid),
    /// F3 + I on an entity or a block; the answer carries the same `query`.
    EntityData { query: i32, target: i32 },
    BlockData { query: i32, pos: [i32; 3] },
}

/// Why a client makes a new body for its player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Crossing {
    /// They died: the client starts over.
    Rebirth,
    /// They read the End's poem: the client keeps their attributes only.
    Poem,
    /// They went to another dimension: the client keeps all it knows of them.
    Journey,
}

impl Crossing {
    /// The parts of its old body that a Java client keeps (`ClientboundRespawnPacket.dataToKeep`).
    pub fn java_keeps(self) -> u8 {
        match self {
            Crossing::Rebirth => 0,
            Crossing::Poem => 1,
            Crossing::Journey => 3,
        }
    }
}

/// What a connection needs to move its player to another dimension.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct DimChange {
    pub dim: crate::world::dim::Dim,
    /// The new dimension's world (chunks come from it from now on).
    #[serde(with = "crate::link::wire::place")]
    pub world: Arc<crate::world::World>,
    pub pos: Pos,
    /// `pos` as something for the client to add to its own state (`TeleportBy`'s `by`, `rel`).
    pub told: (Pos, u16),
    pub gamemode: u8,
    pub own: SpawnInfo,
    pub why: Crossing,
    pub time: time::TimeSync,
    pub weather: Option<(f32, f32)>,
}

impl std::fmt::Debug for DimChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DimChange").field("dim", &self.dim).field("pos", &self.pos).field("why", &self.why).finish_non_exhaustive()
    }
}

/// Mining actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Dig {
    Start,
    /// They hit another side of the block by now.
    Side,
    Abort,
    Finish,
    /// Said for a client that can't know how long the block takes (a plugin's, on Java): it breaks
    /// by itself once it is due, unless the dig is given up before.
    WhenDue,
}

/// How far a client may say it went in one move: as far as with an elytra on Java. (The game puts
/// back who claims more, and nobody asks for the land there.)
pub const LONGEST_MOVE: f64 = 300.0;

/// What comes to the game from outside, in the order it came. (Written down by `crate::journal`:
/// whoever asks gets no answer when it is played again.)
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ToGame {
    Join { uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, skin: Option<SkinData>, ip: Option<std::net::IpAddr>, saved: Option<crate::nbt::Compound>, resume: Option<Resume>, #[serde(skip, default = "to_nobody")] tx: EventTx, #[serde(skip, default = "unanswered")] reply: oneshot::Sender<Result<JoinInfo, Refusal>> },
    /// Somebody logged in: may they come in (`canPlayerLogin`)? If so, whoever plays with
    /// their account is sent away first.
    Admit { uuid: Uuid, name: Arc<str>, ip: std::net::IpAddr, #[serde(skip, default = "unanswered")] reply: oneshot::Sender<Option<Text>> },
    Leave { id: i32 },
    /// A player's skin for the other edition is ready, or the player changed skins:
    /// `bedrock` is what Bedrock viewers get (`PlayerSnapshot::skin`), `java` the profile
    /// properties Java viewers get.
    SetSkin { id: i32, bedrock: Option<SkinData>, java: Option<Arc<[crate::java::auth::Property]>> },
    /// `placed`: how many times the client's connection had been put somewhere by the game
    /// (`Event::places`) when it took this position. `turns`: which way it looks counts even
    /// if the place is out of date by now.
    Move { id: i32, pos: Pos, placed: u32, turns: bool },
    /// Where a client looks that has yet to answer a teleport: nothing else it says of its place
    /// counts till then.
    Turn { id: i32, yaw: f32, pitch: f32 },
    /// A chat message (`signed`: as the player's client signed it).
    Chat { id: i32, msg: String, signed: Option<Box<chat::Signed>> },
    /// The player's client announced the key it signs chat with (checked already).
    ChatKey { id: i32, key: Arc<crate::java::signed::ChatKey> },
    /// An arm swing. `reset` restarts the attack cooldown: Java's punch packet does (as in
    /// vanilla), and a Bedrock swing that hit nothing; a Bedrock swing that comes with an
    /// attack arrives before it and must not, or every Bedrock hit would count as a spam hit.
    Swing { id: i32, reset: bool },
    /// A mod in a Java player's game says something, on a channel of its own (`plugin::mods`).
    FromMod { id: i32, channel: String, data: Vec<u8> },
    /// A Bedrock player's swing, with what their client says it was for. It does not restart
    /// the attack cooldown (see `Swing`).
    SwingFor { id: i32, #[serde(deserialize_with = "known")] source: Known },
    /// A Bedrock player does an emote.
    Emote { id: i32, emote: Emote },
    /// The emotes a Bedrock player has at hand (see `Event::Emotes`).
    Emotes { id: i32, list: Arc<[[u8; 16]]> },
    /// A spear's jab.
    Stab { id: i32 },
    /// Mine a block. `seq` is echoed back in `Event::BlockAck` (Java; 0 for Bedrock).
    /// `face` is the side that is dug at.
    Dig { id: i32, action: Dig, x: i32, y: i32, z: i32, face: u8, seq: i32 },
    /// A click on a block by a client that has yet to answer a teleport: nothing comes of it.
    ClickTooSoon { id: i32, x: i32, y: i32, z: i32, face: u8, seq: i32 },
    /// Right-click on a block face with `hand` (0 main, 1 off). Cursor is within the block.
    UseItemOn { id: i32, hand: u8, x: i32, y: i32, z: i32, face: u8, cursor: [f32; 3], sneaking: bool, seq: i32 },
    /// The player pressed or let go of sneak (spectators stop spectating).
    Sneak { id: i32, sneaking: bool },
    /// The player started or stopped flying (creative and spectator only).
    Flying { id: i32, on: bool },
    /// The client has seen everything up to an `Event::Stamp`.
    Stamp { id: i32, stamp: u32 },
    /// A tick of a Java client is over, its step told (after an `Event::Stamp`).
    Stepped { id: i32 },
    /// Where the client's own clock is, when its moves do not say (`guard::ClientClock`).
    /// `there`: where it was put last (`Event::places`), None while it has yet to get there.
    Clock { id: i32, tick: u32, there: Option<u32> },
    /// The client has seen everything up to an `Event::Fence`.
    Fenced { id: i32, stamp: u32 },
    /// The client lacks the land around it, or has it again.
    Blind { id: i32, on: bool },
    /// The connection measured how long a message takes there and back.
    Ping { id: i32, ms: u32 },
    /// The client's view distance (Java render distance, clamped to 2..=server's).
    ViewDistance { id: i32, view: i32 },
    /// What a Java player's settings say of its skin: the layers that show (a bit each) and
    /// whether it is left-handed.
    SkinLayers { id: i32, parts: u8, left_handed: bool },
    /// The language of a player's game (`de_de`): of one who is about to join, or a new one.
    Speaks { uuid: Uuid, language: String },
    /// What a player plays with: of one who is about to join, or something about it changed.
    PlaysOn { uuid: Uuid, game: Arc<player::PlayedOn> },
    /// A live update has this player's game join anew: they are on their way back
    /// (sim/returning.rs).
    ExpectBack { uuid: Uuid, name: Arc<str>, patience: std::time::Duration },
    /// They will not come.
    NotBack { uuid: Uuid },
    /// What somebody who is about to join on Java finds in the server's menu.
    MenuFor { uuid: Uuid, name: String, language: String, #[serde(skip, default = "unanswered")] reply: oneshot::Sender<crate::plugin::server_menu::Menu> },
    /// A Java player picked something in the server's menu, or wants to see what is in it now.
    MenuPick { id: i32, entry: Option<String> },
    /// A Bedrock player opened the game's settings, where the server can have a page.
    MenuPage { id: i32 },
    /// Whether a Java player has text filtering on.
    TextFiltering { id: i32, on: bool },
    /// The chat filter service answered a request: what of each text to hide.
    Filtered { ticket: u64, masks: Vec<crate::textfilter::Mask> },
    /// Which debug subscriptions a Java client wants, a bit each (sim/debug_views.rs).
    DebugSubscriptions { id: i32, asked: u16 },
    /// A Java client loaded the resource pack built from what plugins add.
    HasPack { id: i32 },
    /// A Bedrock client has the pack that gives it Java's look (src/looks).
    HasLook { id: i32 },
    /// The chunk radius the connection keeps sent to the client now (its tuned view
    /// distance): mobs are shown within it and its chunks stay loaded.
    ChunkRadius { id: i32, radius: i32 },
    /// Whether the line to a Bedrock player is so good that they may hear of the mobs near them in each
    /// tick (`net::tune::Tuner::plenty`).
    Plenty { id: i32, on: bool },
    /// The client opened a tab of the advancement screen.
    SeenAdvancements { id: i32, tab: String },
    /// A Java client has loaded the world after joining or respawning (`player_loaded`):
    /// it can be hurt from now on, not only after the 60 tick timeout.
    Loaded { id: i32 },
    /// A Java client is in the game before it has got through everything it was told on the way
    /// in (`on`), or it is through now: only then vanilla would have let the player in, and the
    /// 60 ticks begin.
    Arriving { id: i32, on: bool },
    /// The player's connection has stopped, as `Event::StandStill` asked, and said all it had to say.
    Stands { id: i32 },
    /// Somebody else is about to join on this player's connection: it has to go to the lead (`cluster`).
    Together { id: i32 },
    /// Right-click in the air (start eating...).
    UseItem { id: i32, hand: u8, seq: i32 },
    /// Let go of the use button.
    ReleaseUse { id: i32 },
    /// A Java player thinks better of it: the bow is lowered and nothing flies.
    CancelUse { id: i32 },
    SelectSlot { id: i32, slot: u8 },
    SwapHands { id: i32 },
    DropHeld { id: i32, all: bool },
    /// A Bedrock player's drop key: so many out of this slot of the inventory. None: the client did
    /// something with its items that is no drop.
    DropFrom { id: i32, what: Option<(u8, u8)> },
    /// Java container click on screen `window` (0 is the player's own inventory).
    Click { id: i32, window: u8, state_id: i32, slot: i16, button: u8, mode: u8 },
    /// What the client thinks the click that comes next will come to.
    Guess { id: i32, guess: Box<hashed::Guess> },
    /// The client closed its screen (whichever is open).
    CloseScreen { id: i32 },
    /// A screen button (stonecutter recipe, enchanting offer...).
    Button { id: i32, window: u8, button: i32 },
    /// The anvil's name field changed.
    Rename { id: i32, name: String },
    /// A trade was picked in a trading screen's list (`ServerboundSelectTradePacket`).
    SelectTrade { id: i32, item: i32 },
    /// A crafter grid slot switched on or off: Java names the screen, Bedrock the block.
    CrafterSlot { id: i32, window: Option<u8>, pos: Option<[i32; 3]>, slot: i32, enabled: bool },
    /// Bedrock `MapInfoRequest`: the client wants the whole picture of a map.
    MapRequest { id: i32, map: i64 },
    /// The command block editor's Done button (`mode`: 0 chain, 1 repeating, 2 impulse).
    SetCommandBlock { id: i32, pos: [i32; 3], command: String, mode: u8, track_output: bool, conditional: bool, automatic: bool },
    /// The structure block editor's buttons (Java `set_structure_block`, Bedrock
    /// `StructureBlockUpdate`).
    SetStructureBlock { id: i32, pos: [i32; 3], request: Box<sim::SbRequest> },
    /// A Bedrock structure block screen's Export button: what the box at `offset` from the
    /// block holds, answered with `CmdEvent::StructureExport`.
    ExportStructure { id: i32, pos: [i32; 3], name: String, offset: [i32; 3], size: [i32; 3], entities: bool },
    /// The jigsaw block editor's Done button (Java `set_jigsaw_block`).
    SetJigsawBlock { id: i32, pos: [i32; 3], request: Box<sim::JigsawRequest> },
    /// The jigsaw block editor's Generate button (Java `jigsaw_generate`).
    JigsawGenerate { id: i32, pos: [i32; 3], levels: i32, keep_jigsaws: bool },
    /// The test block screen's Done button (Java `set_test_block`; mode 0 start, 1 log,
    /// 2 fail, 3 accept).
    SetTestBlock { id: i32, pos: [i32; 3], mode: u8, message: String },
    /// The test instance block screen (Java `test_instance_block_action`; action 0 init,
    /// 1 query, 2 set, 3 reset, 4 save, 5 export, 6 run).
    TestInstanceAction { id: i32, pos: [i32; 3], action: u8, request: Box<sim::TibRequest> },
    /// Java `set_beacon`: the effects chosen in an open beacon screen (registry ids).
    SetBeacon { id: i32, primary: Option<u8>, secondary: Option<u8> },
    /// Recipe book click: fill the open screen's grid for this recipe-book entry.
    PlaceRecipe { id: i32, window: u8, display: u32, max: bool },
    /// Recipe book open/filtering setting (`book`: crafting, furnace, blast furnace, smoker).
    BookSettings { id: i32, book: u8, open: bool, filtering: bool },
    /// The player looked at a highlighted recipe-book entry.
    RecipeSeen { id: i32, display: u32 },
    /// Creative inventory: put a stack straight into a slot (internal numbering), or throw
    /// it when `slot` is None.
    CreativeSet { id: i32, slot: Option<u8>, item: ItemStack },
    /// A Bedrock item stack request (applied whole or not at all).
    StackRequest { id: i32, req: i32, actions: Vec<inventory::StackAction> },
    /// The middle mouse button on a block or an entity; `data` asks for all it holds.
    PickBlock { id: i32, x: i32, y: i32, z: i32, data: bool },
    PickEntity { id: i32, target: i32, data: bool },
    /// A Java client from before 1.21.4 found what it was to pick in this slot.
    PickSlot { id: i32, slot: u8 },
    Attack { id: i32, target: i32 },
    /// Right-click on an entity with `hand` (0 main, 1 off). `at` is the point clicked,
    /// relative to the entity's position (armor stands tell their parts apart by it).
    InteractEntity { id: i32, target: i32, hand: u8, at: [f32; 3] },
    /// A Bedrock player now points at this entity (0: at none), for the interact button
    /// of touch screens (sim/touch.rs).
    LookAt { id: i32, target: i32 },
    Sprint { id: i32, on: bool },
    /// The player started gliding with an elytra (Java `START_FALL_FLYING`, Bedrock
    /// `StartGliding`), or a Bedrock player stopped (`StopGliding`).
    Glide { id: i32, on: bool },
    Respawn { id: i32 },
    /// The player pressed "Leave Bed".
    LeaveBed { id: i32 },
    /// Get off what the player rides (Bedrock's "leave vehicle"; Java clients dismount by
    /// sneaking).
    Dismount { id: i32 },
    /// The player steering a vehicle moved it (Java `MOVE_VEHICLE`; Bedrock's
    /// `PlayerAuthInput` while its client predicts the vehicle).
    MoveVehicle { id: i32, pos: [f64; 3], yaw: f32, pitch: f32, on_ground: Option<bool> },
    /// The keys held by a player whose client leaves the boat it steers to the server
    /// (`mob::vehicle::boat::key` bits; Bedrock clients that do not predict their vehicle).
    SteerBoat { id: i32, keys: u8 },
    /// The walking and jump keys a player holds changed (Java `PLAYER_INPUT`, Bedrock's move
    /// vector while riding): `mob::vehicle::boat::key` bits, and how far the stick goes left
    /// and ahead. `server`: the client leaves moving the mount it steers to the server.
    Input { id: i32, keys: u8, stick: [f32; 2], server: bool },
    /// The player let go of the jump key on a mount that jumps, with this charge (Java
    /// `START_RIDING_JUMP`).
    RideJump { id: i32, scale: i32 },
    /// Which paddles of the boat the player steers are moving (Java `PADDLE_BOAT`, Bedrock
    /// paddling input flags).
    Paddle { id: i32, left: bool, right: bool },
    /// A command block minecart's screen was confirmed (Java `SET_COMMAND_MINECART`).
    CartCommand { id: i32, entity: i32, command: String, track_output: bool },
    /// The inventory key while riding something with a screen of its own (chest boats).
    VehicleInventory { id: i32 },
    /// Hand over everything as it is right now, for a backup. `dirs`: all folders of region files.
    Hold { dirs: Vec<std::path::PathBuf>, #[serde(skip, default = "unanswered")] reply: oneshot::Sender<crate::backup::take::Moment> },
    /// From now on note down who changes what (`crate::history`).
    #[serde(skip)]
    KeepHistory(crate::history::Pen),
    /// Something a player (or who else runs the server) asked for is done.
    Tell { who: Option<Uuid>, text: Text },
    /// Shut down: the game loop ends, plugins stop, everything is saved, then the reply
    /// comes (so the runtime outlives the game thread's timers and plugin calls).
    Stop { #[serde(skip, default = "unanswered")] reply: oneshot::Sender<()> },
    /// A live update starts: every player is saved and taken out without a word (their
    /// connections carry on in the next server process), everything else is saved, and the
    /// game stands still until `Thaw` or `Discard`.
    Freeze { #[serde(skip, default = "unanswered")] reply: oneshot::Sender<Frozen> },
    /// The update was called off: run again (players come back with `Join { resume }`).
    Thaw,
    /// The next process owns the world now: end the game loop without saving anything.
    Discard { #[serde(skip, default = "unanswered")] reply: oneshot::Sender<()> },
    /// A player ran a command (the line without its leading `/`), with the message
    /// arguments their client signed.
    Command { id: i32, line: String, signed: chat::SignedArgs },
    /// The console or RCON ran a command; the output lines come back.
    ServerCommand { line: String, rcon: bool, #[serde(skip, default = "unanswered")] reply: oneshot::Sender<Vec<String>> },
    /// How a line typed on the console can go on: from which character on, and the words.
    Complete { line: String, #[serde(skip, default = "unheard")] reply: std::sync::mpsc::Sender<(usize, Vec<String>)> },
    /// Java tab completion for `text` (the chat box contents, with the `/`).
    Suggest { id: i32, transaction: i32, text: String },
    /// A player answered form `form` (or closed it), as their game sent it.
    FormAnswer { id: i32, form: u32, answer: form::Raw },
    /// A request of the block-interaction features (sign text, a book's pages...), see `blockfx`.
    Act { id: i32, act: blockfx::Act },
    /// The Java statistics screen was opened (sim/stats.rs).
    RequestStats { id: i32 },
    /// A key or menu of a Java client that is no command (sim/commands/client_asks.rs).
    Ask { id: i32, ask: ClientAsk },
    /// A management server method (its name without `minecraft:`) and its parameter.
    Management { #[serde(deserialize_with = "known")] method: Known, param: Option<serde_json::Value>, conn: u32, #[serde(skip, default = "unanswered")] reply: oneshot::Sender<crate::management::RpcResult> },
}

fn to_nobody() -> EventTx {
    post::post().0
}

fn unanswered<T>() -> oneshot::Sender<T> {
    oneshot::channel().0
}

fn unheard<T>() -> std::sync::mpsc::Sender<T> {
    std::sync::mpsc::channel().0
}

/// Who hears at once of what a message did (`ToGame::answers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    All,
    /// This player, and another one.
    To(i32, Option<i32>),
    /// Everyone when the tick ends.
    Later,
}

impl ToGame {
    /// Nothing comes of it before the next tick, so the game need not wake up for it: how a
    /// player moves and digs, and what everyone sees of it when the tick ends. (The rest is
    /// answered at once.)
    fn waits(&self) -> bool {
        matches!(
            self,
            ToGame::Move { .. }
                | ToGame::Turn { .. }
                | ToGame::MoveVehicle { .. }
                | ToGame::Input { .. }
                | ToGame::Paddle { .. }
                | ToGame::SteerBoat { .. }
                | ToGame::Sprint { .. }
                | ToGame::Sneak { .. }
                | ToGame::Swing { .. }
                | ToGame::SwingFor { .. }
                | ToGame::Dig { .. }
                | ToGame::Emote { .. }
                | ToGame::Emotes { .. }
                | ToGame::LookAt { .. }
                | ToGame::Ping { .. }
                | ToGame::Stamp { .. }
                | ToGame::Stepped { .. }
                | ToGame::Clock { .. }
                | ToGame::Fenced { .. }
                | ToGame::Blind { .. }
        )
    }

    /// It has to do with the player and what is within their reach, and nothing else in the level.
    /// (Whatever is not in here finds all of the level. The next tick takes it apart again.)
    fn stays_near(&self) -> bool {
        self.waits()
            || matches!(
                self,
                ToGame::Chat { .. }
                    | ToGame::ChatKey { .. }
                    | ToGame::Stab { .. }
                    | ToGame::Dig { .. }
                    | ToGame::ClickTooSoon { .. }
                    | ToGame::UseItemOn { .. }
                    | ToGame::UseItem { .. }
                    | ToGame::ReleaseUse { .. }
                    | ToGame::CancelUse { .. }
                    | ToGame::Flying { .. }
                    | ToGame::Glide { .. }
                    | ToGame::RideJump { .. }
                    | ToGame::Dismount { .. }
                    | ToGame::SelectSlot { .. }
                    | ToGame::SwapHands { .. }
                    | ToGame::DropHeld { .. }
                    | ToGame::Click { .. }
                    | ToGame::Guess { .. }
                    | ToGame::CloseScreen { .. }
                    | ToGame::VehicleInventory { .. }
                    | ToGame::Button { .. }
                    | ToGame::Rename { .. }
                    | ToGame::SelectTrade { .. }
                    | ToGame::CrafterSlot { .. }
                    | ToGame::SetBeacon { .. }
                    | ToGame::PlaceRecipe { .. }
                    | ToGame::BookSettings { .. }
                    | ToGame::RecipeSeen { .. }
                    | ToGame::CreativeSet { .. }
                    | ToGame::StackRequest { .. }
                    | ToGame::MapRequest { .. }
                    | ToGame::PickBlock { .. }
                    | ToGame::PickEntity { .. }
                    | ToGame::PickSlot { .. }
                    | ToGame::Attack { .. }
                    | ToGame::InteractEntity { .. }
                    | ToGame::ViewDistance { .. }
                    | ToGame::ChunkRadius { .. }
                    | ToGame::Plenty { .. }
                    | ToGame::SkinLayers { .. }
                    | ToGame::SeenAdvancements { .. }
                    | ToGame::RequestStats { .. }
                    | ToGame::Loaded { .. }
                    | ToGame::Arriving { .. }
                    | ToGame::HasPack { .. }
                    | ToGame::HasLook { .. }
            )
    }

    /// Who hears at once of what comes of it, and not only when the tick ends: whoever did it, and
    /// who is hit by a blow. Everybody hears what is said and what the server does.
    pub fn answers(&self) -> Answers {
        match (self, self.player()) {
            (ToGame::Chat { .. } | ToGame::Command { .. } | ToGame::Leave { .. }, _) | (_, None) => Answers::All,
            (ToGame::Attack { target, .. }, Some(id)) => Answers::To(id, Some(*target)),
            (_, Some(_)) if self.waits() => Answers::Later,
            (_, Some(id)) => Answers::To(id, None),
        }
    }

    /// The block whose data this asks for or changes, wherever the client says it is.
    pub fn edits(&self) -> Option<[i32; 3]> {
        match self {
            ToGame::SetStructureBlock { pos, .. } | ToGame::ExportStructure { pos, .. } | ToGame::SetJigsawBlock { pos, .. } | ToGame::JigsawGenerate { pos, .. } | ToGame::SetTestBlock { pos, .. } | ToGame::TestInstanceAction { pos, .. } => Some(*pos),
            ToGame::Act { act: blockfx::Act::SignText { pos, .. } | blockfx::Act::BedrockSign { pos, .. } | blockfx::Act::LecternPage { pos, .. }, .. } => Some(*pos),
            ToGame::Ask { ask: ClientAsk::BlockData { pos, .. }, .. } => Some(*pos),
            _ => None,
        }
    }

    /// The player a request comes from (None for joins and server requests).
    pub fn player(&self) -> Option<i32> {
        match self {
            ToGame::ClickTooSoon { id, .. } | ToGame::Leave { id, .. } | ToGame::Move { id, .. } | ToGame::Turn { id, .. } | ToGame::Chat { id, .. } | ToGame::ChatKey { id, .. } | ToGame::Swing { id, .. } | ToGame::FromMod { id, .. } | ToGame::Emote { id, .. } | ToGame::Emotes { id, .. } | ToGame::SwingFor { id, .. } | ToGame::Ping { id, .. } | ToGame::Stamp { id, .. } | ToGame::Stepped { id } | ToGame::Stab { id } | ToGame::Dig { id, .. } | ToGame::UseItemOn { id, .. } | ToGame::Sneak { id, .. } | ToGame::Flying { id, .. } | ToGame::ViewDistance { id, .. } | ToGame::SkinLayers { id, .. } | ToGame::ChunkRadius { id, .. } | ToGame::Plenty { id, .. } | ToGame::SeenAdvancements { id, .. } | ToGame::UseItem { id, .. } | ToGame::ReleaseUse { id, .. } | ToGame::CancelUse { id } | ToGame::SelectSlot { id, .. } | ToGame::SwapHands { id, .. } | ToGame::DropHeld { id, .. } | ToGame::DropFrom { id, .. } | ToGame::Click { id, .. } | ToGame::Guess { id, .. } | ToGame::CloseScreen { id, .. } | ToGame::Button { id, .. } | ToGame::Rename { id, .. } | ToGame::SelectTrade { id, .. } | ToGame::CrafterSlot { id, .. } | ToGame::MapRequest { id, .. } | ToGame::SetBeacon { id, .. } | ToGame::PlaceRecipe { id, .. } | ToGame::BookSettings { id, .. } | ToGame::RecipeSeen { id, .. } | ToGame::CreativeSet { id, .. } | ToGame::StackRequest { id, .. } | ToGame::PickBlock { id, .. } | ToGame::PickEntity { id, .. } | ToGame::PickSlot { id, .. } | ToGame::Attack { id, .. } | ToGame::InteractEntity { id, .. } | ToGame::Sprint { id, .. } | ToGame::Glide { id, .. } | ToGame::Respawn { id, .. } | ToGame::Command { id, .. } | ToGame::Suggest { id, .. } | ToGame::FormAnswer { id, .. } => Some(*id),
            ToGame::Arriving { id, .. } | ToGame::Stands { id } | ToGame::Together { id } | ToGame::Clock { id, .. } | ToGame::Fenced { id, .. } | ToGame::Blind { id, .. } => Some(*id),
            ToGame::Loaded { id } | ToGame::LeaveBed { id } | ToGame::Dismount { id } | ToGame::VehicleInventory { id } | ToGame::Act { id, .. } | ToGame::RequestStats { id } | ToGame::Ask { id, .. } | ToGame::SetCommandBlock { id, .. } => Some(*id),
            ToGame::SetStructureBlock { id, .. } | ToGame::ExportStructure { id, .. } | ToGame::SetJigsawBlock { id, .. } | ToGame::JigsawGenerate { id, .. } | ToGame::SetTestBlock { id, .. } | ToGame::TestInstanceAction { id, .. } => Some(*id),
            ToGame::MoveVehicle { id, .. } | ToGame::Paddle { id, .. } | ToGame::SteerBoat { id, .. } | ToGame::Input { id, .. } | ToGame::RideJump { id, .. } | ToGame::CartCommand { id, .. } | ToGame::LookAt { id, .. } => Some(*id),
            ToGame::Join { .. } | ToGame::Admit { .. } | ToGame::SetSkin { .. } | ToGame::Hold { .. } | ToGame::KeepHistory(_) | ToGame::Tell { .. } | ToGame::Stop { .. } | ToGame::ServerCommand { .. } | ToGame::Complete { .. } | ToGame::Freeze { .. } | ToGame::Thaw | ToGame::Discard { .. } | ToGame::Management { .. } | ToGame::Filtered { .. } | ToGame::Speaks { .. } | ToGame::PlaysOn { .. } | ToGame::MenuFor { .. } | ToGame::ExpectBack { .. } | ToGame::NotBack { .. } => None,
            ToGame::HasPack { id } | ToGame::HasLook { id } | ToGame::MenuPick { id, .. } | ToGame::MenuPage { id } | ToGame::TextFiltering { id, .. } | ToGame::DebugSubscriptions { id, .. } => Some(*id),
        }
    }
}

/// A player whose connection outlived a live update (or a called-off one) and comes back
/// without logging in again: the client keeps its entity id and what it was doing.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Resume {
    pub id: i32,
    pub sprinting: bool,
    pub sneaking: bool,
    /// The world is another one than the client saw last (`/backup restore`): where it is.
    pub from: Option<Whereabouts>,
    pub busy: Busy,
    /// Its client was told everything anew, as if it had just joined: it knows nothing of what it
    /// had in its hands any more.
    pub anew: bool,
    /// What it said that the machine it comes from had no land for yet, each message written down.
    #[serde(default)]
    pub mail: Vec<crate::replay::codec::Bytes>,
}

/// What a player's hands are at as the game stands still for a live update: their client goes
/// on with it. (Times count from its beginning, as the next process counts ticks of its own.)
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Busy {
    /// The block they dig.
    pub dig: Option<DigOn>,
    /// One they let go of too early, which the server digs on.
    pub late: Option<DigOn>,
    /// The one they began last, given up or not.
    pub dug: Option<DigOn>,
    /// The hand whose item they eat, draw or raise, and for how many ticks they have.
    pub using: Option<(u8, u64)>,
    /// The server's figures are on their screen (`/stats`).
    pub live_stats: bool,
}

/// A block that is being dug.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DigOn {
    pub at: [i32; 3],
    pub ticks: u64,
    pub face: u8,
    pub stage: i8,
    pub when_due: bool,
    /// How far it has come, and how long it takes at this pace (`player::Dig`).
    pub done: f32,
    pub pace: u16,
}

impl Busy {
    /// What is left of it in a world of another day (`/backup restore`).
    pub fn in_another_day(&self) -> Busy {
        Busy { live_stats: self.live_stats, ..Busy::default() }
    }

    /// The longest any of it has lasted, in ticks.
    pub fn ticks(&self) -> u64 {
        let digs = [self.dig, self.late, self.dug].into_iter().flatten().map(|d| d.ticks);
        digs.chain(self.using.map(|u| u.1)).max().unwrap_or(0)
    }
}

/// Where a player's client is.
#[derive(Clone, Copy, Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Whereabouts {
    pub dim: crate::world::dim::Dim,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// It shows the screen of the dead.
    pub dead: bool,
}

/// One of the players a frozen game had.
#[derive(Clone, Copy, Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct FrozenPlayer {
    pub sprinting: bool,
    pub sneaking: bool,
    pub at: Whereabouts,
    pub busy: Busy,
}

/// What a frozen game hands to the process that continues it.
#[derive(Debug, Default)]
pub struct Frozen {
    /// Entity ids below this may still be known to clients.
    pub next_entity_id: i32,
    /// Who was online, by entity id.
    pub players: std::collections::BTreeMap<i32, FrozenPlayer>,
}

/// Server-wide switches the game controls but other tasks act on.
pub struct Control {
    /// Set by /stop: main shuts the server down.
    pub stop: tokio::sync::Notify,
    /// Cleared by /save-off: the background autosave skips chunks.
    pub no_autosave: std::sync::atomic::AtomicBool,
    /// The autosave waits a moment for the game to bring the world's copy of the containers up to
    /// date.
    pub about_to_save: std::sync::atomic::AtomicBool,
    /// The game saved players and mobs just now, and it is the chunks' turn.
    pub save_chunks: tokio::sync::Notify,
    /// The autosave found hardly any room on the disk: operators are to be told.
    pub low_disk: std::sync::atomic::AtomicBool,
    /// When the game task began the step it is running (`now_millis`), 0 while it waits for
    /// the next tick or packet: what the watchdog (max_tick_time) looks at.
    pub busy_since: std::sync::atomic::AtomicU64,
    /// The length of a game tick in milliseconds (`/tick rate`), for the watchdog's report.
    pub tick_millis: std::sync::atomic::AtomicU32,
    /// How much of the time between ticks the last ones took, in percent. 0 while the game sleeps.
    pub load: std::sync::atomic::AtomicU32,
    /// Server list settings the connections read and the management server changes.
    pub motd: parking_lot::RwLock<Arc<str>>,
    /// What a plugin has the server list say in place of these settings.
    pub listing: parking_lot::RwLock<Option<Arc<Listing>>>,
    pub max_players: std::sync::atomic::AtomicI32,
    /// The game mode of newcomers, which Bedrock's lists show.
    pub gamemode: std::sync::atomic::AtomicU8,
    pub enable_status: std::sync::atomic::AtomicBool,
    pub hide_online_players: std::sync::atomic::AtomicBool,
    pub accepts_transfers: std::sync::atomic::AtomicBool,
    /// Whose Java and Bedrock accounts are one player.
    pub links: links::Links,
    /// There are plugins,
    pub plugins: std::sync::atomic::AtomicBool,
    /// and they have something in the server's menu.
    pub menu: std::sync::atomic::AtomicBool,
    /// The management server's notifications, once it runs.
    pub notify: std::sync::OnceLock<crate::management::Notifier>,
}

impl Default for Control {
    fn default() -> Self {
        Control {
            stop: Default::default(),
            no_autosave: Default::default(),
            about_to_save: Default::default(),
            save_chunks: Default::default(),
            low_disk: Default::default(),
            busy_since: Default::default(),
            tick_millis: Default::default(),
            load: Default::default(),
            motd: parking_lot::RwLock::new(Arc::from("A Minecraft Server")),
            listing: Default::default(),
            max_players: std::sync::atomic::AtomicI32::new(20),
            gamemode: Default::default(),
            enable_status: std::sync::atomic::AtomicBool::new(true),
            hide_online_players: Default::default(),
            accepts_transfers: Default::default(),
            links: Default::default(),
            plugins: Default::default(),
            menu: Default::default(),
            notify: Default::default(),
        }
    }
}

impl Control {
    /// Whether one of the switches that other threads set for the game (`journal::flag`) is set,
    /// which it is not any more then.
    pub fn was_set(&self, which: u8) -> bool {
        match crate::journal::here() {
            Some(j) => j.take_flag(which),
            None => self.take_switches(which) != 0,
        }
    }

    /// Of these switches those that are set: they are not any more.
    pub fn take_switches(&self, of: u8) -> u8 {
        use crate::journal::flag::{ABOUT_TO_SAVE, LOW_DISK};
        let all = [(&self.about_to_save, ABOUT_TO_SAVE), (&self.low_disk, LOW_DISK)];
        all.into_iter().filter(|(_, f)| of & f != 0).map(|(b, f)| if b.swap(false, Ordering::AcqRel) { f } else { 0 }).sum()
    }
}

/// What a plugin has the server list say (`words::listing` checks it); what is none or empty
/// is as the owner set it.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Listing {
    pub motd: Option<Arc<str>>,
    pub online: Option<u32>,
    pub max_players: Option<u32>,
    pub hover: Vec<Arc<str>>,
    /// A PNG in base64.
    pub icon: Option<String>,
}

/// The server's entry in the players' lists.
pub struct ListEntry {
    pub motd: Arc<str>,
    pub online: usize,
    pub max_players: usize,
    /// What a plugin has it say, for the rest of it.
    pub own: Option<Arc<Listing>>,
}

impl ListEntry {
    /// The text as Bedrock lists it: the server's name, and a second line if there is one.
    pub fn lines(&self) -> (std::borrow::Cow<'_, str>, Option<std::borrow::Cow<'_, str>>) {
        let mut l = self.motd.lines().map(crate::text::for_bedrock);
        (l.next().unwrap_or_default(), l.next())
    }
}

impl Control {
    /// Before an autosave: the game writes what machines and chests hold to the world at the end
    /// of its tick. (It does not run while nobody is there, and has nothing to write then.)
    pub fn await_containers(&self) {
        use std::sync::atomic::Ordering;
        self.about_to_save.store(true, Ordering::Release);
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            if !self.about_to_save.load(Ordering::Acquire) {
                return;
            }
        }
        self.about_to_save.store(false, Ordering::Release);
    }

    /// Milliseconds since the server started, never 0.
    pub fn now_millis() -> u64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
    }
    /// The game task starts a step (a tick, a packet).
    pub fn begin(&self) {
        self.busy_since.store(Self::now_millis(), std::sync::atomic::Ordering::Relaxed);
    }
    /// The step is done.
    pub fn end(&self) {
        self.busy_since.store(0, std::sync::atomic::Ordering::Relaxed);
    }
    /// Notifications to management connections (nothing happens without a management server).
    pub fn notify(&self) -> &crate::management::Notifier {
        self.notify.get().unwrap_or(&crate::management::Notifier::OFF)
    }
    /// Take the server list settings from flint.toml.
    pub fn set_listing(&self, cfg: &crate::config::Config) {
        use std::sync::atomic::Ordering::Relaxed;
        *self.motd.write() = Arc::from(cfg.motd.as_str());
        self.max_players.store(cfg.max_players.min(i32::MAX as usize) as i32, Relaxed);
        self.gamemode.store(cfg.gamemode_id(), Relaxed);
        self.enable_status.store(cfg.enable_status, Relaxed);
        self.hide_online_players.store(cfg.hide_online_players, Relaxed);
        self.accepts_transfers.store(cfg.accepts_transfers, Relaxed);
    }
    pub fn motd(&self) -> Arc<str> {
        self.motd.read().clone()
    }
    pub fn max_players(&self) -> i32 {
        self.max_players.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// The server's entry in the players' lists: the settings, and in their place what a
    /// plugin has the list say.
    pub fn list_entry(&self, online: usize) -> ListEntry {
        let own = self.listing.read().clone();
        let said = |f: fn(&Listing) -> Option<u32>| own.as_ref().and_then(|l| f(l)).map(|n| n as usize);
        ListEntry {
            motd: own.as_ref().and_then(|l| l.motd.clone()).unwrap_or_else(|| self.motd()),
            online: said(|l| l.online).unwrap_or(online),
            max_players: said(|l| l.max_players).unwrap_or(self.max_players().max(0) as usize),
            own,
        }
    }
}

#[derive(Clone)]
pub struct GameHandle {
    tx: post::Tx<ToGame>,
    /// The overworld.
    pub world: Arc<crate::world::World>,
    /// Every dimension (the Nether and End open when first needed).
    pub worlds: Arc<crate::world::Worlds>,
    pub online: Arc<AtomicUsize>,
    pub control: Arc<Control>,
    /// Who is online, for the server list's player sample.
    pub listing: Arc<parking_lot::Mutex<Vec<Listed>>>,
    /// The game is on another machine, and this is a door to it (`link::door`).
    door: Option<Arc<crate::link::door::Desk>>,
    /// The ways to the other games of this world, if it runs on several machines.
    pub machines: Arc<crate::link::machines::Machines>,
}

/// An online player as the server list shows them.
pub struct Listed {
    pub id: i32,
    pub uuid: Uuid,
    pub name: Arc<str>,
    /// The player's "Allow Server Listings" option (vanilla `allowsListing`).
    pub allows: bool,
}

impl GameHandle {
    /// For the connections of a door: what they say goes into `tx`.
    pub fn at_door(tx: post::Tx<ToGame>, worlds: Arc<crate::world::Worlds>, desk: Arc<crate::link::door::Desk>, machines: Arc<crate::link::machines::Machines>) -> GameHandle {
        GameHandle { tx, world: worlds.overworld.clone(), worlds, online: Default::default(), control: Default::default(), listing: Default::default(), door: Some(desk), machines }
    }

    /// At a door: what it has beside.
    pub fn desk(&self) -> Option<&Arc<crate::link::door::Desk>> {
        self.door.as_ref()
    }

    #[inline]
    pub fn send(&self, m: ToGame) {
        if let ToGame::Leave { id } = &m {
            self.listing.lock().retain(|l| l.id != *id);
        }
        if self.door.as_ref().is_some_and(|d| d.is_shut()) {
            return;
        }
        // (From a door it has some way to go.)
        let waits = m.waits() && self.door.is_none();
        let _ = self.tx.send(m);
        if !waits {
            self.tx.ring();
        }
    }
    /// A player's "Allow Server Listings" option changed.
    pub fn set_listing(&self, id: i32, allows: bool) {
        if let Some(d) = &self.door {
            d.listed(id, allows);
        }
        if let Some(l) = self.listing.lock().iter_mut().find(|l| l.id == id) {
            l.allows = allows;
        }
    }
    /// Vanilla `MinecraftServer.buildPlayerStatus` sample: up to 12 players from a random
    /// place in the list, shuffled; players who don't allow listings show as "Anonymous Player".
    pub fn player_sample(&self) -> Vec<(Uuid, Arc<str>)> {
        let list = self.listing.lock();
        let n = list.len().min(12);
        let offset = fastrand::usize(0..=list.len() - n);
        let mut sample: Vec<(Uuid, Arc<str>)> = list[offset..offset + n]
            .iter()
            .map(|l| if l.allows { (l.uuid, l.name.clone()) } else { (Uuid::nil(), Arc::from("Anonymous Player")) })
            .collect();
        fastrand::shuffle(&mut sample);
        sample
    }
    /// Everyone online, in join order (the query protocol's player list).
    pub fn player_names(&self) -> Vec<String> {
        self.listing.lock().iter().map(|l| l.name.to_string()).collect()
    }
    pub fn online(&self) -> usize {
        self.online.load(Ordering::Relaxed)
    }
    /// What the players' server lists are told.
    pub fn list_entry(&self) -> ListEntry {
        self.control.list_entry(self.online())
    }
    #[allow(clippy::too_many_arguments)]
    pub async fn join(&self, uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, ip: Option<std::net::IpAddr>, tx: EventTx) -> Result<JoinInfo, Text> {
        self.join_as(uuid, name, edition, properties, bedrock, None, ip, None, tx).await
    }

    /// `join`, or with `resume` the return of a player whose connection a live update kept.
    #[allow(clippy::too_many_arguments)]
    /// `skin`: the player's skin for Bedrock viewers when it is not `bedrock`'s (a Java
    /// player's, converted).
    #[allow(clippy::too_many_arguments)]
    pub async fn join_as(&self, uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, skin: Option<SkinData>, ip: Option<std::net::IpAddr>, resume: Option<Resume>, tx: EventTx) -> Result<JoinInfo, Text> {
        let (mut at, mut resume) = (None::<GameHandle>, resume);
        let till = std::time::Instant::now() + crate::link::program::HOLDS;
        // (Land may go on to yet another machine meanwhile.)
        let mut moves = 0;
        while moves < 8 {
            let game = at.as_ref().unwrap_or(self);
            let joined = game.join_here(uuid, name.clone(), edition, properties.clone(), bedrock.clone(), skin.clone(), ip, resume.clone(), tx.clone()).await;
            match joined {
                Ok(info) => {
                    if let Some(since) = resume.and_then(|r| crate::upgrade::stood(r.id)) {
                        log::info!("{name} goes on at another machine after {} ms", since.elapsed().as_millis());
                    }
                    return Ok(JoinInfo { game: at, ..info });
                }
                Err(Refusal::Because(why)) => return Err(why),
                // That machine has died just now. Who is in the game waits until the world goes on somewhere.
                Err(Refusal::Gone) => {
                    if resume.is_none() || at.is_none() && self.door.is_none() || std::time::Instant::now() >= till {
                        break;
                    }
                    at = None;
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                Err(Refusal::Elsewhere(m)) => {
                    moves += 1;
                    let Some(next) = self.machines.game(m).await else { break };
                    at = Some(next);
                    // (What their client said before was for where they were.)
                    if let Some(r) = &mut resume {
                        r.mail.clear();
                    }
                }
            }
        }
        Err(Text::key("multiplayer.disconnect.server_shutdown"))
    }

    /// The same at this game, and no other.
    #[allow(clippy::too_many_arguments)]
    pub async fn join_here(&self, uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, skin: Option<SkinData>, ip: Option<std::net::IpAddr>, resume: Option<Resume>, tx: EventTx) -> Result<JoinInfo, Refusal> {
        crate::memory::enough();
        // Read the save file off the game thread.
        let path = player::data_path(&self.world.dir, &uuid);
        // (A door leaves that to the machine.)
        let saved = if self.door.is_some() { None } else { tokio::task::spawn_blocking(move || player::read_file(&path)).await.ok().flatten() };
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Join { uuid, name: name.clone(), edition, properties, bedrock, skin, ip, saved, resume, tx, reply });
        let joined = rx.await.map_err(|_| Refusal::Gone)?;
        if let Ok(info) = &joined
            && self.door.is_none()
        {
            // Java clients tell their listing option during configuration (the front end sets it
            // after joining); Bedrock has none.
            self.listing.lock().push(Listed { id: info.id, uuid, name, allows: edition == Edition::Bedrock });
        }
        joined
    }
    /// Why somebody who logged in may not come in (None: they may).
    pub async fn admit(&self, uuid: Uuid, name: Arc<str>, ip: std::net::IpAddr) -> std::io::Result<Option<Text>> {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Admit { uuid, name, ip, reply });
        rx.await.map_err(|_| std::io::ErrorKind::ConnectionAborted.into())
    }
    /// Start a live update: save everything and stand still (see `ToGame::Freeze`).
    pub async fn freeze(&self) -> Option<Frozen> {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Freeze { reply });
        let frozen = rx.await.ok()?;
        self.listing.lock().clear();
        Some(frozen)
    }
    pub fn thaw(&self) {
        self.send(ToGame::Thaw);
    }
    pub async fn discard(&self) {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Discard { reply });
        let _ = rx.await;
    }
    /// Run a console or RCON command; returns its output.
    pub async fn server_command(&self, line: String, rcon: bool) -> Vec<String> {
        self.begin_command(line, rcon).await.unwrap_or_default()
    }
    /// The same without waiting: it is on its way to the game when this returns, behind all
    /// that were given before it.
    pub fn begin_command(&self, line: String, rcon: bool) -> oneshot::Receiver<Vec<String>> {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::ServerCommand { line, rcon, reply });
        rx
    }
    /// How a line typed on the console can go on (`ToGame::Complete`). Waits for the game, but not
    /// for one that is stuck.
    pub fn complete(&self, line: String) -> Option<(usize, Vec<String>)> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.send(ToGame::Complete { line, reply });
        answer.recv_timeout(std::time::Duration::from_secs(1)).ok()
    }
    /// Run a management server method on the game thread.
    pub async fn management(&self, method: &'static str, param: Option<serde_json::Value>, conn: u32) -> crate::management::RpcResult {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Management { method, param, conn, reply });
        rx.await.unwrap_or(Err(crate::management::RpcError::Internal(Some("The server is shutting down".into()))))
    }
    /// Stop the game thread and save everything (on shutdown).
    pub async fn stop(&self) {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Stop { reply });
        let _ = rx.await;
    }
}

pub fn spawn(worlds: Arc<crate::world::Worlds>, settings: Settings) -> GameHandle {
    let world = worlds.overworld.clone();
    let (tx, rx) = post::post();
    if let Some(f) = &settings.text_filter {
        let tx = tx.clone();
        f.answers_to(move |ticket, masks| {
            let _ = tx.send(ToGame::Filtered { ticket, masks });
            tx.ring();
        });
    }
    let online = Arc::new(AtomicUsize::new(0));
    let control = Arc::new(Control::default());
    // (Before anybody can join.)
    control.links.load(&sim::admin_dir(&world.dir), settings.cmd.cross_save);
    let handle = GameHandle { tx, world: world.clone(), worlds: worlds.clone(), online: online.clone(), control: control.clone(), listing: Default::default(), door: None, machines: Default::default() };
    // The game runs on its own thread rather than as a tokio task: plugins may block on
    // tokio there (WASI does, for files and output), which a runtime worker may not.
    let rt = tokio::runtime::Handle::current();
    // (Plugins that ask each other for something run one inside the other, each with a stack of
    // its own within this thread's.)
    std::thread::Builder::new()
        .name("flint-game".into())
        .stack_size(8 << 20)
        .spawn(move || {
            let _ctx = rt.enter();
            block_on(sim::run(rx, worlds, online, settings, control));
        })
        .expect("cannot start the game thread");
    handle
}

/// Run a future to completion on the calling thread, parking it while the future waits
/// (tokio's timers and channels wake it).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        crate::memory::rest();
        std::thread::park();
    }
}
