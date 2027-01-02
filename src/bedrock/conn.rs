//! One Bedrock connection: network settings → login → resource packs → start game → play.

use super::blocks::{liquid, put_prompt, put_synced, put_update};
use super::display::Form;
use super::packets::*;
use super::link::{self, Datagram, Link, Listed, Piece};
use super::raknet::ID_GAME;
use super::recipes::Unlock;
use super::skin::SkinData;
use crate::config::Config;
use crate::data;
use crate::game::player::PlayedOn;
use crate::game::{BedrockProfile, Crossing, Dig, Edition, EntitySnapshot, Event, GameHandle, ItemStack, PlayerSnapshot, Pos, ToGame};
use crate::net::pace::Pace;
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use crate::net::deflate::{Deflater, FINAL_BLOCK, Stream, inflate, press, raw_splice, stored_block};
use crate::net::pieces::Pieces;
use crate::net::proxy::Origin;
use crate::looks::SwordPlace;
use crate::plugin::Controls;
use crate::plugin::content::{self, BedrockPack};
use crate::plugin::pictures::bedrock as pictures;
use crate::text::Text;
use crate::world::ChunkPos;
use crate::world::dim::Dim;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use uuid::Uuid;

mod ahead;
mod blockfx;
mod border;
mod bundle;
mod churn;
pub(in crate::bedrock) mod cmd;
mod cmdlist;
mod come_back;
mod cracks;
mod decor;
mod drawings;
mod glides;
mod heads;
mod keep;
mod locator;
mod mirrors;
mod mob_list;
mod on_body;
mod own_body;
mod own_commands;
mod plugin_menu;
mod resume;
mod scene;
mod split;
mod steps;
mod survival;
mod trade;
mod tune;
use tune::Asked;
mod unveil;
pub use decor::frame_block;
pub(crate) use decor::motive as painting_title;
pub use resume::{Parked, resume_relayed};
use survival::{MAX_AIR, TRACKED, meta};

const MAX_DECOMPRESSED: usize = 8 * 1024 * 1024;

/// How a player plays (`InputMode`).
const INPUT_MODE_TOUCH: u32 = 2;
const INPUT_MODE_GAMEPAD: u32 = 3;
/// The size of the pieces a resource pack is sent in (the client asks for them one by one).
const PACK_CHUNK: usize = 128 * 1024;
/// So much of the packs is on its way at once, and so many pieces may be asked for ahead.
const PIECES_AHEAD: usize = 1 << 20;
const MAX_PIECES: usize = 8192;
/// Datagrams read before the rest gets its turn.
const DATAGRAMS: usize = 256;
/// Remarks of a client that go into the log.
const MAX_REMARKS: u8 = 10;
/// Chunks per spliced batch: keeps a batch comfortably under the client's limits.
const CHUNKS_PER_BATCH: usize = 32;
/// The most chunks as seen from afar a player has asked for at a time. Players take turns that
/// way, and one who moves on leaves little behind that nobody needs any more.
const FAR_ASKED: usize = 1024;
/// PlayerList data (skins) per batch before it is flushed.
const SKIN_BYTES_PER_BATCH: usize = 512 * 1024;
/// Eye height: Bedrock positions players by their eyes. Mojang's server adds 1.62001, not
/// 1.62: with 1.62 a teleported player lands a hair inside the ground.
const EYE: f64 = 1.62001;
/// The same of a player who lies in a bed.
const EYE_ABED: f64 = 0.2;

/// How many ticks something that fell stays after its block has come (BDS 1.26.71).
const SETTLES: u8 = 3;
/// When the animations of a fox that holds a display are played a second time.
const REPLAY: Duration = Duration::from_millis(1000);
/// So often they are played to it again, as long as it has the entity. Without them a block is tiny
/// and beside its place, and an Xbox (1.26.71) showed whole ships like that that had come into view
/// far away, many blocks at once. (Why it missed them there is a guess: too far away to be drawn yet.)
const REPLAY_ALL: Duration = Duration::from_secs(5);
/// For how many entities at a time.
const REPLAY_AT_ONCE: usize = 100;
/// What is so near (in blocks) is surely drawn (`held::Told::is_due`).
const BESIDE: f64 = 32.0;
/// Emotes that come faster than this are left out: everybody near is sent each.
const EMOTE_EVERY: Duration = Duration::from_millis(500);
/// A batch that others' compressed parts go into has its own packets as they are up to this size.
const STORED_BELOW: usize = 100;
/// The room for packets that a connection keeps from batch to batch.
const BATCH_KEPT: usize = 16 * 1024;

/// The height of the feet for an eye height the client sent. Whoever stands on something
/// reads a hair too low, which would put the feet in the block below: heights that close to
/// a sixteenth of a block (where every shape ends) are that sixteenth.
fn feet_y(eye: f32) -> f64 {
    let y = eye as f64 - EYE;
    let grid = (y * 16.0).round() / 16.0;
    if (y - grid).abs() < 6e-5 { grid } else { y }
}

/// World clock ids, as Mojang's server 1.26.71 sends them (hashes of the names).
const OVERWORLD_CLOCK: u64 = 7194480507151251734;
/// The overworld clock's time markers: id, name, time of day.
const CLOCK_MARKERS: &[(i64, &str, i32)] = &[
    (-4807795260250801598, "minecraft:day", 1000),
    (6827470627776846754, "minecraft:noon", 6000),
    (-1781951082890426794, "minecraft:sunset", 12000),
    (4918950784056990566, "minecraft:night", 13000),
    (-7184653752370368672, "minecraft:midnight", 18000),
    (2625810911898139949, "minecraft:sunrise", 23000),
];

/// The body of the VoxelShapes packet: vanilla's block collision shapes, sent before
/// StartGame as Bedrock Dedicated Server does. Blocks whose shape is missing lose their
/// collision in the game. Built by tools/gen_voxel_shapes.py.
static VOXEL_SHAPES_RAW: &[u8] = include_bytes!("../assets/bedrock_voxel_shapes.bin");
/// StartGame's block definitions: vanilla's data-driven blocks (calcite and snow bricks,
/// wool and concrete slabs and stairs, ...), which the game only knows from the server.
/// Recorded from Bedrock Dedicated Server 1.26.71.1 with `tools/nethernet_bot blocks`.
static BLOCK_DEFINITIONS: &[u8] = include_bytes!("../assets/bedrock_block_definitions.bin");

fn creative_batch(d: &mut Deflater) -> Vec<u8> {
    let mut b = Vec::new();
    b.uvar(CREATIVE_CONTENT);
    b.extend_from_slice(&super::item::creative_content());
    compress_one(d, &b)
}

/// Data shared by all Bedrock connections, built once.
pub struct Shared {
    /// Xbox Live token signing keys (online mode only).
    pub oidc: Option<Arc<super::auth::OidcKeys>>,
    /// Test hook: encrypt in offline mode too (FLINT_TEST_BEDROCK_ENCRYPTION=1).
    encrypt_offline: bool,
    /// Pre-built compressed batches sent to every client during spawn.
    item_registry: Vec<u8>,
    /// The same with the plugins' items called as in other languages than English, once
    /// somebody spoke them.
    item_registries: parking_lot::Mutex<BTreeMap<String, Vec<u8>>>,
    biomes: Vec<u8>,
    /// The creative inventory, with the lines plugins put below items' names (`item_lines::state`).
    creative: parking_lot::Mutex<(u64, Vec<u8>)>,
    ahead: ahead::Ahead,
}

impl Shared {
    pub fn new(cfg: &Config) -> Self {
        let mut biomes = Vec::new();
        biomes.uvar(BIOME_DEFINITION_LIST);
        biomes.extend_from_slice(&super::biomes::body());

        let mut d = Deflater::new(9);
        let oidc = cfg.online_mode.then(|| Arc::new(super::auth::OidcKeys::new(super::VERSION_NAME)));
        let encrypt_offline = std::env::var("FLINT_TEST_BEDROCK_ENCRYPTION").is_ok_and(|v| v == "1");
        // (Everybody gets these too: made now, before somebody waits for them.)
        super::recipes::batch();
        Self {
            oidc,
            encrypt_offline,
            item_registry: item_registry_in(&mut d, "en_us"),
            item_registries: Default::default(),
            biomes: compress_one(&mut d, &biomes),
            creative: parking_lot::Mutex::new((crate::plugin::item_lines::state(), creative_batch(&mut d))),
            ahead: ahead::Ahead::new(cfg.bedrock.quick_join),
        }
    }

    fn creative(&self) -> Vec<u8> {
        let state = crate::plugin::item_lines::state();
        let mut made = self.creative.lock();
        if made.0 != state {
            *made = (state, creative_batch(&mut Deflater::new(9)));
        }
        made.1.clone()
    }

    /// The ItemRegistry batch for a player whose game has this language. (The game takes what
    /// it is told a plugin's item is called, whether or not it has the plugins' pack.)
    fn item_registry_in(&self, language: &str) -> Vec<u8> {
        let named = crate::plugin::content::get().is_some_and(|c| !c.names.is_empty());
        // (Only for languages the game has: a client may say anything.)
        let known = || crate::plugin::languages::BEDROCK.iter().any(|l| crate::vanilla::languages::named(l) == language);
        if language == "en_us" || !named || !known() {
            return self.item_registry.clone();
        }
        let mut made = self.item_registries.lock();
        made.entry(language.to_string()).or_insert_with(|| item_registry_in(&mut Deflater::new(6), language)).clone()
    }
}

/// The ItemRegistry packet as a batch: vanilla's items and the plugins' own, called as in a
/// language.
fn item_registry_in(d: &mut Deflater, language: &str) -> Vec<u8> {
    let items = super::item::registry_body(language);
    let mut packet = Vec::with_capacity(items.len() + 8);
    packet.uvar(ITEM_REGISTRY);
    packet.extend_from_slice(&items);
    compress_one(d, &packet)
}

/// A full 0xFE batch with one packet, compressed.
pub(super) fn compress_one(d: &mut Deflater, packet: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(packet.len() + 5);
    plain.uvar(packet.len() as u32);
    plain.extend_from_slice(packet);
    let mut out = vec![ID_GAME, 0x00];
    d.raw(&plain, &mut out);
    out
}

fn err(m: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m)
}
fn derr(e: DecodeError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.0)
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Stage {
    NetworkSettings,
    Login,
    /// Identity being checked.
    Verifying,
    /// Waiting for ClientToServerHandshake (encryption on).
    Handshake,
    Packs,
    Spawning,
    Playing,
}

/// Runs when a connection is over for good (its routes are taken down), wherever the
/// connection ended up: in its own task, or parked and relayed after a live update.
pub struct Cleanup(Option<Box<dyn FnOnce() + Send>>);

