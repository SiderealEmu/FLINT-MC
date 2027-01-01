//! Events only commands cause, sent to players as `Event::Cmd`. Each connection turns them
//! into its edition's packets.

use crate::nbt::Tag;
use std::sync::Arc;
use crate::text::Text;
use crate::world::border::Edges;
use uuid::Uuid;

/// Title screen parts (`/title`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum TitleKind {
    Title,
    Subtitle,
    ActionBar,
}

#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum CmdEvent {
    /// Show a title, subtitle or action bar text.
    Title { kind: TitleKind, text: Text },
    /// Title fade in, stay and fade out, in ticks.
    TitleTimes { fade_in: i32, stay: i32, fade_out: i32 },
    /// Clear the title (`reset`: and the times).
    ClearTitle { reset: bool },
    /// A sound by its Java id (`minecraft:entity.pig.ambient`) in a sound category
    /// (Java `SoundSource` order: master, music, record, weather, block, hostile, neutral,
    /// player, ambient, voice, ui). `range`: it carries just so far, however loud it is.
    Sound { id: String, range: Option<f32>, category: u8, pos: [f64; 3], volume: f32, pitch: f32, seed: i64 },
    /// The same from an entity, which it goes along with on Java.
    SoundFrom { entity: i32, id: String, range: Option<f32>, category: u8, pos: [f64; 3], volume: f32, pitch: f32, seed: i64 },
    /// Stop sounds: all, or of one category, or one sound.
    StopSound { category: Option<u8>, id: Option<String> },
    /// A player's game mode changed (tab list, spectator look).
    PlayerGameMode { id: i32, uuid: Uuid, gamemode: u8 },
    /// Send the player to another server (`/transfer`).
    Transfer { host: String, port: i32 },
    /// A game rule changed (clients act on a few: immediate respawn, reduced debug info...).
    GameRule { rule: String, value: i32 },
    /// The world's difficulty changed (0 peaceful .. 3 hard).
    Difficulty { difficulty: u8, locked: bool },
    /// The game mode of newcomers is another now (Bedrock's settings screen shows it).
    DefaultGameMode(u8),
    /// A player became an operator (level 2 and up) or is none any more.
    Rank { id: i32, op: bool },
    /// What a command does that only Bedrock has (commands/bedrock_own.rs).
    ForBedrock(ForBedrock),
    /// The disk with the world is nearly full (for operators).
    LowDiskSpace,
    /// Every game rule and its value, for the world options of an operator who asked.
    RuleValues(#[serde(deserialize_with = "crate::replay::codec::rule_values")] Vec<(crate::replay::pack::Known, String)>),
    /// An entity's or block entity's data for an operator's question number `query`.
    QueriedData { query: i32, data: Option<crate::nbt::Compound> },
    /// The player's spawn point was blocked when they respawned (vanilla game event 0).
    NoRespawnBlock,
    /// Chunks whose biomes changed (`/fillbiome`), with their biomes in Java's encoding.
    ChunkBiomes(Vec<(crate::world::ChunkPos, Vec<u8>)>),
    /// Look through this entity (the player's own id: their own eyes again).
    Camera(i32),
    /// `/test pos`: highlight a block (its absolute and test-relative positions).
    TestHighlight { abs: [i32; 3], rel: [i32; 3] },
    /// What the test instance block screen shows about its test (`test_instance_block_status`):
    /// the test's description and, when asked, its structure's size.
    TestInstanceStatus { status: Text, size: Option<[i32; 3]> },
    /// A command block's saved data for the player who clicked it (vanilla
    /// `openCommandBlock`): Java fills its editor from it, Bedrock is shown the editor.
    CommandBlock { pos: [i32; 3], state: u16, data: std::sync::Arc<crate::nbt::Compound> },
    /// A game master clicked a structure block or jigsaw. Java clients open the editor
    /// from their own copy of the block's data; Bedrock is shown its structure block screen.
    StructureEditor { pos: [i32; 3], jigsaw: bool },
    /// What a structure block's box holds, for a Bedrock client that exports it to a file:
    /// the structure and its lowest corner in the world. None: it may not, or there is no
    /// box.
    StructureExport { name: String, made: Option<(std::sync::Arc<crate::world::worldgen::structure::template::Template>, [i32; 3])> },
    /// A tick's locator bar changes (`waypoint`): the ones of `batch` meant for this player,
    /// in order.
    Waypoints { batch: std::sync::Arc<WaypointBatch>, picks: Vec<u32> },
    /// `/dialog show`: a dialog to open (`show_dialog`).
    ShowDialog(Dialog),
    /// `/dialog clear`: close the open dialog.
    ClearDialog,
    /// The player's post-processing shaders (`post_effects`, sent whole).
    PostEffects(Vec<String>),
    /// `/swing`: an entity swings an arm (hand 0 main, 1 off; `SwingAnimationType` id;
    /// duration in ticks), shown to the entity itself too.
    SwingArm { id: i32, hand: u8, kind: u8, duration: i32 },
    /// Advancements to add (tree indices) or remove, progress of visible ones (the time
    /// each criterion was obtained, in ms), and whether the client shows toasts (`update_advancements`).
    Advancements {
        reset: bool,
        #[serde(with = "crate::link::wire::once")]
        tree: Arc<crate::game::advancement::Tree>,
        added: Vec<usize>,
        removed: Vec<Arc<str>>,
        progress: Vec<(usize, Vec<Option<i64>>)>,
        show: bool,
    },
    /// Open this tab of the advancement screen (`select_advancements_tab`).
    AdvancementTab(Option<Arc<str>>),
    /// A spectator follows their camera: the server moved them here (no teleport).
    ViewPos(super::Pos),
    /// The server's tick rate and whether the game is frozen (`/tick`).
    TickingState { rate: f32, frozen: bool },
    /// Ticks a frozen game still steps forward.
    TickingStep(i32),
    /// Particles (`/particle`): `count` 0 is one particle moving along `delta` × `speed`,
    /// else `count` particles spread by `delta` (Java works them out itself).
    Particle { particle: crate::game::particle::Particle, force: bool, pos: [f64; 3], delta: [f32; 3], speed: f32, count: i32 },
    /// The same with a plugin's own particle.
    Burst(crate::plugin::sparks::Burst),
    /// Particles with a speed of their own along each axis; `random` is vanilla's
    /// `RandomizationType`. A single one is around entities in powder snow and bubble columns:
    /// Bedrock's clients draw those by themselves.
    Drifting { particle: crate::game::particle::Particle, pos: [f64; 3], spread: [f32; 3], speed: [f32; 3], random: u8, count: i32 },
    /// The world spawn moved (compass target, respawn point).
    WorldSpawn(crate::world::SpawnPoint),
    /// Where this player's compass points instead (a plugin's word), or there again.
    Compass(Option<crate::world::SpawnPoint>),
    /// A scoreboard objective: method 0 add, 1 remove, 2 update. `format` is the number
    /// format in its saved form (`{type:"minecraft:fixed",value:...}`).
    Objective { name: String, method: u8, display: Text, hearts: bool, format: Option<Tag> },
    /// Show an objective in a display slot (`list`, `sidebar`...; index into vanilla's
    /// `DisplaySlot` order); an empty name clears the slot.
    DisplayObjective { slot: u8, name: String },
    /// A holder's score in a shown objective.
    Score { holder: String, objective: String, value: i32, display: Option<Text>, format: Option<Tag> },
    /// Remove a holder's score in one objective, or (None) in all.
    ResetScore { holder: String, objective: Option<String> },
    /// A team: method 0 add, 1 remove, 2 update info, 3 add members, 4 remove members.
    Team { name: String, method: u8, info: Option<TeamInfo>, members: Vec<String> },
    /// A boss bar change for this player.
    BossBar { uuid: Uuid, op: BossOp },
    /// All the pictures plugins show this player now (Java's ride on a boss bar:
    /// `plugin::pictures`).
    Pictures(#[serde(with = "crate::replay::codec::pictures")] Vec<crate::plugin::ScreenPicture>),
    /// The picture over the whole screen, or none.
    FullPicture(#[serde(with = "crate::replay::codec::full_picture")] Option<Arc<crate::plugin::FullPicture>>),
    /// A plugin has the player's camera (`game::scene`).
    Scene(super::scene::Told),
    /// A colour comes over a Bedrock player's screen and goes (Java's is a boss bar's title). One
    /// that takes no time at all clears the screen.
    Fade(super::scene::Fade),
    Border(BorderOp),
}

/// Boss bar packet operations. Colours: pink, blue, red, green, yellow, purple, white;
/// styles: progress, notched 6/10/12/20; flags: 1 darken sky, 2 boss music, 4 fog.
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum BossOp {
    Add { name: Text, progress: f32, color: u8, style: u8, flags: u8 },
    Remove,
    Progress(f32),
    Name(Text),
    Style { color: u8, style: u8 },
    Flags(u8),
}

/// What clients know about a team.
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct TeamInfo {
    pub display: Text,
    /// 1: friendly fire, 2: see invisible teammates.
    pub flags: u8,
    /// always 0, never 1, hideForOtherTeams 2, hideForOwnTeam 3.
    pub nametag: u8,
    /// always 0, never 1, pushOtherTeams 2, pushOwnTeam 3.
    pub collision: u8,
    /// Team colour 0..15, 16 = none.
    pub color: u8,
    pub prefix: Text,
    pub suffix: Text,
}

/// World border changes (Bedrock clients have no world border: the connection makes one,
/// bedrock/conn/border.rs).
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum BorderOp {
    /// `own`: the edges, where this is a border the player has for themself.
    Init { center: [f64; 2], old: f64, new: f64, lerp: i64, max: i32, warning_blocks: i32, warning_time: i32, own: Option<Edges> },
    /// The edges of a player's own border while it moves (Java clients move it themselves).
    Own(Edges),
    Center([f64; 2]),
    Size(f64),
    Lerp { old: f64, new: f64, ticks: i64 },
    WarningTime(i32),
    WarningBlocks(i32),
}

/// A dialog to show: a registered one (index in the `minecraft:dialog` registry the client
/// received) or an inline definition.
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Dialog {
    Registered(i32),
    Inline(crate::nbt::Tag),
}

/// A tick's locator bar messages for everyone, each different one once.
#[derive(Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WaypointBatch {
    pub msgs: Vec<WaypointMsg>,
    /// The Java packets, encoded by the first connection that needs them.
    #[serde(skip)]
    pub wire: std::sync::OnceLock<super::Wire>,
}

/// One locator bar change: op 0 track, 1 untrack, 2 update; the icon and where it is (None
/// when untracking).
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WaypointMsg {
    pub op: u8,
    pub uuid: uuid::Uuid,
    pub body: Option<(std::sync::Arc<WaypointIcon>, WaypointKind)>,
}

/// `Waypoint.Icon` as sent: a style id and an optional RGB colour.
#[derive(Debug, Clone, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WaypointIcon {
    pub style: String,
    pub color: Option<i32>,
}