impl Cleanup {
    pub fn new(f: impl FnOnce() + Send + 'static) -> Self {
        Cleanup(Some(Box::new(f)))
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

struct Conn {
    /// The UDP socket datagrams go out on (none when another process holds the transport).
    sock: Option<Arc<UdpSocket>>,
    link: Link,
    cfg: Arc<Config>,
    /// The player asked to swap the two hands and has not been told yet what they hold now.
    hands_swap: bool,
    /// The server's view distance as it is now.
    server_view: i32,
    /// Where a plugin has the compass point, instead of to the world spawn.
    own_compass: Option<crate::world::SpawnPoint>,
    game: GameHandle,
    shared: Arc<Shared>,
    stage: Stage,
    compression: bool,
    /// Encryption (online mode): outgoing and incoming stream ciphers.
    seal: Option<super::auth::BatchCipher>,
    open: Option<super::auth::BatchCipher>,
    pending_login: Option<Vec<u8>>,
    level: u32,
    /// Packets (length-prefixed) waiting for the next batch.
    batch: Vec<u8>,
    /// The batch so far when parts of it came compressed (`splice`): what is in `batch` comes after.
    spliced: Vec<u8>,
    // player
    id: i32,
    /// Who they are in the game, and their name there: their Java account when it is linked
    /// (`game/links.rs`).
    uuid: Uuid,
    name: Arc<str>,
    /// The UUID of the account they signed in with, by which their client knows itself.
    own_id: Uuid,
    gamemode: u8,
    last_death: Option<crate::game::DeathPlace>,
    flight: crate::game::Flight,
    pos: Pos,
    radius: i32,
    sneaking: bool,
    last_emote: Option<std::time::Instant>,
    center: Option<ChunkPos>,
    loaded: FxHashSet<ChunkPos>,
    /// The chunks of `loaded` that were sent as seen from afar (surface chunks, mostly): the
    /// client is told of what is different in the real ones when the player comes near.
    unveil: unveil::Unveil,
    /// What it was told of that its chunks leave out.
    bared: crate::world::buried::Bared,
    /// The land the client keeps from earlier, and what is on its way because of it.
    keep: keep::Keep,
    /// Chunks as they look from afar that were asked for and are not there yet.
    far_asked: FxHashSet<ChunkPos>,
    /// There are more of them to ask for once some of these are there.
    far_more: bool,
    /// The blocks the client is shown in place of the real ones.
    mirages: crate::game::mirage::Mirages,
    /// The blocks told of now are to be drawn at once (`put_prompt`).
    prompt: bool,
    drawings: drawings::Drawings,
    /// Tells the world which chunks are wanted here (the generator drops the rest).
    viewer: crate::world::view::Viewer,
    /// Generated chunks as they become ready (None in superflat worlds).
    chunks_rx: Option<tokio::sync::broadcast::Receiver<ChunkPos>>,
    /// The dimension the player is in, and its world.
    dim: Dim,
    world: Arc<crate::world::World>,
    /// The last dimension change's loading screen id.
    loading_screen: u32,
    joined: bool,
    want_join: bool,
    /// The client has the pack that gives it Java's look (src/looks).
    java_look: bool,
    /// That pack as this client was told of it, and what is in it.
    look_pack: Option<&'static BedrockPack>,
    look_parts: crate::looks::bedrock::Parts,
    /// The client has a pack with Flint's own hand for displays (`hand`).
    own_hand: bool,
    /// And one with whole pieces of moving structures (`hull`); where the player was when the
    /// blocks near them were last looked for.
    own_hull: bool,
    looked_from: Option<[f64; 3]>,
    /// Whether there are any such.
    any_under: bool,
    /// A plugin has the camera (`scene`).
    in_scene: bool,
    /// Its angle of view is not its own (`/camera`, or a plugin brought nearer what it sees).
    other_angle: bool,
    /// The parts of the screen `/hud` hid, a bit for each, and what `/inputpermission` keeps the
    /// player's keys from.
    hidden_hud: u32,
    /// It sits on something that isn't alive: no hearts of a mount on its screen (`seat_hearts`).
    on_seat: bool,
    locks: u32,
    /// The pictures plugins show, which go as titles, and whether it has their pack.
    titles: pictures::Titles,
    /// It took the pictures' pack over this connection.
    pictures_sent: bool,
    /// The same of the pack with what plugins add.
    plugins_sent: bool,
    /// The packs the client still waits for: they go one after the other.
    packs_asked: std::collections::VecDeque<&'static BedrockPack>,
    /// It took the look's pack over this connection.
    look_sent: bool,
    /// Where it shows Java's attack indicator, and whether it is played by touch without a
    /// crosshair (which decides for `SwordPlace::Auto`).
    sword_place: SwordPlace,
    no_crosshair: bool,
    /// A plugin had a picture beside the hotbar, so the indicator stays away from there.
    hotbar_side_taken: bool,
    events: Option<crate::game::EventRx>,
    own_body: own_body::OwnBody,
    helmet_view: own_body::HelmetView,
    /// This player's skin and device, as other Bedrock clients will see them.
    profile: Option<Arc<BedrockProfile>>,
    /// The player's skin as a Java skin while it still has to be signed for Java viewers
    /// (`sign_skin` takes it once the player has joined).
    unsigned_skin: Option<crate::skin::flatten::JavaSkin>,
    /// The task that gets the skin signed; it ends with the connection.
    skin_task: Option<SkinTask>,
    /// When the player last changed skins (a client may not make the server sign skin
    /// after skin).
    skin_changed: Option<Instant>,
    /// Everyone else online. They are in this client's player list from the start and
    /// spawned as entities once the client is in the world (Stage::Playing).
    /// The players this client is shown (a body in its world).
    others: FxHashMap<i32, PlayerSnapshot>,
    /// The other players on its player list, which holds all who are online.
    listed: HashMap<i32, Uuid>,
    /// The client was told that its player wears another skin than its own (a plugin gave it one).
    dressed: bool,
    /// Other players' bodies as this client was last told (survival.rs other_data).
    bodies: FxHashMap<i32, survival::Shown>,
    /// What this client was last told each inventory slot (and the cursor) holds, with the
    /// stack network id it was given.
    inv: Vec<(ItemStack, i32)>,
    /// The slot of the hotbar it holds.
    hotbar: u8,
    next_stack_id: i32,
    /// Slots named by item stack requests the game has not answered yet.
    pending_reqs: HashMap<i32, Vec<survival::Named>>,
    /// The request that took a creative item the client has to be corrected about.
    differing_req: Option<i32>,
    /// The bundles this client holds, which Bedrock fills and empties as containers.
    bundles: bundle::Bundles,
    inv_open: bool,
    /// The open container screen: window id and kind, and the block it belongs to.
    screen: Option<(u8, crate::game::menu::MenuKind)>,
    /// Structure blocks whose screen this client left in its 3D Export mode, which the game
    /// does not know: the client is told so, or its screen would turn back to Save.
    exports: Vec<[i32; 3]>,
    screen_block: [i32; 3],
    /// The client has an unseen villager for a plugin's trade screen (`trade.rs`).
    shopkeeper: bool,
    /// The chest this client was shown so that a plugin's item menu can open on it.
    fake_chest: Option<plugin_menu::FakeChest>,
    /// For the screen that opens next.
    menu_pictures: Option<crate::plugin::menu_pictures::Shown>,
    /// The screen the server closed last, until the client has answered.
    closing: Option<(u8, Instant)>,
    /// The window of the lectern the player reads at.
    lectern: Option<u8>,
    /// The number the client gave its last tick.
    input_tick: u64,
    sent_form: Option<plugin_menu::SentForm>,
    dead: bool,
    /// Item and experience-orb entities spawned on this client.
    entities: FxHashMap<i32, survival::Thing>,
    /// Those far away from a device that gets fewer updates, where they are now, and when it is
    /// told so.
    late: BTreeMap<i32, [f64; 3]>,
    late_due: Option<Instant>,
    /// Where something falling has just come from or become a block, until the block is told:
    /// which one, and whether it landed (`Event::BedrockFalls`).
    falls: FxHashMap<[i32; 3], (i32, bool)>,
    /// What landed goes a little later than its block comes: for how many ticks yet.
    settling: Vec<(i32, u8)>,
    /// Entities that exist while the client is still loading in.
    pending_entities: HashMap<i32, EntitySnapshot>,
    /// Mobs shown on this client, as it sees them.
    mobs: mob_list::Mobs,
    /// The item frames (shown as blocks) and paintings this client has.
    decor: decor::Decors,
    /// The jukeboxes in view that play: where, the song, and the number the client knows its
    /// sound by.
    records: Vec<([i32; 3], u16, u64)>,
    /// The number of the last such sound.
    record_handle: u64,
    /// Mobs shown while the client is still loading in (kept up to date until then).
    pending_mobs: HashMap<i32, crate::game::mob::track::MobSpawn>,
    /// Shoulder parrots shown for each player (this one too), and this player's own (shown
    /// once the client is ready).
    shoulders: HashMap<i32, [Option<crate::game::Shoulder>; 2]>,
    my_shoulders: [Option<crate::game::Shoulder>; 2],
    /// The same of plugins' models on them (`on_body`).
    on_bodies: HashMap<i32, on_body::Shown>,
    my_on_body: Option<Arc<crate::game::on_body::OnBody>>,
    own_models: crate::game::on_body::Own,
    /// Seat links held back a moment (due time, rider actor, SetActorLink body).
    delayed_links: Vec<(Instant, i32, Vec<u8>)>,
    /// Displays whose animations are played again, and when (`flush_replays`).
    replays: Vec<(Instant, i32)>,
    /// All those there are: when the next round of them starts, who is left of this one, and
    /// which one it is.
    replay_round: (Instant, Vec<i32>, u32),
    /// Blocks that moved.
    steps: steps::Steps,
    /// Displays that take their time to where they are to be.
    glides: glides::Glides,
    /// The illusioners in view, and their copies.
    mirrors: HashMap<i32, mirrors::Mirror>,
    /// Those who stand in for heads with a skin of their own.
    heads: heads::Heads,
    /// Other players whose shield just moved: when TransitionBlocking changes, and to what.
    shield_turns: Vec<(Instant, i32, survival::ShieldTurn)>,
    /// Mannequins shown here (Bedrock players see them as players): their uuid and the
    /// profile their skin was last asked for.
    mannequins: HashMap<i32, (Uuid, Arc<crate::nbt::Tag>, u8)>,
    /// Mannequin skins looked up off this task, and the ones held back a moment before they
    /// go out (`mannequin_skin`).
    skins_found: (mpsc::UnboundedSender<FoundSkin>, mpsc::UnboundedReceiver<FoundSkin>),
    delayed_skins: Vec<(Instant, FoundSkin)>,
    /// Who is on this client's locator bar.
    locator: locator::Locator,
    /// Who rides each shown mob according to the server: (passengers, seat offsets).
    rides: HashMap<i32, (Vec<i32>, Vec<[f32; 3]>)>,
    /// The riders this client has seated on each mob (SetActorLink sent).
    linked: HashMap<i32, Vec<i32>>,
    /// All of those riders: their vehicle carries them on this client.
    seated: HashSet<i32>,
    /// What the client was last told of each actor's seat (it keeps it after it got off).
    seats_sent: HashMap<i32, super::mobs::Sent>,
    /// What this player rides and whether it has the first seat (the one that steers).
    vehicle: Option<(i32, bool)>,
    /// The client moves the vehicle it steers itself (its last input said so): the server
    /// then follows the client and does not send it that vehicle's moves.
    predicts_vehicle: bool,
    /// The paddle state and steering keys last sent to the game.
    paddles_sent: (bool, bool),
    steer_sent: Option<u8>,
    /// The keys, stick and "the server moves it" last sent for a mount that is no boat.
    ride_sent: Option<(u8, [f32; 2], bool)>,
    /// How many ticks the jump key has been held on a mount the client moves itself.
    ride_jump: Option<i32>,
    /// The client wants off a plugin's seat: its next input tells whether by the jump key.
    wants_off: bool,
    /// Shown boats with a moving paddle.
    rowing: Vec<i32>,
    /// Whether the client runs the day cycle itself (gamerule dodaylightcycle): only while the
    /// overworld clock runs at rate 1.
    day_cycle: bool,
    /// The game mode of newcomers, which the settings screen calls the default one.
    default_gamemode: u8,
    /// Rain and thunder strengths the client was last told about.
    rain: f32,
    thunder: f32,
    /// Blocks being cracked, by anyone (the client animates them).
    cracking: cracks::Cracks,
    /// The block this player digs.
    digging: cracks::Digging,
    /// The half of a bed, a door or a tall plant that broke last, where its other half is, and when.
    half_broken: Option<([i32; 3], [i32; 3], Instant)>,
    /// A teleport the client has not shown it took yet: where to, and how many inputs came
    /// since (`auth_input` ignores their positions meanwhile).
    tp_wait: Option<(Pos, u8)>,
    look_kept: Option<survival::LookKept>,
    /// The latency questions on their way, oldest first: the anti-cheat's with their stamp
    /// (`Event::Fence`), None for the others.
    pings: std::collections::VecDeque<Asked>,
    /// The client's ticks as the anti-cheat counts them.
    clock: crate::game::guard::ClientClock,
    /// How often the game put the player somewhere (`Event::places`), as told by its events.
    placed: u32,
    /// The last input moved the player.
    stepping: bool,
    /// Absorption, maximum health and movement speed the client was last told about.
    absorption: f32,
    max_health: f32,
    speed: f32,
    /// Its sprint modifier counts in that speed.
    sprint_boost: bool,
    /// By how many levels of Jump Boost their jumps are higher than usual without the effect, and
    /// the effect they have (amplifier, duration, flags, since when).
    jump_more: i32,
    /// The swirls (`Look::bedrock`) the client was last told of around its own body.
    own_swirls: i64,
    /// Whether the client was told last that its own player crawls.
    own_crawl: bool,
    /// How big the client knows its own player to be (the `scale` attribute).
    own_scale: f32,
    /// The client has its player in a bed.
    abed: bool,
    /// Something of the own body changed before the player was in the world: told once it is.
    own_late: bool,
    jump_effect: Option<(u8, i32, u8, std::time::Instant)>,
    /// The player's own breath and look (burning, freezing) as the client last heard them.
    air: i32,
    look: std::sync::Arc<crate::game::effect::Look>,
    /// What commands showed this client: scoreboards, boss bars, a pending kick.
    view: cmd::CmdView,
    /// The language the player reads (`de_de`; None: English), known from the login on.
    reads: Option<Arc<str>>,
    /// The world border as this client was shown it.
    border: border::View,
    /// Device-aware tuning: view distance, chunk pacing, mob update rate (conn/tune.rs).
    tune: tune::Tune,
    churn: churn::Churn,
    /// The client was told to spawn and got the creative and crafting lists.
    spawn_sent: bool,
    /// It was shown the world before it asked, and has not said yet that it is in.
    ahead: bool,
    /// The game has said its first words about the player.
    told: bool,
    /// The recipes wait for the land around the player (`ahead`), since when.
    recipes_due: Option<Instant>,
    /// Which recipes the client has (`recipes::batch`), once it has some.
    recipes_sent: Option<super::recipes::Set>,
    /// The recipes its player knew when it joined, until the client is told of them (`recipe_words`),
    known_recipes: Vec<u16>,
    /// and those learned since that it is not told of yet.
    learned: Vec<u16>,
    /// Live updates: held until the player is in the game (an update waits for logins).
    login: Option<crate::upgrade::LoginGuard>,
    began: Instant,
    /// How much the client says, and what it said that is not read yet.
    pace: Pace,
    inbox: VecDeque<Vec<u8>>,
    /// Pieces of packs it asked for: they are sent as fast as it takes them in.
    pieces: VecDeque<(String, u32)>,
    /// Its remarks that went into the log.
    remarks: u8,
    /// Live updates: once in the game, requests to park arrive here.
    reg: Option<crate::upgrade::Registration>,
    /// The game it is in does not have it any more (`Event::StandStill`).
    stands: bool,
    /// Set when an update takes this connection out of its task.
    park: Option<tokio::sync::oneshot::Sender<crate::upgrade::Parked>>,
    cleanup: Cleanup,
    /// Split screen: which player of the connection this is, and the others sharing it.
    split: split::Split,
    /// Whom the connection is from, and the player's own address where a proxy told it.
    from: Origin,
    address: Option<std::net::IpAddr>,
    /// The address its player joined at, and if they were alone on the connection when it was
    /// last looked whether their game would find back there by itself (come_back.rs).
    came_by: String,
    told_alone: Option<bool>,
}

/// A split-screen sub-client's player before its login: a connection without a transport
/// (its `link` is `Link::Sub`).
fn new_conn(sock: Option<Arc<UdpSocket>>, link: Link, cfg: Arc<Config>, game: GameHandle, shared: Arc<Shared>) -> Conn {
    Conn::new(sock, link, cfg, game, shared, Cleanup(None))
}

pub async fn run(sock: Arc<UdpSocket>, rx: mpsc::Receiver<Datagram>, link: Link, from: Origin, cfg: Arc<Config>, game: GameHandle, shared: Arc<Shared>, login: crate::upgrade::LoginGuard, cleanup: Cleanup) -> io::Result<()> {
    let mut c = Conn::new(Some(sock), link, cfg, game, shared, cleanup);
    c.login = Some(login);
    c.from = from;
    drive(c, rx).await
}

/// Run a connection until it ends, or until a live update takes it out of its task.
async fn drive(mut c: Conn, mut rx: mpsc::Receiver<Datagram>) -> io::Result<()> {
    let r = c.main(&mut rx).await;
    if let Some(reply) = c.park.take() {
        if r.is_ok() && !c.link.closed() {
            let _ = c.flush_net().await;
            match reply.send(crate::upgrade::Parked::Bedrock(Box::new(Parked::new(c, rx)))) {
                Ok(()) => return Ok(()),
                // The update stopped waiting: this connection ends like any other.
                Err(crate::upgrade::Parked::Bedrock(p)) => c = p.into_conn(),
                Err(_) => return Ok(()),
            }
        }
    }
    c.broke_off();
    if c.joined {
        c.game.send(ToGame::Leave { id: c.id });
    }
    c.split_close();
    if !c.link.closed() {
        c.link.disconnect();
        let _ = c.flush_net().await;
    }
    r
}

/// How many batches are kept of a client whose login has to wait.
const WHILE_HELD: usize = 16;

/// How much of the client's allowance (`Pace`) a packet takes.
fn work(id: u32) -> f32 {
    match id {
        PLAYER_AUTH_INPUT => 1.0,
        COMMAND_REQUEST | MODAL_FORM_RESPONSE | SERVER_SETTINGS_REQUEST | PLAYER_SKIN | EMOTE_LIST | SETTINGS_COMMAND => 20.0,
        SUB_CLIENT_LOGIN => 500.0,
        _ => 4.0,
    }
}

/// A mob that still loads in: its spawn is kept current.
fn keep_current(p: &mut crate::game::mob::track::MobSpawn, u: &crate::game::mob::track::MobUpdate) {
    use crate::game::mob::track::MobUpdate;
    match u {
        MobUpdate::Move { to, pos, rot, sync, yaw, pitch, head_yaw, on_ground, .. } => {
            if *pos || *sync {
                p.pos = *to;
            }
            if *rot || *sync {
                p.yaw = *yaw;
                p.pitch = *pitch;
            }
            p.on_ground = *on_ground;
            if *sync {
                p.head_yaw = *head_yaw;
            }
        }
        MobUpdate::Head { head_yaw, .. } => p.head_yaw = *head_yaw,
        MobUpdate::Flight { pos, yaw, pitch, .. } => {
            p.pos = *pos;
            // (A structure's block is shown this far from where it is said to be.)
            if let Some(crate::game::mob::decor::moving::Piece::Block { at, .. }) = p.data.piece {
                p.pos = [pos[0] - at[0] as f64, pos[1] - at[1] as f64, pos[2] - at[2] as f64];
            }
            p.yaw = *yaw;
            p.pitch = *pitch;
        }
        MobUpdate::Piece { pos, .. } => {
            if let Some(crate::game::mob::decor::moving::Piece::Block { at, .. }) = p.data.piece {
                p.pos = [pos[0] - at[0] as f64, pos[1] - at[1] as f64, pos[2] - at[2] as f64];
            }
        }
        MobUpdate::Data { data, health, max_health, .. } => {
            p.data = data.clone();
            p.health = *health;
            p.max_health = *max_health;
        }
        MobUpdate::Air { data, .. } => p.data = data.clone(),
        MobUpdate::Passengers { list, seats, .. } => {
            p.passengers = list.clone();
            p.seats = seats.clone();
        }
        MobUpdate::Equipment { slots, .. } | MobUpdate::OnShape { slots, .. } => {
            for (i, stack) in slots {
                if let Some(e) = p.equipment.get_mut(*i as usize) {
                    *e = stack.clone();
                }
            }
        }
        MobUpdate::Leash { holder, .. } => p.leash = *holder,
        _ => {}
    }
}

/// Whether this is what a client calls the pack (`<uuid>_<version>`).
fn is_pack(asked: &str, p: &BedrockPack) -> bool {
    asked.split('_').next().is_some_and(|u| u.eq_ignore_ascii_case(&p.id.to_string()))
}

/// The stick as the player holds it, whatever the client makes of it: the last thing in an
/// input, after the vehicle it moves, the stick once more and where the camera looks.
fn raw_stick(r: &mut Reader) -> DResult<[f32; 2]> {
    if r.bool()? {
        r.zz64()?;
    }
    r.skip(5 * 4)?;
    Ok([r.f32_le()?, r.f32_le()?])
}

/// The experiment (1.26.70) with which the game lets anything into the off hand, uses it from there
/// and swaps the two hands. Without it Mojang's server refuses all of that, and so does the game.
const OFFHAND_PARITY: &str = "offhand_parity";

/// The experiments that are on, and whether any ever was: none, but for blocks that need one and
/// for `[combat] bedrock_offhand`.
fn put_experiments(b: &mut Vec<u8>, any_offhand: bool) {
    let blocks = super::custom_blocks::needs_experiment().then_some(super::custom_blocks::EXPERIMENT);
    let on = blocks.into_iter().chain(any_offhand.then_some(OFFHAND_PARITY));
    b.u32_le(on.clone().count() as u32);
    for name in on.clone() {
        b.str(name);
        b.bool(true);
    }
    b.bool(on.count() > 0);
}

impl Conn {
    fn new(sock: Option<Arc<UdpSocket>>, link: Link, cfg: Arc<Config>, game: GameHandle, shared: Arc<Shared>, cleanup: Cleanup) -> Conn {
        let level = cfg.compression_level;
        let gamemode = cfg.gamemode_id();
        let radius = cfg.view_distance as i32;
        let chunks_rx = Some(game.world.chunks_ready());
        let world = game.world.clone();
        let tune = tune::Tune::new(&cfg, link.peer().ip(), matches!(link, Link::RakNet(_)));
        let sword_place = cfg.looks.read(&cfg.combat).map_or(SwordPlace::Auto, |l| l.1);
        Conn {
            sock,
            link,
            cfg,
            hands_swap: false,
            server_view: radius,
            own_compass: None,
            game,
            shared,
            stage: Stage::NetworkSettings,
            compression: false,
            seal: None,
            open: None,
            pending_login: None,
            from: Origin::Player,
            address: None,
            level,
            batch: Vec::new(),
            spliced: Vec::new(),
            id: 0,
            uuid: Uuid::nil(),
            name: "".into(),
            own_id: Uuid::nil(),
            gamemode,
            last_death: None,
            flight: Default::default(),
            pos: Pos { x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, on_ground: true },
            radius,
            sneaking: false,
            last_emote: None,
            center: None,
            loaded: Default::default(),
            unveil: Default::default(),
            bared: Default::default(),
            keep: Default::default(),
            far_asked: FxHashSet::default(),
            far_more: false,
            mirages: Default::default(),
            prompt: false,
            drawings: Default::default(),
            viewer: Default::default(),
            chunks_rx,
            dim: Dim::Overworld,
            world,
            loading_screen: 0,
            joined: false,
            want_join: false,
            java_look: false,
            look_pack: None,
            look_parts: Default::default(),
            own_hand: false,
            own_hull: false,
            looked_from: None,
            any_under: false,
            plugins_sent: false,
            in_scene: false,
            other_angle: false,
            hidden_hud: 0,
            on_seat: false,
            locks: 0,
            titles: pictures::Titles::default(),
            pictures_sent: false,
            packs_asked: Default::default(),
            look_sent: false,
            sword_place,
            no_crosshair: false,
            hotbar_side_taken: false,
            events: None,
            own_body: Default::default(),
            helmet_view: Default::default(),
            profile: None,
            unsigned_skin: None,
            skin_task: None,
            skin_changed: None,
            others: Default::default(),
            listed: HashMap::new(),
            dressed: false,
            bodies: Default::default(),
            absorption: 0.0,
            max_health: 20.0,
            speed: 0.1,
            sprint_boost: false,
            jump_more: 0,
            jump_effect: None,
            own_swirls: 0,
            own_crawl: false,
            own_scale: 1.0,
            abed: false,
            own_late: false,
            air: MAX_AIR,
            look: Default::default(),
            inv: vec![(ItemStack::EMPTY, 0); TRACKED + survival::MENU_SLOTS],
            hotbar: 0,
            next_stack_id: 0,
            pending_reqs: HashMap::new(),
            differing_req: None,
            bundles: Default::default(),
            inv_open: false,
            screen: None,
            exports: Vec::new(),
            screen_block: [0; 3],
            shopkeeper: false,
            fake_chest: None,
            menu_pictures: None,
            closing: None,
            lectern: None,
            input_tick: 0,
            sent_form: None,
            dead: false,
            entities: Default::default(),
            late: BTreeMap::new(),
            late_due: None,
            falls: Default::default(),
            settling: Vec::new(),
            pending_entities: HashMap::new(),
            mobs: Default::default(),
            decor: Default::default(),
            records: Vec::new(),
            record_handle: 0,
            pending_mobs: HashMap::new(),
            shoulders: HashMap::new(),
            my_shoulders: [None; 2],
            my_on_body: None,
            own_models: Default::default(),
            on_bodies: HashMap::new(),
            delayed_links: Vec::new(),
            replays: Vec::new(),
            replay_round: (Instant::now() + REPLAY_ALL, Vec::new(), 0),
            steps: Default::default(),
            glides: Default::default(),
            mirrors: HashMap::new(),
            heads: Default::default(),
            shield_turns: Vec::new(),
            mannequins: HashMap::new(),
            skins_found: mpsc::unbounded_channel(),
            delayed_skins: Vec::new(),
            locator: Default::default(),
            rides: HashMap::new(),
            linked: HashMap::new(),
            seated: HashSet::new(),
            seats_sent: HashMap::new(),
            vehicle: None,
            predicts_vehicle: false,
            paddles_sent: (false, false),
            steer_sent: None,
            ride_sent: None,
            ride_jump: None,
            wants_off: false,
            rowing: Vec::new(),
            default_gamemode: 0,
            day_cycle: false,
            rain: 0.0,
            thunder: 0.0,
            cracking: Default::default(),
            digging: Default::default(),
            half_broken: None,
            tp_wait: None,
            look_kept: None,
            pings: Default::default(),
            clock: Default::default(),
            placed: 0,
            stepping: false,
            view: cmd::CmdView::default(),
            reads: None,
            border: Default::default(),
            spawn_sent: false,
            ahead: false,
            told: false,
            recipes_due: None,
            recipes_sent: None,
            known_recipes: Vec::new(),
            learned: Vec::new(),
            login: None,
            began: Instant::now(),
            pace: Pace::default(),
            inbox: VecDeque::new(),
            pieces: VecDeque::new(),
            remarks: 0,
            reg: None,
            stands: false,
            park: None,
            cleanup,
            tune,
            churn: Default::default(),
            split: split::Split::default(),
            came_by: String::new(),
            told_alone: None,
        }
    }

    async fn main(&mut self, rx: &mut mpsc::Receiver<Datagram>) -> io::Result<()> {
        let mut msgs = Vec::new();
        let mut idle = tokio::time::interval(Duration::from_secs(5));
        idle.tick().await;
        loop {
            // A client that said more than anybody has to say is listened to more slowly.
            let rest = self.pace.wait();
            // Its land goes to another machine, and the player with it.
            if self.stands && self.reg.is_some() && !self.view.kicked {
                self.split_drain();
                self.flush_batch();
                // (Nobody looks at this land from here any more.)
                self.viewer = Default::default();
                self.split.subs.iter_mut().flatten().for_each(|s| s.viewer = Default::default());
                self.park = Some(crate::upgrade::rest(self.id));
                self.game.send(ToGame::Stands { id: self.id });
                return Ok(());
            }
            // Who logs in while the packs are still being made waits for them. The line stays alive meanwhile:
            // a game whose first words nobody answers gives up within two seconds.
            let held = self.pending_login.is_some();
            let hear = rest.is_none() && (self.inbox.is_empty() || held && self.inbox.len() < WHILE_HELD);
            let more = rest.is_none() && !self.inbox.is_empty() && !held;
            let deadline = [rest.map(|d| Instant::now() + d), self.link.next_deadline(), self.tune_deadline(), self.unveil_deadline(), self.keep_deadline(), self.screens_deadline(), self.steps_deadline(), self.glides.deadline(), self.recipes_deadline()];
            let deadline = deadline.into_iter().chain(self.split.subs.iter().flatten().flat_map(|s| [s.screens_deadline(), s.unveil_deadline(), s.steps_deadline(), s.glides.deadline()])).flatten().min();
            let [sub1, sub2, sub3] = &mut self.split.subs;
            tokio::select! {
                d = rx.recv(), if hear => {
                    let Some(d) = d else { return Ok(()) };
                    self.link.receive(d, &mut msgs)?;
                    for _ in 0..DATAGRAMS {
                        let Ok(d) = rx.try_recv() else { break };
                        self.link.receive(d, &mut msgs)?;
                    }
                    self.inbox.extend(msgs.drain(..));
                    self.read_inbox().await?;
                }
                _ = std::future::ready(()), if more => self.read_inbox().await?,
                _ = crate::looks::settled(), if held && rest.is_none() => self.read_inbox().await?,
                ev = async { match self.events.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => {
                    let Some(ev) = ev else { return Ok(()) };
                    self.event(&ev);
                    while let Some(Ok(ev)) = self.events.as_mut().map(|r| r.try_recv()) {
                        self.event(&ev);
                    }
                    self.told = true;
                }
                _ = async { match deadline { Some(d) => tokio::time::sleep_until(d.into()).await, None => std::future::pending().await } } => {}
                got = async { match self.chunks_rx.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => self.chunks_ready(got),
                w = split::wake(sub1) => self.sub_wake(0, w),
                w = split::wake(sub2) => self.sub_wake(1, w),
                w = split::wake(sub3) => self.sub_wake(2, w),
                _ = idle.tick() => {
                    self.check_life()?;
                }
                req = async { match self.reg.as_mut() { Some(r) => r.rx.recv().await, None => std::future::pending().await } } => {
                    match req {
                        // A live update: everything queued goes out, then the task gives
                        // the connection up as it stands.
                        Some(crate::upgrade::ParkReq::Park(reply)) => {
                            while let Some(Ok(ev)) = self.events.as_mut().map(|r| r.try_recv()) {
                                self.event(&ev);
                            }
                            for sub in self.split.subs.iter_mut().flatten() {
                                while let Some(Ok(ev)) = sub.events.as_mut().map(|r| r.try_recv()) {
                                    sub.event(&ev);
                                }
                            }
                            self.split_drain();
                            self.flush_batch();
                            self.park = Some(reply);
                            return Ok(());
                        }
                        Some(crate::upgrade::ParkReq::Kick(msg)) => {
                            self.disconnect_msg(&msg);
                            self.link.unthrottle();
                            self.view.kicked = true;
                        }
                        None => self.reg = None,
                    }
                }
            }
            if self.link.closed() {
                return Ok(());
            }
            self.tune_turn();
            self.keep_turn();
            self.unveil_turn();
            self.screens_turn();
            self.glides_turn();
            self.steps_turn();
            self.own_body_turn();
            self.helmet_view_turn();
            self.pictures_turn();
            self.pieces_turn()?;
            self.recipes_turn();
            self.returns_turn();
            self.split_drain();
            self.flush_batch();
            self.flush_net().await?;
            if self.view.kicked {
                return Ok(());
            }
        }
    }

    /// What the client said and is not read yet, as far as its pace allows.
    /// Err or a kick: the connection is over.
    async fn read_inbox(&mut self) -> io::Result<()> {
        while self.pace.wait().is_none() && !self.link.closed() && !self.view.kicked {
            if self.pending_login.is_none() {
                let Some(m) = self.inbox.pop_front() else { return Ok(()) };
                self.game_batch(m)?;
            }
            if self.pending_login.is_some() && !crate::looks::are_settled() {
                return Ok(());
            }
            if let Some(req) = self.pending_login.take() {
                if let Err(reason) = self.login(req).await {
                    log::info!("Bedrock login from {} refused: {reason}", self.link.peer());
                    self.flush_batch();
                    self.flush_net().await?;
                    return Ok(());
                }
            }
            if self.want_join {
                self.want_join = false;
                let (tx, rx) = crate::game::post::post();
                self.settle_identity();
                let skin = self.java_skin();
                self.say_language();
                let res = self.game.join(self.uuid, self.name.clone(), Edition::Bedrock, skin, self.profile.clone(), Some(self.ip()), tx).await;
                if let Err(reason) = self.start_game(res, rx) {
                    self.flush_batch();
                    self.flush_net().await?;
                    return Err(io::Error::other(reason));
                }
                self.show_ahead();
            }
            // Split screen: logins and joins of the connection's other players.
            self.split_step().await;
        }
        Ok(())
    }

    /// Whether the client is still worth waiting for.
    fn check_life(&self) -> io::Result<()> {
        let (since, joining) = (self.began.elapsed(), !self.joined);
        let greeting = matches!(self.stage, Stage::NetworkSettings | Stage::Login | Stage::Handshake);
        if self.link.last_recv().elapsed() > Duration::from_secs(20)
            || joining && !self.link.connected() && since > Duration::from_secs(15)
            || joining && greeting && since > Duration::from_secs(45)
            || joining && since > Duration::from_secs(1800)
        {
            return Err(err("timed out"));
        }
        if self.link.stuck() {
            return Err(err("takes in nothing it is sent"));
        }
        Ok(())
    }

    /// Chunks of this player's world finished generating: send the ones in view.
    fn chunks_ready(&mut self, got: Result<ChunkPos, tokio::sync::broadcast::error::RecvError>) {
        let _reader = crate::text::read_by(self.reads.as_ref());
        use tokio::sync::broadcast::error::{RecvError, TryRecvError};
        let mut rescan = false;
        let mut ready = Vec::new();
        match got {
            Ok(p) => {
                ready.push(p);
                while let Some(rx) = self.chunks_rx.as_mut() {
                    match rx.try_recv() {
                        Ok(p) => ready.push(p),
                        Err(TryRecvError::Lagged(_)) => {
                            rescan = true;
                            break;
                        }
                        Err(_) => break,
                    }
                }
            }
            Err(RecvError::Lagged(_)) => rescan = true,
            Err(RecvError::Closed) => self.chunks_rx = None,
        }
        if let Some(c) = self.center {
            let r = self.radius;
            if rescan {
                ready = self.missing_chunks(c);
            }
            ready.retain(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2) <= r * r && self.wants_chunk(c, *p));
            crate::world::view::nearest_first(&mut ready, c);
            self.send_chunks(&ready);
            if self.far_more && !self.tune.blocked && self.far_asked.len() < FAR_ASKED / 2 {
                self.send_missing();
            }
        }
    }

    async fn flush_net(&mut self) -> io::Result<()> {
        if self.link.has_output() || self.link.next_deadline().is_some_and(|d| d <= Instant::now()) {
            let out = self.link.flush();
            if let Some(sock) = &self.sock {
                for (to, d) in out {
                    sock.send_to(&d, to).await?;
                }
            }
        }
        Ok(())
    }

    // ---------- batches ----------

    fn game_batch(&mut self, mut m: Vec<u8>) -> io::Result<()> {
        // m[0] == 0xFE
        let mut end = m.len();
        if let Some(c) = &mut self.open {
            end = 1 + c.open(&mut m[1..]).ok_or(err("bad batch checksum"))?;
        }
        let body = &m[1..end];
        let plain: Vec<u8>;
        let data: &[u8] = if self.compression {
            let (&alg, rest) = body.split_first().ok_or(err("empty batch"))?;
            match alg {
                0xff => rest,
                0x00 => {
                    let mut out = Vec::new();
                    if !inflate(false, rest, &mut out, MAX_DECOMPRESSED) {
                        return Err(err("bad deflate batch"));
                    }
                    plain = out;
                    &plain
                }
                _ => return Err(err("unsupported compression")),
            }
        } else {
            plain = Vec::new();
            let _ = &plain;
            body
        };
        self.pace.spend(0.0, data.len());
        let mut r = Reader::new(data);
        let mut count = 0;
        while r.remaining() > 0 && !self.link.closed() && !self.view.kicked {
            let len = r.uvar().map_err(derr)? as usize;
            let pk = r.take(len).map_err(derr)?;
            let mut pr = Reader::new(pk);
            let header = pr.uvar().map_err(derr)?;
            if self.stage != Stage::Playing {
                log::debug!("bedrock {}: received packet {} ({} bytes)", self.link.peer(), header & 0x3ff, pk.len());
            }
            self.pace.spend(work(header & 0x3ff), 0);
            // Split screen: the header also says which player of the connection sent this.
            match split::sender(header) {
                Some(0) => self.packet(header & 0x3ff, &mut pr)?,
                Some(n) => self.sub_packet(n, header & 0x3ff, &mut pr)?,
                None => {}
            }
            count += 1;
            if count > 1024 {
                return Err(err("too many packets in batch"));
            }
        }
        Ok(())
    }

    /// Queue one packet; `f` writes the payload after the header.
    fn send(&mut self, id: u32, f: impl FnOnce(&mut Vec<u8>)) {
        let mut p = Vec::with_capacity(64);
        p.uvar(id | split::addressee(self.split.sub));
        f(&mut p);
        if self.stage != Stage::Playing {
            log::debug!("bedrock {}: sent packet {id} ({} bytes)", self.link.peer(), p.len());
        }
        self.batch.uvar(p.len() as u32);
        self.batch.extend_from_slice(&p);
    }

    /// PlaySound: a sound by its resource pack name (the position goes in eighths of a block).
    fn play_sound(&mut self, name: &str, pos: [f32; 3], volume: f32, pitch: f32) {
        self.play_sound_from(name, pos, volume, pitch, None);
    }

    /// `music`: a sound that can be changed later by its number, that starts so many seconds
    /// into it, and that is not left out for being far off (its player may come nearer).
    fn play_sound_from(&mut self, name: &str, pos: [f32; 3], volume: f32, pitch: f32, music: Option<(u64, f32)>) {
        self.send(PLAY_SOUND, |b| {
            b.str(name);
            b.block_pos((pos[0] * 8.0) as i32, (pos[1] * 8.0) as i32, (pos[2] * 8.0) as i32);
            b.f32_le(volume);
            b.f32_le(pitch);
            b.zz32(0); // loop count
            b.bool(music.is_some()); // bypass the listener range check
            b.bool(music.is_some()); // handle
            if let Some((handle, _)) = music {
                b.u64_le(handle);
            }
            b.bool(music.is_some()); // playback position
            if let Some((_, seconds)) = music {
                b.f32_le(seconds);
            }
            b.bool(false); // no start delay
            b.bool(false); // not attached to an entity
        });
    }

    /// StopSound: a sound by its resource pack name, or all of them.
    fn stop_sound(&mut self, name: Option<&str>) {
        self.send(STOP_SOUND, |b| {
            b.str(name.unwrap_or(""));
            b.bool(name.is_none()); // stop all
            b.bool(false);
        });
    }

    fn flush_batch(&mut self) {
        self.tell_learned();
        if !self.spliced.is_empty() {
            let mut out = std::mem::take(&mut self.spliced);
            self.press_batch(&mut out);
            out.extend_from_slice(&FINAL_BLOCK);
            self.send_sealed(out);
            return;
        }
        if self.batch.is_empty() {
            return;
        }
        if self.split.sub != 0 {
            // A sub-client's packets travel in the primary player's batches.
            let packets = std::mem::take(&mut self.batch);
            self.split.out.push(split::Seg::Packets(packets));
            return;
        }
        let mut out = Vec::with_capacity(self.batch.len() + 8);
        out.push(ID_GAME);
        if self.compression {
            if self.batch.len() >= self.cfg.bedrock.compression_threshold as usize {
                out.push(0x00);
                press(Stream::Raw, self.level, &self.batch, &mut out);
            } else {
                out.push(0xff);
                out.extend_from_slice(&self.batch);
            }
        } else {
            out.extend_from_slice(&self.batch);
        }
        self.clear_batch();
        self.send_sealed(out);
    }

    /// Puts packets into the batch that were compressed once for everybody (`Deflater::part`),
    /// after the ones it has. `put` writes them.
    fn splice(&mut self, put: impl FnOnce(&mut Vec<u8>)) {
        let mut out = std::mem::take(&mut self.spliced);
        if out.is_empty() {
            out.extend([ID_GAME, 0x00]);
        }
        self.press_batch(&mut out);
        put(&mut out);
        self.spliced = out;
    }

    /// Moves what is in the batch to the end of `out`, a deflate stream that goes on.
    fn press_batch(&mut self, out: &mut Vec<u8>) {
        match self.batch.len() {
            0 => {}
            // (A few packets are not worth compressing.)
            1..STORED_BELOW => stored_block(&self.batch, out),
            _ => press(Stream::Part, self.level, &self.batch, out),
        }
        self.clear_batch();
    }

    /// The batch is on its way. Joining fills it with hundreds of KB, playing with a few: the
    /// room for the former is not kept.
    fn clear_batch(&mut self) {
        self.batch.clear();
        self.batch.shrink_to(BATCH_KEPT);
    }

    fn send_raw_batch(&mut self, b: Vec<u8>) {
        if self.stage != Stage::Playing {
            log::debug!("bedrock {}: sent a prebuilt batch ({} bytes)", self.link.peer(), b.len());
        }
        if self.split.sub != 0 {
            // Prebuilt batches are addressed to a primary player: unpack and readdress.
            split::readdress(&b, self.split.sub, &mut self.batch);
            return;
        }
        self.flush_batch();
        self.send_sealed(b);
    }

    /// Hand a finished 0xFE batch to the transport, encrypting it first in online mode.
    fn send_sealed(&mut self, mut b: Vec<u8>) {
        if self.split.sub != 0 {
            self.split.out.push(split::Seg::Batch(b));
            return;
        }
        if let Some(c) = &mut self.seal {
            c.seal(&mut b);
        }
        self.link.send(b);
    }

    fn disconnect_msg(&mut self, msg: &str) {
        self.send(DISCONNECT, |b| {
            b.zz32(0);
            b.uvar(0);
            b.str(msg);
            b.str("");
        });
    }

    /// The player's address.
    fn ip(&self) -> std::net::IpAddr {
        self.address.unwrap_or_else(|| self.link.peer().ip())
    }

    /// The player came through a proxy.
    fn through_proxy(&self) -> bool {
        self.address.is_some()
    }

    /// Who the proxy says the player is. Anybody else goes again.
    fn login_by_proxy(&mut self, req: &[u8]) -> Result<super::auth::Identity, String> {
        use super::auth::Unproven;
        if self.from == Origin::Stranger {
            self.disconnect_msg("This server is part of a network. Join through the network's own address.");
            return Err("it is none of waterdog_addresses in flint.toml".into());
        }
        let (words, why) = match super::auth::verify_by_proxy(req, self.shared.oidc.is_some()) {
            Ok((id, address)) => {
                self.address = Some(address);
                self.tune.tuner.set_local(crate::net::tune::is_local(address));
                return Ok(id);
            }
            Err(Unproven::NoExtras) => {
                log::warn!("WaterdogPE at {} does not say who its players are: set use_login_extras: true in its config.yml", self.link.peer());
                ("This server's proxy is not set up for it yet.", "no login extras".to_string())
            }
            Err(Unproven::NotSignedIn) => ("disconnectionScreen.notAuthenticated", "the proxy says that they are not signed in to Xbox Live".into()),
            Err(Unproven::Broken(e)) => ("disconnectionScreen.notAuthenticated", e),
        };
        self.disconnect_msg(words);
        Err(why)
    }

    /// Verify the player's identity; in online mode, start encryption.
    async fn login(&mut self, req: Vec<u8>) -> Result<(), String> {
        let id = match &self.shared.oidc {
            _ if self.from != Origin::Player => self.login_by_proxy(&req)?,
            Some(keys) => {
                let (keys, kid) = (keys.clone(), super::auth::token_kid(&req));
                let req2 = req.clone();
                let r = tokio::task::spawn_blocking(move || {
                    if kid.is_some() {
                        keys.ensure(kid.as_deref());
                    }
                    super::auth::verify_login(&req2, Some(&keys))
                })
                .await
                .map_err(|_| "auth task failed".to_string())?;
                match r {
                    Ok(id) if id.authenticated => id,
                    Ok(_) => {
                        self.disconnect_msg("disconnectionScreen.notAuthenticated");
                        return Err("not signed in to Xbox Live".into());
                    }
                    Err(e) => {
                        self.disconnect_msg("disconnectionScreen.notAuthenticated");
                        return Err(e);
                    }
                }
            }
            None => super::auth::verify_login(&req, None).map_err(|e| {
                self.disconnect_msg("disconnectionScreen.invalidName");
                e
            })?,
        };
        if id.authenticated {
            log::info!("{} signed in with Xbox Live (XUID {})", id.name, id.xuid);
        }
        self.name = id.name.clone().into();
        (self.uuid, self.own_id) = (id.uuid, id.uuid);
        self.tune.tuner.set_device(id.device.clone());
        self.level = self.tune.tuner.profile().compression;
        match &id.skin_note {
            Some(note) => log::info!("{} wears a {note}", id.name),
            None => log::info!("{}: no usable skin in the login; others see the built-in one", id.name),
        }
        self.profile = Some(Arc::new(BedrockProfile {
            skin: id.skin.unwrap_or_else(|| super::skin::default_skin().clone()),
            xuid: id.xuid.clone(),
            platform: id.platform,
            device_id: id.device_id.clone(),
            sub: 0,
        }));
        self.split.playfab_id = id.playfab_id.clone();
        self.came_by = id.came_by.clone();
        // NetherNet: the login must come from the client that set up this connection (DTLS
        // encrypts it, so there is no Minecraft encryption to stop a replayed login).
        // (Signaling already refused HTTP offers without an identity in online mode.)
        if self.link.bound_key().is_some_and(|k| *k != id.key) {
            self.disconnect_msg("disconnectionScreen.notAuthenticated");
            return Err("login key differs from the NetherNet identity".into());
        }
        // (Who can read this is where its datagrams say they are from: with a proxy, all hangs on that.)
        if (self.shared.oidc.is_some() || self.shared.encrypt_offline || self.through_proxy()) && self.link.encrypts() {
            let (jwt, key) = super::auth::server_handshake(&id.key);
            self.send(SERVER_TO_CLIENT_HANDSHAKE, |b| b.str(&jwt));
            self.flush_batch();
            self.seal = Some(super::auth::BatchCipher::new(&key));
            self.open = Some(super::auth::BatchCipher::new(&key));
            self.stage = Stage::Handshake;
        } else {
            self.login_success();
        }
        Ok(())
    }

    /// A player whose accounts are linked plays as their Java account: with its save and name.
    fn settle_identity(&mut self) {
        if let Some(java) = self.game.control.links.plays_as(self.own_id) {
            log::info!("{} plays as {}: their accounts are linked", self.name, java.name);
            (self.uuid, self.name) = (java.uuid, java.name);
        }
    }

    /// The overworld clock's time (SyncWorldClocks, sync state).
    fn sync_clock(&mut self, time: i32) {
        self.send(SYNC_WORLD_CLOCKS, |b| {
            b.uvar(0); // sync state
            b.uvar(1);
            b.uvar64(OVERWORLD_CLOCK);
            b.zz32(time);
            b.bool(false); // not paused
        });
    }

    fn login_success(&mut self) {
        self.send(PLAY_STATUS, |b| b.i32_be(PLAY_STATUS_LOGIN_SUCCESS));
        let (look, parts) = crate::looks::for_bedrock().unzip();
        self.look_pack = look;
        self.look_parts = parts.unwrap_or_default();
        // The client downloads the packs it does not have over this connection.
        let (packs, required) = self.packs();
        self.send(RESOURCE_PACKS_INFO, |b| {
            b.bool(required);
            b.bool(false); // addons
            b.bool(false); // scripts
            b.bool(false); // force disable vibrant visuals
            b.bytes(&[0; 16]); // world template uuid
            b.str("0.0.0"); // world template version (as Mojang's server writes "none")
            // texture packs (VarUInt32 count since the Cereal format)
            b.uvar(packs.len() as u32);
            for p in &packs {
                b.b_uuid(&p.id);
                b.str(p.version);
                b.u64_le(p.zip.len() as u64);
                b.str(""); // content key (not encrypted)
                b.str(""); // sub-pack
                b.str(""); // content identity
                b.bool(false); // scripts
                b.bool(false); // part of an addon
                b.bool(false); // ray tracing
                b.str(""); // download URL: none, the pack comes over this connection
            }
        });
        self.stage = Stage::Packs;
    }

    /// The packs this server has for Bedrock clients, and whether they have to be taken: the
    /// one built from what plugins add (their items' icons and names), if they add anything,
    /// the one that draws pictures on the screen, if a plugin shows any, and the one that gives
    /// them Java's look (src/looks).
    fn packs(&self) -> (Vec<&'static BedrockPack>, bool) {
        let (plugins, look) = (content::get().and_then(|c| c.bedrock_pack()), self.look_pack);
        let drawn = Self::pictures_pack();
        let required = plugins.is_some() && self.cfg.plugins.require_pack || look.is_some() && self.cfg.looks.require_pack;
        (plugins.into_iter().chain(drawn).chain(look).collect(), required)
    }

    fn pictures_pack() -> Option<&'static BedrockPack> {
        content::get().filter(|c| c.pictures).map(|_| pictures::pack())
    }

    /// The client has its packs. Does it have Java's look, and the one that draws pictures? A
    /// client that may say no does not tell whether it did, only that it is done.
    fn packs_done(&mut self) {
        let required = self.packs().1;
        let taken = |pack: &BedrockPack, file: &str, sent: bool| {
            if sent {
                crate::looks::note_taken(file, pack, self.uuid);
            }
            required || sent || crate::looks::has_taken(file, pack, self.uuid)
        };
        let look = self.look_pack.map(|p| taken(p, "java_on_bedrock", self.look_sent));
        self.titles.on = Self::pictures_pack().is_some_and(|p| taken(p, "pictures_on_bedrock", self.pictures_sent));
        self.java_look = look.unwrap_or(self.java_look);
        // (Both of these packs have it.)
        let plugins = content::get().and_then(|c| c.bedrock_pack()).is_some_and(|p| taken(p, "plugins_on_bedrock", self.plugins_sent));
        self.own_hand = super::hand::offered() && (plugins || look == Some(true));
        self.own_hull = super::hull::offered() && plugins;
    }

    /// Whether this server lets Bedrock players hold anything in the off hand.
    fn any_offhand(&self) -> bool {
        self.cfg.combat.rules().is_ok_and(|r| r.any_offhand)
    }

    /// ResourcePackStack: the packs the client applies, in order, which ends the pack
    /// exchange.
    fn pack_stack(&mut self) {
        let (packs, required) = self.packs();
        let any_offhand = self.any_offhand();
        self.send(RESOURCE_PACK_STACK, |b| {
            b.bool(required);
            b.uvar(packs.len() as u32);
            for p in packs {
                b.str(&p.id.to_string());
                b.str(p.version);
                b.str(""); // sub-pack
            }
            b.str("*"); // base game version: any, as Mojang's server sends
            put_experiments(b, any_offhand);
            b.u8(0); // editor pack types
        });
    }

    /// The client asked for packs it does not have yet (`<uuid>_<version>` each): say
    /// how the first of them will arrive. The client then asks for it piece by piece, and
    /// hears of the next one with the last piece.
    /// False when it asked for nothing this server has.
    fn pack_offer(&mut self, wanted: &[String]) -> bool {
        self.packs_asked = self.packs().0.into_iter().filter(|p| wanted.iter().any(|w| is_pack(w, p))).collect();
        if self.packs_asked.is_empty() {
            log::debug!("bedrock {}: asked for packs {wanted:?}, none of them the server's", self.link.peer());
        }
        self.next_pack()
    }

    /// Announce the next pack the client asked for, if there is one left.
    fn next_pack(&mut self) -> bool {
        let Some(p) = self.packs_asked.pop_front() else { return false };
        self.send(RESOURCE_PACK_DATA_INFO, |b| {
            b.str(&format!("{}_{}", p.id, p.version));
            b.u32_le(PACK_CHUNK as u32);
            b.u32_le(p.zip.len().div_ceil(PACK_CHUNK) as u32);
            b.u64_le(p.zip.len() as u64);
            b.uvar(p.sha256.len() as u32);
            b.bytes(&p.sha256);
            b.bool(false); // premium
            b.u8(6); // pack type: resources
        });
        true
    }

    /// The pieces of packs asked for, while the line has room.
    fn pieces_turn(&mut self) -> io::Result<()> {
        while self.link.backlog() < PIECES_AHEAD {
            let Some((pack, index)) = self.pieces.pop_front() else { break };
            self.pack_chunk(&pack, index)?;
        }
        Ok(())
    }

    /// One piece of a pack, as the client asked for it.
    fn pack_chunk(&mut self, pack_id: &str, index: u32) -> io::Result<()> {
        let Some(p) = self.packs().0.into_iter().find(|p| is_pack(pack_id, p)) else { return Err(err("no such pack to send")) };
        let start = index as usize * PACK_CHUNK;
        if start >= p.zip.len() {
            return Err(err("bad resource pack chunk request"));
        }
        let data = p.zip.part(start, PACK_CHUNK)?;
        self.send(RESOURCE_PACK_CHUNK_DATA, |b| {
            b.str(pack_id);
            b.u32_le(index);
            b.u64_le(start as u64);
            b.uvar(data.len() as u32);
            b.bytes(&data);
        });
        // One piece per batch: a batch may not grow past what one packet can hold.
        self.flush_batch();
        if start + PACK_CHUNK >= p.zip.len() {
            self.look_sent |= self.look_pack.is_some_and(|l| l.id == p.id);
            self.pictures_sent |= p.id == pictures::pack().id;
            self.plugins_sent |= content::get().and_then(|c| c.bedrock_pack()).is_some_and(|l| l.id == p.id);
            self.next_pack();
        }
        Ok(())
    }

    // ---------- packets ----------

    fn packet(&mut self, id: u32, r: &mut Reader) -> io::Result<()> {
        let _reader = crate::text::read_by(self.reads.as_ref());
        let _packet = crate::nbt::from_client();
        match (self.stage, id) {
            (Stage::NetworkSettings, REQUEST_NETWORK_SETTINGS) => {
                let proto = r.i32_be().map_err(derr)?;
                if proto != super::PROTOCOL {
                    let st = if proto > super::PROTOCOL { PLAY_STATUS_FAILED_SERVER } else { PLAY_STATUS_FAILED_CLIENT };
                    self.send(PLAY_STATUS, |b| b.i32_be(st));
                    self.flush_batch();
                    return Err(err("protocol mismatch"));
                }
                let threshold = self.cfg.bedrock.compression_threshold;
                self.send(NETWORK_SETTINGS, |b| {
                    b.u16_le(threshold.max(1));
                    b.u16_le(0); // flate
                    b.bool(false);
                    b.u8(0);
                    b.f32_le(0.0);
                    b.u8(1); // SCTP recovery profile: fast
                });
                self.flush_batch();
                self.compression = true;
                self.stage = Stage::Login;
            }
            (Stage::Login, LOGIN) => {
                let _proto = r.i32_be().map_err(derr)?;
                let req_len = r.uvar().map_err(derr)? as usize;
                // Verified (possibly over the network) once this batch is done.
                self.pending_login = Some(r.take(req_len).map_err(derr)?.to_vec());
                self.stage = Stage::Verifying;
            }
            (Stage::Handshake, CLIENT_TO_SERVER_HANDSHAKE) => self.login_success(),
            (Stage::Packs, RESOURCE_PACK_CLIENT_RESPONSE) => {
                // The answer as a number and again as its name (the Cereal format).
                let status = r.uvar().map_err(derr)?;
                let _name = r.str(64).map_err(derr)?;
                match status {
                    // "Send me these packs."
                    1 => {
                        let n = r.uvar().map_err(derr)?.min(64);
                        let mut wanted = Vec::new();
                        for _ in 0..n {
                            wanted.push(r.str(128).map_err(derr)?.to_string());
                        }
                        // Nothing of ours to send: go on to the list of packs in use.
                        if !self.pack_offer(&wanted) {
                            self.pack_stack();
                        }
                    }
                    // "I have every pack": the order to apply them in comes next.
                    2 => self.pack_stack(),
                    3 => {
                        self.packs_done();
                        self.want_join = true;
                    }
                    _ => return Err(err("resource packs refused")),
                }
            }
            (Stage::Packs, RESOURCE_PACK_CHUNK_REQUEST) => {
                let pack = r.str(128).map_err(derr)?.to_string();
                let index = r.i32_le().map_err(derr)?;
                if self.pieces.len() >= MAX_PIECES {
                    return Err(err("too many resource pack pieces asked for"));
                }
                self.pieces.push_back((pack, index.max(0) as u32));
            }
            (Stage::Spawning | Stage::Playing, REQUEST_CHUNK_RADIUS) => {
                let want = r.zz32().map_err(derr)?;
                // The most the client can take follows (older clients leave it out).
                let max = r.u8().map(i32::from).unwrap_or(0);
                self.chunk_radius_request(want, max);
                self.shared.ahead.remember(self.own_id, (want, max));
                if self.stage == Stage::Spawning && !self.spawn_sent {
                    self.spawn_words();
                    self.recipe_words();
                }
            }
            (Stage::Spawning, SET_LOCAL_PLAYER_AS_INITIALISED) => {
                self.stage = Stage::Playing;
                self.took_it();
                // (Effects that last from the time before: unseen, burning no more, swirls.)
                if std::mem::take(&mut self.own_late) {
                    self.own_data();
                }
                self.game.send(ToGame::Loaded { id: self.id });
                let others: Vec<PlayerSnapshot> = self.others.values().cloned().collect();
                for p in &others {
                    self.add_player(p);
                }
                let (me, mine, pos) = (self.id, self.my_shoulders, self.pos);
                self.show_shoulders(me, mine, pos, true);
                self.dress_own();
                let mut pending: Vec<EntitySnapshot> = std::mem::take(&mut self.pending_entities).into_values().collect();
                pending.sort_by_key(|e| e.id);
                for e in &pending {
                    self.spawn_entity(e);
                }
                let mut mobs: Vec<crate::game::mob::track::MobSpawn> = std::mem::take(&mut self.pending_mobs).into_values().collect();
                mobs.sort_by_key(|m| m.id);
                self.show_mobs(&mobs);
                self.seat_shown(&mobs);
                self.retie(&mobs);
            }
            (Stage::Spawning | Stage::Playing, PLAYER_AUTH_INPUT) => self.auth_input(r).map_err(derr)?,
            (Stage::Packs | Stage::Spawning | Stage::Playing, CLIENT_CACHE_STATUS) => self.keeps_land(r)?,
            (Stage::Spawning | Stage::Playing, CLIENT_CACHE_BLOB_STATUS) => self.land_known(r)?,
            (Stage::Playing, NETWORK_STACK_LATENCY) => {
                // (Answers come in the order of the questions.)
                match self.pings.pop_front() {
                    Some(Asked::Fence(stamp)) => {
                        self.acts_now();
                        self.game.send(ToGame::Fenced { id: self.id, stamp });
                    }
                    Some(Asked::Stamp(stamp)) => self.game.send(ToGame::Stamp { id: self.id, stamp }),
                    _ if self.fake_chest_answer() => {}
                    _ => self.latency_answer(),
                }
            }
            // The player picked another skin in the pause menu.
            (Stage::Playing, PLAYER_SKIN) => {
                r.take(16).map_err(derr)?; // the player's own uuid
                match super::skin::Skin::read(r) {
                    Ok(skin) => self.change_skin(skin),
                    Err(e) => log::debug!("{}: unreadable skin change: {e}", self.name),
                }
            }
            (Stage::Spawning | Stage::Playing, TEXT) => {
                // needs_translation, category, type, ...
                let _nt = r.bool().map_err(derr)?;
                let _cat = r.u8().map_err(derr)?;
                let ty = r.u8().map_err(derr)?;
                if ty == 1 {
                    let _source = r.str(256).map_err(derr)?;
                    let msg = crate::game::chat::typed(r.str(512).map_err(derr)?);
                    if !msg.is_empty() {
                        self.game.send(ToGame::Chat { id: self.id, msg: msg.chars().take(256).collect(), signed: None });
                    }
                }
            }
            (Stage::Spawning | Stage::Playing, SETTINGS_COMMAND | SET_DIFFICULTY | SET_DEFAULT_GAME_TYPE | SET_PLAYER_GAME_TYPE | REQUEST_PERMISSIONS) => self.settings_screen(id, r).map_err(derr)?,
            (Stage::Spawning | Stage::Playing, COMMAND_REQUEST) => {
                // The origin that follows only repeats who sent it.
                let line = r.str(32767).map_err(derr)?;
                let line = crate::game::chat::typed(line).trim_start_matches('/').to_string();
                if !line.is_empty() {
                    self.game.send(ToGame::Command { id: self.id, line, signed: None });
                }
            }
            // The answer to a form: its number, then the answer as JSON if there is one,
            // then why there is none (the player closed it, or was busy with a screen).
            (Stage::Spawning | Stage::Playing, MODAL_FORM_RESPONSE) => {
                let form = r.uvar().map_err(derr)?;
                let data = if r.bool().map_err(derr)? { Some(r.str(65536).map_err(derr)?.to_string()) } else { None };
                let busy = data.is_none() && r.bool().unwrap_or(false) && r.u8().unwrap_or(0) == 1;
                if self.form_refused(form, busy) {
                    return Ok(());
                }
                self.game.send(ToGame::FormAnswer { id: self.id, form, answer: crate::game::form::Raw::Bedrock(data) });
            }
            (Stage::Playing, SERVER_SETTINGS_REQUEST) => self.game.send(ToGame::MenuPage { id: self.id }),
            (Stage::Spawning | Stage::Playing, COMMAND_BLOCK_UPDATE) => {
                if let Some(msg) = cmd::command_block_update(self.id, r).map_err(derr)? {
                    self.game.send(msg);
                }
            }
            (Stage::Playing, STRUCTURE_BLOCK_UPDATE) => {
                let (msg, exports) = cmd::structure_block_update(self.id, r).map_err(derr)?;
                if let ToGame::SetStructureBlock { pos, .. } = &msg {
                    self.exports.retain(|p| p != pos);
                    if exports && self.exports.len() < 64 {
                        self.exports.push(*pos);
                    }
                }
                self.game.send(msg);
            }
            (Stage::Playing, STRUCTURE_TEMPLATE_DATA_REQUEST) => self.structure_template_request(r).map_err(derr)?,
            (Stage::Spawning | Stage::Playing, INVENTORY_TRANSACTION) => {
                if let Err(e) = self.inventory_transaction(r) {
                    log::trace!("inventory transaction: {e}");
                }
            }
            (Stage::Spawning | Stage::Playing, ITEM_STACK_REQUEST) => {
                if let Err(e) = self.stack_requests(r) {
                    log::trace!("item stack request: {e}");
                }
            }
            (Stage::Playing, INTERACT) => self.interact(r).map_err(derr)?,
            (Stage::Playing, BLOCK_PICK_REQUEST) => self.pick_block(r).map_err(derr)?,
            (Stage::Playing, ACTOR_PICK_REQUEST) => self.pick_actor(r).map_err(derr)?,
            (Stage::Spawning | Stage::Playing, CONTAINER_CLOSE) => self.container_close(r).map_err(derr)?,
            (Stage::Playing, MAP_INFO_REQUEST) => {
                // The pixels the client lists are only a checksum of what it has; it gets
                // the whole map back.
                let map = r.zz64().map_err(derr)?;
                self.game.send(ToGame::MapRequest { id: self.id, map });
            }
            (Stage::Spawning | Stage::Playing, POSITION_TRACKING_DB_CLIENT_REQUEST) => {
                let _query = r.u8().map_err(derr)?;
                let handle = r.zz32().map_err(derr)?;
                self.lodestone_place(handle);
            }
            (Stage::Playing, PLAYER_TOGGLE_CRAFTER_SLOT_REQUEST) => {
                let pos = [r.i32_le().map_err(derr)?, r.i32_le().map_err(derr)?, r.i32_le().map_err(derr)?];
                let slot = r.u8().map_err(derr)? as i32;
                let disabled = r.bool().map_err(derr)?;
                self.game.send(ToGame::CrafterSlot { id: self.id, window: None, pos: Some(pos), slot, enabled: !disabled });
            }
            (Stage::Spawning | Stage::Playing, MOB_EQUIPMENT) => self.mob_equipment(r).map_err(derr)?,
            (Stage::Spawning | Stage::Playing, RESPAWN) => self.respawn_packet(r).map_err(derr)?,
            // The end credits are over (status 1): back to the respawn point.
            (Stage::Spawning | Stage::Playing, SHOW_CREDITS) => {
                let _ = r.uvar64().map_err(derr)?;
                if r.zz32().map_err(derr)? == 1 {
                    self.game.send(ToGame::Respawn { id: self.id });
                }
            }
            // The loading screen of the last dimension change is gone (type 2, end): the client is
            // in the new dimension (vanilla Java's `hasChangedDimension`), even if it stands still.
            (Stage::Playing, SERVERBOUND_LOADING_SCREEN) => {
                let kind = r.zz32().map_err(derr)?;
                let screen = if r.bool().map_err(derr)? { Some(r.u32_le().map_err(derr)?) } else { None };
                if kind == 2 && screen == Some(self.loading_screen) {
                    self.own_body.due = None;
                    self.helmet_view.due = None;
                    if let Some(l) = &mut self.look_kept {
                        l.arrive();
                    }
                    let tick = self.clock.moves();
                    self.tell_clock(tick);
                    self.game.send(ToGame::Move { id: self.id, pos: self.pos, placed: self.placed, turns: false });
                }
            }
            // The client says it is leaving (some clients send this instead of RakNet's own notice).
            (_, DISCONNECT) => {
                let reason = r.zz32().unwrap_or(-1);
                let hidden = r.bool().unwrap_or(true);
                let msg = if hidden { "" } else { r.str(4096).unwrap_or("") };
                if self.remarks < MAX_REMARKS {
                    self.remarks += 1;
                    log::info!("Bedrock client {} ({}) disconnected: reason {reason} {msg:?}", self.name, self.link.peer());
                }
                self.link.set_closed();
            }
            // The client could not read a packet we sent (it usually leaves right after).
            (_, PACKET_VIOLATION_WARNING) if self.remarks < MAX_REMARKS => {
                self.remarks += 1;
                let kind = r.zz32().unwrap_or(-1);
                let severity = r.zz32().unwrap_or(-1);
                let packet = r.zz32().unwrap_or(-1);
                let context: String = r.str(4096).unwrap_or("").chars().take(256).collect();
                log::warn!("Bedrock client {} ({}) could not read packet {packet}: type {kind}, severity {severity}, {context:?}", self.name, self.link.peer());
            }
            (Stage::Playing, PLAYER_ACTION) => {
                let _ = r.uvar64().map_err(derr)?;
                match r.zz32().map_err(derr)? {
                    ACTION_STOP_SLEEPING => self.game.send(ToGame::LeaveBed { id: self.id }),
                    // The client is back from the death screen: its body's size once more,
                    // now that it is alive again (when Mojang's server sends it).
                    ACTION_RESPAWN if !self.dead => self.own_size(0.6, 1.8),
                    _ => {}
                }
            }
            (Stage::Spawning | Stage::Playing, ANIMATE) => {
                // The client swings first and sends the attack after it, so the swing itself
                // must not restart the attack cooldown: the attack does, or a swing that hit
                // nothing (the missed-swing input flag).
                if r.u8().map_err(derr)? == 1 {
                    r.uvar64().map_err(derr)?;
                    r.f32_le().map_err(derr)?;
                    let source = if r.bool().map_err(derr)? { swing_source(r.str(32).map_err(derr)?) } else { "" };
                    self.game.send(ToGame::SwingFor { id: self.id, source });
                }
            }
            // (Whose it is stands in it too, but this client plays only this player.)
            (Stage::Playing, EMOTE) => {
                r.uvar64().map_err(derr)?;
                let id = r.str(64).map_err(derr)?.to_string();
                let ticks = r.uvar().map_err(derr)?;
                let (_xuid, _platform) = (r.str(64).map_err(derr)?, r.str(256).map_err(derr)?);
                let quiet = r.u8().map_err(derr)? & EMOTE_MUTE_CHAT != 0;
                if uuid::Uuid::try_parse(&id).is_ok() && self.last_emote.is_none_or(|t| t.elapsed() >= EMOTE_EVERY) {
                    self.last_emote = Some(std::time::Instant::now());
                    self.game.send(ToGame::Emote { id: self.id, emote: crate::game::Emote { id: id.into(), ticks, quiet } });
                }
            }
            (Stage::Playing, EMOTE_LIST) => {
                r.uvar64().map_err(derr)?;
                let n = r.uvar().map_err(derr)?;
                // (There is room for six on the wheel.)
                if n <= 32 {
                    let list = (0..n).map(|_| r.take(16).map(|b| <[u8; 16]>::try_from(b).unwrap_or_default())).collect::<DResult<Vec<_>>>().map_err(derr)?;
                    self.game.send(ToGame::Emotes { id: self.id, list: list.into() });
                }
            }
            // (Most clients say it in their input: `INPUT_START_FLYING`.)
            (Stage::Playing, REQUEST_ABILITY) => {
                if r.zz32().map_err(derr)? == ASKED_FLYING && r.u8().map_err(derr)? == 1 {
                    let on = r.bool().map_err(derr)?;
                    if on != self.flight.flying {
                        if with_flight(ability_values(self.gamemode), &self.flight) & ABILITY_MAY_FLY != 0 {
                            self.flight.flying = on;
                            self.game.send(ToGame::Flying { id: self.id, on });
                        }
                        // The answer: it flies, or it may not.
                        self.send_abilities();
                    }
                }
            }
            (Stage::Playing, BLOCK_ACTOR_DATA | BOOK_EDIT | LECTERN_UPDATE) => {
                if let Err(e) = self.fx_packet(id, r) {
                    log::trace!("block interaction packet {id}: {}", e.0);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The client may show itself in the world; and the list of items.
    fn spawn_words(&mut self) {
        self.spawn_sent = true;
        // (What was learned meanwhile is told after `recipe_words`: they are all the player knows.)
        self.recipes_due.get_or_insert_with(Instant::now);
        self.send(PLAY_STATUS, |b| b.i32_be(PLAY_STATUS_PLAYER_SPAWN));
        self.flush_batch();
        let creative = self.shared.creative();
        self.send_raw_batch(creative);
    }

    /// All recipes, and which of them the player knows.
    fn recipe_words(&mut self) {
        let (set, batch) = super::recipes::batch();
        self.recipes_sent = Some(set);
        self.send_raw_batch(batch.to_vec());
        let known = std::mem::take(&mut self.known_recipes);
        self.send(UNLOCKED_RECIPES, |b| super::recipes::put_unlocked(b, Unlock::All, &known));
        self.recipes_due = None;
    }

    fn start_game(&mut self, join: Result<crate::game::JoinInfo, Text>, rx: crate::game::EventRx) -> Result<(), String> {
        let _reader = crate::text::read_by(self.reads.as_ref());
        let join = match join {
            Ok(j) => j,
            Err(reason) => {
                let reason = reason.to_bedrock();
                self.send(DISCONNECT, |b| {
                    b.zz32(0);
                    b.uvar(0);
                    b.str(&reason);
                    b.str("");
                });
                return Err(reason);
            }
        };
        self.plays_in(&join);
        self.joined = true;
        // In the game: from here a live update can carry this connection over.
        // Live updates take whole connections: a console's other players go with its first.
        if self.split.sub == 0 {
            self.reg = Some(crate::upgrade::register(crate::upgrade::Who::Bedrock { returns: false }));
        }
        self.login = None;
        self.link.logged_in();
        self.id = join.id;
        self.sign_skin();
        self.pos = join.spawn;
        self.dim = join.dim;
        self.chunks_rx = Some(join.world.chunks_ready());
        self.world = join.world.clone();
        self.events = Some(rx);
        self.tell_look();
        self.tell_pictures();
        self.stage = Stage::Spawning;
        self.gamemode = join.gamemode;
        self.flight = join.flight;
        self.last_death = join.own.death_place();
        let clock = join.time.overworld();
        self.day_cycle = clock.is_some_and(|c| c.rate == 1.0);
        let day_time = crate::game::time::bedrock_time(clock.map_or(0, |c| c.total));
        (self.rain, self.thunder) = join.weather.unwrap_or((0.0, 0.0));
        let (day_cycle, rain, thunder) = (self.day_cycle, self.rain, self.thunder);

        let (id, gm, p) = (self.id, game_type(self.gamemode), self.pos);
        let motd = self.cfg.motd.clone();
        // The game reads the time of day from world clocks (Mojang's server 1.26.71 sends no
        // SetTime at all). In its order: the overworld clock's time before StartGame, the
        // clock with its time markers after.
        self.sync_clock(day_time);
        self.own_dimensions();
        self.send(JIGSAW_STRUCTURE_DATA, |b| {
            // {"processors":[], "template_pools":[], "jigsaws":[], "structure_sets":[]} as network NBT
            b.u8(10);
            b.uvar(0);
            for k in ["processors", "template_pools", "jigsaws", "structure_sets"] {
                b.u8(9);
                b.str(k);
                b.u8(0); // an empty list has no element type (TAG_End), as gophertunnel and Geyser write it
                b.zz32(0);
            }
            b.u8(0);
        });
        self.send(VOXEL_SHAPES, |b| b.extend_from_slice(VOXEL_SHAPES_RAW));
        let flat = self.world.is_flat_world();
        let dim = self.dim.bedrock_id();
        let hardcore = self.cfg.hardcore;
        let difficulty = join.difficulty as i32;
        // The world spawn (where compasses point); outside its dimension the player's own spot.
        let ws = if self.dim == self.world.spawn_point().dim {
            self.world.spawn_point().pos
        } else {
            [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
        };
        let mut rules = super::rules::all(&join.rules);
        // (The client's clock runs only as fast as the world's does.)
        if let Some(day) = rules.iter_mut().find(|r| r.0 == super::rules::DAY) {
            day.1 = super::rules::Rule::Bool(day_cycle);
        }
        let any_offhand = self.any_offhand();
        let newcomers = game_type(join.default_gamemode);
        self.default_gamemode = join.default_gamemode;
        self.send(START_GAME, |b| {
            b.zz64(id as i64);
            b.uvar64(id as u64);
            b.zz32(gm);
            b.vec3(p.x as f32, (p.y + EYE) as f32, p.z as f32);
            b.f32_le(p.pitch);
            b.f32_le(p.yaw);
            b.i64_le(0); // seed
            b.i16_le(0); // spawn biome type
            b.str("minecraft:plains");
            b.zz32(dim);
            b.zz32(if flat { 2 } else { 1 }); // generator: flat or infinite
            b.zz32(newcomers); // the mode of the world
            b.bool(hardcore);
            b.zz32(difficulty);
            b.block_pos(ws[0], ws[1], ws[2]);
            b.bool(true); // achievements disabled
            b.zz32(0); // editor world type
            b.bool(false);
            b.bool(false);
            b.u8(0); // editor level migration version
            b.zz32(0); // day cycle lock time
            b.uvar(0); // education offer
            b.bool(false);
            b.str("");
            b.f32_le(rain);
            b.f32_le(if rain > 0.0 { thunder } else { 0.0 }); // lightning
            b.bool(false); // platform locked content
            b.bool(true); // multiplayer
            b.bool(true); // LAN broadcast
            b.zz32(4); // XBL broadcast: public
            b.zz32(4); // platform broadcast: public
            b.bool(true); // commands enabled
            b.bool(false); // texture packs required
            // Game rules: every rule Mojang's server lists, so the client never falls back
            // on a default of its own. Coordinates show as on Java's F3 screen.
            super::rules::put(b, &rules);
            put_experiments(b, any_offhand);
            b.bool(false); // bonus chest
            b.bool(false); // start with map
            b.u8(1); // permissions: member
            b.i32_le(4); // server chunk tick radius
            for _ in 0..10 {
                b.bool(false); // locked packs/templates/gamertags/persona/skins/emotes...
            }
            b.str("*"); // base game version
            b.i32_le(0);
            b.i32_le(0);
            b.bool(true); // new nether
            b.str("");
            b.str(""); // education shared resource uri
            b.bool(false); // force experimental gameplay: absent
            b.u8(0); // chat restriction
            b.bool(false); // disable player interactions
            b.zz32(0); // server editor connection policy
            b.bool(false); // anonymous block drops in editor
            b.str("flint"); // level id
            b.str(&motd); // world name
            b.str("00000000-0000-0000-0000-000000000000"); // template content identity: none
            b.bool(false); // trial
            b.zz32(40); // rewind history
            b.bool(true); // server authoritative block breaking
            b.i64_le(day_time as i64); // time
            b.zz32(0); // enchantment seed
            super::custom_blocks::write_definitions(b, BLOCK_DEFINITIONS);
            b.str(&Uuid::new_v4().to_string());
            b.bool(true); // server authoritative inventory
            b.str(super::VERSION_NAME);
            b.bytes(&[0x0a, 0x00, 0x00]); // property data: empty compound
            b.u64_le(0); // block state checksum
            b.bytes(&[0; 16]); // world template id
            b.bool(false); // client side generation
            b.bool(true); // block network ids are hashes
            b.bool(false); // server authoritative sound
            b.bool(true); // server join information present
            b.bool(false);
            b.bool(false);
            b.bool(false);
            b.bool(true); // managed chat join info
            b.bool(false);
            b.str("");
            b.str("");
            b.str("");
            b.str("");
        });
        // What entities have besides their metadata, then the same for plugin models (their
        // pose and spin).
        for d in super::properties::definitions() {
            self.send(SYNC_ACTOR_PROPERTY, |b| crate::nbt::write_bedrock_network(&d, b));
        }
        let models = crate::plugin::content::get().map_or(&[][..], |r| &r.models[..]);
        for m in models.iter().filter(|m| m.leads()) {
            self.send(SYNC_ACTOR_PROPERTY, |b| crate::nbt::write_bedrock_network(&crate::plugin::models::property_definitions(m), b));
        }
        if self.own_hand {
            self.send(SYNC_ACTOR_PROPERTY, |b| crate::nbt::write_bedrock_network(&super::hand::property_definitions(None), b));
        }
        if self.own_hull {
            self.send(SYNC_ACTOR_PROPERTY, |b| crate::nbt::write_bedrock_network(&super::hull::property_definitions(), b));
        }
        let looks = crate::plugin::item_looks::things();
        if looks > 0 {
            self.send(SYNC_ACTOR_PROPERTY, |b| crate::nbt::write_bedrock_network(&super::hand::property_definitions(Some(looks)), b));
        }
        let paintings = crate::plugin::content::get().map_or(&[][..], |r| r.paintings());
        let shapes = || crate::plugin::mobs::shapes_of(crate::plugin::content::get().map_or(&[][..], |r| r.mobs()));
        for s in shapes() {
            self.send(SYNC_ACTOR_PROPERTY, |b| crate::nbt::write_bedrock_network(&crate::plugin::shapes::property_definitions(s), b));
        }
        self.flush_batch();
        // A sub-client shares the item registry its primary player was sent (Mojang's server
        // sends it once per connection).
        if self.split.sub == 0 {
            let reg = self.shared.item_registry_in(&self.language());
            self.send_raw_batch(reg);
        }
        let bio = self.shared.biomes.clone();
        self.send_raw_batch(bio);
        // What armour can be trimmed with (the smithing table, and trims worn by anyone).
        self.send(TRIM_DATA, super::item::trim_data);
        // Mojang's list of entity types, with those of plugins' models and mobs added.
        let own = [
            self.own_hand.then_some((super::hand::ACTOR, super::hand::RID)),
            (looks > 0).then_some((super::hand::LOOK, super::hand::LOOK_RID)),
            self.own_hull.then_some((super::hull::ACTOR, super::hull::RID)),
        ];
        let own: Vec<(&str, i32)> = own.into_iter().flatten().collect();
        self.send(AVAILABLE_ACTOR_IDENTIFIERS, |b| crate::nbt::write_bedrock_network(&crate::plugin::models::actor_identifiers(&own, models, shapes(), paintings), b));
        self.send(CAMERA_PRESETS, super::camera::presets);
        self.send(CAMERA_AIM_ASSIST_PRESETS, super::camera::aim_assist);
        self.send(CAMERA_SPLINE, |b| b.uvar(0)); // none
        self.send(SYNC_WORLD_CLOCKS, |b| {
            b.uvar(1); // initialise the registry
            b.uvar(1);
            b.uvar64(OVERWORLD_CLOCK);
            b.str("minecraft:overworld");
            b.zz32(day_time);
            b.bool(false); // not paused
            b.uvar(CLOCK_MARKERS.len() as u32);
            for &(id, name, time) in CLOCK_MARKERS {
                b.uvar64(id as u64);
                b.str(name);
                b.zz32(time);
                b.bool(true); // a period follows
                b.i32_le(24000);
            }
        });
        self.send(SET_DIFFICULTY, |b| b.uvar(difficulty as u32));
        self.send(SET_COMMANDS_ENABLED, |b| b.bool(true));
        self.own_setup();

        // Player list: this player first, then everyone already online. The player's own
        // entry carries their skin marked not to replace the one their game has equipped.
        let me = PlayerSnapshot {
            id: self.id,
            uuid: self.own_id,
            name: self.name.clone(),
            edition: Edition::Bedrock,
            pos: self.pos,
            gamemode: self.gamemode,
            properties: Vec::new().into(),
            bedrock: self.profile.clone(),
            skin: self.profile.as_ref().and_then(|p| p.skin.own_view()),
            equipment: Arc::new(Default::default()),
            look: Default::default(),
            attrs: Default::default(),
            dim: self.dim,
            shoulders: [None; 2], on_body: None,
            list_name: None,
            list_order: 0,
            shown_name: None,
            op: false,
            chat_key: None,
        };
        self.player_list_add(std::iter::once(&me).chain(join.others.iter()));
        Ok(())
    }

    /// Rain and thunder LevelEvents (no position).
    fn weather_event(&mut self, ev: i32, data: i32) {
        self.send(LEVEL_EVENT, |b| {
            b.zz32(ev);
            b.vec3(0.0, 0.0, 0.0);
            b.zz32(data);
        });
    }

    // ---------- this player's skin, for Java viewers ----------

    /// The language of this player's game, as `vanilla::languages` names it.
    fn language(&self) -> String {
        crate::vanilla::languages::named(&self.tune.tuner.device.language)
    }

    /// Tell the game which language this player speaks, before it joins, and read in it.
    fn say_language(&mut self) {
        let language = self.language();
        self.reads = Some(language.as_str().into()).filter(|_| language != "en_us");
        self.game.send(ToGame::Speaks { uuid: self.uuid, language });
        self.say_game();
    }

    /// The game it has joined may be on another machine than the one that was asked: that one hears the same.
    fn plays_in(&mut self, join: &crate::game::JoinInfo) {
        if let Some(g) = &join.game {
            self.game = g.clone();
            self.say_language();
        }
    }

    /// The same for what this player plays with.
    fn say_game(&mut self) {
        let device = &self.tune.tuner.device;
        let controls = match device.input_mode as u32 {
            INPUT_MODE_TOUCH => Controls::Touch,
            INPUT_MODE_GAMEPAD => Controls::Controller,
            _ => Controls::Keyboard,
        };
        let game = PlayedOn { version: device.game_version.clone(), brand: String::new(), device: device.os_name().into(), controls };
        self.game.send(ToGame::PlaysOn { uuid: self.uuid, game: Arc::new(game) });
    }

    /// The profile properties this player joins with: its skin as Java clients take it,
    /// when that was signed before, else nothing (Java clients then draw a default skin
    /// until `sign_skin` has had it signed).
    fn java_skin(&mut self) -> Arc<[crate::java::auth::Property]> {
        self.unsigned_skin = None;
        let none = || Vec::new().into();
        let Some(skins) = crate::skin::service().filter(|s| s.bedrock_to_java()) else { return none() };
        let Some(profile) = &self.profile else { return none() };
        // The built-in skin is what Java clients would draw anyway.
        if profile.skin == *super::skin::default_skin() {
            return none();
        }
        let Some(java) = super::skin::java_form(&profile.skin.encoded()) else {
            log::debug!("{}'s skin cannot be shown to Java players", self.name);
            return none();
        };
        match skins.signed_cached(&crate::skin::java_key(&java)) {
            Some(p) => vec![p].into(),
            None => {
                self.unsigned_skin = Some(java);
                none()
            }
        }
    }

    /// Once joined: have the skin signed off this task, and hand it to the game when it is
    /// back. Nothing is uploaded before a Java player is there to see it.
    fn sign_skin(&mut self) {
        self.skin_task = None;
        let Some(java) = self.unsigned_skin.take() else { return };
        let Some(skins) = crate::skin::service().filter(|s| s.can_sign()) else { return };
        let (game, id, name) = (self.game.clone(), self.id, self.name.clone());
        let xuid = self.profile.as_ref().map(|p| p.xuid.clone()).unwrap_or_default();
        self.skin_task = Some(SkinTask(tokio::spawn(async move {
            skins.java_viewer().await;
            if let Ok(Some(p)) = tokio::task::spawn_blocking(move || skins.sign(&java, &xuid, &name)).await {
                game.send(ToGame::SetSkin { id, bedrock: None, java: Some(vec![p].into()) });
            }
        })));
    }

    /// The player changed skins while playing: Bedrock viewers get the new one at once,
    /// Java viewers once it is signed.
    fn change_skin(&mut self, skin: super::skin::Skin) {
        const EVERY: Duration = Duration::from_secs(5);
        if self.skin_changed.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        self.skin_changed = Some(Instant::now());
        let Some(encoded) = skin.encoded() else { return };
        let Some(old) = self.profile.clone() else { return };
        // The profile is what a live update carries over.
        self.profile = Some(Arc::new(BedrockProfile { skin: encoded.clone(), xuid: old.xuid.clone(), platform: old.platform, device_id: old.device_id.clone(), sub: old.sub }));
        let java = self.java_skin();
        self.game.send(ToGame::SetSkin { id: self.id, bedrock: Some(encoded), java: (!java.is_empty()).then_some(java) });
        self.sign_skin();
    }

    // ---------- other players ----------

    /// PlayerList entries (with skins), in batches of a bounded size.
    fn player_list_add<'a>(&mut self, players: impl Iterator<Item = &'a PlayerSnapshot>) {
        let mut pending = Vec::new();
        let mut joined = Vec::new();
        let mut bytes = 0;
        let mut players = players.peekable();
        while let Some(p) = players.next() {
            bytes += skin_of(p).len();
            pending.push(list_entry(p));
            if p.id != self.id {
                self.listed.insert(p.id, p.uuid);
            }
            joined.push((p.id, p.name.to_string()));
            if bytes >= SKIN_BYTES_PER_BATCH || players.peek().is_none() {
                self.send_listed(std::mem::take(&mut pending));
                bytes = 0;
            }
        }
        for (id, name) in joined {
            self.score_holder_joined(&name, id);
        }
    }

    /// One PlayerList packet, in a batch of its own around the skins as they were compressed for
    /// everybody.
    fn send_listed(&mut self, list: Vec<Listed>) {
        let mut own = Vec::new();
        own.uvar(PLAYER_LIST | split::addressee(self.split.sub));
        own.uvar(list.len() as u32);
        // The packets of a sub-client travel in batches of another player, and before the
        // client agreed to compression nothing is compressed.
        if self.split.sub != 0 || !self.compression {
            for e in &list {
                own.bytes(&e.before);
                own.bytes(&e.skin.encoded());
                own.bytes(&e.after);
            }
            self.batch.uvar(own.len() as u32);
            self.batch.extend_from_slice(&own);
            self.flush_batch();
            return;
        }
        self.flush_batch();
        if self.stage != Stage::Playing {
            log::debug!("bedrock {}: sent the player list ({} entries)", self.link.peer(), list.len());
        }
        let len = own.len() + list.iter().map(|e| e.before.len() + e.skin.len() + e.after.len()).sum::<usize>();
        let mut head = Vec::with_capacity(128);
        head.uvar(len as u32);
        head.extend_from_slice(&own);
        let mut out = vec![ID_GAME, 0x00];
        let mut pieces = Vec::with_capacity(list.len() * 2 + 1);
        for e in list {
            head.extend_from_slice(&e.before);
            stored_block(&head, &mut out);
            pieces.push(Piece::Own(std::mem::take(&mut out)));
            head.clear();
            head.extend_from_slice(e.skin.rest());
            head.extend_from_slice(&e.after);
            pieces.push(Piece::Skin(e.skin));
        }
        stored_block(&head, &mut out);
        out.extend_from_slice(&FINAL_BLOCK);
        pieces.push(Piece::Own(out));
        if self.seal.is_none() && self.link.takes_pieces() {
            self.link.send_pieces(pieces);
        } else {
            self.send_sealed(link::joined(&pieces));
        }
    }

    /// Another name for a player in the list: their entry goes out again, whole, and takes the
    /// place of the one the client has.
    fn rename_listed(&mut self, p: &PlayerSnapshot) {
        let own = p.id == self.id;
        if !own && !self.listed.contains_key(&p.id) {
            return;
        }
        let mut p = p.clone();
        if own {
            p.uuid = self.own_id;
            p.skin = self.profile.as_ref().and_then(|p| p.skin.own_view());
        } else if let Some(o) = self.others.get_mut(&p.id) {
            o.list_name = p.list_name.clone();
        }
        self.send_listed(vec![list_entry(&p)]);
    }

    /// Another name above a player's head.
    fn shown_name(&mut self, id: i32, name: Option<&Arc<str>>) {
        let Some(o) = self.others.get_mut(&id) else { return };
        o.shown_name = name.cloned();
        let name = name.unwrap_or(&o.name).clone();
        if self.stage != Stage::Playing {
            return;
        }
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(1);
            meta(b, 4, META_T_STRING); // the name tag
            b.str(&name);
            b.uvar(0); // entity properties: ints
            b.uvar(0); // floats
            b.uvar64(0); // tick
        });
    }

    fn player_list_remove(&mut self, uuid: &Uuid) {
        self.send(PLAYER_LIST, |b| {
            b.uvar(1);
            b.uvar(0); // remove
            b.u8(1); // legacy action byte: remove
            b.b_uuid(uuid);
        });
    }

    /// Spawn another player's body. Its PlayerList entry (and so its skin) must come first.
    fn add_player(&mut self, p: &PlayerSnapshot) {
        let gm = game_type(p.gamemode);
        let (player, command, extra) = cmd::rank(p.op);
        let bedrock = p.edition == crate::game::Edition::Bedrock;
        let turning = survival::blocks(&p.look, 0, bedrock);
        let body = survival::other_body(&p.look, 0, bedrock, turning);
        self.bodies.insert(p.id, survival::Shown { turning, sent: Some(body.key(p.look.bedrock)), ..Default::default() });
        // The body of a split-screen sub-client is sent "from" that sub-client, as Mojang's
        // server does, so the console it plays on knows it for one of its own players.
        self.send(ADD_PLAYER | split::from_sub(p.bedrock.as_ref().map_or(0, |b| b.sub)), |b| {
            b.b_uuid(&p.uuid);
            b.str(&p.name);
            b.uvar64(p.id as u64);
            b.str(""); // platform chat id
            b.vec3(p.pos.x as f32, p.pos.y as f32, p.pos.z as f32);
            b.vec3(0.0, 0.0, 0.0); // velocity
            b.f32_le(p.pos.pitch);
            b.f32_le(p.pos.yaw);
            b.f32_le(p.pos.yaw); // head yaw
            super::item::write_instance(b, &p.equipment[0], 0); // held item
            b.zz32(gm);
            put_player_metadata(b, p.shown_name.as_ref().unwrap_or(&p.name), &body, survival::scale_of(p), p.look.bedrock);
            b.uvar(0); // entity properties: ints
            b.uvar(0); // floats
            // Ability data
            b.i64_le(p.id as i64);
            b.u8(player);
            b.u8(command);
            b.uvar(1);
            b.u16_le(1); // base layer
            b.u32_le(ABILITY_ALL); // every ability is set by this layer
            b.u32_le(ABILITY_SURVIVAL | extra);
            b.f32_le(0.05);
            b.f32_le(1.0);
            b.f32_le(0.1);
            b.uvar(0); // entity links
            b.bool(false); // not riding a block
            b.str(p.bedrock.as_ref().map_or("", |b| b.device_id.as_str()));
            b.i32_le(p.bedrock.as_ref().map_or(-1, |b| b.platform));
        });
        let eq = p.equipment.clone();
        self.equipment(p.id, &eq);
        if p.shoulders.iter().any(Option::is_some) {
            self.show_shoulders(p.id, p.shoulders, p.pos, true);
        }
        self.dress(p.id, p.on_body.as_ref(), p.pos, true);
        self.tell_below_name(&p.name, true);
    }

    /// Take another player's body away, and what sat on it.
    fn hide_player(&mut self, id: i32) {
        self.forget_links(id);
        self.bodies.remove(&id);
        if self.others.remove(&id).is_some() && self.stage == Stage::Playing {
            self.hide_shoulders(id);
            self.undress(id);
            self.send(REMOVE_ACTOR, |b| b.zz64(id as i64));
        }
    }

    /// Show what is on a player's shoulders now: a parrot actor seated on the player for each
    /// (`delay`: the player is new to this client, which needs a moment before the seat link).
    fn show_shoulders(&mut self, player: i32, new: [Option<crate::game::Shoulder>; 2], pos: Pos, delay: bool) {
        let old = self.shoulders.get(&player).copied().unwrap_or([None; 2]);
        for i in 0..2 {
            if old[i] == new[i] {
                continue;
            }
            if let Some(o) = old[i] {
                self.delayed_links.retain(|d| d.1 != o.actor);
                self.send(REMOVE_ACTOR, |b| b.zz64(o.actor as i64));
            }
            if let Some(n) = new[i] {
                let (add, link) = super::mobs::shoulder_parrot(n.actor, player, n.variant, i == 0, [pos.x as f32, pos.y as f32, pos.z as f32]);
                self.send(ADD_ACTOR, |b| b.extend_from_slice(&add));
                if delay {
                    self.delayed_links.push((Instant::now() + Duration::from_millis(500), n.actor, link));
                } else {
                    self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&link));
                }
            }
        }
        if new.iter().any(Option::is_some) {
            self.shoulders.insert(player, new);
        } else {
            self.shoulders.remove(&player);
        }
    }

    /// Take a player's shoulder parrots off this client (the player leaves or is redrawn).
    fn hide_shoulders(&mut self, player: i32) {
        if let Some(old) = self.shoulders.remove(&player) {
            for o in old.into_iter().flatten() {
                self.delayed_links.retain(|d| d.1 != o.actor);
                self.send(REMOVE_ACTOR, |b| b.zz64(o.actor as i64));
            }
        }
    }

    /// Have a mannequin's skin sent: the one its profile names, looked up off this task when
    /// that takes the network or the disk. Nothing happens when the profile and the layers
    /// shown are the ones the skin was last asked for.
    fn mannequin_skin(&mut self, id: i32, uuid: Uuid, data: &crate::game::mob::data::Synced) {
        let profile = super::mannequin::profile(data).unwrap_or_else(|| Arc::new(crate::nbt::Tag::Compound(Default::default())));
        let parts = super::mannequin::parts(data);
        if self.mannequins.get(&id).is_some_and(|(_, p, l)| **p == *profile && *l == parts) {
            return;
        }
        self.mannequins.insert(id, (uuid, profile.clone(), parts));
        let lookup = super::mannequin::lookup(&profile, parts);
        if super::mannequin::needs_service(&lookup) {
            let tx = self.skins_found.0.clone();
            tokio::task::spawn_blocking(move || {
                let skin = super::mannequin::resolve(&lookup);
                let _ = tx.send((id, profile, parts, skin));
            });
        } else {
            let skin = if let super::mannequin::Source::Own(skin) = lookup.source { Some(skin) } else { None };
            self.delayed_skins.push((Instant::now() + super::mannequin::SKIN_DELAY, (id, profile, parts, skin)));
        }
    }

    /// Send the mannequin skins that are found and whose moment has come, to mannequins that
    /// are still shown with the profile they were found for.
    fn flush_mannequin_skins(&mut self) {
        while let Ok(found) = self.skins_found.1.try_recv() {
            self.delayed_skins.push((Instant::now() + super::mannequin::SKIN_DELAY, found));
        }
        if self.delayed_skins.is_empty() {
            return;
        }
        let now = Instant::now();
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.delayed_skins).into_iter().partition(|d| d.0 <= now);
        self.delayed_skins = wait;
        for (_, (id, profile, parts, skin)) in due {
            let Some((uuid, p, l)) = self.mannequins.get(&id) else { continue };
            if !Arc::ptr_eq(p, &profile) || *l != parts || !self.mobs.contains_key(&id) {
                continue;
            }
            let uuid = *uuid;
            let skin = skin.as_ref().unwrap_or(super::skin::default_skin());
            let (entry, remove) = super::mannequin::skin_entry(&uuid, id, skin);
            self.send_listed(vec![entry]);
            self.send(PLAYER_LIST, |b| b.extend_from_slice(&remove));
        }
    }

    /// Send the seat links whose moment has come.
    fn flush_delayed_links(&mut self) {
        if self.delayed_links.is_empty() {
            return;
        }
        let now = Instant::now();
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.delayed_links).into_iter().partition(|d| d.0 <= now);
        self.delayed_links = wait;
        for (_, _, link) in due {
            self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&link));
        }
    }

    /// Play the animations of foxes that hold displays once more, a moment after they came:
    /// an actor the client has not set up yet may miss them.
    fn flush_replays(&mut self) {
        let now = Instant::now();
        if now >= self.replay_round.0 && self.replay_round.1.is_empty() {
            let (nth, me) = (self.replay_round.2.wrapping_add(1), self.pos);
            let mut all: Vec<i32> = self.mobs.iter().filter(|(_, m)| m.held.is_some()).map(|(id, _)| id).collect();
            all.retain(|id| {
                let Some(m) = self.mobs.get_mut(id) else { return false };
                let beside = (m.pos[0] - me.x).powi(2) + (m.pos[1] - me.y).powi(2) + (m.pos[2] - me.z).powi(2) < BESIDE * BESIDE;
                m.held.as_mut().is_some_and(|told| told.is_due(beside, nth.wrapping_add(*id as u32)))
            });
            // (Those of a ship one after the other: what they are told is the same.)
            all.sort_unstable_by_key(|id| std::cmp::Reverse(*id));
            self.replay_round = (now + REPLAY_ALL, all, nth);
        }
        let round = &mut self.replay_round.1;
        if !round.is_empty() {
            let these = round.split_off(round.len().saturating_sub(REPLAY_AT_ONCE));
            let again = |id: &i32| self.mobs.get(id).and_then(|m| Some(m.held.as_ref()?.again(super::mobs::actor(*id, m)).collect::<Vec<_>>())).unwrap_or_default();
            let mut list = these.iter().rev().flat_map(again).collect();
            super::held::together(&mut list);
            self.send_all(list);
        }
        if self.replays.is_empty() {
            return;
        }
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.replays).into_iter().partition(|d| d.0 <= now);
        self.replays = wait;
        let play = |id: i32| self.mobs.get(&id).and_then(|m| Some(m.held.as_ref()?.play(super::mobs::actor(id, m)))).unwrap_or_default();
        let mut list = due.into_iter().flat_map(|d| play(d.1)).collect();
        super::held::together(&mut list);
        self.send_all(list);
    }

    /// The blocks near the player are there for them, where whole pieces of a structure are seen.
    fn flush_near(&mut self) {
        if !self.any_under {
            self.looked_from = None;
            return;
        }
        let eye = [self.pos.x, self.pos.y, self.pos.z];
        let was = self.looked_from.replace(eye).unwrap_or(eye);
        // (Who falls is to land on something: where they are some ticks on counts too.)
        let fall = ((was[1] - eye[1]) * 8.0).clamp(0.0, 24.0);
        let (mut any, mut turned) = (false, Vec::new());
        for (id, m) in self.mobs.iter().filter(|m| m.1.is_under()) {
            any = true;
            turned.extend(m.comes_near(eye, fall).map(|near| (id, near)));
        }
        self.any_under = any;
        for (id, near) in turned {
            let list = self.mobs.get_mut(&id).map(|m| super::mobs::set_near(id, m, near)).unwrap_or_default();
            self.send_all(list);
        }
    }

    /// Mobs that this client comes to see at once.
    fn show_mobs<'a>(&mut self, list: impl IntoIterator<Item = &'a crate::game::mob::track::MobSpawn>) {
        let mut poses = Vec::new();
        for m in list {
            self.show_mob(m, &mut poses);
        }
        super::held::together(&mut poses);
        self.send_all(poses);
    }

    /// Spawn a mob on this client (types Bedrock cannot show are skipped). The animations of what
    /// holds a display go to `poses`: the blocks of a ship have the same ones.
    fn show_mob(&mut self, m: &crate::game::mob::track::MobSpawn, poses: &mut Vec<(u32, Vec<u8>)>) {
        if crate::game::mob::types::get(m.ty).bedrock.is_empty() && m.data.shape.is_none() || super::mobs::not_shown(m) || self.mobs.contains_key(&m.id) {
            return;
        }
        // Item frames are blocks here, and paintings have a packet of their own.
        if self.show_decor(m) {
            return;
        }
        let mut shown = super::mobs::Shown::of(m, self.own_hand);
        shown.dim = self.dim.bedrock_id();
        shown.own_hull = self.own_hull;
        shown.any_pose = self.java_look && self.look_parts.stands;
        if shown.paddles != [false; 2] && !self.rowing.contains(&m.id) {
            self.rowing.push(m.id);
        }
        let mannequin = m.ty == crate::game::mob::types_gen::id::MANNEQUIN;
        let mut body = super::mobs::come_held(m.id, &mut shown).unwrap_or_else(|| {
            let mut body = match shown.form {
                Form::Hidden => Vec::new(),
                _ if mannequin => super::mobs::add_mannequin(m),
                _ => super::mobs::add_actor(m, shown.in_hand()),
            };
            body.extend(super::mobs::dress(m.id, &m.data, &shown));
            body
        });
        if shown.held.is_some() {
            self.replays.push((Instant::now() + REPLAY, m.id));
            poses.extend(body.extract_if(.., |p| p.0 == ANIMATE_ENTITY));
        }
        self.any_under |= shown.is_under();
        self.mobs.insert(m.id, shown);
        for (pid, body) in body {
            self.send(pid, |b| b.extend_from_slice(&body));
        }
        if mannequin {
            self.mannequins.remove(&m.id);
            self.mannequin_skin(m.id, m.uuid, &m.data);
        }
        self.mirror_seen(m);
        if m.ty == crate::game::mob::types_gen::id::ENDER_DRAGON {
            for (pid, body) in super::mobs::dragon_parts(m.id, m.pos) {
                self.send(pid, |b| b.extend_from_slice(&body));
            }
        }
        if !m.passengers.is_empty() {
            self.rides.insert(m.id, (m.passengers.clone(), m.seats.clone()));
            self.sync_links(m.id);
        }
    }

    /// Those who sit on something of what was shown take their seats.
    fn seat_shown(&mut self, shown: &[crate::game::mob::track::MobSpawn]) {
        let last = crate::game::mob::track::last_riders(shown);
        for m in shown {
            if let Some(v) = m.vehicle
                && last.get(&v) == Some(&m.id)
                && self.mobs.contains_key(&v)
            {
                self.rides.insert(v, (m.vehicle_passengers.to_vec(), m.vehicle_seats.to_vec()));
                self.sync_links(v);
            }
        }
    }

    /// Mobs that were shown before the holder of their lead (a fence knot is younger than
    /// what hangs on it, and mobs are shown oldest first): their actor data names an actor
    /// the client did not have yet, so it is sent again now that it has it.
    fn retie(&mut self, shown: &[crate::game::mob::track::MobSpawn]) {
        for m in shown {
            if m.leash.is_some_and(|h| h > m.id && self.mobs.contains_key(&h)) && self.mobs.contains_key(&m.id) {
                let (pid, body) = super::mobs::actor_data(m);
                self.send(pid, |b| b.extend_from_slice(&body));
            }
        }
    }

    /// Whether this client has an actor for an entity id (a shown mob, a player here, itself).
    fn shows(&self, id: i32) -> bool {
        id == self.id || self.mobs.get(&id).is_some_and(|m| m.form != Form::Hidden) || self.others.contains_key(&id)
    }

    /// Seat (or unseat) the riders of a shown mob so the client matches the server: links for
    /// riders it shows, with their seat offsets (players stand at eye height on Bedrock).
    fn sync_links(&mut self, vehicle: i32) {
        let (want, seats) = self.rides.get(&vehicle).cloned().unwrap_or_default();
        let have = self.linked.remove(&vehicle).unwrap_or_default();
        let shown_vehicle = self.mobs.get(&vehicle).is_some_and(|m| m.form != Form::Hidden);
        match want.iter().position(|&p| p == self.id) {
            Some(seat) if shown_vehicle => self.set_vehicle(Some((vehicle, seat == 0))),
            _ if self.vehicle.is_some_and(|(v, _)| v == vehicle) => self.set_vehicle(None),
            _ => {}
        }
        let actor = self.mobs.get(&vehicle).map_or(vehicle, |m| super::mobs::actor(vehicle, m));
        // (Type 0 is a boat: a vehicle that is not shown has none.)
        let vehicle_ty = self.mobs.get(&vehicle).map_or(u16::MAX, |m| m.ty);
        for &p in &have {
            if (!want.contains(&p) || !shown_vehicle) && self.shows(p) {
                self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&super::mobs::link(actor, p, 0)));
                self.got_off(p);
            }
        }
        if !shown_vehicle {
            return;
        }
        // Whoever stays is linked again when someone gets on or off (BDS 1.26.71). (Displays are
        // told of where they are instead.)
        let sits = |c: &Conn, p: i32| c.shows(p) && !c.mobs.get(&p).is_some_and(|m| crate::game::mob::far::goes_alone(m.ty));
        let relink = have.iter().ne(want.iter().filter(|&&p| sits(self, p)));
        let mut now = Vec::new();
        for (i, &p) in want.iter().enumerate() {
            if !sits(self, p) {
                continue;
            }
            let rider = self.mobs.get(&p).map(|m| m.ty);
            let seat = super::mobs::seat(vehicle_ty, i, want.len(), rider).unwrap_or_else(|| {
                // Java's place, a player standing at eye height.
                let seat = seats.get(i).copied().unwrap_or_default();
                let mut seat = self.mobs.get(&vehicle).map_or(seat, |m| m.seat(seat));
                seat[1] += match rider {
                    None => EYE as f32 + super::mobs::player_seat_lift(vehicle_ty),
                    // A minecart riding something has its own origin that much higher.
                    Some(ty) => super::mobs::y_offset(ty) as f32,
                };
                seat
            });
            if let Some(body) = super::mobs::seat_data(p, seat, vehicle_ty, self.seats_sent.entry(p).or_insert_with(super::mobs::no_seat)) {
                self.send(SET_ACTOR_DATA, |b| b.extend_from_slice(&body));
            }
            if relink {
                if p == self.id
                    && let Some(m) = self.mobs.get(&vehicle).filter(|m| super::mobs::is_plugin_seat(m.ty))
                {
                    let body = super::mobs::server_says_off(vehicle, m);
                    self.send(SET_ACTOR_DATA, |b| b.extend_from_slice(&body));
                }
                let kind = if i == 0 { 1 } else { 2 };
                self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&super::mobs::link(actor, p, kind)));
            }
            now.push(p);
            if self.seated.insert(p) {
                self.shield_data(p);
            }
        }
        if !now.is_empty() {
            self.linked.insert(vehicle, now);
        }
    }

    /// Whether what this player rides has a screen of its own (a boat with a chest, a horse).
    fn rides_storage(&self) -> bool {
        use crate::game::mob;
        self.vehicle.and_then(|(v, _)| self.mobs.get(&v)).is_some_and(|m| mob::types::get(m.ty).is_a(mob::types_gen::base::ABSTRACTCHESTBOAT) || mob::gear::has_screen(m.ty))
    }

    /// What this player rides changed.
    fn set_vehicle(&mut self, v: Option<(i32, bool)>) {
        if self.vehicle.map(|v| v.0) != v.map(|v| v.0) {
            self.predicts_vehicle = false;
            self.paddles_sent = (false, false);
            self.steer_sent = None;
            self.ride_jump = None;
            self.wants_off = false;
            // Whoever gets on or off starts anew: what is still held comes with the next input.
            if self.ride_sent.take().is_some() {
                self.game.send(ToGame::Input { id: self.id, keys: 0, stick: [0.0; 2], server: false });
            }
        }
        self.vehicle = v;
        let seat = v.and_then(|(v, _)| self.mobs.get(&v)).is_some_and(|m| !super::mobs::has_hearts(m.ty));
        self.seat_hearts(seat);
    }

    /// The client asked to get off what it rides. Its game does so by the jump key, too, where
    /// Java's gets off by sneaking alone; on a plugin's seat that key is the plugin's (to climb, to
    /// brake), so there the input of this tick decides (`settle_off`).
    fn leave_vehicle(&mut self) {
        if self.vehicle.and_then(|(v, _)| self.mobs.get(&v)).is_some_and(|m| super::mobs::is_plugin_seat(m.ty)) {
            self.wants_off = true;
        } else {
            self.game.send(ToGame::Dismount { id: self.id });
        }
    }

    /// Whoever asked to leave a plugin's seat gets off, unless it was the jump key: then they are
    /// told that they still sit, since the client may have got up by itself.
    fn settle_off(&mut self, jump: bool) {
        use crate::game::mob::vehicle::boat::key;
        if !std::mem::take(&mut self.wants_off) {
            return;
        }
        let Some((v, first)) = self.vehicle else { return };
        // (Let go of in the same tick: it was held by the input before.)
        if !jump && self.ride_sent.is_none_or(|s| s.0 & key::JUMP == 0) {
            self.game.send(ToGame::Dismount { id: self.id });
            return;
        }
        let actor = self.mobs.get(&v).map_or(v, |m| super::mobs::actor(v, m));
        let link = super::mobs::link(actor, self.id, if first { 1 } else { 2 });
        self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&link));
    }

    /// The vehicle part of the client's input: a boat in this player's hands is moved by the
    /// client when it predicts its vehicle (the input then carries where the boat is), and by
    /// the server from the keys held when it does not.
    fn vehicle_input(&mut self, has: impl Fn(u32) -> bool, at: [f32; 3], stick: [f32; 2], touch_classic: bool, rot: Option<(f32, f32)>) {
        use crate::game::mob::vehicle::boat::key;
        let stick = stick.map(|v| if v.is_nan() { 0.0 } else { v.clamp(-1.0, 1.0) });
        let jump = has(INPUT_JUMP_DOWN) || has(INPUT_JUMP_CURRENT_RAW);
        self.settle_off(jump);
        let keys = |stick: [f32; 2]| {
            let held = [(jump, key::JUMP), (stick[1] > 0.0, key::UP), (stick[1] < 0.0, key::DOWN), (stick[0] > 0.0, key::LEFT), (stick[0] < 0.0, key::RIGHT), (has(INPUT_SPRINT_DOWN), key::SPRINT)];
            held.iter().filter(|h| h.0).fold(0, |all, h| all | h.1)
        };
        let Some((v, first)) = self.vehicle else {
            self.predicts_vehicle = false;
            // On foot only the keys count, for data packs that ask what is pressed.
            let sent = (keys(stick), [0.0; 2], false);
            if self.ride_sent.unwrap_or_default() != sent {
                self.ride_sent = Some(sent);
                self.game.send(ToGame::Input { id: self.id, keys: sent.0, stick: sent.1, server: false });
            }
            return;
        };
        let ty = self.mobs.get(&v).map(|m| m.ty);
        let boat = ty.is_some_and(super::mobs::is_boat);
        // In a boat, the two paddle buttons of the classic touch controls stand for the stick
        // (both row ahead).
        let stick = if boat && touch_classic {
            match (has(INPUT_PADDLE_LEFT), has(INPUT_PADDLE_RIGHT)) {
                (true, true) => [0.0, 1.0],
                (true, false) => [-1.0, 0.0],
                (false, true) => [1.0, 0.0],
                _ => [0.0, 0.0],
            }
        } else {
            stick
        };
        // Every rider's walking keys, as Java's PLAYER_INPUT gives them, whatever the seat (a
        // minecart is nudged along its rails by them, plugins read them), and the stick
        // itself: a living mount is moved by the server from its first rider's, unless the
        // client says that it moves the mount.
        let keys = keys(stick);
        let living = ty.is_some_and(|ty| crate::game::mob::types::get(ty).is_a(crate::game::mob::types_gen::base::MOB));
        let predicted = first && living && has(INPUT_CLIENT_PREDICTED_VEHICLE);
        let sent = (keys, stick, first && !boat && !predicted);
        if self.ride_sent != Some(sent) {
            self.ride_sent = Some(sent);
            self.game.send(ToGame::Input { id: self.id, keys, stick, server: sent.2 });
        }
        if !first {
            self.predicts_vehicle = false;
            return;
        }
        let Some(ty) = ty else { return };
        if !boat {
            self.predicts_vehicle = predicted;
            if !predicted {
                self.ride_jump = None;
                return;
            }
            // The client jumps by itself; the others see and hear it when the key goes up.
            self.ride_jump = match (self.ride_jump, jump) {
                (held, true) => Some(held.map_or(0, |h| h + 1)),
                (Some(held), false) => {
                    self.game.send(ToGame::RideJump { id: self.id, scale: held.min(10) * 10 });
                    None
                }
                (None, false) => None,
            };
            let Some((pitch, yaw)) = rot else { return };
            if !(at.iter().all(|c| c.is_finite()) && pitch.is_finite() && yaw.is_finite()) {
                return;
            }
            let pos = [at[0] as f64, at[1] as f64, at[2] as f64];
            if let Some(m) = self.mobs.get_mut(&v) {
                (m.pos, m.yaw, m.head_yaw, m.pitch) = (pos, yaw, yaw, pitch);
            }
            self.game.send(ToGame::MoveVehicle { id: self.id, pos, yaw, pitch, on_ground: None });
            return;
        }
        let predicted = has(INPUT_CLIENT_PREDICTED_VEHICLE);
        self.predicts_vehicle = predicted;
        if predicted {
            // The flag can come a tick before the first rotation (just got in).
            let Some((pitch, yaw)) = rot else { return };
            if !(at.iter().all(|c| c.is_finite()) && pitch.is_finite() && yaw.is_finite()) {
                return;
            }
            let pos = [at[0] as f64, at[1] as f64 - super::mobs::y_offset(ty), at[2] as f64];
            let yaw = yaw - super::mobs::yaw_offset(ty);
            if let Some(m) = self.mobs.get_mut(&v) {
                (m.pos, m.yaw, m.head_yaw, m.pitch) = (pos, yaw, yaw, pitch);
            }
            self.game.send(ToGame::MoveVehicle { id: self.id, pos, yaw, pitch, on_ground: None });
            // The paddles as Geyser reads them ("these are flipped").
            let up = has(INPUT_UP);
            let paddles = (up || has(INPUT_PADDLE_RIGHT), up || has(INPUT_PADDLE_LEFT));
            if paddles != self.paddles_sent {
                self.paddles_sent = paddles;
                self.game.send(ToGame::Paddle { id: self.id, left: paddles.0, right: paddles.1 });
            }
            self.steer_sent = None;
        } else {
            // The keys, as Geyser's own boat simulation reads them.
            let [x, y] = stick;
            let mut keys = 0;
            if y > 0.35 {
                keys |= key::UP;
            }
            if y < -0.35 {
                keys |= key::DOWN;
            }
            if x > 0.35 {
                keys |= key::LEFT;
            }
            if x < -0.35 {
                keys |= key::RIGHT;
            }
            if self.steer_sent != Some(keys) {
                self.steer_sent = Some(keys);
                self.game.send(ToGame::SteerBoat { id: self.id, keys });
            }
        }
    }

    /// Bedrock's rowing animation runs on a time the server counts: every tick, each shown
    /// boat with a moving paddle gets its times (BDS 1.26.71). The boat this client rows itself
    /// is left to it.
    fn tick_rowing(&mut self) {
        if self.rowing.is_empty() {
            return;
        }
        const ROWING_SPEED: f32 = 0.04;
        let own = self.vehicle.filter(|_| self.predicts_vehicle).map(|v| v.0);
        let mut out = Vec::new();
        let mobs = &mut self.mobs;
        self.rowing.retain(|id| {
            let Some(m) = mobs.get_mut(id).filter(|m| m.paddles != [false; 2]) else { return false };
            if Some(*id) != own {
                for side in 0..2 {
                    if m.paddles[side] {
                        m.row_time[side] += ROWING_SPEED;
                    }
                }
                out.push(super::mobs::row_times(*id, m));
            }
            true
        });
        for body in out {
            self.send(SET_ACTOR_DATA, |b| b.extend_from_slice(&body));
        }
    }

    /// An actor went away: forget the seats it had or took.
    fn forget_links(&mut self, id: i32) {
        if self.vehicle.is_some_and(|(v, _)| v == id) {
            self.set_vehicle(None);
        }
        self.rides.remove(&id);
        for p in self.linked.remove(&id).unwrap_or_default() {
            self.got_off(p);
        }
        for l in self.linked.values_mut() {
            l.retain(|&p| p != id);
        }
        self.seated.remove(&id);
        self.seats_sent.remove(&id);
    }

    /// A rider's vehicle no longer carries it: another player stands where they are now.
    fn got_off(&mut self, id: i32) {
        if !self.seated.remove(&id) || self.stage != Stage::Playing {
            return;
        }
        if let Some(o) = self.others.get(&id) {
            self.move_player(id, o.pos);
        }
        self.shield_data(id);
    }

    /// A player became visible: seat them if they ride something shown.
    fn seat_player(&mut self, id: i32) {
        let vehicles: Vec<i32> = self.rides.iter().filter(|(_, r)| r.0.contains(&id)).map(|(v, _)| *v).collect();
        for v in vehicles {
            self.sync_links(v);
        }
    }

    /// A mob this client shows goes, with a dragon's part hit boxes.
    fn hide_mob(&mut self, id: i32, shown: &super::mobs::Shown) {
        self.mannequins.remove(&id);
        self.glides.forget(id);
        let left = self.steps.forget(id).into_iter().map(super::mobs::remove);
        let copies = self.mirror_gone(id);
        self.send_all(left.chain(copies).chain(super::mobs::gone(id, shown)));
    }

    /// What changed on mobs this tick.
    fn mob_updates(&mut self, list: &crate::game::MobUpdates) {
        use super::shared::{Say, Shared};
        use crate::game::mob::track::MobUpdate;
        use crate::net::tune::Pass;
        let shared = list.bedrock.get_or_init(|| Shared::new(list));
        let (full, profile, now) = (self.tune.full_detail(), self.tune.tuner.profile(), Instant::now());
        // (The packets of a second player on one device name that player.)
        let first_player = self.split.sub == 0;
        let (mut picks, mut out, mut reseat, mut held) = (Vec::with_capacity(list.len().min(256)), Vec::new(), Vec::new(), Vec::new());
        let eye = [self.pos.x, self.pos.y, self.pos.z];
        // (`near_by.rs`: and the mob that was last told of that way.)
        let (close, mut heard) = (full && self.mobs_every_tick(), None);
        // The mob that was last told something in its own way: the rest follows after that.
        let mut own = None;
        let mut mirrored = Vec::new();
        let mut at = 0;
        for (i, u) in list.iter().enumerate() {
            let id = u.id();
            if !self.pending_mobs.is_empty()
                && let Some(p) = self.pending_mobs.get_mut(&id)
            {
                keep_current(p, u);
                continue;
            }
            if list.far && matches!(u, MobUpdate::Air { due: false, .. }) {
                continue;
            }
            if let MobUpdate::Near { at, .. } = u {
                if !close || !crate::game::mob::near_by::is_near(at.pos, eye) {
                    continue;
                }
                heard = Some(id);
            }
            let Some(mut shown) = self.mobs.next_mut(id, &mut at) else {
                self.decor_update(u);
                continue;
            };
            if !self.mirrors.is_empty() && self.mirrors.contains_key(&id) && !matches!(u, MobUpdate::Near { .. }) {
                mirrored.push(u);
            }
            // The boat this client moves itself: it knows better where it is.
            if self.predicts_vehicle && self.vehicle == Some((id, true)) && matches!(u, MobUpdate::Move { .. } | MobUpdate::Near { .. } | MobUpdate::Motion { .. } | MobUpdate::Unfelt { .. }) {
                continue;
            }
            if heard == Some(id) && shown.knows(u) {
                continue;
            }
            // (A device that gets fewer updates has a way of its own to wait.)
            let waiting = !full && self.tune.throttle.holds(id);
            if waiting && matches!(u, MobUpdate::Far { .. }) || shown.skips(u, (full && list.far).then_some(eye)) {
                continue;
            }
            // Now, or later merged with the next ones when the mob is far away and this
            // device gets fewer updates.
            if !full {
                let dist2 = match u {
                    MobUpdate::Move { to, .. } => Some((to[0] - self.pos.x).powi(2) + (to[1] - self.pos.y).powi(2) + (to[2] - self.pos.z).powi(2)),
                    _ => None,
                };
                let pass = self.tune.throttle.offer(u, dist2, &profile, now, &mut held);
                for f in held.drain(..) {
                    own = Some(id);
                    self.apply_mob_update(&f, &mut out, &mut reseat);
                }
                if pass == Pass::Hold {
                    continue;
                }
                let Some(again) = self.mobs.get_mut(&id) else { continue };
                shown = again;
            }
            match shared.say(i, u, shown, first_player && own != Some(id)) {
                Say::Nothing => {}
                Say::Packet(n) => picks.push(n),
                Say::Own => {
                    own = Some(id);
                    self.apply_mob_update(u, &mut out, &mut reseat);
                }
            }
        }
        self.send_pieces(&shared.packets, &picks);
        for u in mirrored {
            self.mirror_update(u, &mut out);
        }
        super::held::together(&mut out);
        for (pid, body) in out {
            self.send(pid, |b| b.extend_from_slice(&body));
        }
        for v in reseat {
            self.sync_links(v);
        }
    }

    /// Turn one update of a shown mob into packets (in `out`), those of now: some take their time.
    fn apply_mob_update(&mut self, u: &crate::game::mob::track::MobUpdate, out: &mut Vec<(u32, Vec<u8>)>, reseat: &mut Vec<i32>) {
        match self.glide(u) {
            None => self.tell_mob_update(u, out, reseat),
            Some(Some(now)) => self.tell_mob_update(&now, out, reseat),
            Some(None) => {}
        }
    }

    fn tell_mob_update(&mut self, u: &crate::game::mob::track::MobUpdate, out: &mut Vec<(u32, Vec<u8>)>, reseat: &mut Vec<i32>) {
        use crate::game::mob::track::MobUpdate;
        let id = u.id();
        let Some(shown) = self.mobs.get_mut(&id) else { return };
        let shift = shown.shift;
        super::mobs::update(u, shown, out);
        self.any_under |= shown.is_under();
        if shown.shift != shift && self.linked.contains_key(&id) {
            reseat.push(id);
        }
        self.note_step(id);
        let Some(shown) = self.mobs.get_mut(&id) else { return };
        if std::mem::take(&mut shown.anew) {
            // (First of all: the new actor may have the number of one that was to go.)
            out.splice(..0, self.steps.forget(id).into_iter().map(super::mobs::remove));
            if let Some(told) = shown.held.as_mut() {
                told.came();
                self.replays.push((Instant::now() + REPLAY, id));
            }
            // Who rides it, and what it rides, is linked again.
            self.linked.remove(&id);
            self.seats_sent.remove(&id);
            reseat.push(id);
            for (v, l) in self.linked.iter_mut().filter(|(_, l)| l.contains(&id)) {
                l.retain(|&p| p != id);
                reseat.push(*v);
            }
            if let Some(v) = self.rides.iter().find(|(_, r)| r.0.contains(&id)).map(|(v, _)| *v)
                && !reseat.contains(&v)
            {
                reseat.push(v);
            }
        }
        let Some(shown) = self.mobs.get(&id) else { return };
        if shown.paddles != [false; 2] && matches!(u, MobUpdate::Data { .. }) && !self.rowing.contains(&id) {
            self.rowing.push(id);
        }
        // A mannequin given another profile or other layers (`/data merge`) gets its new skin.
        if let MobUpdate::Data { data, .. } = u
            && let Some(&(uuid, ..)) = self.mannequins.get(&id)
        {
            self.mannequin_skin(id, uuid, data);
        }
        if let MobUpdate::Passengers { list, seats, .. } = u {
            self.rides.insert(id, (list.clone(), seats.clone()));
            reseat.push(id);
        }
    }

    /// Someone's arm swing (of the main hand), with what it is for (`SWING_SOURCES`, or
    /// nothing). `own`: this client is to swing its own arm too.
    fn swing_event(&mut self, id: i32, source: &str, own: bool, offhand: bool) {
        let sees = if id == self.id { own } else { self.others.contains_key(&id) };
        if !sees || self.stage != Stage::Playing {
            return;
        }
        self.send(ANIMATE, |b| {
            b.u8(1); // swing arm
            b.uvar64(id as u64);
            b.f32_le(0.0);
            b.bool(!source.is_empty());
            if !source.is_empty() {
                b.str(source);
            }
            b.u8(offhand as u8);
        });
    }

    /// Someone else's emote. (Everyone's own client plays its own.)
    fn emote_event(&mut self, id: i32, emote: &crate::game::Emote) {
        if id == self.id || !self.others.contains_key(&id) || self.stage != Stage::Playing {
            return;
        }
        self.send(EMOTE, |b| {
            b.uvar64(id as u64);
            b.str(&emote.id);
            b.uvar(emote.ticks);
            b.str(""); // xuid
            b.str(""); // platform id
            b.u8(EMOTE_SERVER_SIDE | if emote.quiet { EMOTE_MUTE_CHAT } else { 0 });
        });
    }

    fn move_player(&mut self, id: i32, p: Pos) {
        let abed = self.others.get(&id).is_some_and(|o| survival::lies(&o.look));
        self.send(MOVE_ACTOR_ABSOLUTE, |b| put_player_move(b, id, p, if abed { EYE_ABED } else { EYE }));
    }

    /// The players who moved this tick. Their packets are made once for everybody, and
    /// compressed once too, although everyone is told of others (`net::pieces`).
    fn player_moves(&mut self, moved: &[crate::game::MoveUpdate], shared: &std::sync::OnceLock<Pieces>) {
        let playing = self.stage == Stage::Playing;
        // (The packets of a second player on one device name that player.)
        let first_player = self.split.sub == 0;
        let mut picks = Vec::with_capacity(moved.len());
        for (i, m) in moved.iter().enumerate() {
            if m.id == self.id {
                continue;
            }
            let Some(o) = self.others.get_mut(&m.id) else { continue };
            let turned = angle_byte(o.pos.yaw) != angle_byte(m.pos.yaw) || angle_byte(o.pos.pitch) != angle_byte(m.pos.pitch);
            o.pos = m.pos;
            // A rider goes where the vehicle goes.
            if !playing || !turned && self.seated.contains(&m.id) {
                continue;
            }
            // (The packets made for everybody are those of players on their feet.)
            if first_player && !survival::lies(&o.look) {
                picks.push(i as u32);
            } else {
                self.move_player(m.id, m.pos);
            }
        }
        let make = || {
            let mut all = Pieces::default();
            for m in moved {
                all.push(|b| super::shared::put_packet(b, MOVE_ACTOR_ABSOLUTE, |b| put_player_move(b, m.id, m.pos, EYE)));
            }
            all
        };
        if !picks.is_empty() {
            self.send_pieces(shared.get_or_init(make), &picks);
        }
    }

    /// Queues packets that were made for everybody.
    fn send_pieces(&mut self, all: &Pieces, picks: &[u32]) {
        if self.compression && all.len_of(picks) >= self.cfg.bedrock.compression_threshold as usize {
            let level = self.level;
            self.splice(|out| all.deflate(picks, level, out));
        } else {
            all.copy(picks, &mut self.batch);
        }
    }

    fn auth_input(&mut self, r: &mut Reader) -> DResult<()> {
        self.flush_delayed_links();
        self.flush_replays();
        self.flush_near();
        self.flush_shield_turns();
        self.flush_mannequin_skins();
        if self.stage == Stage::Playing {
            self.heads_turn();
        }
        self.mirrors_tick();
        self.refresh_locator();
        let pitch = r.f32_le()?;
        let yaw = r.f32_le()?;
        let (x, y, z) = (r.f32_le()?, r.f32_le()?, r.f32_le()?);
        let stick = [r.f32_le()?, r.f32_le()?]; // move vector
        let _head_yaw = r.f32_le()?;
        let n = r.uvar()?;
        if n > INPUT_FLAG_COUNT {
            return Err(DecodeError("too many input flags"));
        }
        let mut flags = 0u128;
        for _ in 0..n {
            let f = r.zz32()?;
            if (0..128).contains(&f) {
                flags |= 1 << f;
            }
        }
        if ![x, y, z, yaw, pitch].iter().all(|v| v.is_finite()) {
            return Err(DecodeError("bad position"));
        }
        // Nobody gets further out than this (as on Java).
        let (x, y, z) = (x.clamp(-3.0e7, 3.0e7), y.clamp(-2.0e7, 2.0e7), z.clamp(-3.0e7, 3.0e7));
        let has = |f: u32| flags & (1u128 << f) != 0;
        if self.stage == Stage::Playing {
            let tick = self.clock.tick();
            self.tell_clock(tick);
        }
        let sneaking = has(INPUT_SNEAKING);
        if sneaking != self.sneaking && self.stage == Stage::Playing {
            self.game.send(ToGame::Sneak { id: self.id, sneaking });
        }
        if std::mem::replace(&mut self.sneaking, sneaking) != sneaking {
            self.own_sneak();
        }
        if self.stage == Stage::Playing {
            if has(INPUT_START_SPRINTING) {
                self.game.send(ToGame::Sprint { id: self.id, on: true });
            }
            if has(INPUT_STOP_SPRINTING) {
                self.game.send(ToGame::Sprint { id: self.id, on: false });
            }
            if has(INPUT_START_FLYING) {
                self.flight.flying = true;
                self.game.send(ToGame::Flying { id: self.id, on: true });
            }
            if has(INPUT_START_GLIDING) {
                self.game.send(ToGame::Glide { id: self.id, on: true });
            }
            if has(INPUT_STOP_GLIDING) {
                self.game.send(ToGame::Glide { id: self.id, on: false });
            }
            if has(INPUT_STOP_FLYING) {
                self.flight.flying = false;
                self.game.send(ToGame::Flying { id: self.id, on: false });
            }
            if has(INPUT_MISSED_SWING) {
                self.game.send(ToGame::Swing { id: self.id, reset: true });
            }
            if has(INPUT_SWAP_OFFHAND) {
                self.hands_swap = true;
                self.game.send(ToGame::SwapHands { id: self.id });
            }
        }
        let fy = feet_y(y);
        // Standing on something: a vertical collision while not moving up.
        let on_ground = has(INPUT_VERTICAL_COLLISION) && fy <= self.pos.y + 1e-4;
        let pos = Pos { x: x as f64, y: fy, z: z as f64, yaw, pitch, on_ground };
        // Inputs sent before the client took a teleport carry its old position (a stale
        // one after a teleport up would count as a fall). Java clients answer with the
        // teleport's id; Bedrock ones flag the first input after it (as Mojang's server
        // expects). Until then positions are ignored; a client that never flags it is
        // believed once it stands at the target, or after two seconds.
        let stale = match self.tp_wait {
            Some((to, n)) => {
                let there = (pos.x - to.x).abs() < 0.5 && (pos.y - to.y).abs() < 0.5 && (pos.z - to.z).abs() < 0.5;
                if has(INPUT_HANDLED_TELEPORT) || there || n >= 40 {
                    self.tp_wait = None;
                    false
                } else {
                    self.tp_wait = Some((to, n + 1));
                    true
                }
            }
            None => false,
        };
        let mut pos = pos;
        if !stale {
            self.look_as_before(&mut pos);
        }
        let moved = (pos.x - self.pos.x).abs() > 1e-4 || (pos.y - self.pos.y).abs() > 1e-4 || (pos.z - self.pos.z).abs() > 1e-4;
        let turned = (pos.yaw - self.pos.yaw).abs() > 0.01 || (pos.pitch - self.pos.pitch).abs() > 0.01;
        // The first input without a step goes on too: the game knows from it that the player
        // stands still (stance.rs).
        let stopped = !stale && std::mem::replace(&mut self.stepping, moved) && !moved;
        if self.stage == Stage::Playing && !stale && (moved || turned || stopped || on_ground != self.pos.on_ground) {
            let near = (pos.x - self.pos.x).abs().max((pos.z - self.pos.z).abs()) <= crate::game::LONGEST_MOVE;
            self.pos = pos;
            self.sees_own();
            let tick = self.clock.moves();
            self.tell_clock(tick);
            self.game.send(ToGame::Move { id: self.id, pos, placed: self.placed, turns: false });
            if moved && near {
                self.update_chunks();
            }
        }
        let input_mode = r.uvar()?;
        if input_mode as i32 != self.tune.tuner.device.input_mode {
            // (They took the controller, or put it down.)
            self.tune.tuner.device.input_mode = input_mode as i32;
            self.say_game();
        }
        r.uvar()?; // play mode
        let interaction_model = r.zz32()?;
        r.skip(8)?; // interact pitch/yaw
        self.input_tick = r.uvar64()?;
        r.skip(12)?; // delta
        if r.bool()? {
            self.auth_item_interaction(r)?;
        }
        if r.bool()? && !self.stack_request(r)? {
            return Ok(()); // unparseable request: the rest of the packet is lost
        }
        if r.bool()? {
            let n = r.uvar()?.min(64);
            let mut started = None;
            for _ in 0..n {
                let action = r.zz32()?;
                let (bx, by, bz) = (r.zz32()?, r.zz32()?, r.zz32()?);
                let face = r.zz32()?;
                // A punch at an item frame's block is a hit on the frame.
                if self.frame_dig((bx, by, bz), action) {
                    // (It may not say that it gave up the block before.)
                    if matches!(action, ACTION_START_BREAK | ACTION_CONTINUE_DESTROY_BLOCK) {
                        if let Some((x, y, z)) = self.digging.leave().filter(|_| self.stage == Stage::Playing) {
                            self.game.send(ToGame::Dig { id: self.id, action: Dig::Abort, x, y, z, face: 0, seq: 0 });
                        }
                    }
                    continue;
                }
                let dig = self.digging.read(action, (bx, by, bz), &mut started);
                if self.stage == Stage::Playing {
                    match action {
                        ACTION_CRACK_BREAK => self.punch_block(bx, by, bz, face),
                        ACTION_STOP_SLEEPING => self.game.send(ToGame::LeaveBed { id: self.id }),
                        _ => {}
                    }
                }
                if let Some(action) = dig {
                    if self.stage == Stage::Playing {
                        self.acts_now();
                        self.game.send(ToGame::Dig { id: self.id, action, x: bx, y: by, z: bz, face: (face as u8).min(5), seq: 0 });
                    }
                }
            }
        }
        // The vehicle the client moves itself: its rotation (pitch, yaw), then its id.
        let rot = if r.bool()? { Some((r.f32_le()?, r.f32_le()?)) } else { None };
        // One who is held still walks nowhere, but the stick is as they hold it.
        let stick = if self.flight.still { raw_stick(r).unwrap_or(stick) } else { stick };
        if self.stage == Stage::Playing {
            // Touch screens: tap to interact (0), a joystick and a crosshair (1), or the classic
            // controls (2), which row with two paddle buttons.
            const INTERACTION_CROSSHAIR: i32 = 1;
            const INTERACTION_CLASSIC: i32 = 2;
            self.no_crosshair = input_mode == INPUT_MODE_TOUCH && interaction_model != INTERACTION_CROSSHAIR;
            let touch_classic = input_mode == INPUT_MODE_TOUCH && interaction_model == INTERACTION_CLASSIC;
            self.vehicle_input(has, [x, y, z], stick, touch_classic, rot);
            self.tick_rowing();
            self.tick_settling();
            self.border_tick();
        }
        Ok(())
    }

    /// A block the player can see changed.
    fn block_changed(&mut self, [x, y, z]: [i32; 3], state: u16, layer: bool) {
        if !layer {
            self.block_changed_crack(x, y, z, state);
        }
        if !self.loaded.contains(&ChunkPos::of_block(x, z)) {
            return;
        }
        let state = self.shown_at([x, y, z], state);
        self.head_changed([x, y, z], state);
        // (A light may stand in water, or have stood in it.)
        self.update_block(x, y, z, state, layer || self.mirages.lights.contains_key(&[x, y, z]));
        if let Some(a) = crate::world::encode::bedrock_block_actor(x, y, z, state, None) {
            self.send(BLOCK_ACTOR_DATA, |b| {
                b.block_pos(x, y, z);
                crate::nbt::write_bedrock_network(&a, b);
            });
            if crate::game::blockfx::bedrock_update_twice(state) {
                self.update_block(x, y, z, state, false);
            }
        }
    }

    fn blocks_changed(&mut self, s: &crate::game::SectionChange) {
        for &(at, state, layer) in &s.blocks {
            self.block_changed(s.pos(at), state, layer);
        }
    }

    /// Tell of what the client's chunks leave out. (It is all plain rock.)
    fn tell_bared(&mut self, list: Vec<crate::game::SectionChange>) {
        for s in list {
            self.changed_together(&s);
        }
    }

    /// Blocks of one cube, in one packet but for those of which there is more to tell.
    fn changed_together(&mut self, s: &crate::game::SectionChange) {
        if !self.loaded.contains(&ChunkPos { x: s.section[0], z: s.section[2] }) {
            // (Nobody digs there any more.)
            for &(at, state, _) in &s.blocks {
                let [x, y, z] = s.pos(at);
                self.block_changed_crack(x, y, z, state);
            }
            return;
        }
        let (own, plain): (Vec<_>, Vec<_>) = s.blocks.iter().map(|b| (s.pos(b.0), b.1, b.2)).partition(|&(at, state, layer)| !self.plainly_told(at, state, layer));
        for (at, state, layer) in own {
            self.block_changed(at, state, layer);
        }
        self.blocks_of_section(s.section, plain);
    }

    /// Whether the client only has to hear what the block at a place is now. (Else something else may be
    /// shown there, it has data, somebody is digging it.)
    fn plainly_told(&self, at: [i32; 3], state: u16, layer: bool) -> bool {
        !(layer
            || self.shown_at(at, state) != state
            || self.mirages.lights.contains_key(&at)
            || self.cracking.contains(at.into())
            || crate::world::encode::bedrock_block_actor(at[0], at[1], at[2], state, None).is_some())
    }

    /// Runs after every turn of the connection's loop: near its player's eyes the client knows all
    /// blocks as they are.
    fn bared_turn(&mut self) {
        let list = self.bared.around(&self.world, [self.pos.x, self.pos.y + EYE, self.pos.z]);
        self.tell_bared(list);
    }

    /// What the client is shown for the block at `pos`, which really is `state`. (An item frame is a
    /// block to it, so there can be no light where one hangs.)
    fn shown_at(&self, pos: [i32; 3], state: u16) -> u16 {
        if !self.mirages.lights.is_empty() && self.decor.frame_at.contains_key(&(pos[0], pos[1], pos[2])) {
            return self.mirages.unlit(pos, state);
        }
        self.mirages.shown(pos, state)
    }

    /// Many blocks changed. Who is shown them all as they are gets the packets made for
    /// everybody.
    fn many_blocks_changed(&mut self, m: &crate::game::ManyBlocks) {
        self.heads.changed = true;
        let frames = &self.decor.frame_at;
        let own_way = self.split.sub != 0
            || !self.falls.is_empty()
            || !self.mirages.no_blocks()
            || !self.mirages.lights.is_empty() && m.any(|at| self.mirages.lights.contains_key(&at))
            || self.border.covers(m)
            || !self.cracking.is_empty() && m.any(|[x, y, z]| self.cracking.contains((x, y, z)))
            || !frames.is_empty() && m.any(|[x, y, z]| frames.contains_key(&(x, y, z)));
        self.draw_churned(m);
        if own_way {
            for s in &m.sections {
                self.changed_together(s);
            }
            self.falls.clear();
            return;
        }
        let shared = m.bedrock.get_or_init(|| super::blocks::Shared::new(&m.sections));
        let level = self.compression.then_some(self.cfg.compression_level);
        if let Some(packed) = shared.pick(&self.loaded, level, &mut self.batch) {
            self.splice(|out| out.extend_from_slice(packed.get().map_or(&[], |p| p)));
        }
    }

    /// Show a block. `layer`: also say what the spot's second block layer holds, which is
    /// water where the block is wet on Java (waterlogged, kelp, seagrass, bubble columns) and
    /// nothing otherwise. The layer keeps what an earlier block left there, and the game
    /// fills it on its own when its player puts a block into water, so it is sent whenever
    /// water was or is involved (`Event::BlockChanged`).
    fn update_block(&mut self, x: i32, y: i32, z: i32, state: u16, layer: bool) {
        self.border_uncover((x, y, z));
        let hash = data::java_to_bedrock()[state as usize];
        // An item frame shown in that block stays while the block is air.
        if hash == data::java_to_bedrock()[0] && self.decor_block_changed((x, y, z)) {
            return;
        }
        match self.falls.remove(&[x, y, z]).filter(|f| self.entities.contains_key(&f.0)) {
            Some((id, landed)) => self.send(UPDATE_BLOCK_SYNCED, |b| put_synced(b, [x, y, z], hash, id, landed)),
            None if self.prompt => self.send(UPDATE_BLOCK, |b| put_prompt(b, [x, y, z], hash, false)),
            None => self.send(UPDATE_BLOCK, |b| put_update(b, [x, y, z], hash, false)),
        }
        if layer {
            self.send(UPDATE_BLOCK, |b| put_update(b, [x, y, z], liquid(state), true));
        }
    }

    /// Go to another dimension: the loading screen, then the new dimension's chunks (the
    /// sequence Bedrock servers such as Dragonfly use).
    fn change_dimension(&mut self, c: &crate::game::DimChange) {
        // Everything shown in the old dimension goes (shoulder parrots first: they ride).
        let seated: Vec<i32> = self.shoulders.keys().copied().collect();
        for p in seated {
            self.hide_shoulders(p);
        }
        self.undress_all();
        let mut gone: Vec<i64> = self.entities.drain().map(|(i, _)| i as i64).collect();
        gone.extend(self.decor.take_actors());
        self.records_end();
        for (i, m) in std::mem::take(&mut self.mobs).iter() {
            if m.form != Form::Hidden {
                gone.push(super::mobs::actor(i, m) as i64);
            }
            gone.extend(m.plate(i).map(|p| p as i64));
            if m.tag.is_some() {
                gone.push(super::mobs::tag_actor(i) as i64);
            }
            if m.ty == crate::game::mob::types_gen::id::ENDER_DRAGON {
                gone.extend((1..=8).map(|k| (i + k) as i64));
            }
        }
        gone.extend(self.steps.clear().into_iter().map(|i| i as i64));
        self.glides.clear();
        gone.extend(self.mirror_actors().map(|i| i as i64));
        self.mirrors.clear();
        gone.extend(self.heads.actors());
        self.heads.clear();
        gone.extend(self.others.drain().map(|(id, _)| id as i64));
        self.bodies.clear();
        for id in gone {
            self.send(REMOVE_ACTOR, |b| b.zz64(id));
        }
        self.no_drawings();
        self.pending_entities.clear();
        self.pending_mobs.clear();
        self.late.clear();
        self.tune.throttle.clear();
        self.churn.clear();
        self.cracking.clear();
        // A change to the dimension the client is in does nothing there. So between two that
        // are one to it (a data pack's own that looks like the Nether, and the Nether) it
        // passes through another one, with a few empty chunks to stand in.
        let (from, to) = (self.dim.bedrock_id(), c.dim.bedrock_id());
        if from == to {
            let by_way_of = if to == 0 { 2 } else { 0 };
            self.show_dimension(by_way_of, c.pos, true);
            self.empty_chunks(by_way_of, c.pos);
        }
        self.dim = c.dim;
        self.world = c.world.clone();
        self.chunks_rx = Some(c.world.chunks_ready());
        self.loaded.clear();
        self.keep.clear();
        self.unveil.clear();
        self.bared.clear();
        self.far_asked.clear();
        self.mirages.clear();
        self.border_forget();
        self.radius_for_world();
        self.center = None;
        self.pos = c.pos;
        let respawn = c.why == Crossing::Rebirth;
        if respawn {
            self.dead = false;
        }
        if self.gamemode != c.gamemode {
            self.game_mode_event(c.gamemode);
        }
        let (p, id) = (c.pos, self.id);
        self.show_dimension(to, p, respawn);
        if respawn {
            self.send(RESPAWN, |b| {
                b.vec3(p.x as f32, (p.y + EYE) as f32, p.z as f32);
                b.u8(1); // ready to spawn
                b.uvar64(id as u64);
            });
        }
        self.own_data();
        if respawn {
            self.own_new_body();
        }
        if Dim::all().any(|d| !d.is_vanilla()) {
            self.tell_last_death(); // it may not count where two are one to the client
        }
        if respawn {
            self.put_again(p);
        } else {
            self.teleport(p);
            self.look_kept = Some(survival::LookKept::new(p.pitch));
        }
        self.update_chunks();
        if self.stage == Stage::Playing {
            let (me, mine, pos) = (self.id, self.my_shoulders, self.pos);
            self.show_shoulders(me, mine, pos, true);
            self.dress_own();
        }
    }

    /// Tell the client of the dimensions besides its three (DimensionData), before anything
    /// happens in one.
    fn own_dimensions(&mut self) {
        // Mojang's server names the behaviour pack that brings a dimension. Clients are never
        // sent those packs, so one id stands for all of the server's data packs.
        const PACK: Uuid = Uuid::from_u128(0x666c_696e_7400_4000_8000_6461_7461_7061);
        let own: Vec<_> = Dim::all().filter_map(|d| Some((d.key(), d.bedrock_custom()?))).collect();
        if own.is_empty() {
            return;
        }
        self.send(DIMENSION_DATA, |b| {
            b.uvar(own.len() as u32);
            for (name, d) in &own {
                b.str(name);
                b.zz32(d.min_y);
                b.zz32(d.height);
                b.zz32(5); // the generator: nothing is generated by the client
                b.zz32(d.id);
                b.b_uuid(&PACK);
                b.str("minecraft:ocean"); // the biome where no chunk says one, as Mojang's server
                b.zz32(d.clouds.unwrap_or(128));
                b.bool(d.clouds.is_some());
            }
        });
    }

    /// The client's own part of a dimension change: the loading screen of its dimension `dim`
    /// with the player at `p`.
    fn show_dimension(&mut self, dim: i32, p: Pos, respawn: bool) {
        self.loading_screen = self.loading_screen.wrapping_add(1);
        let (screen, id) = (self.loading_screen, self.id);
        self.send(CHANGE_DIMENSION, |b| {
            b.zz32(dim);
            b.vec3(p.x as f32, p.y as f32, p.z as f32); // the feet, unlike everywhere else
            b.bool(respawn);
            b.bool(true);
            b.u32_le(screen);
        });
        self.send(STOP_SOUND, |b| {
            b.str("");
            b.bool(false); // stop all: no, the portal sound plays on
            b.bool(false);
        });
        self.send(PLAY_STATUS, |b| b.i32_be(PLAY_STATUS_PLAYER_SPAWN));
        // Since 1.19.50 the server sends the dimension change acknowledgement itself.
        self.send(PLAYER_ACTION, |b| {
            b.uvar64(id as u64);
            b.zz32(14); // dimension change done
            b.block_pos(0, 0, 0);
            b.block_pos(0, 0, 0);
            b.zz32(0);
        });
    }

    /// The chunks around `p` with nothing in them, in `dim`, one of Bedrock's three dimensions.
    fn empty_chunks(&mut self, dim: i32, p: Pos) {
        let c = ChunkPos::of_block(p.x.floor() as i32, p.z.floor() as i32);
        let tail = crate::world::encode::bedrock_nothing(dim);
        for (x, z) in (-3..=3).flat_map(|z| (-3..=3).map(move |x| (c.x + x, c.z + z))) {
            self.send(LEVEL_CHUNK, |b| {
                b.zz32(x);
                b.zz32(z);
                b.zz32(dim);
                b.uvar(0); // sub-chunks
                b.bool(false); // no sub-chunk limit
                b.bool(false); // no blob cache
                b.uvar(0); // blob hashes
                b.uvar(tail.len() as u32);
                b.extend_from_slice(&tail);
                b.bool(false); // no biome update of the client's own
            });
        }
    }

    fn update_chunks(&mut self) {
        let c = ChunkPos::of_block(self.pos.x.floor() as i32, self.pos.z.floor() as i32);
        if self.center == Some(c) {
            return;
        }
        self.center = Some(c);
        let r = self.radius;
        let (bx, by, bz) = (self.pos.x.floor() as i32, self.pos.y.floor() as i32, self.pos.z.floor() as i32);
        self.send(NETWORK_CHUNK_PUBLISHER_UPDATE, |b| {
            b.block_pos(bx, by, bz);
            b.uvar((r * 16) as u32);
            b.u32_le(0);
        });
        // Forget chunks outside the circle (the client drops them on its own).
        self.loaded.retain(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2) <= (r + 1).pow(2));
        self.keep.retain(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2) <= (r + 1).pow(2));
        self.unveil.retain(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2) <= (r + 1).pow(2));
        self.bared.retain(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2) <= (r + 1).pow(2));
        self.records_out_of_view(c, r);
        self.far_asked.retain(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2) <= r * r);
        let real = self.real_radius();
        self.viewer.look_far(&self.world, c, real, r);
        let changes = self.mirages.shades.look_from(c);
        self.shades_changed(changes);
        self.send_missing();
    }

    /// Send what the client lacks of its view, nearest first, and ask for what is not there.
    pub(super) fn send_missing(&mut self) {
        let Some(c) = self.center else { return };
        self.far_more = false;
        let mut want = self.missing_chunks(c);
        want.sort_by_key(|p| (p.x - c.x).pow(2) + (p.z - c.z).pow(2));
        self.send_chunks(&want);
    }

    /// Chunks in the view circle around `c` the client does not have.
    fn missing_chunks(&self, c: ChunkPos) -> Vec<ChunkPos> {
        let r = self.radius;
        let mut want = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                if dx * dx + dz * dz > r * r {
                    continue;
                }
                let p = ChunkPos { x: c.x + dx, z: c.z + dz };
                if self.wants_chunk(c, p) {
                    want.push(p);
                }
            }
        }
        want
    }

    /// Send the chunks of `list` that are ready (the rest follow as they are generated). It is
    /// in the order they are wanted in: a view can be 29,000 chunks, of which no more are looked
    /// at than the connection has room for, and only so many asked for ahead (`FAR_ASKED`).
    fn send_chunks(&mut self, list: &[ChunkPos]) {
        let world = self.world.clone();
        let dim = self.dim.bedrock_id();
        // Near the player the real chunk; further out what it looks like from afar.
        let (real, c) = (self.real_radius(), self.center);
        let near = |p: &ChunkPos| c.is_none_or(|c| (p.x - c.x).abs() <= real && (p.z - c.z).abs() <= real);
        let hurries = self.viewer.hurries();
        let mut list = list.iter();
        let mut flushed = false;
        loop {
            let mut group = Vec::with_capacity(CHUNKS_PER_BATCH);
            for p in list.by_ref() {
                let near = near(p);
                if self.keep.is_coming(p) || near && self.loaded.contains(p) && self.unveil(*p) {
                    continue;
                }
                let ready = if near {
                    let real = world.bedrock_chunk_ready(*p).map(|e| (e, None));
                    if real.is_none() && hurries && !self.loaded.contains(p) { world.bedrock_meanwhile(*p) } else { real }
                } else if self.far_asked.len() < FAR_ASKED || self.far_asked.contains(p) {
                    world.bedrock_far_ready(*p)
                } else {
                    self.far_more = true;
                    break;
                };
                if let Some((e, shown)) = ready {
                    // Only named, if the client may have it from earlier.
                    let Some(named) = self.keep.may_name(p, group.len()) else { break };
                    self.far_asked.remove(p);
                    group.push((*p, e, shown, named && !self.loaded.contains(p)));
                    if group.len() == CHUNKS_PER_BATCH {
                        break;
                    }
                } else if !near {
                    self.far_asked.insert(*p);
                }
            }
            if group.is_empty() {
                return;
            }
            if !std::mem::replace(&mut flushed, true) {
                self.flush_batch();
            }
            // No faster than the connection carries them: the rest follow as it drains.
            if !self.chunk_room() {
                self.chunks_held();
                // Have the next ones made meanwhile.
                for p in list.take(FAR_ASKED) {
                    if near(p) {
                        let there = self.loaded.contains(p);
                        if (!there || !self.unveil(*p)) && world.bedrock_chunk_ready(*p).is_none() && !there && hurries {
                            world.bedrock_meanwhile(*p);
                        }
                    } else if self.far_asked.len() < FAR_ASKED && world.bedrock_far_ready(*p).is_none() {
                        self.far_asked.insert(*p);
                    }
                }
                break;
            }
            // (Those that are only named count when they are there.)
            self.chunks_sent(group.iter().filter(|g| !g.3).count());
            // One batch: stored(head_i) + precompressed tail_i ... + final block.
            let mut out = Vec::with_capacity(group.len() * 600);
            out.push(ID_GAME);
            out.push(0x00);
            let mut head = Vec::with_capacity(32);
            for (p, enc, shown, named) in &group {
                let names = named.then(|| enc.names());
                let mut pk = Vec::with_capacity(24);
                pk.uvar(LEVEL_CHUNK | split::addressee(self.split.sub));
                pk.zz32(p.x);
                pk.zz32(p.z);
                pk.zz32(dim);
                pk.uvar(enc.sub_chunk_count);
                pk.bool(false); // no sub-chunk limit
                pk.bool(names.is_some()); // blob cache
                pk.uvar(names.map_or(0, |n| n.hashes.len() as u32));
                names.iter().flat_map(|n| &n.hashes).for_each(|h| pk.u64_le(*h));
                let raw_len = names.map_or(enc.raw_len, |n| n.rest_len());
                pk.uvar(raw_len as u32 - 1); // (the last byte is client_biome_update)
                head.clear();
                head.uvar((pk.len() + raw_len) as u32);
                head.extend_from_slice(&pk);
                match names {
                    Some(n) => {
                        head.extend_from_slice(&n.short);
                        raw_splice(&head, &n.rest, &mut out);
                        self.keep.named(*p, enc, shown.clone());
                    }
                    None => {
                        raw_splice(&head, &enc.spliced, &mut out);
                        self.keep.whole(p);
                        self.loaded.insert(*p);
                        self.unveil.sent(*p, shown.clone());
                        self.bared.sent(*p, &enc.hiding);
                    }
                }
            }
            out.extend_from_slice(&FINAL_BLOCK);
            self.send_sealed(out);
            let there: Vec<ChunkPos> = group.iter().filter(|g| !g.3).map(|g| g.0).collect();
            if !there.is_empty() {
                self.chunks_there(&there);
                world.have_gone(there.iter().copied().filter(|p| self.loaded.contains(p)));
            }
        }
    }

    /// The client has these chunks now: what is in them and does not come with them.
    fn chunks_there(&mut self, list: &[ChunkPos]) {
        self.border_chunks_sent(list);
        for p in list {
            self.unveil_sides(*p);
            let (open, again) = self.bared.meet(&self.world, *p, |p| self.loaded.contains(p));
            self.tell_bared(open);
            for p in again {
                // (With the next chunks that are sent.)
                self.chunk_again(&p);
                self.center = None;
            }
            let list = self.mirages.of_chunk(*p, &self.world);
            self.mirages.tells(list.iter().map(|b| b.0));
            self.show_all(list);
            let mut sea = self.mirages.sea_of(*p, &self.world);
            self.mirages.tells(sea.iter().map(|b| b.0));
            self.show_mirages(&mut sea, &Default::default());
            if !self.mirages.is_empty() {
                let near: Vec<_> = self.mirages.beside_chunk(*p).collect();
                self.unveil_beside(near.iter().copied());
                let bare = self.bared.beside(&self.world, near);
                self.tell_bared(bare);
            }
        }
        self.decor_in_chunks(list);
        self.entities_in_chunks(list);
        self.heads.changed = true;
    }

    /// Show what became of the structures the client sees from afar.
    fn shades_changed(&mut self, changes: crate::game::shade::Changes) {
        let list = self.mirages.after(changes, &self.world);
        self.show_all(list);
    }

    fn show_all(&mut self, list: Vec<([i32; 3], u16)>) {
        self.show_mirages(&mut list.into_iter().map(|(at, state)| (at, state, true)).collect::<Vec<_>>(), &Default::default());
    }

    /// Show the client blocks that are not there, in the chunks it has as they really are.
    /// (With `Event::BlockChanged::layer`.) `prompt`: the cubes of 16 blocks to draw at once.
    fn show_mirages(&mut self, list: &mut [([i32; 3], u16, bool)], prompt: &std::collections::HashSet<[i32; 3]>) {
        // (What can be seen beside them is to be there.)
        self.unveil_beside(list.iter().map(|b| (b.0, b.1)));
        let bare = self.bared.beside(&self.world, list.iter().map(|b| (b.0, b.1)));
        self.tell_bared(bare);
        // (In the order that packs best, as with real ones: `blocks::Shared`.)
        let hashes = data::java_to_bedrock();
        list.sort_by_key(|([x, y, z], state, _)| (hashes[*state as usize], *y, *z, *x));
        for &(at, state, layer) in &*list {
            if self.loaded.contains(&ChunkPos::of_block(at[0], at[2])) {
                self.prompt = !prompt.is_empty() && prompt.contains(&at.map(|n| n >> 4));
                self.block_changed(at, state, layer);
            }
        }
        self.prompt = false;
    }

    /// The player learned or forgot recipes.
    fn unlocked(&mut self, how: Unlock, list: &[u16]) {
        if !self.spawn_sent || self.recipes_due.is_some() {
            match how {
                Unlock::All => {
                    self.known_recipes = list.to_vec();
                    self.learned.clear();
                }
                Unlock::New => self.learned.extend(list),
                Unlock::Gone => {
                    self.known_recipes.retain(|r| !list.contains(r));
                    self.learned.retain(|r| !list.contains(r));
                }
            }
            return;
        }
        // What it learned at once is one note on the screen.
        if how == Unlock::New {
            return self.learned.extend(list);
        }
        self.tell_learned();
        self.send(UNLOCKED_RECIPES, |b| super::recipes::put_unlocked(b, how, list));
    }

    fn tell_learned(&mut self) {
        if self.learned.is_empty() || !self.spawn_sent || self.recipes_due.is_some() {
            return;
        }
        let list = std::mem::take(&mut self.learned);
        // (Some are no secret on Bedrock.)
        if super::recipes::any_locked(&list) {
            self.send(UNLOCKED_RECIPES, |b| super::recipes::put_unlocked(b, Unlock::New, &list));
        }
    }

    fn event(&mut self, ev: &Event) {
        let _reader = crate::text::read_by(self.reads.as_ref());
        self.placed = self.placed.wrapping_add(ev.places().is_some() as u32);
        if matches!(self.stage, Stage::Login | Stage::Verifying | Stage::Handshake | Stage::Packs) {
            return;
        }
        match ev {
            Event::Message { text, overlay } => self.message_event(text, *overlay),
            Event::ChatLine(line) => self.message_event(&line.text(), false),
            Event::Distances { view, own, set, .. } => self.new_view_distance(*view, *own, *set),
            Event::Commands { level, tree, lists } => self.commands_event(*level, tree.as_deref(), lists.as_ref()),
            Event::CommandLists(lists) => self.command_lists(lists),
            Event::Kick(reason) => self.kick_event(reason),
            Event::StandStill => self.stands = true,
            // A data pack reload changed the recipes: the new table replaces the old one (the
            // packet clears the client's recipes first). Before the spawn, the spawn sends it.
            Event::UpdateRecipes if self.spawn_sent && self.recipes_due.is_none() => {
                let (set, batch) = super::recipes::batch();
                if self.recipes_sent != Some(set) {
                    self.recipes_sent = Some(set);
                    self.send_raw_batch(batch.to_vec());
                }
            }
            Event::RecipeBook { recipes, .. } => {
                let known: Vec<u16> = recipes.iter().map(|r| r.0).collect();
                self.unlocked(Unlock::All, &known);
            }
            Event::RecipesUnlocked(list) => self.unlocked(Unlock::New, list),
            Event::RecipesRemoved(list) => self.unlocked(Unlock::Gone, list),
            // A plugin's form: the game lays it out from JSON and answers with its number.
            Event::Form { id, form } => {
                self.form_open(*id, form.bedrock());
            }
            Event::SettingsPage { id, form } => {
                let page = form.bedrock();
                self.send(SERVER_SETTINGS_RESPONSE, |b| {
                    b.uvar(*id);
                    b.str(&page);
                });
            }
            Event::CloseForm => {
                self.sent_form = None;
                self.send(CLIENTBOUND_CLOSE_FORM, |_| {});
            }
            Event::Toast { title, message, .. } => self.send(TOAST_REQUEST, |b| {
                b.str(&crate::text::for_bedrock(title));
                b.str(&crate::text::for_bedrock(message));
            }),
            Event::Book { window, book } => self.book_open(*window, book),
            Event::Cmd(ev) => self.cmd_event(ev),
            Event::Fx(fx) => self.fx_event(fx),
            Event::Chat(line) => self.typed_text(cmd::TEXT_RAW, line),
            Event::BlockChanged { x, y, z, state, layer } => self.block_changed([*x, *y, *z], *state, *layer),
            Event::BedrockFalls(list) => {
                self.falls = list.iter().map(|f| (f.at, (f.id, f.landed))).collect();
                self.settling.extend(list.iter().filter(|f| f.landed && self.entities.contains_key(&f.id)).map(|f| (f.id, SETTLES)));
            }
            Event::BlocksChanged(s) => self.blocks_changed(s),
            Event::ManyBlocks(m) => self.many_blocks_changed(m),
            Event::Shade(s) => {
                let changes = self.mirages.shades.set(s);
                self.shades_changed(changes);
            }
            Event::ChunksAgain(list) => {
                if list.iter().filter(|p| self.chunk_again(p)).count() > 0 {
                    self.center = None;
                    self.update_chunks();
                }
            }
            // (Told of in `mirages_turn`. When the last ones go out it is now: a live update may be next.)
            Event::Lights(lights) => {
                let again = self.mirages.set_lights(lights, &self.world);
                if again.iter().filter(|p| self.chunk_again(p)).count() > 0 {
                    self.center = None;
                    self.update_chunks();
                }
                if lights.is_empty() {
                    let late = self.mirages.late.all();
                    self.tell_late(late);
                }
            }
            Event::Drawings(news) => self.draw(news),
            Event::Mirages(list) => {
                for &(pos, state, layer) in list.iter() {
                    self.mirages.set(pos, state);
                    let chunk = ChunkPos::of_block(pos[0], pos[2]);
                    if self.mirages.at(pos).is_some() {
                        // (Told of in `mirages_turn`. It may be a shown sea that is there now.)
                        self.mirages.late.add(pos, layer);
                        continue;
                    }
                    let wet = self.mirages.late.drop(pos);
                    if self.world.is_loaded(chunk) {
                        // (The real one follows, which says nothing of a second layer that was to
                        // be told of with the one before it.)
                        if wet && self.loaded.contains(&chunk) {
                            self.update_block(pos[0], pos[1], pos[2], self.world.get_block(pos[0], pos[1], pos[2]), true);
                        }
                    } else if self.chunk_again(&chunk) {
                        // The game does not have the real one at hand: the client gets the whole
                        // chunk again when it is there.
                        self.center = None;
                        self.update_chunks();
                    }
                }
            }
            Event::MiragesNow(list) => {
                let mut again = false;
                for &(pos, state, layer) in list.iter() {
                    self.mirages.set(pos, state);
                    let chunk = ChunkPos::of_block(pos[0], pos[2]);
                    // (As above, but that the real ones are told of in the same way.)
                    if self.mirages.at(pos).is_some() || self.world.is_loaded(chunk) {
                        self.mirages.late.add(pos, layer);
                    } else {
                        self.mirages.late.drop(pos);
                        again |= self.chunk_again(&chunk);
                    }
                }
                self.mirages.late.hurry();
                if again {
                    self.center = None;
                    self.update_chunks();
                }
            }
            Event::StormLeaves(chunks) => {
                self.mirages.set_storm(chunks, |at| self.loaded.contains(at), &self.world);
                // (As with lights.)
                if self.mirages.is_calm() {
                    let late = self.mirages.late.all();
                    self.tell_late(late);
                }
            }
            Event::Seas(list) => {
                for (chunk, sea) in list.iter() {
                    self.mirages.set_sea(*chunk, sea.clone(), self.loaded.contains(chunk));
                }
                // (As with lights.)
                if self.mirages.sea_is_still() {
                    let late = self.mirages.late.all();
                    self.tell_late(late);
                }
            }
            Event::BlockEntityData { x, y, z, state, data, .. } if self.mirages.at([*x, *y, *z]).is_none() => {
                if self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    if let Some(mut a) = crate::world::encode::bedrock_block_actor(*x, *y, *z, *state, Some(data)) {
                        if self.exports.contains(&[*x, *y, *z]) && a.str("id") == Some("StructureBlock") {
                            a.insert("data", crate::nbt::Tag::Int(5));
                        }
                        self.send(BLOCK_ACTOR_DATA, |b| {
                            b.block_pos(*x, *y, *z);
                            crate::nbt::write_bedrock_network(&a, b);
                        });
                    }
                }
            }
            Event::LevelEvent { x, y, z, bedrock, data, .. } => {
                if *bedrock != 0 && self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    self.send(LEVEL_EVENT, |b| {
                        b.zz32(*bedrock);
                        b.vec3(*x as f32 + 0.5, *y as f32 + 0.5, *z as f32 + 0.5);
                        b.zz32(*data);
                    });
                }
            }
            Event::BlockAction { x, y, z, action, param, block } => {
                let name = crate::data::blocks::registry().blocks[*block as usize].name;
                if *action != 1 || !self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                } else if name == "bell" {
                    // Bedrock swings a bell from its block actor (Geyser `JavaBlockEventTranslator`):
                    // directions south, west, north, east are 0 to 3.
                    let dir = match *param {
                        3 => 0,
                        4 => 1,
                        2 => 2,
                        _ => 3,
                    };
                    let mut c = crate::nbt::Compound::new();
                    c.insert("id", crate::nbt::Tag::String("Bell".into()));
                    c.insert("isMovable", crate::nbt::Tag::Byte(1));
                    c.insert("x", crate::nbt::Tag::Int(*x));
                    c.insert("y", crate::nbt::Tag::Int(*y));
                    c.insert("z", crate::nbt::Tag::Int(*z));
                    c.insert("Direction", crate::nbt::Tag::Int(dir));
                    c.insert("Ringing", crate::nbt::Tag::Byte(1));
                    c.insert("Ticks", crate::nbt::Tag::Int(0));
                    self.send(BLOCK_ACTOR_DATA, |b| {
                        b.block_pos(*x, *y, *z);
                        crate::nbt::write_bedrock_network(&c, b);
                    });
                } else if name.ends_with("chest") || name.ends_with("shulker_box") || name == "barrel" {
                    // Chest, ender chest, shulker box and barrel lids.
                    self.send(BLOCK_EVENT, |b| {
                        b.block_pos(*x, *y, *z);
                        b.zz32(1); // change chest state
                        b.zz32((*param > 0) as i32);
                    });
                } else if name == "spawner" {
                    // The spawner's countdown starts again (Geyser `JavaBlockEventTranslator`).
                    self.send(BLOCK_EVENT, |b| {
                        b.block_pos(*x, *y, *z);
                        b.zz32(1);
                        b.zz32(0);
                    });
                }
            }
            Event::Sound { java, pos, volume, pitch, .. } if self.blow_sound(java).is_some() => {
                if let Some(name) = self.blow_sound(java)
                    && self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32))
                {
                    self.play_sound(&name, pos.map(|v| v as f32), *volume, *pitch);
                }
            }
            Event::Sound { bedrock, pos, .. } => {
                if !bedrock.is_empty() && self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    self.send(LEVEL_SOUND_EVENT, |b| {
                        b.str(bedrock);
                        b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                        b.zz32(-1);
                        b.str(""); // no entity (as Mojang's server sends it)
                        b.bool(false); // baby
                        b.bool(false); // relative volume
                        b.i64_le(-1);
                        b.bool(false); // no separate firing position
                    });
                }
            }
            Event::LevelSound { pos, name, extra, state, entity } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    let extra = if *state != 0 { data::java_to_bedrock()[*state as usize] as i32 } else { *extra };
                    self.send(LEVEL_SOUND_EVENT, |b| {
                        b.str(name);
                        b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                        b.zz32(extra);
                        b.str(entity);
                        b.bool(false); // baby
                        b.bool(false); // relative volume
                        b.i64_le(-1);
                        b.bool(false); // no separate firing position
                    });
                }
            }
            Event::ActorSound { id, pos, name, entity } => {
                if self.stage == Stage::Playing && self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    // Getting on something is heard from where Bedrock has it.
                    let at = self.mobs.get(id).filter(|_| *name == "mount").map_or(*pos, |m| m.origin());
                    let (pid, body) = super::mobs::actor_sound(name, at, -1, entity, false, *id as i64);
                    self.send(pid, |b| b.extend_from_slice(&body));
                }
            }
            Event::PlayerSound { id, pos, name, extra } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    self.send(LEVEL_SOUND_EVENT, |b| {
                        b.str(name);
                        b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                        b.zz32(*extra);
                        b.str("minecraft:player");
                        b.bool(false); // baby
                        b.bool(false); // relative volume
                        b.i64_le(*id as i64);
                        b.bool(false); // no separate firing position
                    });
                }
            }
            Event::PlayerBlockSound { id, pos, name, block } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    let extra = match *block {
                        0 => -1,
                        b => data::java_to_bedrock()[b as usize] as i32,
                    };
                    let (pid, body) = super::mobs::actor_sound(name, *pos, extra, "minecraft:player", false, *id as i64);
                    self.send(pid, |b| b.extend_from_slice(&body));
                }
            }
            Event::PistonArm { x, y, z, sticky, state, progress, attached } => {
                if self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    let a = crate::world::encode::bedrock_piston_arm(*x, *y, *z, *sticky, *state, *progress, attached);
                    self.send(BLOCK_ACTOR_DATA, |b| {
                        b.block_pos(*x, *y, *z);
                        crate::nbt::write_bedrock_network(&a, b);
                    });
                }
            }
            Event::BedrockMovingBlock { pos: at @ [x, y, z], moved, piston, expanding } => {
                if self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    self.update_block(*x, *y, *z, crate::game::kind::default_state("moving_piston"), false);
                    let a = crate::world::encode::bedrock_moving_block(*at, *moved, *piston, *expanding);
                    self.send(BLOCK_ACTOR_DATA, |b| {
                        b.block_pos(*x, *y, *z);
                        crate::nbt::write_bedrock_network(&a, b);
                    });
                }
            }
            Event::BedrockPistonHead { pos: [x, y, z], state } => {
                if self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    self.update_block(*x, *y, *z, *state, false);
                }
            }
            Event::BedrockLevelEvent { pos, id, data } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    self.send(LEVEL_EVENT, |b| {
                        b.zz32(*id);
                        b.vec3(pos[0], pos[1], pos[2]);
                        b.zz32(*data);
                    });
                }
            }
            Event::BedrockItemBreak { pos, item } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    // BDS 1.26.71: six puffs of the item's own particle; an egg's are crumbs of
                    // the item (particle 14, with its id above).
                    let data = match item.info().name {
                        "snowball" => 15,
                        "ice_ball" => 105,
                        _ => 14 | (super::item::ids(item).0 as i32) << 16,
                    };
                    let puffs = if item.info().name == "splash_potion" { 5 } else { 6 };
                    for _ in 0..puffs {
                        self.send(LEVEL_EVENT, |b| {
                            b.zz32(2009);
                            b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                            b.zz32(data);
                        });
                    }
                }
            }
            Event::BedrockSleepers { able, needed, sleeping } => {
                /// `LevelEventSleepingPlayers`.
                const SLEEPING_PLAYERS: i32 = 9801;
                let mut tag = crate::nbt::Compound::new();
                tag.insert("ableToSleep", crate::nbt::Tag::Int(*able as i32));
                tag.insert("overworldPlayerCount", crate::nbt::Tag::Int(*needed as i32));
                tag.insert("sleepingPlayerCount", crate::nbt::Tag::Int(*sleeping as i32));
                let mut nbt = Vec::new();
                crate::nbt::write_bedrock_network(&tag, &mut nbt);
                self.send(LEVEL_EVENT_GENERIC, |b| {
                    b.zz32(SLEEPING_PLAYERS);
                    b.bytes(&nbt[2..]);
                });
            }
            Event::BedrockLevelEventNbt { pos, id, body } => {
                if self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    self.send(LEVEL_EVENT_GENERIC, |b| {
                        b.zz32(*id);
                        b.bytes(body);
                    });
                }
            }
            Event::GlobalLevelEvent { pos, bedrock, global, .. } => {
                if !bedrock.is_empty() {
                    // Geyser's sounds for these: the death roar carries; the summoning roar
                    // has a random pitch.
                    let (volume, pitch) = if *global { (4.0, 1.0) } else { (64.0, 0.8 + fastrand::f32() * 0.3) };
                    self.play_sound(bedrock, [pos[0] as f32 + 0.5, pos[1] as f32 + 0.5, pos[2] as f32 + 0.5], volume, pitch);
                }
            }
            Event::BedrockBlockEvent { x, y, z, kind, data } => {
                if self.loaded.contains(&ChunkPos::of_block(*x, *z)) {
                    self.send(BLOCK_EVENT, |b| {
                        b.block_pos(*x, *y, *z);
                        b.zz32(*kind);
                        b.zz32(*data);
                    });
                }
            }
            Event::PlayerJoined(p) => {
                if p.id != self.id {
                    self.player_list_add(std::iter::once(p));
                }
            }
            Event::PlayerShown(p, _) => {
                // Known first: what it wears is only sent for a player this client knows.
                self.others.insert(p.id, p.clone());
                if self.stage == Stage::Playing {
                    self.add_player(p);
                }
                if p.look.stance.flat && survival::lies(&p.look) {
                    self.lie_down(p.id);
                }
                self.seat_player(p.id);
            }
            Event::PlayersHidden(list) => {
                for &id in list {
                    self.hide_player(id);
                }
            }
            // A player's skin arrived late or changed: the client takes a listed player's
            // skin from the player list entry, so the entry is sent again.
            Event::PlayerSkin { player: p, bedrock, .. } => {
                let told = if p.id == self.id {
                    // (Its own skin it knows, unless it was told of another.)
                    let others = self.profile.as_ref().is_some_and(|own| own.skin != *skin_of(p));
                    std::mem::replace(&mut self.dressed, others) || others
                } else {
                    self.listed.contains_key(&p.id)
                };
                if *bedrock && told {
                    self.player_list_add(std::iter::once(p));
                }
            }
            Event::PlayerLeft { id, uuid } => {
                self.hide_player(*id);
                self.listed.remove(id);
                self.score_holder_left(*id);
                self.waypoint_left(uuid);
                self.player_list_remove(uuid);
            }
            Event::Moves { moved, bedrock, .. } => self.player_moves(moved, bedrock),
            Event::Inventory { slots, cursor, .. } => self.inventory_event(slots, cursor.as_ref()),
            Event::StackResponse { req, ok, slots } => self.stack_response(*req, *ok, slots),
            Event::MenuPictures(shown) => self.menu_pictures = Some(shown.clone()),
            Event::OpenScreen { window, kind, block, entity, title } => self.open_screen_event(*window, *kind, *block, *entity, title.as_ref()),
            Event::MerchantOffers { window, merchant, title, offers, level, show_progress, .. } => {
                self.merchant_offers_event(*window, *merchant, title, offers, *level, *show_progress)
            }
            Event::InteractText { text } => self.interact_text_event(text),
            Event::CommandCartScreen { entity } => {
                // The command block screen is the client's own; it opens on a container of
                // the cart (Geyser's CommandBlockMinecartEntity.interact) and answers with
                // CommandBlockUpdate.
                let e = *entity;
                self.send(CONTAINER_OPEN, |b| {
                    b.u8(1);
                    b.u8(CONTAINER_COMMAND_BLOCK);
                    b.block_pos(0, 0, 0);
                    b.zz64(e as i64);
                });
            }
            Event::ScreenContent { window, slots, .. } => self.screen_content_event(*window, slots),
            Event::ScreenSlots { window, slots, .. } => self.screen_slots_event(*window, slots),
            Event::ScreenData { window, data, changed } => self.screen_data_event(*window, *data, *changed),
            Event::EnchantOptions(options) => self.enchant_options_event(options),
            Event::ScreenClosed { window } => self.screen_closed_event(*window),
            Event::SelectSlot(slot) => {
                self.hotbar = (*slot).min(8);
                self.select_slot_event(*slot)
            }
            Event::Health { health, max, food, saturation, absorption } => self.health_event(*health, *max, *food, *saturation, *absorption),
            Event::EffectSet { effect, amplifier, duration, flags, new } => self.effect_event(*effect, *amplifier, *duration, *flags, *new),
            Event::EffectRemoved { effect } => self.effect_removed(*effect),
            Event::Attributes { id, list, speed } if *id == self.id => {
                self.speed_event(*speed, list);
                self.jump_event(list);
                self.own_scale_event(list);
            }
            Event::Attributes { id, list, .. } => self.other_scale_event(*id, list),
            Event::Look { id, look } | Event::LookAgain { id, look } => self.look_event(*id, look.clone()),
            Event::Air { air } => self.air_event(*air),
            Event::Totem { id } => self.totem_event(*id),
            Event::MapData(u) => self.map_event(u),
            Event::Teleported { .. } | Event::HoneyDrops { .. } | Event::Drowning { .. } => {}
            Event::Teleport(pos) | Event::TeleportBy { pos, .. } | Event::Turned { pos, .. } | Event::LookAt { pos, .. } => {
                self.pos = *pos;
                self.teleport(*pos);
                self.update_chunks();
            }
            Event::Experience { progress, level, .. } => self.experience_event(*progress, *level),
            Event::YouDied { message, at } => {
                self.died_event(&message.to_bedrock_plain());
                self.last_death = Some(*at);
                self.tell_last_death();
            }
            Event::YouRespawned { pos, .. } => self.respawned_event(*pos),
            Event::Sleeping { id, bed } => self.sleeping(*id, *bed),
            Event::SpawnPoint { dim, pos } => self.spawn_point(*dim, *pos),
            // (Mojang's server sends nothing: tools/bedrock_diff script `portals`.)
            Event::PortalTravel => {}
            Event::ShowCredits => {
                let id = self.id;
                self.send(SHOW_CREDITS, |b| {
                    b.uvar64(id as u64);
                    b.zz32(0); // start
                });
            }
            Event::Velocity(v) => self.velocity_event(self.id, *v),
            Event::GameMode { mode, .. } => self.game_mode_event(*mode),
            Event::Flight(f) => self.flight_event(*f),
            Event::ListName(p) => self.rename_listed(p),
            // Bedrock sorts its player list itself.
            Event::ListOrder { .. } => {}
            Event::ShownName { id, name } => self.shown_name(*id, name.as_ref()),
            Event::Time(t) => {
                if let Some(c) = t.overworld() {
                    let tick_itself = c.rate == 1.0;
                    if tick_itself != self.day_cycle {
                        self.day_cycle = tick_itself;
                        self.rule_changed(super::rules::DAY, super::rules::Rule::Bool(tick_itself));
                    }
                    let time = crate::game::time::bedrock_time(c.total);
                    self.send(SET_TIME, |b| b.zz32(time));
                    self.sync_clock(time);
                }
            }
            Event::Weather(w) => {
                // Geyser's updateRain/updateThunder: LevelEvent start/stop with the strength
                // scaled to 0..65535; thunder only shows while it rains.
                if let Some(r) = w.rain {
                    let was = self.rain > 0.0;
                    self.rain = r;
                    let now = r > 0.0;
                    self.weather_event(if now { LEVEL_EVENT_START_RAINING } else { LEVEL_EVENT_STOP_RAINING }, (r * 65535.0) as i32);
                    if was != now && self.thunder > 0.0 {
                        let t = self.thunder;
                        self.weather_event(if now { LEVEL_EVENT_START_THUNDERSTORM } else { LEVEL_EVENT_STOP_THUNDERSTORM }, if now { (t * 65535.0) as i32 } else { 0 });
                    }
                }
                if let Some(t) = w.thunder {
                    self.thunder = t;
                    if self.rain > 0.0 {
                        self.weather_event(if t > 0.0 { LEVEL_EVENT_START_THUNDERSTORM } else { LEVEL_EVENT_STOP_THUNDERSTORM }, (t * 65535.0) as i32);
                    }
                }
            }
            Event::EntitySpawned(e) => {
                if self.stage == Stage::Playing {
                    self.spawn_entity(e);
                } else {
                    self.pending_entities.insert(e.id, e.clone());
                }
            }
            Event::EntityChanged { now: e, .. } => {
                // Only one this client was shown (the game shows each player what is near).
                if let Some(p) = self.pending_entities.get_mut(&e.id) {
                    *p = e.clone();
                } else if self.stage == Stage::Playing && self.entities.contains_key(&e.id) {
                    self.entity_changed(e);
                }
            }
            Event::EntityFlags(e) | Event::EntityHeld(e) => {
                if self.stage == Stage::Playing {
                    self.entity_flags_changed(e);
                } else if self.pending_entities.contains_key(&e.id) {
                    self.pending_entities.insert(e.id, e.clone());
                }
            }
            Event::EntitiesRemoved(ids) => {
                for id in ids {
                    self.pending_entities.remove(id);
                }
                self.remove_entities(ids);
            }
            Event::EntitiesMoved(moves) => self.entities_moved(moves),
            Event::ThingsGo { list, at } => self.things_go(list, Some(*at)),
            Event::SeatsMoved(seats) => self.seats_moved(seats),
            Event::Riders { .. } | Event::SitsOnNew(_) => {} // `SeatsMoved` is what this edition gets
            Event::MountEffect { .. } => {} // for Java
            Event::Explosion { center, radius, small, blast, silent, .. } => {
                if self.loaded.contains(&ChunkPos::of_block(center[0].floor() as i32, center[2].floor() as i32)) {
                    self.explosion(*center, *radius, *small, *blast, *silent);
                }
            }
            Event::Impulse(v) => self.velocity_event(self.id, *v),
            Event::Together(list) => list.iter().for_each(|e| self.event(e)),
            Event::ShoveNobody(_) => {} // Java only
            Event::Stamp(n) => self.ask_when_seen(Asked::Stamp(*n)),
            Event::Fence(n) => self.ask_when_seen(Asked::Fence(*n)),
            Event::MountImpulse { id, push: _, vel } | Event::MountVelocity { id, vel } => self.velocity_event(*id, *vel),
            Event::GameEvent { event, value: _ } => self.game_event(*event),
            Event::Cooldown { group, ticks } => {
                let (item, ticks) = (crate::plugin::content::bedrock_cooldown_id(group), *ticks);
                self.send(CLIENT_START_ITEM_COOLDOWN, |b| {
                    b.str(&item);
                    b.zz32(ticks);
                });
            }
            Event::MobsShown(list) => {
                if self.stage == Stage::Playing {
                    self.show_mobs(list);
                    self.seat_shown(list);
                    self.retie(list);
                } else {
                    self.pending_mobs.extend(list.iter().map(|m| (m.id, m.clone())));
                }
            }
            Event::MobsHidden(list) => {
                for id in list {
                    self.pending_mobs.remove(id);
                    self.tune.throttle.forget(*id);
                    self.forget_links(*id);
                    if let Some(m) = self.mobs.remove(id) {
                        self.hide_mob(*id, &m);
                    }
                    self.hide_decor(*id);
                }
            }
            Event::MobUpdates(list) => self.mob_updates(list),
            Event::VehicleMove { id, pos, yaw, pitch } => {
                // A move of the vehicle this client steers was refused: it goes back.
                if let Some(m) = self.mobs.get_mut(id) {
                    let (pid, body) = super::mobs::teleport(*id, m, *pos, *yaw, *pitch);
                    self.send(pid, |b| b.extend_from_slice(&body));
                }
            }
            Event::DragonParts { id, parts, flap, growl } => {
                if let Some(m) = self.mobs.get(id) {
                    let at = m.pos;
                    for (pid, body) in super::mobs::dragon_part_moves(*id, parts) {
                        self.send(pid, |b| b.extend_from_slice(&body));
                    }
                    // (Java clients make these themselves.)
                    for name in [(*flap, "flap"), (*growl, "mad")].into_iter().filter(|s| s.0).map(|s| s.1) {
                        let (pid, body) = super::mobs::actor_sound(name, at, -1, "minecraft:ender_dragon", false, *id as i64);
                        self.send(pid, |b| b.extend_from_slice(&body));
                    }
                }
            }
            Event::MobSound { bedrock, pos, entity, baby, block, volume, .. } => {
                if !bedrock.is_empty() && self.stage == Stage::Playing && self.loaded.contains(&ChunkPos::of_block(pos[0].floor() as i32, pos[2].floor() as i32)) {
                    let extra = match *block {
                        0 if *bedrock == "splash" => crate::game::splash_data(*volume),
                        0 => -1,
                        b => data::java_to_bedrock()[b as usize] as i32,
                    };
                    let (pid, body) = super::mobs::sound(bedrock, *pos, extra, entity, *baby);
                    self.send(pid, |b| b.extend_from_slice(&body));
                }
            }
            Event::TakeItem { collector, item, orb: None, .. } => self.take_item(*collector, *item),
            Event::TakeItem { item, orb: Some(at), .. } => {
                // The sound of an orb; it just goes away then.
                if self.entities.contains_key(item) {
                    self.send(LEVEL_EVENT, |b| {
                        b.zz32(1051);
                        b.vec3(at[0] as f32, at[1] as f32, at[2] as f32);
                        b.zz32(0);
                    });
                }
            }
            Event::Equipment { id, equipment, .. } => {
                if let Some(o) = self.others.get_mut(id) {
                    o.equipment = equipment.clone();
                }
                self.equipment(*id, equipment);
            }
            // What kills has no hurt animation on Bedrock, only the death.
            Event::Hurt { kind: crate::game::DamageKind::Kill, .. } | Event::Hurt { deadly: true, .. } => {}
            Event::Hurt { id, kind, pos, .. } => self.hurt_event(*id, super::mobs::hurt_cause(*kind), pos),
            Event::Crit { id, magic } => self.crit(*id, *magic),
            Event::AttackMeter(meter) => self.attack_meter(*meter),
            Event::BedrockPlayerEvent { id, event, data } => self.actor_event(*id, *event, *data),
            Event::KineticHit { id } => self.actor_event(*id, ACTOR_EVENT_KINETIC_DAMAGE_DEALT, 2),
            Event::Died { id } => self.actor_event(*id, ACTOR_EVENT_DEATH, 0),
            Event::Using { id, hand } => self.using(*id, *hand),
            Event::Guarded { id, rests } => self.guarded(*id, *rests),
            Event::ShieldDown { id, ticks } => self.shield_down(*id, *ticks),
            Event::Bite { id, stack } => {
                // The crumbs and the crunch of eating: the item's id. (There is room for its data
                // value, but Mojang's server leaves out even which potion is drunk.)
                let (item, ..) = super::item::ids(stack);
                self.actor_event(*id, ACTOR_EVENT_FEED, (item as i32) << 16);
            }
            Event::UseFinished { stack, drink } => {
                const EAT: i32 = 1;
                const CONSUME: i32 = 3;
                let (item, ..) = super::item::ids(stack);
                let method = if *drink { CONSUME } else { EAT };
                self.send(COMPLETED_USING_ITEM, |b| {
                    b.i16_le(item);
                    b.i32_le(method);
                });
            }
            Event::PlayerMove { id, play } => self.player_move(*id, *play),
            Event::StandsAboard { id, on } => self.stands_aboard(*id, *on),
            Event::OwnBody { shown } => self.show_own_body(*shown),
            Event::Fogs(fogs) => self.lay_fogs(fogs.clone()),
            Event::ToMod { .. } => {}
            Event::SpinAttack { id, on } => self.spin_attack(*id, *on),
            Event::OnBody { id, on } => {
                let playing = self.stage == Stage::Playing;
                if *id == self.id {
                    self.my_on_body = on.clone();
                    if playing {
                        self.dress(*id, on.as_ref(), self.pos, false);
                    }
                } else if let Some(o) = self.others.get_mut(id) {
                    o.on_body = on.clone();
                    let pos = o.pos;
                    if playing {
                        self.dress(*id, on.as_ref(), pos, false);
                    }
                }
            }
            Event::Shoulders { id, shoulders } => {
                let playing = self.stage == Stage::Playing;
                if *id == self.id {
                    self.my_shoulders = *shoulders;
                    if playing {
                        let pos = self.pos;
                        self.show_shoulders(*id, *shoulders, pos, false);
                    }
                } else if let Some(o) = self.others.get_mut(id) {
                    o.shoulders = *shoulders;
                    let pos = o.pos;
                    if playing {
                        self.show_shoulders(*id, *shoulders, pos, false);
                    }
                }
            }
            Event::ChangeDimension(c) => self.change_dimension(c),
            Event::BlockBroken { by, x, y, z, state } => self.block_broken(*by, *x, *y, *z, *state),
            // Whoever digs is shown their own blows as their client reports them.
            Event::Dug { by, x, y, z, face, tick } if *by != self.id => self.dug(*x, *y, *z, *face as i32, tick % 5 == 1),
            Event::Dug { .. } => {}
            Event::BreakProgress { by, x, y, z, stage, ticks } => self.break_progress(*by, *x, *y, *z, *stage, *ticks),
            Event::Swing { id, offhand, .. } => self.swing_event(*id, "", false, *offhand),
            Event::SwingFor { id, source, own } => self.swing_event(*id, source, *own, false),
            Event::Emote { id, emote } => self.emote_event(*id, emote),
            Event::Emotes { id, list } => {
                if *id != self.id && self.others.contains_key(id) && self.stage == Stage::Playing {
                    self.send(EMOTE_LIST, |b| {
                        b.uvar64(*id as u64);
                        b.uvar(list.len() as u32);
                        list.iter().for_each(|e| b.bytes(e));
                    });
                }
            }
            _ => {}
        }
    }
}

/// The skin Bedrock viewers see on a player: the one made for them (a Java player's skin,
/// converted, or the one a Bedrock player changed to), else the one the Bedrock player
/// logged in with, else the built-in one.
fn skin_of(p: &PlayerSnapshot) -> &SkinData {
    match (&p.skin, &p.bedrock) {
        (Some(s), _) => s,
        (None, Some(b)) => &b.skin,
        (None, None) => super::skin::default_skin(),
    }
}

/// A mannequin's skin, found: the mannequin, the profile and layers it was found for, and the
/// skin (`None`: Flint's plain one).
type FoundSkin = (i32, Arc<crate::nbt::Tag>, u8, Option<SkinData>);

/// The background task that gets a skin signed; dropping it stops the wait.
struct SkinTask(tokio::task::JoinHandle<()>);

impl Drop for SkinTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// One PlayerList "add" entry.
fn list_entry(p: &PlayerSnapshot) -> Listed {
    let bp = p.bedrock.as_deref();
    let mut b = Vec::with_capacity(96);
    b.uvar(1); // add
    b.u8(0); // legacy action byte: add
    b.b_uuid(&p.uuid);
    b.zz64(p.id as i64);
    b.str(&crate::text::for_bedrock(p.list_name.as_ref().unwrap_or(&p.name)));
    b.str(bp.map_or("", |b| b.xuid.as_str()));
    b.str(""); // PlayFab id
    b.str(""); // platform chat id
    b.i32_le(bp.map_or(-1, |b| b.platform));
    let mut after = Vec::with_capacity(8);
    after.bool(false); // teacher
    after.bool(false); // host
    after.bool(bp.is_some_and(|b| b.sub != 0)); // a split-screen sub-client
    after.bytes(&[0, 0, 0, 0xff]); // player colour
    Listed { before: b, skin: skin_of(p).clone(), after }
}