/// Where a tracked waypoint is: an exact block, a chunk, or a direction (radians).
#[derive(Debug, Clone, Copy, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum WaypointKind {
    Block([i32; 3]),
    Chunk(i32, i32),
    Azimuth(f32),
}

/// What the commands that only Bedrock has do to its clients.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ForBedrock {
    /// `/camerashake`; `turning`: it turns the camera rather than moving it.
    Shake { stop: bool, intensity: f32, seconds: f32, turning: bool },
    Camera(CameraWord),
    /// All that `/fog` laid over the player's fog, the lowest first.
    Fogs(Vec<String>),
    /// Parts of the screen, by number, are hidden or shown again.
    Hud { parts: Vec<u8>, shown: bool },
    /// All that the player's keys can't do now, a bit for each.
    Locks(u32),
    /// `/controlscheme`: how the keys move the player, by number.
    Scheme(u8),
    /// An effect's picture fills the screen for a moment (Bedrock's number of the effect).
    OnScreen(i32),
    /// `/aimassist clear`: how it is without one.
    NoAimAssist,
    /// `/music`: a level event and its body.
    Music { event: i32, body: Arc<[u8]> },
    /// `/playanimation`: entities play an animation, then go on to `next`.
    Animation { ids: Vec<i32>, name: String, next: String, until: String, controller: String, blend: f32 },
    /// A raw text, over the screen or (None) in the chat.
    Raw { kind: Option<TitleKind>, json: String },
}

/// `/camera`: numbers of presets and eases are the client's.
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum CameraWord {
    Clear,
    /// It goes along with an entity (None: no longer).
    Tie(Option<i32>),
    /// It looks at an entity, so far from its middle (None: no longer).
    Target(Option<(i32, Option<[f32; 3]>)>),
    /// Seconds to fade in, stay and fade out; the colour.
    Fade { times: Option<[f32; 3]>, color: Option<[u8; 3]> },
    /// The angle of view (None: as usual again).
    Angle { degrees: Option<f32>, seconds: f32, ease: u8 },
    /// `rot`: pitch and yaw.
    Set { preset: u8, ease: Option<(u8, f32)>, pos: Option<[f64; 3]>, rot: Option<[f32; 2]>, facing: Option<[f64; 3]>, view: Option<[f32; 2]>, entity: Option<[f32; 3]>, default: bool },
}