/// An empty ItemInstance.
/// The entity metadata a player body needs: flags, name tag, air and its size.
fn put_player_metadata(b: &mut Vec<u8>, name: &str, body: &survival::Body, scale: f32, effects: i64) {
    use survival::{KEY_FLAGS_TWO, KEY_HEIGHT, KEY_SCALE, KEY_WIDTH};
    const KEY_NAME: u32 = 4;
    const KEY_AIR: u32 = 7;
    const KEY_MAX_AIR: u32 = 42;
    const KEY_ALWAYS_SHOW_NAME: u32 = 81;
    b.uvar(10);
    meta(b, META_FLAGS, META_T_I64);
    b.zz64(body.flags);
    meta(b, KEY_NAME, META_T_STRING);
    b.str(name);
    meta(b, KEY_AIR, META_T_I16);
    b.i16_le(300);
    meta(b, KEY_SCALE, META_T_F32);
    b.f32_le(scale);
    meta(b, KEY_MAX_AIR, META_T_I16);
    b.i16_le(300);
    meta(b, KEY_WIDTH, META_T_F32);
    b.f32_le(body.width);
    meta(b, KEY_HEIGHT, META_T_F32);
    b.f32_le(body.height);
    // Players' names always show (Mojang's server sends 1); keys go in rising order.
    meta(b, KEY_ALWAYS_SHOW_NAME, META_T_BYTE);
    b.u8(1);
    meta(b, KEY_FLAGS_TWO, META_T_I64);
    b.zz64(body.flags2);
    meta(b, META_VISIBLE_EFFECTS, META_T_I64);
    b.zz64(effects);
}

/// MoveActorAbsolute for a player whose eyes are `eye` above its feet.
fn put_player_move(b: &mut Vec<u8>, id: i32, p: Pos, eye: f64) {
    b.uvar64(id as u64);
    b.u8(if p.on_ground { 1 } else { 0 });
    b.vec3(p.x as f32, (p.y + eye) as f32, p.z as f32);
    b.u8(angle_byte(p.pitch));
    b.u8(angle_byte(p.yaw));
    b.u8(angle_byte(p.yaw)); // head yaw
}

/// Degrees to the 1/256-turn byte used by MoveActorAbsolute.
fn angle_byte(deg: f32) -> u8 {
    (deg.rem_euclid(360.0) / (360.0 / 256.0)) as u8
}

#[cfg(test)]
mod voxel_shape_tests {
    use super::VOXEL_SHAPES_RAW;
    use crate::net::buf::{DResult, Reader};

    /// The VoxelShapes body reads back whole, the way the game parses it.
    #[test]
    fn voxel_shapes_body_is_complete() {
        fn read(r: &mut Reader) -> DResult<(usize, usize)> {
            let shapes = r.uvar()? as usize;
            for _ in 0..shapes {
                let size = [r.u8()?, r.u8()?, r.u8()?];
                let cells = r.uvar()? as usize;
                assert_eq!(cells, size.iter().map(|&n| n as usize).product::<usize>().div_ceil(8)); // one bit a cell
                r.take(cells)?;
                for _ in 0..3 {
                    let n = r.uvar()? as usize;
                    r.take(n * 4)?;
                }
            }
            let names = r.uvar()? as usize;
            for _ in 0..names {
                assert!(r.str(256)?.starts_with("minecraft:"));
                r.take(2)?;
            }
            r.take(2)?;
            Ok((shapes, names))
        }
        let mut r = Reader::new(VOXEL_SHAPES_RAW);
        let (shapes, names) = read(&mut r).expect("VoxelShapes body");
        assert_eq!((shapes, names), (287, 220));
        assert_eq!(r.remaining(), 0);
    }

    /// StartGame's block definitions: a count, then names with their NBT properties.
    #[test]
    fn block_definitions_start_with_a_named_block() {
        let mut r = Reader::new(super::BLOCK_DEFINITIONS);
        assert_eq!(r.uvar().unwrap(), 125);
        assert_eq!(r.str(256).unwrap(), "minecraft:black_concrete_double_slab");
        assert_eq!(r.u8().unwrap(), 10); // a compound follows
    }
}

#[cfg(test)]
mod feet_tests {
    use super::*;

    #[test]
    fn standing_players_are_above_the_ground() {
        for ground in [-60.0, 63.0, 63.5, 100.9375, 319.0] {
            // What clients send: the eyes 1.62 above the ground, or the place they were told.
            assert_eq!(feet_y((ground + 1.62) as f32), ground);
            assert_eq!(feet_y((ground + EYE) as f32), ground);
        }
        assert!((feet_y(65.0) - 63.37999).abs() < 1e-5);
    }
}
