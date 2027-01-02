//! WebAssembly plugins. The format is the `plugin` world in `plugin-sdk/wit/flint.wit`.
//!
//! Each plugin is a component in the plugins folder (`plugins/*.wasm`), compiled once by
//! Cranelift and run in its own sandbox: its memory is capped, a call that runs too long
//! is stopped, and the only files it sees are its data folder `plugins/<id>/`. A plugin
//! that traps (panics, runs out of time or memory) is disabled and the server goes on.
//!
//! Plugins never see connections or packets. They act on the game through [`Host`], which
//! the simulation implements, so whatever a plugin does reaches Java and Bedrock players
//! the way everything else in the game does.
//!
//! Calls happen on the game thread, one at a time. The simulation lends itself to the
//! plugin for the length of one call (see [`HostPtr`]); events a plugin's own actions
//! cause while it runs are queued and delivered after it returns.
//!
//! A plugin may keep a SQL database ([`db`]), send web requests to the hosts the owner
//! allowed it ([`net`]) and show a web site where the owner lets it ([`web`]); none of
//! these goes through the simulation.

mod alarms;
pub mod arts;
pub mod beds;
pub mod block_looks;
pub(crate) mod biome_looks;
pub mod buildings;
pub mod changes;
mod compiled;
pub mod fill;
mod fit;
mod game_pictures;
mod ground;
pub mod coats;
pub mod content;
pub mod config;
pub mod counts;
pub mod cracks;
pub mod cuts;
pub mod db;
mod db_log;
pub mod doors;
pub mod cues;
pub mod earlier_pack;
pub mod effects;
pub mod enchants;
mod evs;
pub mod fails;
pub mod fences;
pub mod flats;
pub mod follow;
pub mod fonts;
pub mod fixed;
pub mod formula;
pub mod hung;
pub mod impact;
pub mod in_hand;
pub mod item_boards;
pub mod item_lines;
pub mod item_looks;
pub mod item_pictures;
pub mod item_uses;
mod java;
mod java_pack;
pub mod jobs;
pub mod known;
pub mod land;
pub mod languages;
pub mod liquids;
mod finds;
pub mod deeds;
mod lists;
pub mod loot;
pub mod marks;
pub mod particle_files;
mod memories;
pub mod menu;
pub mod menu_pictures;
pub mod mobs;
pub mod mods;
mod moving;
pub mod near;
pub mod models;
mod modules;
pub mod net;
pub mod sockets;
pub mod tcp;
mod older;
pub mod glowing;
pub mod helmet_view;
pub mod leaves;
pub mod plants;
pub mod own_body;
pub mod packs;
mod holding;
pub mod toasts;
pub mod pack_files;
pub mod repaint;
mod repeats;
pub mod perms;
pub mod pictured;
pub mod pictures;
mod pieces;
pub mod player_moves;
pub mod powers;
mod prints;
pub mod odd;
pub mod own_names;
pub mod returns;
pub mod recipes;
pub mod room;
mod runtime;
pub mod samples;
mod scripts;
pub mod server_menu;
pub mod poses;
pub mod shapes;
pub mod shields;
mod short_names;
pub mod skins;
pub mod sounds;
pub mod sparks;
pub mod starter;
pub mod typed;
pub mod stash;
pub mod strangers;
pub mod times;
pub mod traits;
mod trims;
pub mod updates;
mod watch;
pub mod web;
pub mod whole;
pub mod wings;
pub mod words;
pub mod worn;
pub mod zip;
pub use evs::Evs;
pub use runtime::{API_VERSION, Again, Fresh, Ready, Renewal, Runtime, Sight, Standing, count_ticks, next_tick};
#[cfg(test)]
mod one_piece_tests;
#[cfg(test)]
pub(crate) use runtime::tests as runtime_tests;
#[cfg(test)]
pub(crate) use scripts::tests::can_run as scripts_run_here;
pub use packs::is_one as is_pack;
pub use scripts::is_script;

use crate::command::live::OwnLists;
use crate::command::tree::{Extra, Part, Tree};
use crate::game::plugin_packs;
use std::collections::HashMap;
use std::sync::Arc;

/// The plugin API's types, generated from the WIT file.
pub use runtime::bindings::flint::plugin::types::*;

/// Who tells nothing else has a keyboard.
impl Default for Controls {
    fn default() -> Self {
        Controls::Keyboard
    }
}

impl PartialEq for Dimension {
    fn eq(&self, o: &Dimension) -> bool {
        match (self, o) {
            (Dimension::Other(a), Dimension::Other(b)) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(o),
        }
    }
}

impl PartialEq for LeadEnd {
    fn eq(&self, o: &LeadEnd) -> bool {
        match (self, o) {
            (LeadEnd::Entity(a), LeadEnd::Entity(b)) => a == b,
            (LeadEnd::Fence(a), LeadEnd::Fence(b)) => (a.dimension, a.x, a.y, a.z) == (b.dimension, b.x, b.y, b.z),
            _ => false,
        }
    }
}

impl PartialEq for NameTag {
    fn eq(&self, o: &NameTag) -> bool {
        (&self.prefix, &self.suffix, self.colour, self.hidden) == (&o.prefix, &o.suffix, o.colour, o.hidden)
    }
}

/// Plugin settings (`[plugins]` in flint.toml).
#[derive(Clone, Debug)]
pub struct Settings {
    pub enabled: bool,
    /// Folder holding `*.wasm` plugins and their data folders.
    pub folder: std::path::PathBuf,
    /// Folder of the server's own for the plugins' machine code (see `compiled`).
    pub code_folder: std::path::PathBuf,
    /// Others keep the code of other plugins there too, so what is not for these stays.
    pub code_shared: bool,
    pub max_memory_mb: u32,
    pub timeout_ms: u32,
    /// How many of the plugins' jobs run at once (0: half as many as the machine has cores), and
    /// how long one may take.
    pub job_threads: u32,
    pub job_seconds: u32,
    /// How big a plugin's database may grow (MB).
    pub database_max_mb: u32,
    /// The hosts each plugin may send web requests to.
    pub network: Arc<net::Policy>,
    /// How often in ten minutes a plugin that stopped by itself is started again.
    pub restarts: u32,
    /// Load the plugins again by themselves when a file in the folder changes.
    pub watch: bool,
    /// Who may get plugins from the network (`/plugins get`, `update`).
    pub downloads: Downloads,
    /// The plugins `collect` loaded before the world opened, until the game takes them.
    pub preloaded: Preloaded,
}

impl Settings {
    /// Whether `collect` found any.
    pub fn any(&self) -> bool {
        self.preloaded.0.lock().is_some()
    }
}

/// Who may get plugins from the network from inside the game (`[plugins] downloads`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Downloads {
    /// New ones only the console; operators of level 4 newer versions of those there are.
    #[default]
    Console,
    /// Operators of level 4 too.
    Operators,
    Nobody,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            folder: "plugins".into(),
            code_folder: "cache/plugins".into(),
            code_shared: false,
            max_memory_mb: 64,
            timeout_ms: 1000,
            job_threads: 0,
            job_seconds: 60,
            database_max_mb: 256,
            network: Arc::default(),
            restarts: 0,
            watch: false,
            downloads: Downloads::default(),
            preloaded: Preloaded::default(),
        }
    }
}

/// Plugins loaded ahead of the game (see [`collect`]), handed over once.
#[derive(Clone, Default)]
pub struct Preloaded(Arc<parking_lot::Mutex<Option<Box<Runtime>>>>, Arc<std::sync::atomic::AtomicBool>);

impl std::fmt::Debug for Preloaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.lock().is_some() { "Preloaded(plugins)" } else { "Preloaded(none)" })
    }
}

/// Load the plugins and ask each what it adds to the game, before the world opens and
/// before anyone can connect: clients are told about items and resource packs as they
/// join, so content has to be complete by then. The loaded plugins wait in the settings
/// for the game to start them. Call it outside the async runtime (plugins may block on
/// their files).
///
/// `collect` comes before the data packs are read, since plugins can bring files of that
/// kind, and [`Collected::install`] after: the rest is made with the game's data at hand.
pub fn collect(s: &Settings) -> Collected {
    if !s.enabled {
        return Collected(None);
    }
    // Done, whatever comes of it: the game does not load the same files a second time.
    s.preloaded.1.store(true, std::sync::atomic::Ordering::Release);
    runtime::tidy_code(s);
    let rt = Runtime::load(s);
    strangers::look(&s.folder, &ids_of(rt.as_ref()));
    let Some(mut rt) = rt else {
        plugin_packs::install(Vec::new());
        return Collected(None);
    };
    let mut declared = rt.content();
    for n in std::mem::take(&mut declared.notes) {
        rt.add_note(n);
    }
    if !declared.enchantments.is_empty() {
        log::info!("Plugins add {} enchantment(s)", declared.enchantments.len());
        enchants::install(std::mem::take(&mut declared.enchantments));
    }
    item_looks::given::want();
    let packs = std::mem::take(&mut declared.world_files);
    for p in &packs {
        log::info!("The plugin {} brings {} data pack file(s)", p.name, p.files.len() + p.merges.len());
    }
    for n in plugin_packs::clashes(&packs, |a, b| rt.goes_with(a, b)) {
        rt.add_note(n);
    }
    plugin_packs::install(packs);
    Collected(Some((rt, declared)))
}

/// Whether this Flint would run the plugins of a folder: a line for each file, and whether all
/// that are to run do. (`flint --check-plugins`, for whoever is about to update a server.)
pub fn check_folder(s: &Settings) -> (Vec<String>, bool) {
    report(s, Ready::make(s).as_ref())
}

/// The same, and whether it can read the data packs among them and those of the world in `world`, if there
/// are any. For a process that does nothing else: what is in the packs is put in place in it.
pub fn check_folder_and_packs(s: &Settings, world: &std::path::Path) -> (Vec<String>, bool) {
    let ready = Ready::make(s);
    let (mut lines, good) = report(s, ready.as_ref());
    let (packs, others) = ready.map(|r| r.data_packs()).unwrap_or_default();
    if packs.is_empty() && !world.join("datapacks").read_dir().is_ok_and(|mut d| d.next().is_some()) {
        return (lines, good);
    }
    if let Err(e) = crate::vanilla::ensure() {
        lines.push(format!("Data packs: cannot be looked at: {e}"));
        return (lines, false);
    }
    let (more, fine) = crate::game::start_packs::look_over(world, packs, others);
    lines.extend(more);
    (lines, good && fine)
}

fn report(s: &Settings, ready: Option<&Ready>) -> (Vec<String>, bool) {
    let strangers = strangers::in_folder(&s.folder, &ready.map(Ready::ids).unwrap_or_default());
    let (mut lines, good) = ready.map_or((Vec::new(), true), |r| r.report());
    if !strangers.is_empty() {
        lines.extend(strangers);
        lines.push(strangers::more());
    }
    (lines, good)
}

/// The ids of all plugins that are there, also of those that do not run.
pub fn ids_of(rt: Option<&Runtime>) -> Vec<String> {
    rt.map(|rt| rt.standings().into_iter().map(|p| p.info.id).collect()).unwrap_or_default()
}

/// The loaded plugins and what they add, between the two steps of the start.
#[must_use]
pub struct Collected(Option<(Runtime, content::Declared)>);

impl Collected {
    /// `notes`: what reading the data packs had to say about the plugins.
    pub fn install(self, s: &Settings, notes: Vec<String>) {
        if let Some((mut rt, declared)) = self.0 {
            notes.into_iter().for_each(|n| rt.keep_note(n));
            install(s, rt, declared);
        }
    }
}

fn install(s: &Settings, mut rt: Runtime, mut declared: content::Declared) {
    let declared_recipes = std::mem::take(&mut declared.recipes);
    let declared_loot = std::mem::take(&mut declared.loot);
    let declared_land = std::mem::take(&mut declared.land);
    let checked = content::check(declared);
    let recipes = recipes::check(declared_recipes, &checked.item_stacks());
    for n in checked.left_out.iter().cloned().chain(recipes::clashes(&recipes)) {
        rt.add_note(n);
    }
    let loot = loot::check(declared_loot, &checked.item_stacks());
    let land = land::check(declared_land);
    // Blocks first: every block table is built from the block registry, and the registry
    // is built the first time anything asks for it, which building the packs does.
    let customs = checked.customs();
    if !customs.is_empty() && !crate::data::blocks::install_custom(customs) {
        log::error!("the plugins' blocks came too late for the block tables: they are missing in this run");
    }
    if let Some(reg) = content::Registry::build(checked, crate::bedrock::first_custom_item_id()) {
        log::info!(
            "Plugins add {} item(s) and {} block(s); resource packs: Java {} KiB, Bedrock {} KiB",
            reg.items.len() - reg.blocks.len(),
            reg.blocks.len(),
            reg.java.zip.len().div_ceil(1024),
            reg.bedrock.zip.len().div_ceil(1024)
        );
        // Kept on disk too, for a look inside and for hosting the Java pack elsewhere
        // (`java_pack_url`). The folder's name is not one a plugin's data folder can have.
        let dir = s.folder.join("resource.packs");
        let saved = std::fs::create_dir_all(&dir)
            .and_then(|_| write_changed(&dir.join("java.zip"), &reg.java.zip.read()?))
            .and_then(|_| write_changed(&dir.join("bedrock.mcpack"), &reg.bedrock.zip.read()?));
        if let Err(e) = saved {
            log::warn!("cannot save the resource packs in {}: {e}", dir.display());
        }
        let mobs = reg.mobs().len();
        content::install(reg);
        if mobs > 0 {
            log::info!("Plugins add {mobs} mob(s)");
        }
        // Made now and not with the first mob, to tell of a biome there is none of.
        content::get().map(content::Registry::own_spawns);
    }
    // After the content: recipes make plugin items' stacks.
    if !recipes.is_empty() {
        log::info!("Plugins add {} recipe(s)", recipes.len());
        recipes::install(recipes);
    }
    if !loot.is_empty() {
        log::info!("Plugins change {} loot table(s) or folder(s) of them", loot.len());
        loot::install(loot);
    }
    // After the blocks, which it is made of.
    if !land.is_empty() {
        log::info!("Plugins add {} thing(s) to newly made land", land::install(land));
    }
    // Most of the plugins' code and of what lies ready for them was only needed for this. (Until
    // the game has them no plugin runs, so nothing is written there.)
    let _ = CODE.set(s.code_folder.clone());
    let_go_of_code(true);
    *s.preloaded.0.lock() = Some(Box::new(rt));
}

/// Writes a large file, unless it says just that already: mostly nothing changed since the last start.
fn write_changed(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let same = || Ok::<_, std::io::Error>(std::fs::metadata(file)?.len() == bytes.len() as u64 && std::fs::read(file)? == bytes);
    if same().unwrap_or(false) { Ok(()) } else { std::fs::write(file, bytes) }
}

/// Where the plugins' code lies that this server runs.
static CODE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The parts of the plugins' code that nobody runs need no memory. `data`: nor does what lies
/// ready for them to start with, which only goes while none of them runs.
pub fn let_go_of_code(data: bool) {
    let Some(folder) = CODE.get() else { return };
    match crate::memory::let_go(folder, data) {
        Ok(gone) => log::debug!("{} KiB of the plugins' code let go of", gone >> 10),
        Err(e) => log::debug!("the plugins' code stays in memory: {e}"),
    }
}

/// What freshly loaded plugins (a reload) declare that is not as it was.
#[derive(Default)]
pub struct Differs {
    /// Content the server did not start with, and what it started with stays until a restart.
    pub restart: bool,
    /// Their data pack files.
    pub packs: Vec<plugin_packs::PluginPack>,
}

pub fn content_differs(rt: &mut Runtime) -> Differs {
    let mut declared = rt.content();
    let packs = std::mem::take(&mut declared.world_files);
    let restart = !plugin_packs::waits(&packs).is_empty() || differs(declared);
    if plugin_packs::settled() {
        let clashes = |packs: &[Arc<plugin_packs::PluginPack>]| plugin_packs::clashes(packs, |a, b| rt.goes_with(a, b));
        let before = clashes(&plugin_packs::get());
        for n in plugin_packs::clashes(&packs, |a, b| rt.goes_with(a, b)).into_iter().filter(|n| !before.contains(n)) {
            log::warn!("plugins: {n}");
        }
    }
    Differs { restart, packs }
}

/// Whether it takes a restart to have this content.
fn differs(mut declared: content::Declared) -> bool {
    if !enchants::same(&declared.enchantments) {
        return true;
    }
    let declared_recipes = std::mem::take(&mut declared.recipes);
    let declared_loot = std::mem::take(&mut declared.loot);
    let declared_land = std::mem::take(&mut declared.land);
    let checked = content::check(declared);
    let fresh_recipes = recipes::check(declared_recipes, &checked.item_stacks());
    let fresh_loot = loot::check(declared_loot, &checked.item_stacks());
    let fresh_land = land::check(declared_land);
    let fresh = content::Registry::build(checked, crate::bedrock::first_custom_item_id());
    let same = match (content::get(), fresh) {
        (None, None) => true,
        (Some(have), Some(new)) => have.same_as(&new),
        _ => false,
    };
    !same || recipes::get() != fresh_recipes.as_slice() || loot::get() != fresh_loot.as_slice() || land::get() != fresh_land.as_slice()
}

/// What plugins make of a projectile that is at something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShotOutcome {
    Hits,
    /// The block does nothing; what the projectile does by itself it does.
    Idle,
    /// Nor does the projectile.
    Spent,
}

macro_rules! events {
    ($($ev:ident,)*) => {
        /// Kinds of events (sets of them: `Evs`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Ev {
            $($ev,)*
        }

        impl Ev {
            pub const ALL: &[Ev] = &[$(Ev::$ev,)*];
        }
    };
}

events! {
    Join,
    Quit,
    Chat,
    Complete,
    BlockBreak,
    BlockPlace,
    Interact,
    Move,
    Damage,
    Death,
    Respawn,
    Login,
    PlayerCommand,
    InteractEntity,
    ToggleSneak,
    SwapHands,
    Emote,
    DropItem,
    PickupItem,
    Consume,
    GameModeChange,
    ChangeDimension,
    EntitySpawn,
    EntityDamage,
    EntityDeath,
    Explode,
    BlockChange,
    Message,
    SignChange,
    BookSign,
    ProjectileHit,
    Portal,
    Piston,
    Dispense,
    ChunkLoad,
    ChunkUnload,
    Redstone,
    ContentsChange,
    StructureArrive,
    StructureClick,
    StructureShot,
    Fish,
    FishWait,
    Announce,
    BlockHit,
    ItemRelease,
    Sleep,
    Wake,
    Teleport,
    HoldSlot,
    LevelChange,
    Hunger,
    Craft,
    Enchant,
    Trade,
    Advancement,
    OpenContainer,
    CloseContainer,
    Tame,
    Breed,
    Mount,
    Dismount,
    Target,
    ShieldBlock,
    PlatePress,
    Ask,
    Swing,
    Blow,
    Make,
    ShownBlockClick,
    Jump,
    ToggleSprint,
    ToggleFlight,
    ToggleGlide,
    GetUp,
    Wear,
    ItemBreak,
    Effect,
    EffectEnd,
    Heal,
    Experience,
    Launch,
    BlockDrops,
    EntityDrops,
    PlayerDrops,
    TreeGrow,
    MoveItems,
    PrepareResult,
    HopperMove,
    ItemWear,
    PrepareEnchant,
    PrepareMake,
    Transform,
    ItemDespawn,
    FluidTouch,
    JobDone,
    JobProgress,
    ModMessage,
    Ban,
    Allow,
    Operator,
    Bell,
    Note,
    Raid,
    PortalOpen,
    Push,
    Lead,
    Lightning,
    Dying,
    Knockback,
    Ignite,
    Arrive,
    WeatherChange,
    PluginStop,
    Suspicion,
    Loot,
    NightSkip,
    SetSpawn,
    PickItem,
    MobPickup,
    Splash,
    MobEffect,
    MobTeleport,
    VillagerJob,
    Offers,
    Beacon,
    Statistics,
    InventoryChange,
    Ready,
    ConsoleCommand,
    GameRule,
    RecipeUnlock,
    Fuel,
    Barter,
    Mend,
    Split,
    Hatch,
    Sounds,
}

/// What plugins made of something a player fished up.
#[derive(Clone, Debug)]
pub enum Catch {
    Keep,
    /// An empty hook.
    Nothing,
    Other(ItemStack),
}

/// What a dying mob drops, gathered until all of it is known (sim/plugin_drops.rs).
pub struct DyingMob {
    pub id: i32,
    pub items: Vec<DroppedItem>,
}

pub struct DroppedItem {
    pub pos: [f64; 3],
    pub stack: crate::game::item::ItemStack,
    /// It stays longer than others do (a nether star).
    pub lasting: bool,
}

/// What plugins made of what a dying player leaves behind.
#[derive(Clone, Debug)]
pub enum Parting {
    Usual,
    /// They keep it all.
    KeepAll,
    Changed(PlayerDrops),
}

/// What plugins made of what is about to come out of a grid or a work block.
#[derive(Clone, Debug)]
pub enum Verdict {
    Usual,
    Nothing,
    Other(Made),
}

/// What plugins made of something the game asked them about: as it was, not at all, or this.
#[derive(Clone, Debug, PartialEq)]
pub enum Say<T> {
    Usual,
    Nothing,
    Other(T),
}

/// What plugins made of somebody's death.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dying {
    /// Nobody touched it.
    Usual,
    /// They live, with this much health.
    Saved(f32),
    /// No totem saves them.
    Dies,
}

/// What plugins made of a line the game is about to announce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Announce {
    /// Nobody touched it.
    Keep,
    Silent,
    /// This text instead (with `§` codes).
    Say(String),
}

/// What a plugin said about an explosion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blast {
    Allow,
    Cancel,
    KeepBlocks,
}

/// How far plugins see points of interest at once.
pub const POINTS_FAR: u32 = 128;

/// Looks for a place away from the game thread (`Host::find_place`).
pub type Finder = Box<dyn FnOnce() -> Option<FoundPlace> + Send>;

/// Whether plugins changed something about groups and players since that was saved, and whether
/// it was about what they may do.
#[derive(Clone, Copy, Debug, Default)]
pub struct PermsTold {
    pub changed: bool,
    pub rights: bool,
}

/// Particles as a plugin shows them (`server.spawn-particle`).
#[derive(Clone, Copy, Debug)]
pub struct Particles<'a> {
    pub particle: &'a str,
    pub at: Location,
    pub count: u32,
    pub spread: Vec3,
    pub speed: f32,
    /// To players up to 512 blocks away, and all of them whatever their game is set to.
    pub far: bool,
}

/// What plugins may do to the game. The simulation implements it; every method works the
/// same for both editions. (The defaults do nothing: tests implement what they check.)
#[allow(unused_variables)]
pub trait Host {
    /// The plugin just did something that ends when it stops, or took it back.
    fn did(&mut self, plugin: &str, what: deeds::Deed, done: bool) {}
    /// A plugin is about to ask something about a world, or to change something in it.
    fn about_to_look(&mut self) {}
    /// About all players, or the server.
    fn about_to_ask(&mut self) {}
    /// About one player, or it has something for them.
    fn about_to_meet(&mut self, _player: i32) {}
    /// About one entity, or it does something with it that nothing else feels.
    fn about_to_touch(&mut self, _entity: i32) {}
    /// About two entities, or one does something to the other that is felt no farther away than a player's blow.
    fn about_to_touch_both(&mut self, _entity: i32, _other: i32) {}
    /// It puts an entity somewhere else.
    fn about_to_move(&mut self, _entity: i32, _to: Location) {}
    /// About everybody in a world.
    fn about_to_list(&mut self) {}
    /// About nothing but the block at a place.
    fn about_to_see(&mut self, _d: Dimension, _x: i32, _z: i32) {}
    /// About what is between two places (x and z), or it does something that nobody farther away
    /// feels.
    fn about_to_look_around(&mut self, _d: Dimension, _from: [f64; 2], _to: [f64; 2]) {}
    /// About those that a selector means, from a place.
    fn about_to_select(&mut self, _selector: &str, _at: Location) {}
    /// A command is about to do what it does.
    fn about_to_run(&mut self, _line: &str) {}
    /// It has something for all who are between two places.
    fn about_to_tell(&mut self, _d: Dimension, _from: [f64; 2], _to: [f64; 2]) {}
    /// The plugin is done.
    fn has_looked(&mut self) {}
    fn server_info(&self) -> ServerInfo;
    fn dimensions(&self) -> Vec<DimensionInfo> {
        Vec::new()
    }
    fn known_commands(&mut self, player: Option<i32>) -> Vec<KnownCommand> {
        Vec::new()
    }
    fn create_world(&mut self, plugin: &str, world: &NewWorld) -> Result<Dimension, String> {
        Err("not supported".into())
    }
    fn remove_world(&mut self, plugin: &str, world: Dimension) -> Result<(), String> {
        Err("not supported".into())
    }
    fn hold_chunks(&mut self, plugin: &str, chunks: &[ChunkPos]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn release_chunks(&mut self, plugin: &str, chunks: &[ChunkPos]) {}
    /// Put land back as it was generated. The number `Runtime::on_land_renewed` will come with.
    fn renew_land(&mut self, plugin: &str, from: BlockPos, to: BlockPos, entities: bool) -> Result<u32, String> {
        Err("not supported".into())
    }
    fn follow_blocks(&mut self, plugin: &str, kinds: &[String], turns: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn players(&self) -> Vec<Player>;
    fn player(&self, id: i32) -> Option<Player>;
    fn find_player(&self, name: &str) -> Option<Player>;
    fn player_by_uuid(&self, uuid: &str) -> Option<Player> {
        self.players().into_iter().find(|p| p.uuid.eq_ignore_ascii_case(uuid))
    }
    fn player_language(&self, id: i32) -> String {
        "en_us".into()
    }
    fn client(&self, id: i32) -> Option<PlayerClient> {
        None
    }
    fn idle_time(&self, id: i32) -> u32 {
        0
    }
    /// What something is called in a language.
    fn name_of(&self, what: Named, id: &str, language: &str) -> String {
        id.into()
    }
    fn stack_name(&self, item: &ItemStack, language: &str) -> String {
        item.id.clone()
    }
    /// Somebody who has been on the server, by name or UUID.
    fn known_player(&self, who: &str) -> Option<KnownPlayer> {
        None
    }
    fn known_players(&self) -> Vec<KnownPlayer> {
        Vec::new()
    }
    /// Every ban, or that of one player or address.
    fn bans(&mut self) -> Vec<Ban> {
        Vec::new()
    }
    fn get_ban(&mut self, who: &str) -> Option<Ban> {
        None
    }
    /// Ban a player or an address for so many seconds, or for good, in the name of `source`.
    fn add_ban(&mut self, who: &str, reason: Option<String>, seconds: Option<u64>, source: String) -> Result<Ban, String> {
        Err("not supported".into())
    }
    fn lift_ban(&mut self, who: &str) -> bool {
        false
    }
    fn allow_list(&mut self) -> Vec<KnownPlayer> {
        Vec::new()
    }
    fn set_allowed(&mut self, who: &str, allowed: bool) -> Result<bool, String> {
        Err("not supported".into())
    }
    fn operators(&mut self) -> Vec<Operator> {
        Vec::new()
    }
    /// (Level 0: none any more.)
    fn set_operator(&mut self, who: &str, level: u8) -> Result<(), String> {
        Err("not supported".into())
    }
    fn player_address(&mut self, id: i32) -> Option<String> {
        None
    }
    fn server_setting(&mut self, name: &str) -> Option<String> {
        None
    }
    fn set_server_setting(&mut self, plugin: &str, name: &str, value: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn away_player(&mut self, uuid: &str) -> Option<AwayPlayer> {
        None
    }
    fn away_items(&mut self, uuid: &str, items: PlayerItems) -> Result<Vec<Option<ItemStack>>, String> {
        Err("not supported".into())
    }
    fn set_away_slot(&mut self, uuid: &str, items: PlayerItems, slot: u8, item: Option<&ItemStack>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn open_away_items(&mut self, viewer: i32, uuid: &str, items: PlayerItems, can_change: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn move_away_player(&mut self, uuid: &str, to: Location) -> Result<(), String> {
        Err("not supported".into())
    }
    fn broadcast(&mut self, msg: &str);
    fn send_message(&mut self, id: i32, msg: &str);
    fn send_action_bar(&mut self, id: i32, msg: &str);
    fn send_title(&mut self, id: i32, title: &str, subtitle: &str, times: [u32; 3]);
    /// Answer whoever ran the plugin command being done (`to` is on whose behalf).
    fn reply(&mut self, to: &CommandSender, msg: &str);
    /// The command being done cannot be done, and why.
    fn refuse(&mut self, why: &str) {}
    /// The names there are for a part of commands (already in order, each once).
    fn set_command_names(&mut self, list: String, names: Vec<String>) {}
    fn kick(&mut self, id: i32, reason: &str);
    /// Send player `id` to another server. False when there is no such player.
    fn transfer(&mut self, id: i32, host: &str, port: u16) -> bool {
        false
    }
    /// Whether player `id` is online.
    fn is_here(&self, id: i32) -> bool {
        true
    }
    /// Whether there is an entity `id`, or a player.
    fn is_there(&mut self, id: i32) -> bool {
        true
    }
    /// Its id from then on.
    fn teleport(&mut self, id: i32, to: Location) -> Result<i32, String>;
    fn set_game_mode(&mut self, id: i32, mode: GameMode);
    fn set_health(&mut self, id: i32, health: f32);
    fn set_food(&mut self, id: i32, food: u8);
    fn hunger(&self, id: i32) -> Option<Hunger> {
        None
    }
    /// (The speed is finite and 0 to 10.)
    fn set_flight(&mut self, id: i32, flight: Flight) {}
    fn flight(&self, id: i32) -> Option<Flight> {
        None
    }
    fn hold_still(&mut self, plugin: &str, id: i32, still: bool) {}
    fn hide_player(&mut self, id: i32, seen_by: Option<Viewers>) {}
    fn show_player(&mut self, id: i32) {}
    fn keep_out_of_view(&mut self, id: i32, of: Vec<String>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn out_of_view_of(&self, id: i32) -> Vec<String> {
        Vec::new()
    }
    fn show_own_body(&mut self, id: i32, shown: bool) {}
    fn set_fogs(&mut self, plugin: &str, id: i32, fogs: Vec<String>) {}
    /// (Its model is there, and its numbers can be.)
    fn wear_model(&mut self, plugin: &str, id: i32, name: &str, worn: Option<&WornModel>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn worn_models(&self, plugin: &str, id: i32) -> Vec<(String, WornModel)> {
        Vec::new()
    }
    fn set_compass(&mut self, id: i32, target: Option<BlockPos>) {}
    fn set_view_distance(&mut self, id: i32, chunks: Option<u32>) {}
    fn set_unnoticed_by(&mut self, id: i32, by: Onlookers) {}
    fn unnoticed_by(&self, id: i32) -> Onlookers {
        Onlookers::empty()
    }
    fn show_blocks(&mut self, id: i32, blocks: &[ShownBlock]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn show_blocks_now(&mut self, id: i32, blocks: &[ShownBlock]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn show_sea(&mut self, id: i32, chunks: &[ShownSea]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn show_covered_sea(&mut self, id: i32, covers: &[String], chunks: &[CoveredSea]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn show_storm_leaves(&mut self, id: i32, chunks: &[ChunkPos]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn show_real_blocks(&mut self, id: i32) {}
    fn show_lights(&mut self, plugin: &str, id: i32, lights: Vec<ShownLight>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn draw(&mut self, plugin: &str, id: i32, drawings: &[Drawing]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn erase(&mut self, plugin: &str, id: i32, names: Option<&[String]>) {}
    fn set_seen_by(&mut self, id: i32, players: Option<Vec<String>>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_saved(&mut self, id: i32, saved: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    /// Of an entity that is in the active area.
    fn is_saved(&self, id: i32) -> bool {
        true
    }
    fn entity_by_uuid(&mut self, uuid: &str) -> Option<Entity> {
        None
    }
    fn seen_by(&mut self, id: i32) -> Option<Vec<String>> {
        None
    }
    fn can_see(&self, viewer: i32, id: i32) -> bool {
        true
    }
    fn carried_over(&self, id: i32) -> bool {
        false
    }
    fn ping(&self, id: i32) -> Option<u32> {
        None
    }
    fn set_player_time(&mut self, id: i32, time: Option<PlayerTime>) {}
    fn set_player_weather(&mut self, id: i32, weather: Option<Weather>) {}
    /// `clock`: its place in `envattr::clocks`.
    fn set_player_clock(&mut self, id: i32, clock: usize, time: Option<PlayerTime>) {}
    fn set_weather_areas(&mut self, plugin: &str, dim: Dimension, areas: Option<Vec<WeatherArea>>) {}
    fn weather_at(&self, at: Location) -> SkyStrength {
        SkyStrength { rain: 0.0, thunder: 0.0 }
    }
    fn set_frozen_ticks(&mut self, id: i32, ticks: u32) {}
    fn set_list_name(&mut self, id: i32, name: Option<&str>) {}
    fn set_list_order(&mut self, id: i32, order: i32) {}
    fn set_name_tag(&mut self, id: i32, tag: Option<NameTag>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn name_tag(&self, id: i32) -> Option<NameTag> {
        None
    }
    /// What the server list says; None: what the owner set.
    fn set_server_list(&mut self, listing: Option<crate::game::Listing>) {}
    fn objectives(&self) -> Vec<Objective> {
        Vec::new()
    }
    fn set_objective(&mut self, objective: &Objective) -> Result<(), String> {
        Err("not supported".into())
    }
    fn remove_objective(&mut self, name: &str) -> bool {
        false
    }
    fn show_objective(&mut self, place: ScorePlace, objective: Option<&str>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        None
    }
    /// Set a score, or with `add` add to it: what it is then.
    fn set_score(&mut self, holder: &str, objective: &str, value: i32, add: bool) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn reset_score(&mut self, holder: &str, objective: &str) -> bool {
        false
    }
    fn scores(&self, objective: &str) -> Vec<(String, i32)> {
        Vec::new()
    }
    fn teams(&self) -> Vec<Team> {
        Vec::new()
    }
    fn set_team(&mut self, team: &Team) -> Result<(), String> {
        Err("not supported".into())
    }
    fn remove_team(&mut self, name: &str) -> bool {
        false
    }
    fn team_members(&self, name: &str) -> Vec<String> {
        Vec::new()
    }
    fn join_team(&mut self, holder: &str, team: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn leave_team(&mut self, holder: &str) -> bool {
        false
    }
    fn team_of(&self, holder: &str) -> Option<String> {
        None
    }
    /// A chat line of pieces that were checked (`words::check`).
    fn send_parts(&mut self, id: i32, parts: &[MessagePart]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn broadcast_parts(&mut self, parts: &[MessagePart]) {}
    fn open_workstation(&mut self, id: i32, station: Workstation) -> Result<(), String> {
        Err("not supported".into())
    }
    /// Show `viewer` the items of player `owner`.
    fn open_inventory(&mut self, viewer: i32, owner: i32, items: PlayerItems, can_change: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn open_disposal(&mut self, id: i32, title: &str, rows: u8) -> Result<(), String> {
        Err("not supported".into())
    }
    /// Ask for a chunk without waiting for it: whether it is there now.
    fn load_chunk(&mut self, chunk: ChunkPos) -> bool {
        true
    }
    fn add_exhaustion(&mut self, id: i32, amount: f32) {}
    fn respawn_point(&self, id: i32) -> Option<Location> {
        None
    }
    fn set_respawn_point(&mut self, id: i32, to: Option<Location>) -> Result<(), String> {
        Ok(())
    }
    fn statistic(&self, id: i32, kind: &str, what: &str) -> Result<i32, String> {
        Ok(0)
    }
    fn statistics(&self, id: i32) -> Vec<(String, String, i32)> {
        Vec::new()
    }
    /// Of somebody by their UUID, online or not.
    fn statistic_of(&mut self, uuid: &str, kind: &str, what: &str) -> Result<i32, String> {
        Ok(0)
    }
    /// Who has the most of something, online or not.
    fn top_statistic(&mut self, most: u32, kind: &str, what: &str) -> Result<Vec<Ranked>, String> {
        Ok(Vec::new())
    }
    fn has_played_before(&self, id: i32) -> bool {
        false
    }
    fn set_statistic(&mut self, id: i32, kind: &str, what: &str, value: i32) -> Result<(), String> {
        Ok(())
    }
    fn advancements(&mut self) -> Vec<Advancement> {
        Vec::new()
    }
    fn advancement(&mut self, id: i32, advancement: &str) -> Result<AdvancementProgress, String> {
        Err(near::of("advancement", advancement, "advancement"))
    }
    /// Give or take away an advancement, or one step of it.
    fn set_advancement(&mut self, id: i32, advancement: &str, step: Option<&str>, has: bool) -> Result<bool, String> {
        Ok(true)
    }
    fn set_experience(&mut self, id: i32, level: i32, progress: f32) {}
    fn give_experience(&mut self, id: i32, points: i32) {}
    fn add_effect(&mut self, id: i32, effect: &Effect) -> bool {
        false
    }
    fn remove_effect(&mut self, id: i32, effect: &str) -> bool {
        false
    }
    fn clear_effects(&mut self, id: i32) {}
    fn effects(&mut self, id: i32) -> Vec<Effect> {
        Vec::new()
    }
    fn give_item(&mut self, id: i32, item: &ItemStack) -> Result<(), String>;
    fn take_item(&mut self, id: i32, item: &str, count: u32) -> u32 {
        0
    }
    fn count_items(&self, id: i32, item: &str) -> u32 {
        0
    }
    fn room_for(&self, id: i32, item: &ItemStack) -> u32 {
        0
    }
    fn inventory(&self, id: i32) -> Vec<Option<ItemStack>>;
    /// Everything a player carries, anew.
    fn set_inventory(&mut self, id: i32, items: &[Option<ItemStack>]) -> Result<(), String> {
        Err("no players here".into())
    }
    fn set_slot(&mut self, id: i32, slot: u8, item: Option<&ItemStack>) -> Result<(), String>;
    /// What hangs on a player's mouse pointer.
    fn cursor_item(&self, id: i32) -> Option<ItemStack> {
        None
    }
    fn set_cursor_item(&mut self, id: i32, item: Option<&ItemStack>) -> Result<(), String> {
        Err("no players here".into())
    }
    /// Push a gliding player as a rocket does; the rocket's id.
    fn boost_glide(&mut self, id: i32, rocket: Option<&ItemStack>) -> Result<i32, String> {
        Err("no players here".into())
    }
    /// How far a player's weapon has recharged.
    fn attack_strength(&self, id: i32) -> f32 {
        0.0
    }
    /// The side of a block a player clicked, while that click is handled.
    fn clicked(&self) -> Option<BlockClick> {
        None
    }
    /// What is behind that which plugins are being told of.
    fn origin(&mut self) -> Origin {
        Origin { block: None, entity: None }
    }
    /// Where the other half of a block of this state is.
    fn other_half(&self, pos: BlockPos, block: &str) -> Option<BlockPos> {
        None
    }
    /// Whether that is no click on the block, but where an item that is used in the air will act.
    fn aimed(&self) -> bool {
        false
    }
    /// Put a recipe in a player's book or take it out; whether that changed anything.
    fn set_recipe(&mut self, id: i32, recipe: &str, known: bool) -> Result<bool, String> {
        Err("no recipes here".into())
    }
    fn knows_recipe(&self, id: i32, recipe: &str) -> bool {
        false
    }
    fn held_slot(&self, id: i32) -> Option<u32> {
        None
    }
    fn set_held_slot(&mut self, id: i32, slot: u32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn ender_chest(&self, id: i32) -> Vec<Option<ItemStack>> {
        Vec::new()
    }
    fn set_ender_slot(&mut self, id: i32, slot: u8, item: Option<&ItemStack>) -> Result<(), String> {
        Err("not supported".into())
    }
    /// All 27 slots at once.
    fn set_ender_chest(&mut self, id: i32, items: &[Option<ItemStack>]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn container(&mut self, pos: BlockPos) -> Option<Vec<Option<ItemStack>>> {
        None
    }
    /// All slots of a container at once.
    fn set_container(&mut self, pos: BlockPos, items: &[Option<ItemStack>]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_container_slot(&mut self, pos: BlockPos, slot: u32, item: Option<&ItemStack>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn entity(&mut self, id: i32) -> Option<Entity> {
        None
    }
    fn entities(&mut self, dimension: Dimension) -> Vec<Entity> {
        Vec::new()
    }
    fn entities_near(&mut self, center: Location, radius: f64) -> Vec<Entity> {
        Vec::new()
    }
    fn select(&mut self, selector: &str, at: Location, by: Option<i32>) -> Result<Vec<Entity>, String> {
        Err("not supported".into())
    }
    /// How many `select` would find.
    fn count_entities(&mut self, selector: &str, at: Location, by: Option<i32>) -> Result<u32, String> {
        Err("not supported".into())
    }
    fn spawn_entity(&mut self, kind: &str, at: Location, data: Option<&str>) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn drop_item(&mut self, item: &ItemStack, at: Location) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn remove_entity(&mut self, id: i32) -> bool {
        false
    }
    fn damage(&mut self, id: i32, amount: f32, attacker: Option<i32>, kind: Option<&str>) -> Result<bool, String> {
        Ok(false)
    }
    fn entity_data(&mut self, id: i32) -> Option<String> {
        None
    }
    fn merge_entity_data(&mut self, id: i32, data: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_entity_name(&mut self, id: i32, name: Option<&str>) {}
    fn entity_tags(&mut self, id: i32) -> Vec<String> {
        Vec::new()
    }
    fn has_entity_tag(&mut self, id: i32, tag: &str) -> bool {
        false
    }
    fn add_entity_tag(&mut self, id: i32, tag: &str) -> Result<bool, String> {
        Err("not supported".into())
    }
    fn remove_entity_tag(&mut self, id: i32, tag: &str) -> bool {
        false
    }
    fn equipment(&mut self, id: i32) -> Vec<Option<ItemStack>> {
        Vec::new()
    }
    fn set_equipment(&mut self, id: i32, slot: EquipmentSlot, item: Option<&ItemStack>, drop_chance: Option<f32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn get_mob(&mut self, id: i32) -> Option<MobState> {
        None
    }
    fn set_owner(&mut self, id: i32, player: Option<&str>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_sitting(&mut self, id: i32, sitting: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_baby(&mut self, id: i32, grows_in: Option<u32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_in_love(&mut self, id: i32, ticks: u32, by: Option<i32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_lead(&mut self, id: i32, to: Option<LeadEnd>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_thinks(&mut self, id: i32, thinks: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_stays(&mut self, id: i32, stays: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    /// On its back (`saddle`), or on its body.
    fn set_gear(&mut self, id: i32, saddle: bool, item: Option<&ItemStack>) -> Result<(), String> {
        Err("not supported".into())
    }
    /// (Checked: a short line. Empty: no button.)
    fn set_touch_button(&mut self, id: i32, text: Option<String>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn touch_button(&mut self, id: i32) -> Option<String> {
        None
    }
    fn suspicions(&mut self, player: i32) -> Vec<(Suspicion, u32)> {
        Vec::new()
    }
    fn kicked(&self, player: i32) -> Option<String> {
        None
    }
    fn raids(&mut self, dimension: Dimension) -> Vec<Raid> {
        Vec::new()
    }
    fn start_raid(&mut self, at: BlockPos, omen: u32) -> Result<Raid, String> {
        Err("not supported".into())
    }
    fn stop_raid(&mut self, dimension: Dimension, id: i32) -> bool {
        false
    }
    fn dragon_fight(&mut self, dimension: Dimension) -> Option<DragonState> {
        None
    }
    fn respawn_dragon(&mut self, dimension: Dimension) -> Result<(), String> {
        Err("not supported".into())
    }
    fn spawning(&mut self, dimension: Dimension, group: SpawnGroup) -> Spawning {
        Spawning { most: 0, every: 0 }
    }
    /// How it is undone, if it was done.
    fn set_spawning(&mut self, dimension: Dimension, group: SpawnGroup, to: Option<Spawning>) -> Result<deeds::Deed, String> {
        Err("not supported".into())
    }
    fn find_way(&mut self, id: i32, to: Vec3) -> Result<FoundWay, String> {
        Err("not supported".into())
    }
    fn killer(&mut self, id: i32) -> Option<i32> {
        None
    }
    fn spawn_reason(&mut self, id: i32) -> Option<&'static str> {
        None
    }
    fn walk_to(&mut self, id: i32, to: Vec3, speed: f64) -> Result<bool, String> {
        Err("not supported".into())
    }
    fn is_walking(&mut self, id: i32) -> bool {
        false
    }
    fn stop_walking(&mut self, id: i32) {}
    fn look_at(&mut self, id: i32, at: Vec3) -> Result<(), String> {
        Err("not supported".into())
    }
    fn swing_arm(&mut self, entity: i32, hand: Hand) -> Result<(), String> {
        Err("not supported".into())
    }
    fn spawn_npc(&mut self, plugin: &str, at: Location, npc: &Npc) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn npc(&mut self, entity: i32) -> Option<Npc> {
        None
    }
    fn set_npc(&mut self, plugin: &str, entity: i32, npc: &Npc) -> Result<(), String> {
        Err("not supported".into())
    }
    fn attack_target(&mut self, id: i32) -> Option<i32> {
        None
    }
    fn set_attack_target(&mut self, id: i32, target: Option<i32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn attribute(&mut self, entity: i32, name: &str) -> Option<f64> {
        None
    }
    fn enchantment_level(&mut self, entity: i32, id: &str) -> u8 {
        0
    }
    fn set_task(&mut self, id: i32, task: Option<&MobTask>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn get_task(&mut self, id: i32) -> Option<MobTask> {
        None
    }
    fn set_fighter(&mut self, id: i32, fighter: Option<&Fighter>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn get_fighter(&mut self, id: i32) -> Option<Fighter> {
        None
    }
    fn get_breath(&mut self, entity: i32) -> Option<Breath> {
        None
    }
    fn set_breath(&mut self, entity: i32, ticks: u32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn get_absorption(&mut self, entity: i32) -> f32 {
        0.0
    }
    fn set_absorption(&mut self, entity: i32, half_hearts: f32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn rest_after_hurt(&mut self, entity: i32) -> Option<u32> {
        None
    }
    fn set_rest_after_hurt(&mut self, entity: i32, ticks: Option<u32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_attribute(&mut self, entity: i32, name: &str, base: f64) -> Result<(), String> {
        Err("not supported".into())
    }
    /// The bonus has its whole name, `create:grip`.
    fn add_bonus(&mut self, entity: i32, attribute: &str, bonus: &AttributeBonus) -> Result<(), String> {
        Err("not supported".into())
    }
    fn remove_bonus(&mut self, entity: i32, attribute: &str, id: &str) -> Result<bool, String> {
        Err("not supported".into())
    }
    fn bonuses(&mut self, entity: i32, attribute: &str) -> Vec<AttributeBonus> {
        Vec::new()
    }
    fn velocity(&mut self, id: i32) -> Option<Vec3> {
        None
    }
    fn set_velocity(&mut self, id: i32, velocity: Vec3) {}
    fn add_velocity(&mut self, id: i32, by: Vec3) {}
    fn on_ground(&mut self, id: i32) -> bool {
        false
    }
    fn set_item_entity(&mut self, id: i32, item: &ItemStack) -> Result<(), String> {
        Err("not supported".into())
    }
    fn mount(&mut self, id: i32, vehicle: i32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn dismount(&mut self, id: i32) -> bool {
        false
    }
    fn vehicle(&mut self, id: i32) -> Option<i32> {
        None
    }
    fn passengers(&mut self, id: i32) -> Vec<i32> {
        Vec::new()
    }
    fn held_keys(&mut self, player: i32) -> Option<HeldKeys> {
        None
    }
    /// Put a model in the world (`id` is the calling plugin's, checked by the runtime).
    fn spawn_model(&mut self, model: &str, at: Location, pose: ModelPose) -> Result<i32, String> {
        Err("not supported".into())
    }
    /// The model entity `id` shows (`gems:cog`), if it is a model.
    fn model_of(&mut self, id: i32) -> Option<String> {
        None
    }
    fn pose_model(&mut self, id: i32, pose: ModelPose) -> Result<(), String> {
        Err("not supported".into())
    }
    /// Spin a model, `degrees` a tick (finite and within `models::MAX_SPIN`).
    fn spin_model(&mut self, id: i32, axis: ModelAxis, degrees: f32) -> Result<(), String> {
        Err("not supported".into())
    }
    /// Have a mob with a shape play one of its animations, or a player one of the plugins'
    /// (`blades:slash`), or stop that (None).
    fn play_animation(&mut self, id: i32, name: Option<&str>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn get_block(&mut self, pos: BlockPos) -> String;
    fn set_block(&mut self, pos: BlockPos, block: &str) -> Result<(), String>;
    fn fill_blocks(&mut self, from: BlockPos, to: BlockPos, block: &str) -> Result<u32, String> {
        Err("not supported".into())
    }
    fn read_blocks(&mut self, from: BlockPos, to: BlockPos) -> Result<BlockArea, String> {
        Err("not supported".into())
    }
    fn set_blocks(&mut self, at: BlockPos, area: &BlockArea, how: AreaPlacing) -> Result<u32, String> {
        Err("not supported".into())
    }
    fn turned_block(&self, block: &str, turn: TemplateTurn, mirror: TemplateMirror) -> Result<String, String> {
        Err("not supported".into())
    }
    fn set_block_property(&mut self, pos: BlockPos, name: &str, value: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn whole_block(&mut self, pos: BlockPos) -> Vec<BlockPos> {
        vec![pos]
    }
    fn sit_down(&mut self, id: i32, pos: BlockPos, seat: u32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn sitters(&mut self, pos: BlockPos) -> Vec<Option<i32>> {
        Vec::new()
    }
    fn sit_at(&mut self, id: i32, at: Location) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_pose(&mut self, id: i32, pose: Option<BodyPose>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn pose(&self, id: i32) -> Option<BodyPose> {
        None
    }
    fn spawn_structure(&mut self, blocks: &[StructureBlock], at: Location) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn lift_structure(&mut self, blocks: &[BlockPos], middle: BlockPos) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn drive_structure(&mut self, id: i32, motion: StructureMotion) -> Result<(), String> {
        Err("not supported".into())
    }
    fn move_structure(&mut self, id: i32, to: Vec3, turn: Turn, ticks: u32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn land_structure(&mut self, id: i32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn structure(&mut self, id: i32) -> Option<Structure> {
        None
    }
    fn structure_blocks(&mut self, id: i32) -> Vec<StructureBlock> {
        Vec::new()
    }
    fn structures(&mut self) -> Vec<i32> {
        Vec::new()
    }
    fn set_structure_clicks(&mut self, id: i32, blocks: &StructureClicks) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_structure_solid(&mut self, id: i32, solid: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_structure_hoppers(&mut self, id: i32, reach: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn structure_standing(&mut self, id: i32) -> Vec<i32> {
        Vec::new()
    }
    fn raycast_structures(&mut self, start: Location, direction: Vec3, distance: f64) -> Option<StructureHit> {
        None
    }
    fn structure_point(&mut self, id: i32, point: Vec3) -> Option<Vec3> {
        None
    }
    fn structure_block_at(&mut self, pos: StructurePos) -> Option<String> {
        None
    }
    fn set_structure_block(&mut self, pos: StructurePos, block: Option<&str>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn structure_container(&mut self, pos: StructurePos) -> Option<Vec<Option<ItemStack>>> {
        None
    }
    fn set_structure_slot(&mut self, pos: StructurePos, slot: u32, item: Option<&ItemStack>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn structure_insert(&mut self, pos: StructurePos, item: &ItemStack, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        Err("not supported".into())
    }
    fn structure_extract(&mut self, pos: StructurePos, id: Option<&str>, count: u8, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        Err("not supported".into())
    }
    fn structure_data(&mut self, pos: StructurePos) -> Option<String> {
        None
    }
    fn merge_structure_data(&mut self, pos: StructurePos, data: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn fluid(&mut self, pos: BlockPos) -> Option<Fluid> {
        None
    }
    fn take_fluid(&mut self, pos: BlockPos) -> Option<String> {
        None
    }
    fn place_fluid(&mut self, pos: BlockPos, fluid: &str) -> Result<bool, String> {
        Err("not supported".into())
    }
    fn break_block(&mut self, pos: BlockPos, drops: bool) -> bool {
        false
    }
    /// `plugin` asks for it.
    fn break_block_as(&mut self, plugin: &str, player: i32, pos: BlockPos) -> Result<(), String> {
        Err("not supported".into())
    }
    fn block_data(&mut self, pos: BlockPos) -> Option<String> {
        None
    }
    fn sign_lines(&mut self, pos: BlockPos, back: bool) -> Option<Vec<String>> {
        None
    }
    fn set_sign_lines(&mut self, pos: BlockPos, lines: &[String], back: bool) -> Result<(), String> {
        Err("not supported".into())
    }
    fn get_data(&mut self, plugin: &str, on: DataHolder, key: &str) -> Option<String> {
        None
    }
    fn set_data(&mut self, plugin: &str, on: DataHolder, key: &str, value: Option<&str>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn data_keys(&mut self, plugin: &str, on: DataHolder) -> Vec<String> {
        Vec::new()
    }
    fn item_in_use(&mut self, player: i32) -> Option<ItemUse> {
        None
    }
    fn wear_item(&mut self, player: i32, hand: Hand, amount: u16) -> Result<bool, String> {
        Err("not supported".into())
    }
    fn set_item_cooldown(&mut self, player: i32, item: &str, ticks: u32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn item_cooldown(&mut self, player: i32, item: &str) -> u32 {
        0
    }
    fn shoot(&mut self, shooter: i32, shot: &Shot) -> Result<i32, String> {
        Err("not supported".into())
    }
    fn merge_block_data(&mut self, pos: BlockPos, data: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn highest_block(&mut self, dimension: Dimension, x: i32, z: i32) -> Option<i32> {
        None
    }
    fn redstone_power(&mut self, pos: BlockPos) -> u8 {
        0
    }
    /// The plugin's own redstone output at a block that gives off redstone (the runtime
    /// has checked that the block there is one of the calling plugin's).
    fn set_redstone_output(&mut self, pos: BlockPos, power: u8) -> Result<(), String> {
        Err("not supported".into())
    }
    /// The same for one side of the block only.
    fn set_side_redstone_output(&mut self, pos: BlockPos, side: Direction, power: u8) -> Result<(), String> {
        Err("not supported".into())
    }
    fn side_redstone_power(&mut self, pos: BlockPos, side: Direction) -> u8 {
        0
    }
    fn biome(&mut self, pos: BlockPos) -> String {
        "minecraft:plains".into()
    }
    fn set_biome(&mut self, from: BlockPos, to: BlockPos, biome: &str) -> Result<u32, String> {
        Ok(0)
    }
    fn light(&mut self, pos: BlockPos) -> Option<LightLevel> {
        None
    }
    fn is_loaded(&mut self, pos: BlockPos) -> bool {
        true
    }
    fn is_in_play(&mut self, pos: BlockPos) -> bool {
        true
    }
    fn block_hardness(&mut self, block: &str) -> Option<f32> {
        None
    }
    /// What of the server can be read from other threads, for jobs.
    fn reads(&mut self) -> Option<Arc<dyn jobs::Reads>> {
        None
    }
    fn read_chunk(&mut self, chunk: ChunkPos) -> Option<ChunkBlocks> {
        None
    }
    /// A channel for mods was opened that was not open before (`mods`).
    fn channel_opened(&mut self, channel: &str) {}
    fn mod_channels(&self, id: i32) -> Vec<String> {
        Vec::new()
    }
    fn send_to_mod(&mut self, id: i32, channel: &str, data: Vec<u8>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn saved_regions(&mut self, dimension: Dimension) -> Vec<(i32, i32)> {
        Vec::new()
    }
    fn saved_chunks(&mut self, dimension: Dimension, rx: i32, rz: i32) -> Vec<ChunkPos> {
        Vec::new()
    }
    fn changed_chunks(&mut self, dimension: Dimension, since: u64) -> ChunkChanges {
        ChunkChanges { upto: since, chunks: Vec::new() }
    }
    /// Put a picture (checked by the runtime) on player `id`'s screen on behalf of `plugin`.
    fn show_picture(&mut self, plugin: &str, id: i32, name: &str, picture: &ScreenPicture) -> Result<(), String> {
        Err("not supported".into())
    }
    fn hide_picture(&mut self, plugin: &str, id: i32, name: &str) {}
    /// An item as a slot shows it (the runtime checked the place).
    fn show_item(&mut self, plugin: &str, id: i32, name: &str, item: item_pictures::OnScreen) -> Result<(), String> {
        Err("not supported".into())
    }
    /// The same for the picture that fills the screen.
    fn show_full_picture(&mut self, plugin: &str, id: i32, picture: FullPicture) -> Result<(), String> {
        Err("not supported".into())
    }
    fn hide_full_picture(&mut self, plugin: &str, id: i32) {}
    fn can_show_pictures(&self, id: i32) -> bool {
        false
    }
    fn new_map(&mut self, plugin: &str) -> Result<i32, String> {
        Err("not supported".into())
    }
    /// Draw on a map `plugin` made (the runtime checked the rectangle and the pixels).
    fn draw_map(&mut self, plugin: &str, map: i32, x: u8, y: u8, width: u8, pixels: &[u32]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_map_markers(&mut self, plugin: &str, map: i32, markers: &[MapMarker]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn block_info(&mut self, block: &str) -> Option<BlockInfo> {
        None
    }
    fn block_boxes(&mut self, block: &str, kind: BlockBoxesKind) -> Option<Vec<BlockBox>> {
        None
    }
    fn show_cracks(&mut self, pos: BlockPos, progress: Option<f32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn insert_item(&mut self, pos: BlockPos, item: &ItemStack, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        Err("not supported".into())
    }
    fn extract_item(&mut self, pos: BlockPos, id: Option<&str>, count: u8, side: Option<Direction>) -> Result<Option<ItemStack>, String> {
        Err("not supported".into())
    }
    fn set_on_fire(&mut self, id: i32, ticks: u32) -> bool {
        false
    }
    fn fire_ticks(&mut self, id: i32) -> u32 {
        0
    }
    fn eye_location(&mut self, id: i32) -> Option<Location> {
        None
    }
    /// Follow a line (the runtime checked that its numbers are numbers).
    fn raycast(&mut self, start: Location, direction: Vec3, distance: f64, stops: RayStops, ignore: Option<i32>) -> Option<RayHit> {
        None
    }
    fn spawn_location(&self) -> Location;
    fn set_spawn_location(&mut self, to: Location) -> Result<(), String> {
        Ok(())
    }
    fn border(&self, dimension: Dimension) -> Option<Border> {
        None
    }
    fn set_border(&mut self, dimension: Dimension, border: &Border) -> Result<(), String> {
        Ok(())
    }
    fn player_border(&self, id: i32) -> Option<Border> {
        None
    }
    fn set_player_border(&mut self, id: i32, border: Option<&Border>) -> Result<(), String> {
        Ok(())
    }
    fn roll_loot(&mut self, table: &str, at: Location, who: Option<i32>, luck: f32) -> Result<Vec<ItemStack>, String> {
        Ok(Vec::new())
    }
    fn templates(&self) -> Vec<String> {
        Vec::new()
    }
    fn template_size(&self, id: &str) -> Result<Vec3, String> {
        Err(format!("there is no template {id}"))
    }
    fn template_blocks(&self, id: &str, turn: TemplateTurn, mirror: TemplateMirror) -> Result<Vec<(BlockPos, String)>, String> {
        Err(format!("there is no template {id}"))
    }
    fn place_template(&mut self, id: &str, at: BlockPos, how: TemplatePlacing) -> Result<(), String> {
        Err("there is no land here".into())
    }
    /// Keep a box of the world as `plugin`'s template `name`.
    fn save_template(&mut self, plugin: &str, name: &str, from: BlockPos, to: BlockPos, entities: bool) -> Result<(), String> {
        Err("there is no land here".into())
    }
    /// A box of the world, with what lives in it.
    fn copy_building(&mut self, from: BlockPos, to: BlockPos, entities: bool) -> Result<Building, String> {
        Err("there is no land here".into())
    }
    fn place_building(&mut self, at: BlockPos, what: &Building, how: AreaPlacing) -> Result<u32, String> {
        Err("there is no land here".into())
    }
    /// Keep a building as `plugin`'s template `name`.
    fn save_building(&mut self, plugin: &str, name: &str, what: &Building) -> Result<(), String> {
        Err("there is no land here".into())
    }
    fn remove_template(&mut self, plugin: &str, name: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn place_feature(&mut self, id: &str, at: BlockPos) -> Result<(), String> {
        Err("there is no land here".into())
    }
    fn place_structure(&mut self, id: &str, at: BlockPos) -> Result<(), String> {
        Err("there is no land here".into())
    }
    fn bone_meal(&mut self, at: BlockPos) -> bool {
        false
    }
    fn random_tick(&mut self, at: BlockPos) -> bool {
        false
    }
    /// The portal somebody who goes through one here comes out of.
    fn structures_at(&mut self, pos: BlockPos) -> Vec<StructureHere> {
        Vec::new()
    }
    fn portal_exit(&mut self, pos: BlockPos) -> Result<Option<BlockPos>, String> {
        Ok(None)
    }
    /// The points of interest up to so many blocks away (at most `POINTS_FAR`), the nearest first.
    fn points_of_interest(&mut self, near: BlockPos, radius: u32, what: &str) -> Result<Vec<PointOfInterest>, String> {
        Ok(Vec::new())
    }
    /// What finds the place (it runs on another thread), or why there is nothing to look for.
    fn find_place(&mut self, near: BlockPos, kind: PlaceKind, what: &str) -> Result<Finder, String> {
        Err("there is no land here".into())
    }
    /// (Of these, those with a dimension are about what it has for itself, wherever it has that.)
    fn time_of_day(&self, dimension: Option<Dimension>) -> u32 {
        0
    }
    fn day(&self, dimension: Option<Dimension>) -> u64 {
        0
    }
    fn set_time_of_day(&mut self, ticks: Option<u32>, dimension: Option<Dimension>) -> Result<(), String> {
        Ok(())
    }
    fn game_time(&self) -> u64 {
        0
    }
    fn weather(&self, dimension: Option<Dimension>) -> Weather {
        Weather::Clear
    }
    fn biome_looks(&mut self) -> Vec<BiomeLook> {
        Vec::new()
    }
    /// Biomes by their numbers and what `data::biome_looks::find` gave for them.
    fn wear_looks(&mut self, what: &[(u8, u16)]) {}
    fn set_weather(&mut self, weather: Option<Weather>, duration: Option<u32>, dimension: Option<Dimension>) -> Result<(), String> {
        Ok(())
    }
    fn game_rule(&self, name: &str, dimension: Option<Dimension>) -> Option<String> {
        None
    }
    fn set_game_rule(&mut self, name: &str, value: Option<&str>, dimension: Option<Dimension>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn difficulty(&self, dimension: Option<Dimension>) -> Difficulty {
        Difficulty::Normal
    }
    fn set_difficulty(&mut self, difficulty: Option<Difficulty>, dimension: Option<Dimension>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn explode(&mut self, at: Location, power: f32, fire: bool, break_blocks: bool, by: Option<i32>) -> Result<(), String> {
        Ok(())
    }
    fn make_vibration(&mut self, at: Location, event: &str, by: Option<i32>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn strike_lightning(&mut self, at: Location, effect_only: bool) -> Result<(), String> {
        Ok(())
    }
    fn play_sound(&mut self, category: Option<SoundCategory>, sound: &str, at: Location, volume: f32, pitch: f32, only: Option<&[i32]>) {}
    /// Lay aside what a player is about to hear, for `on-sounds` to be asked about it.
    fn shape_sounds(&mut self, player: i32) -> Result<(), String> {
        Err("not supported".into())
    }
    fn stop_sound(&mut self, player: i32, sound: Option<&str>) {}
    fn spawn_particle(&mut self, shown: Particles, only: Option<&[i32]>) -> Result<(), String> {
        Ok(())
    }
    /// These blocks give this off by themselves from now on (`effects`).
    fn set_block_effects(&mut self, plugin: &str, blocks: &str, effects: Vec<BlockEffect>) -> Result<(), String> {
        Ok(())
    }
    fn run_command(&mut self, line: &str) -> Vec<String>;
    /// The same without a word to operators, and it says whether it worked.
    fn run_quietly(&mut self, line: &str) -> Result<Vec<String>, String> {
        Ok(self.run_command(line))
    }
    fn run_command_as(&mut self, id: i32, line: &str);
    /// Whether player `id` has a permission (`perms`); false for nobody online.
    fn has_permission(&self, id: i32, node: &str) -> bool {
        false
    }
    fn member_has_permission(&self, uuid: &str, node: &str) -> bool {
        false
    }
    fn groups(&self) -> Vec<PlayerGroup> {
        Vec::new()
    }
    fn set_group(&mut self, group: PlayerGroup) -> Result<(), String> {
        Err("not supported".into())
    }
    fn remove_group(&mut self, name: &str) -> bool {
        false
    }
    /// What the owner said about a player; None: that is no UUID.
    fn member(&self, uuid: &str) -> Option<GroupMember> {
        None
    }
    fn set_member(&mut self, member: GroupMember) -> Result<(), String> {
        Err("not supported".into())
    }
    /// What of that ends by itself, and when, in seconds since 1970.
    fn endings(&self, uuid: &str) -> Vec<(Grant, u64)> {
        Vec::new()
    }
    fn set_ending(&mut self, uuid: &str, what: Grant, at: Option<u64>) -> Result<(), String> {
        Err("not supported".into())
    }
    /// What is said about a player under a name, by them or their groups.
    fn value_of(&self, uuid: &str, name: &str) -> Option<String> {
        None
    }
    fn set_value(&mut self, uuid: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        Err("not supported".into())
    }
    /// What the game has to say for a word in a text (`fill`); `about`: the player it is about.
    fn word(&mut self, name: &str, detail: &str, about: Option<i32>) -> fill::Said {
        fill::Said::Unknown
    }
    /// The game's own words.
    fn known_words(&self) -> Vec<WordSpec> {
        Vec::new()
    }
    /// Show player `id` a form on behalf of `plugin`: the form's number, or what is
    /// wrong with it.
    fn show_form(&mut self, plugin: &str, id: i32, form: Form) -> Result<u32, String> {
        Err("not supported".into())
    }
    fn close_form(&mut self, plugin: &str, id: i32) {}
    /// Put something into the server's menu (`server_menu`), with the texts its words can be keys of.
    fn set_menu_entry(&mut self, plugin: &str, entry: MenuEntry, texts: Arc<languages::Texts>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn remove_menu_entry(&mut self, plugin: &str, id: &str) -> bool {
        false
    }
    fn show_server_menu(&mut self, id: i32) -> bool {
        false
    }
    /// Show player `id` an item menu on behalf of `plugin`: the menu's number, or what
    /// is wrong with it.
    fn show_menu(&mut self, plugin: &str, id: i32, menu: ItemMenu) -> Result<u32, String> {
        Err("not supported".into())
    }
    /// Open a trade screen with `plugin`'s offers for player `id`: the menu's number.
    fn open_trades(&mut self, plugin: &str, id: i32, title: &str, offers: &[TradeOffer]) -> Result<u32, String> {
        Err("not supported".into())
    }
    fn set_trades(&mut self, plugin: &str, id: i32, offers: &[TradeOffer]) -> Result<(), String> {
        Err("not supported".into())
    }
    /// What a villager or a wandering trader sells.
    fn villager_trades(&mut self, id: i32) -> Result<Vec<TradeOffer>, String> {
        Err("not supported".into())
    }
    fn set_villager_trades(&mut self, id: i32, offers: &[TradeOffer]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn set_menu_item(&mut self, plugin: &str, id: i32, slot: u32, item: Option<ItemStack>) {}
    /// Another title and other pictures for the item menu `plugin` shows player `id`.
    fn set_menu_title(&mut self, plugin: &str, id: i32, title: String, pictures: &[String]) -> Result<(), String> {
        Err("not supported".into())
    }
    fn close_menu(&mut self, plugin: &str, id: i32) {}
    fn menu_items(&self, plugin: &str, id: i32) -> Vec<MenuItem> {
        Vec::new()
    }
    fn stash_items(&mut self, plugin: &str, name: &str) -> Result<Vec<MenuItem>, String> {
        Err("no server".into())
    }
    fn set_stash_item(&mut self, plugin: &str, name: &str, slot: u32, item: Option<ItemStack>) -> Result<(), String> {
        Err("no server".into())
    }
    fn add_to_stash(&mut self, plugin: &str, name: &str, slots: u32, item: ItemStack) -> Result<Option<ItemStack>, String> {
        Err("no server".into())
    }
    fn remove_stash(&mut self, plugin: &str, name: &str) -> Result<bool, String> {
        Err("no server".into())
    }
    fn stashes(&self, plugin: &str) -> Vec<String> {
        Vec::new()
    }
    fn set_boss_bar(&mut self, plugin: &str, id: i32, bar: &str, look: &BossBar) {}
    fn remove_boss_bar(&mut self, plugin: &str, id: i32, bar: &str) {}
    /// Put `plugin`'s mark `name` on player `id`'s locator bar, or change it.
    fn set_mark(&mut self, plugin: &str, id: i32, name: &str, mark: &Mark) -> Result<(), String> {
        Err("not supported".into())
    }
    fn remove_mark(&mut self, plugin: &str, id: i32, name: &str) {}
    /// Make player `id` look like something else to the others, or like themself again.
    fn set_disguise(&mut self, plugin: &str, id: i32, disguise: Option<&Disguise>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn disguise(&self, id: i32) -> Option<Disguise> {
        None
    }
    /// Give player `id` another skin, or their own again.
    fn set_skin(&mut self, plugin: &str, id: i32, skin: Option<&NpcSkin>) -> Result<(), String> {
        Err("not supported".into())
    }
    fn skin(&self, id: i32) -> Option<NpcSkin> {
        None
    }
    /// The signed skin a player wears now: a value and its signature.
    fn skin_textures(&self, id: i32) -> Option<(String, Option<String>)> {
        None
    }
    /// Send player `id`'s camera from shot to shot (`game::scene`).
    fn move_camera(&mut self, plugin: &str, id: i32, shots: &[CameraShot]) -> Result<(), String> {
        Err("not supported".into())
    }
    /// End the scene `plugin` shows a player.
    fn release_camera(&mut self, plugin: &str, id: i32) {}
    fn camera(&self, id: i32) -> Option<Location> {
        None
    }
    /// Cover a player's screen with a colour: ticks to come, to stay, to go. False when they are not
    /// shown it.
    fn fade_screen(&mut self, id: i32, color: u32, ticks: [u32; 3]) -> bool {
        false
    }
    fn shake_camera(&mut self, id: i32, strength: f32, ticks: u32) {}
    fn set_zoom(&mut self, id: i32, times: f32, ticks: u32) {}
    fn set_spyglass(&mut self, id: i32, times: Option<f32>) {}
    fn show_screen_effect(&mut self, id: i32, what: ScreenEffect) {}
    fn set_sidebar(&mut self, plugin: &str, id: i32, title: &str, lines: &[String]) {}
    fn clear_sidebar(&mut self, plugin: &str, id: i32) {}
    fn set_tab_list(&mut self, id: i32, header: &str, footer: &str) {}
    /// Show player `id` a toast, or say what is wrong with it.
    fn show_toast(&mut self, id: i32, toast: &Toast) -> Result<(), String> {
        Err("not supported".into())
    }
    /// Open a book on player `id`'s screen, or say what is wrong with it.
    fn show_book(&mut self, id: i32, book: &Book) -> Result<(), String> {
        Err("not supported".into())
    }
}

/// Something that happened and that plugins only hear of, kept until their turn in the tick
/// (`sim/plugin_news.rs`). Players and entities are as they were when it happened.
#[derive(Debug)]
pub enum News {
    Wake(Player, BlockPos),
    /// The slot they turned to, and the one before.
    HoldSlot(Player, u32, u32),
    Blow(Player, Blow),
    /// Their new level, and the one before.
    Level(Player, u32, u32),
    /// What they made, and the recipe's id.
    Craft(Player, ItemStack, String),
    Enchant(Player, ItemStack, u32),
    /// The signal at a plugin's block changed while plugins were busy: it was a call of theirs.
    Redstone { dim: crate::world::dim::Dim, pos: [i32; 3], was: u8 },
    /// Where which machine made something, what it took for it and what came of it.
    Make(BlockPos, String, Vec<ItemStack>, Vec<ItemStack>),
    /// The trader and what was bought.
    Trade(Player, Entity, ItemStack),
    /// Its id and title.
    Advancement(Player, String, Option<String>),
    /// The kind of screen, and the block or entity it showed.
    Close(Player, &'static str, Option<BlockPos>, Option<i32>),
    Tame(Player, Entity),
    Breed { by: Option<Player>, parent: Entity, other: Entity, child: Option<i32> },
    Dismount(Entity, Option<Entity>),
    Jump(Player),
    Sprint(Player, bool),
    /// They got up from how a plugin had them lie or crawl.
    GetUp(Player, BodyPose),
    /// They stopped gliding.
    Landed(Player),
    /// What they wear there now, and what they wore before.
    Wear(Player, EquipmentSlot, Option<ItemStack>, Option<ItemStack>),
    /// What is worn out.
    ItemBreak(Player, ItemStack),
    /// Its id.
    EffectEnd(Player, String),
    /// Slots of an item menu that changed: the plugin that showed it and the menu's number.
    Menu(Player, String, u32, Vec<u32>),
    /// An offer that was taken on a plugin's trade screen: the plugin, the menu's number, which.
    Offer(Player, String, u32, u32),
    /// A skin that a plugin gave them is on them, or what is wrong with it.
    Skin(Player, String, NpcSkin, Option<String>),
    /// A ban, and whether it was lifted.
    Ban(Ban, bool),
    /// Who is on the allow list now, or off it.
    Allow(KnownPlayer, bool),
    /// An operator as they are now (level 0: none any more), and the level they had.
    Operator(Operator, u8),
    /// What became of a raid that goes on.
    Raid(Raid, RaidStep),
}

impl News {
    /// Whose doing it was: nobody hears of someone who is gone.
    pub fn player(&self) -> Option<i32> {
        match self {
            News::Wake(p, ..) | News::HoldSlot(p, ..) | News::Blow(p, ..) | News::Level(p, ..) | News::Craft(p, ..) | News::Enchant(p, ..) | News::Menu(p, ..) => Some(p.id),
            News::Jump(p) | News::Landed(p) | News::GetUp(p, ..) | News::Sprint(p, ..) | News::Wear(p, ..) | News::ItemBreak(p, ..) | News::EffectEnd(p, ..) => Some(p.id),
            News::Trade(p, ..) | News::Offer(p, ..) | News::Skin(p, ..) | News::Advancement(p, ..) | News::Close(p, ..) | News::Tame(p, ..) => Some(p.id),
            News::Breed { .. } | News::Dismount(..) | News::Make(..) | News::Redstone { .. } => None,
            News::Ban(..) | News::Allow(..) | News::Operator(..) | News::Raid(..) => None,
        }
    }
}

/// A block a plugin wants a player to have broken.
#[derive(Debug)]
pub struct BreakAs {
    pub plugin: String,
    pub player: i32,
    pub dim: crate::world::dim::Dim,
    pub pos: [i32; 3],
    /// The kind of block it was then (`Registry::block_index`).
    pub block: u16,
}

/// How many things have set each other off up to here: a plugin's command ran a plugin's command,
/// something died of what a plugin did when something had died.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chain {
    pub commands: u32,
    pub events: u32,
    /// It goes on from an earlier tick.
    waited: bool,
}

impl Chain {
    /// So many commands may set each other off in a row: more do so without an end.
    pub const COMMANDS: u32 = 32;
    /// The same for events, of which the rest waits for the next tick.
    pub const EVENTS: u32 = 64;
    /// So many may be set off by others at once: if each command runs two more, that soon comes to
    /// billions.
    pub const COMMANDS_AT_ONCE: u32 = 4000;
    pub const EVENTS_AT_ONCE: u32 = 1000;
    /// So much may wait for the next tick.
    pub const WAITING: usize = 10_000;
}

/// What waits until plugins return, and what else came of something that waited.
#[derive(Default)]
pub struct Queue {
    waiting: std::collections::VecDeque<(Chain, Queued)>,
    /// What waits for the next tick.
    later: Vec<(Chain, Queued)>,
    /// What is being done right now is so deep in a chain.
    now: Chain,
    /// The queue is being worked off.
    pub under_way: bool,
    /// So many commands and events were set off by others since then.
    commands: u32,
    events: u32,
}

impl Queue {
    pub fn push(&mut self, q: Queued) {
        let mut chain = self.now;
        if q.is_command() {
            chain.commands += 1;
            self.commands += (chain.commands > 1) as u32;
        } else {
            chain.events += 1;
        }
        self.waiting.push_back((chain, q));
    }

    /// Whether one more command may wait here.
    pub fn takes_command(&self) -> bool {
        self.now.commands < Chain::COMMANDS && (self.now.commands == 0 || self.commands < Chain::COMMANDS_AT_ONCE)
    }

    /// Nothing waits for the plugins to return.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The next thing to do.
    pub fn next(&mut self) -> Option<Queued> {
        while let Some((chain, q)) = self.waiting.pop_front() {
            let set_off = !q.is_command() && (chain.events > 1 || chain.waited);
            if set_off && (chain.events > Chain::EVENTS || self.events == Chain::EVENTS_AT_ONCE) {
                self.later.push((Chain { events: 1, waited: true, ..chain }, q));
                continue;
            }
            self.events += set_off as u32;
            self.now = chain;
            return Some(q);
        }
        None
    }

    /// All is done. How much waits for the next tick, and how much of it was too much.
    pub fn done(&mut self) -> (usize, usize) {
        let lost = self.later.len().saturating_sub(Chain::WAITING);
        self.later.truncate(Chain::WAITING);
        (self.now, self.commands, self.events, self.under_way) = (Chain::default(), 0, 0, false);
        (self.later.len(), lost)
    }

    /// The next tick is here: whether something waited for it.
    pub fn go_on(&mut self) -> bool {
        self.waiting.extend(self.later.drain(..));
        !self.waiting.is_empty()
    }
}

/// An event that happened while plugins were busy, delivered once they return.
#[derive(Debug)]
pub enum Queued {
    Join(i32),
    Death(i32, String),
    /// Someone's death is to be announced with this line.
    AnnounceDeath(i32, crate::text::Text),
    Respawn(i32),
    /// A mob died (what it was, and who killed it).
    EntityDeath(Box<Entity>, Option<i32>),
    /// A player arrived in another dimension (from this one).
    ChangeDimension(i32, Dimension),
    /// A plugin command run from inside a plugin call: who ran it and the line.
    Command(Option<i32>, String),
    /// One that was read with the command tree (`CmdState::for_plugins` has it).
    ReadCommand,
    /// A form was answered (closed) by something a plugin did: the player, the plugin
    /// that showed it, the form's number and the answer.
    FormAnswer(i32, String, u32, FormResponse),
    /// An item menu went from a player's screen by something a plugin did: the player,
    /// the plugin that showed it, the menu's number, what its open slots held, and whether
    /// that is the plugin's now.
    MenuClosed(i32, String, u32, Vec<MenuItem>, bool),
    /// A plugin stopped, and why.
    PluginStopped(String, PluginEnd),
}

impl Queued {
    fn is_command(&self) -> bool {
        matches!(self, Queued::Command(..) | Queued::ReadCommand)
    }
}

/// A form a player has open.
pub struct OpenForm {
    pub number: u32,
    /// The plugin that showed it, and hears the answer.
    pub plugin: String,
    pub form: Arc<crate::game::form::Form>,
}

/// An item menu a player has open.
pub struct OpenMenu {
    pub number: u32,
    /// The plugin that showed it, and hears the clicks.
    pub plugin: String,
    /// The screen's window id: the menu is on screen while the player's screen has it.
    pub window: u8,
    /// What is in its open slots when it closes is the plugin's.
    pub hand_over: bool,
    pub title: crate::nbt::Tag,
}

/// A sidebar a plugin shows a player.
pub struct Sidebar {
    pub plugin: String,
    pub title: String,
    pub lines: Vec<String>,
}

/// A mark on a player's locator bar.
pub struct OwnMark {
    /// What the client knows it by.
    pub uuid: uuid::Uuid,
    pub mark: Mark,
    /// What it looks like for a player who has the plugins' pack, or has not (`packed`).
    pub look: Arc<crate::game::command_out::WaypointIcon>,
    pub packed: bool,
    /// What the client was told last: the level it was in, the block, the look.
    pub shown: Option<(crate::world::dim::Dim, [i32; 3], Arc<crate::game::command_out::WaypointIcon>)>,
}

/// The marks of each player, by (plugin, the plugin's name for it).
pub type Marks = std::collections::BTreeMap<i32, std::collections::BTreeMap<(String, String), OwnMark>>;

/// What plugins have on players' screens, by player id. A player who leaves takes
/// theirs along; disabling the plugins clears everything.
#[derive(Default)]
pub struct Screens {
    pub forms: std::collections::BTreeMap<i32, OpenForm>,
    /// Who has a screen before them that a plugin draws. Java's game leaves it there when they
    /// answer, until it is told otherwise.
    pub drawn: std::collections::BTreeSet<i32>,
    pub menus: std::collections::BTreeMap<i32, OpenMenu>,
    /// Boss bars by (plugin, the plugin's name for the bar): the id clients know the bar
    /// by, and how it looks.
    pub bars: std::collections::BTreeMap<i32, std::collections::BTreeMap<(String, String), (uuid::Uuid, BossBar)>>,
    pub sidebars: std::collections::BTreeMap<i32, Sidebar>,
    /// Those of other plugins that have to wait below it, the next one last.
    pub sidebars_below: std::collections::BTreeMap<i32, Vec<Sidebar>>,
    /// What operators have before them of `/plugins settings`.
    pub settings: std::collections::BTreeMap<i32, config::Page>,
    /// The plugins whose page of `/plugins menu` those are to come back to.
    pub settings_back: std::collections::BTreeMap<i32, String>,
    /// What operators have before them of `/plugins menu`.
    pub menu: std::collections::BTreeMap<i32, menu::Page>,
    /// What the buttons of the server's menu before players pick (`/menu`),
    pub server_menu: std::collections::BTreeMap<i32, Vec<String>>,
    /// and the page of it that Bedrock players have in the game's settings.
    pub pages: std::collections::BTreeMap<i32, (u32, Arc<crate::game::form::Form>, Vec<String>)>,
    /// Pictures by (plugin, the plugin's name for it). One boss bar carries all of a
    /// player's (`pictures`); it is there as long as there are any.
    pub pictures: std::collections::BTreeMap<i32, std::collections::BTreeMap<(String, String), ScreenPicture>>,
    /// The items among those (`show_item`), and those whose pictures are still on their way.
    pub items: std::collections::BTreeMap<i32, std::collections::BTreeMap<(String, String), item_pictures::OnScreen>>,
    /// Whose picture fills a player's screen.
    pub full_pictures: std::collections::BTreeMap<i32, String>,
    /// Who holds a player still (`hold_still`).
    pub held: std::collections::BTreeMap<i32, String>,
    /// The fogs each plugin has laid for a player. They get all of them, so that a diver's clear water
    /// and a storm's mist do not take each other away.
    pub fogs: std::collections::BTreeMap<i32, std::collections::BTreeMap<String, Vec<String>>>,
    pub marks: Marks,
    pub scenes: std::collections::BTreeMap<i32, crate::game::scene::Scene>,
    /// The colours over players' screens.
    pub fades: std::collections::BTreeMap<i32, crate::game::scene::Fade>,
    /// Counts forms, bars and marks, for their numbers and ids.
    pub next: u32,
}

impl Screens {
    /// A player has nothing of `/plugins` before them any more.
    pub fn no_pages(&mut self, id: i32) {
        self.settings.remove(&id);
        self.settings_back.remove(&id);
        self.menu.remove(&id);
        self.server_menu.remove(&id);
    }
}

/// A command some plugin added.
#[derive(Clone, Debug)]
pub struct CommandInfo {
    pub name: String,
    pub plugin: usize,
    /// The plugin's id, and what the plugin calls the command where `name` is an alias.
    pub id: String,
    pub main: String,
    pub usage: String,
    pub description: String,
    pub op_level: u8,
    /// The permission a player needs instead of the level.
    pub permission: Option<String>,
    /// Players' command lists have it. (`/<plugin>:<name>` always works, and is listed when
    /// the short name went to another plugin.)
    pub shown: bool,
    /// The ways to write it; none: its plugin takes any words.
    pub forms: Arc<[Vec<Part>]>,
}

/// A plugin's command as it is used.
#[derive(Clone, Debug)]
pub struct Used {
    /// The player it is run by or as, or the console (which stands for command blocks too).
    pub sender: CommandSender,
    /// Where it is run from.
    pub place: Location,
    /// What its parts were given.
    pub values: Vec<CommandGiven>,
}

/// A command without parts, used where its user stands.
impl From<CommandSender> for Used {
    fn from(sender: CommandSender) -> Used {
        let nowhere = Location { dimension: Dimension::Overworld, x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0 };
        let place = if let CommandSender::Player(p) = &sender { p.location } else { nowhere };
        Used { sender, place, values: Vec::new() }
    }
}

impl CommandInfo {
    /// The name its plugin knows it by, however long it was typed.
    pub fn own_name(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or(&self.name)
    }
}

/// Who wants the plugins loaded again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedBy {
    Player(i32),
    /// Someone else, such as the console, who reads the log.
    Console,
    /// Nobody: a file in the folder changed (`[plugins] watch`), or a plugin that stopped starts again.
    Folder,
}

/// A reload under way (see `Plugins::start_reload`).
pub struct Reloading {
    made: std::sync::mpsc::Receiver<Option<Fresh>>,
    pub by: AskedBy,
    /// Only say what it would change (`/plugins check`).
    pub only_look: bool,
    pub again: Again,
}

/// What something comes from, for `get-origin`.
#[derive(Clone, Copy, Default)]
pub struct Behind {
    /// The block whose turn it is, or that a player clicked.
    pub block: Option<(crate::world::dim::Dim, [i32; 3])>,
    /// The player, mob or whatever else moves.
    pub by: Option<i32>,
}

/// The game's handle on its plugins.
#[derive(Default)]
pub struct Plugins {
    /// None when there are no plugins, and while a call is running (the runtime is lent
    /// out so the simulation can be lent to it).
    rt: Option<Box<Runtime>>,
    busy: bool,
    /// Events some plugin wants.
    wanted: Evs,
    /// Which changes of blocks they hear of.
    pub heard: Arc<changes::Heard>,
    /// The items the server keeps for plugins.
    pub stashes: stash::Stashes,
    /// Until when carts with a hopper that were kept from it do not ask again, by entity id.
    pub cart_rests: std::collections::BTreeMap<i32, u64>,
    /// Plugin commands and aliases by name.
    commands: HashMap<String, Arc<CommandInfo>>,
    /// Vanilla's command tree with the plugin commands added (None: no plugin commands).
    tree: Option<Arc<Tree>>,
    /// The same for what no person types: functions and command blocks. There the game's own
    /// command goes before a plugin's of the same name.
    quiet_tree: Option<Arc<Tree>>,
    /// Set when the commands changed: players get their command lists again.
    pub commands_changed: bool,
    /// Plugins that stopped by themselves, whose screens are to be taken away.
    pub fallen: Vec<String>,
    /// What plugins changed about groups and players, which is still to be saved.
    pub perms_told: PermsTold,
    /// The names plugins keep for parts of their commands (`set-command-names`), as they are
    /// typed.
    pub names: Arc<OwnLists>,
    pub timers: bool,
    /// Some plugin does something at a time of the day.
    alarms: bool,
    /// Plugins being made ready to take the place of these, and who asked for it.
    pub reloading: Option<Reloading>,
    /// Those that stopped by themselves and start again.
    pub returns: returns::Returns,
    /// Plugins being got from the network, or being asked about there.
    pub fetching: Option<updates::Fetching>,
    /// Plugins that are looked at closely (`plugins times <plugin> <seconds>`), and until when.
    pub looks: Vec<(String, std::time::Instant)>,
    /// Hears of changes in the plugins folder (`[plugins] watch`).
    changes: Option<std::sync::mpsc::Receiver<()>>,
    /// Hears of changes in plugins' settings files.
    configs: Option<watch::Configs>,
    /// Events that happened while plugins were busy.
    pub queue: Queue,
    /// The log does not hear before this tick that plugins go on without an end.
    pub endless_told: u64,
    /// What plugins hear of at their next turn.
    pub news: Vec<News>,
    /// Blocks players are to break, as plugins asked (`break-block-as`).
    pub breaks: Vec<BreakAs>,
    /// The `/plugins` command exists (plugins are switched on).
    pub enabled: bool,
    /// Forms, boss bars and sidebars plugins are showing.
    pub screens: Screens,
    /// The data packs' dialogs on the screens of players on Bedrock.
    pub dialogs: crate::game::dialog::Dialogs,
    /// What players look like to the others, by their ids.
    pub disguises: std::collections::BTreeMap<i32, crate::game::disguise::Costume>,
    /// The skins that plugins gave players.
    pub skins: crate::game::PluginSkins,
    /// Which plugin did what to whom, of all that ends with it.
    pub deeds: deeds::Deeds,
    /// Somebody's sounds are laid aside for the end of the tick (sim/plugin_sounds.rs).
    pub shaping: bool,
    /// Who has which permission (`permissions.json`), and the nodes plugins declared.
    pub perms: perms::Permissions,
    /// Command trees for players who may not use every plugin command they would see by
    /// level, by the commands they may not use.
    hidden_trees: HashMap<Vec<String>, Arc<Tree>>,
    /// Vanilla's tree for reading the commands of players whose permissions give or take
    /// vanilla commands, by those changes.
    own_trees: HashMap<Vec<String>, Arc<Tree>>,
    /// Redstone at plugin blocks: what each one last heard, and what plugins make some give.
    pub redstone: Redstone,
    /// Plugin blocks whose items changed this tick, for `on-contents-change` (told in this
    /// order).
    pub contents: std::collections::BTreeSet<(crate::world::dim::Dim, [i32; 3])>,
    /// Models that spin, by entity id (ticked in id order).
    pub spinning: std::collections::BTreeMap<i32, Spin>,
    /// Animations players' bodies are playing, by their ids.
    pub playing: std::collections::BTreeMap<i32, player_moves::Playing>,
    /// Moving structures that got to where they were sent, for `on-structure-arrive`.
    pub arrived: Vec<(crate::world::dim::Dim, i32)>,
    /// Cracks plugins show on blocks their machines dig, the oldest first.
    pub cracks: Vec<Cracks>,
    /// Counts cracks, for their numbers.
    pub next_crack: i32,
    /// Chunks plugins wait for (`hold-chunks`), the first asked for first.
    pub awaited: Vec<Awaited>,
    /// Land that is being put back as it was generated (`renew-land`), the first asked for first.
    pub renewals: Vec<Renewing>,
    /// Counts them, for their numbers.
    pub next_renewal: u32,
    /// Java players whose view shakes (`shake-camera`).
    pub shaking: std::collections::BTreeMap<i32, crate::game::sim::Shaking>,
    /// Java players who see everything nearer, or whose spyglass does less than others (`game::zoom`):
    /// their games are told when they begin to run or to look through it.
    pub nearer: std::collections::BTreeSet<i32>,
    /// The blocks plugins follow (`follow-blocks`).
    pub follows: follow::Follows,
    /// What blocks give off by themselves (`set-block-effects`).
    pub effects: effects::Effects,
    /// What players find in the server's menu.
    pub server_menu: server_menu::ServerMenu,
    /// Worlds plugins want gone: they go with this tick.
    pub doomed: Vec<crate::world::dim::Dim>,
    /// Worlds that are being made as copies of others.
    pub copies: Vec<crate::world::dim::Dim>,
    /// Pressure plates that plugins kept up, and under whom, with the world's time until which
    /// they are not asked about the same one again.
    pub kept_up: std::collections::BTreeMap<(crate::world::dim::Dim, [i32; 3], i32), u64>,
    /// The same for mobs that plugins kept from picking up an item (the mob, the item).
    pub left_lying: std::collections::BTreeMap<(i32, i32), u64>,
    /// The same for machines whose fuel they kept.
    pub cold: std::collections::BTreeMap<(crate::world::dim::Dim, [i32; 3]), u64>,
    /// Who joined and whose game does not show the world yet, while a plugin waits for that.
    pub unready: Vec<i32>,
    /// And for nights that go on because a plugin said so.
    pub long_nights: std::collections::BTreeMap<crate::world::dim::Dim, u64>,
}

/// Chunks a plugin waits for, each with its dimension.
pub struct Awaited {
    pub plugin: String,
    pub chunks: Vec<(crate::world::dim::Dim, i32, i32)>,
}

/// Land that is being put back as it was generated.
pub struct Renewing {
    pub plugin: String,
    pub number: u32,
    pub dim: crate::world::dim::Dim,
    /// The corners of the box.
    pub lo: [i32; 3],
    pub hi: [i32; 3],
    /// Whether the mobs come back that the land was made with.
    pub entities: bool,
    pub land: crate::world::renew::Renewal,
    /// The chunks that are not put back yet.
    pub left: std::collections::VecDeque<crate::world::ChunkPos>,
    /// How many blocks changed so far.
    pub changed: u32,
}

/// Breakers numbered this or below are plugins' machines (`show-cracks`), not entities.
pub const MACHINE: i32 = -1_000_000_000;

/// The cracks a plugin shows on a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cracks {
    pub dim: crate::world::dim::Dim,
    pub pos: [i32; 3],
    /// Who breaks it, as clients are told: `MACHINE` or below.
    pub by: i32,
    /// The block that is dug: when another takes its place the cracks go.
    pub state: u16,
    pub stage: i8,
    /// How far the plugin said it is, and at which tick the stage before this one began.
    pub progress: f32,
    pub since: u64,
    /// The tick of the plugin's last call, and of the last word to clients.
    pub called: u64,
    pub sent: u64,
    /// How far a Bedrock client is, which moves its cracks on by itself: as of `sent`, and
    /// what it adds each tick.
    pub shown: f32,
    pub pace: f32,
    /// How far they are meant to be when the next step is due.
    pub aim: f32,
}

/// A spinning model: how far round it is (degrees, 0 to 360) and when its Java viewers
/// were last sent where it will be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spin {
    pub dim: crate::world::dim::Dim,
    pub angle: f32,
    /// Ticks until the next rotation is sent (0: send it now).
    pub due: u32,
}

/// Redstone at plugin blocks, by dimension and position. Only blocks with power in them
/// or out of them are kept, and a block that goes takes its entries with it. Looked up
/// and changed by position only (no walk over these decides anything).
#[derive(Default)]
pub struct Redstone {
    /// The power each plugin block last heard coming in (`on-redstone`).
    pub heard: HashMap<(crate::world::dim::Dim, [i32; 3]), u8>,
    /// The power plugins make their blocks give (`set-redstone-output`).
    pub given: HashMap<(crate::world::dim::Dim, [i32; 3]), u8>,
    /// The power plugins make one side of their blocks give (`set-side-redstone-output`),
    /// by side: down, up, north, south, west, east.
    pub sides: HashMap<(crate::world::dim::Dim, [i32; 3]), [u8; 6]>,
}

impl Plugins {
    /// Load every plugin in the folder (not enabled yet: see `Runtime::enable_all`).
    pub fn load(s: &Settings) -> Plugins {
        let mut p = Plugins { enabled: s.enabled, ..Default::default() };
        if s.enabled {
            // Loaded already when the server started them ahead of the world.
            let ahead = s.preloaded.0.lock().take();
            p.rt = if s.preloaded.1.swap(false, std::sync::atomic::Ordering::AcqRel) { ahead } else { ahead.or_else(|| Runtime::load(s).map(Box::new)) };
            p.set_commands(Vec::new());
            if s.watch {
                p.changes = watch::start(s.folder.clone());
            }
        }
        p.watch_configs();
        p.refresh();
        p
    }

    /// Listen to changes in the settings files of the plugins there are.
    fn watch_configs(&mut self) {
        let all = self.rt.as_ref().map(|r| r.configs()).unwrap_or_default();
        self.configs = watch::Configs::watch(all.into_iter().map(|(id, c)| (id, c.file().to_path_buf())).collect());
    }

    /// The next plugin whose settings file changed, and what is in it.
    pub fn config_changed(&self) -> Option<(String, config::OnDisk)> {
        self.configs.as_ref().filter(|_| !self.busy)?.next()
    }

    /// Whether a plugin's file changed since this was last asked, and the plugins can be
    /// loaded again now (a change waits for a reload that is under way).
    pub fn folder_changed(&self) -> bool {
        self.changes.as_ref().is_some_and(|c| self.reloading.is_none() && !self.busy && c.try_recv().is_ok())
    }

    /// Whether any plugin wants this kind of event and can take it now (false while
    /// plugins are busy).
    #[inline]
    pub fn wants(&self, ev: Ev) -> bool {
        self.subscribed(ev) && !self.busy
    }

    /// There are plugins, though maybe none that is switched on.
    pub fn running(&self) -> bool {
        self.rt.is_some() || self.busy
    }

    /// A plugin wants this event (it may have to wait in the queue while a call runs).
    #[inline]
    pub fn subscribed(&self, ev: Ev) -> bool {
        self.wanted.has(ev)
    }

    /// As if a plugin wanted this event, for tests without plugins.
    #[cfg(test)]
    pub fn want(&mut self, ev: Ev) {
        self.wanted.set(ev, true);
        self.heard = Arc::new(changes::Heard::of(&[None]));
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Without plugins: take it that these changes are heard of.
    pub fn listens(&mut self, to: Option<&Arc<changes::Heard>>) {
        self.wanted.set(Ev::BlockChange, to.is_some());
        if let Some(h) = to && !Arc::ptr_eq(h, &self.heard) {
            self.heard = h.clone();
        }
    }

    /// Other blocks are in the tags now.
    pub fn tags_changed(&mut self) {
        if let Some(rt) = &mut self.rt {
            rt.kinds_anew();
        }
        self.refresh();
    }

    /// Events some plugin wants.
    pub fn wanted(&self) -> Evs {
        self.wanted
    }

    /// A tick begins, for the clocks of `plugins times`.
    pub fn count_tick(&mut self) {
        if let Some(rt) = &mut self.rt {
            rt.count_tick();
        }
    }

    /// The game stands still from now on: what plugins have in memory can wait on the disk.
    pub fn all_away(&mut self) {
        if let Some(rt) = &mut self.rt {
            rt.all_away();
        }
    }

    /// Whether a plugin waits for something that does not come with the game's ticks.
    pub fn waits(&self) -> bool {
        self.rt.as_ref().is_some_and(|rt| rt.waits()) || !self.awaited.is_empty() || !self.renewals.is_empty() || !self.copies.is_empty()
    }

    /// Whether something is being done for a plugin that comes to an end by itself.
    pub fn at_work(&self) -> bool {
        self.rt.as_ref().is_some_and(|rt| rt.at_work()) || !self.awaited.is_empty() || !self.renewals.is_empty() || !self.copies.is_empty()
    }

    /// Lend out the runtime for a call (None: no plugins, or already busy).
    pub fn begin(&mut self) -> Option<Box<Runtime>> {
        if self.busy {
            return None;
        }
        let rt = self.rt.take()?;
        self.busy = true;
        Some(rt)
    }

    /// Take the runtime back after a call.
    pub fn end(&mut self, rt: Box<Runtime>) {
        self.rt = Some(rt);
        self.busy = false;
        self.refresh();
    }

    /// Make the plugins in the folder ready on a thread of its own, for a reload, or only to
    /// look at what that would change. The ones there are go on meanwhile. False when one is
    /// under way already.
    pub fn start_reload(&mut self, s: &Settings, by: AskedBy, only_look: bool, again: Again) -> bool {
        if self.reloading.is_some() {
            return false;
        }
        let (tx, made) = std::sync::mpsc::channel();
        let s = s.clone();
        // (Where all of them go, what they ran in goes too.)
        let engine = self.rt.as_ref().filter(|_| again != Again::All).and_then(|rt| rt.engine());
        let begun = std::thread::Builder::new().name("flint-plugin-code".into()).stack_size(8 << 20).spawn(move || {
            let made = Fresh::make(&s, engine);
            strangers::look(&s.folder, &ids_of(made.as_ref().map(|m| &*m.rt)));
            crate::memory::release();
            let _ = tx.send(made);
        });
        if let Err(e) = begun {
            log::error!("cannot reload the plugins: {e}");
            return false;
        }
        self.reloading = Some(Reloading { made, by, only_look, again });
        self.timers = true;
        true
    }

    /// Get plugins from the network, or ask there about newer ones, on a thread of its own. False
    /// when that is under way already.
    pub fn start_fetching(&mut self, s: &Settings, by: AskedBy, wish: updates::Wish) -> bool {
        if self.fetching.is_some() {
            return false;
        }
        self.fetching = updates::Fetching::start(s, by, wish);
        self.timers |= self.fetching.is_some();
        self.fetching.is_some()
    }

    /// What came of `start_fetching`, once it is there and the plugins can be loaded again.
    pub fn fetched(&mut self) -> Option<(updates::Answer, AskedBy)> {
        if self.busy || self.reloading.is_some() {
            return None;
        }
        let answer = self.fetching.as_ref()?.answer()?;
        Some((answer, self.fetching.take()?.by))
    }

    /// The plugins `start_reload` made ready and who asked for them and why, once they are.
    pub fn reload_ready(&mut self) -> Option<(Option<Fresh>, Reloading)> {
        if self.busy {
            return None;
        }
        let r = self.reloading.as_ref()?;
        let made = match r.made.try_recv() {
            Ok(made) => made,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        Some((made, self.reloading.take()?))
    }

    /// Replace the runtime (reload). The old one must have been disabled.
    pub fn replace(&mut self, rt: Option<Box<Runtime>>) {
        self.rt = rt;
        self.busy = false;
        self.names = Default::default();
        self.follows.clear();
        self.effects.clear();
        self.server_menu.clear();
        self.watch_configs();
        self.set_commands(Vec::new());
        self.refresh();
    }

    /// Put others in the place of some of the plugins, which have been disabled; those that `stay`
    /// go on.
    pub fn renew(&mut self, mut rt: Box<Runtime>, stay: &std::collections::BTreeSet<String>) {
        if let Some(old) = self.rt.take() {
            rt.take_in(*old, stay);
        }
        self.rt = Some(rt);
        self.watch_configs();
        self.refresh();
    }

    /// What there is of a plugin beside the plugin itself goes: it has stopped.
    pub fn forget(&mut self, plugin: &str) {
        let lists = typed::list_name(plugin, "");
        if self.names.keys().any(|l| l.starts_with(&lists)) {
            Arc::make_mut(&mut self.names).retain(|l, _| !l.starts_with(&lists));
        }
        if self.follows.any() {
            self.follows.follow(plugin, Default::default(), false);
        }
        if self.effects.any() {
            self.effects.forget(plugin);
        }
        self.server_menu.forget(plugin);
        self.awaited.retain(|a| a.plugin != plugin);
        self.renewals.retain(|r| r.plugin != plugin);
    }

    /// Bring the lists that `/plugins` and `/perm` complete from up to date.
    pub fn list_names(&mut self) {
        if !self.enabled || self.busy {
            return;
        }
        let ids = self.runtime().map(|r| r.ids()).unwrap_or_default();
        let groups = self.perms.groups.keys().cloned().chain([perms::DEFAULT_GROUP.to_string()]).collect();
        let nodes = self.perms.declared.keys().cloned().collect();
        let powers = powers::Power::ALL.iter().map(|p| p.name()).chain([powers::EVERYTHING]).map(String::from).collect();
        let used = self.perms.groups.values().flat_map(|g| g.values.keys()).chain(self.perms.players.values().flat_map(|m| m.values.keys()));
        let values = std::collections::BTreeSet::from_iter(used.cloned().chain(["prefix", "suffix"].map(String::from))).into_iter().collect();
        let configs = self.runtime().map(|r| r.configs()).unwrap_or_default();
        let settings = configs.iter().flat_map(|(_, c)| c.all()).map(|(s, _)| s.name).collect();
        for (list, now) in
            [(typed::SETTINGS, settings), (typed::PLUGINS, ids), (typed::GROUPS, groups), (typed::PERMISSIONS, nodes), (typed::POWERS, powers), (typed::VALUES, values)]
        {
            if self.names.get(list).is_none_or(|had| !had.iter().eq(&now)) {
                Arc::make_mut(&mut self.names).insert(list.into(), Arc::new(now.into_iter().collect()));
            }
        }
    }

    /// Look at the runtime again: wanted events, timers, commands.
    fn refresh(&mut self) {
        match &mut self.rt {
            Some(rt) => {
                self.wanted = rt.wanted();
                if self.wanted.has(Ev::BlockChange) {
                    let now = rt.changes();
                    if !self.heard.is_of(&now) {
                        self.heard = Arc::new(changes::Heard::of(&now));
                    }
                    if self.heard.nothing() {
                        self.wanted.set(Ev::BlockChange, false);
                    }
                }
                self.timers = rt.has_timers() || self.reloading.is_some() || self.returns.waits() || self.fetching.is_some() || !self.looks.is_empty();
                self.alarms = rt.has_alarms();
                if let Some(list) = rt.take_commands() {
                    self.fallen.extend(rt.take_fallen());
                    self.perms.set_declared(rt.declared_permissions());
                    self.set_commands(list);
                }
            }
            None => {
                self.wanted = Evs::NONE;
                self.timers = self.reloading.is_some() || self.fetching.is_some() || !self.looks.is_empty();
                self.alarms = false;
            }
        }
    }

    /// Look at a plugin closely for a while. An error when that cannot be.
    pub fn look_closely(&mut self, id: &str, long: std::time::Duration) -> Result<(), String> {
        self.rt.as_mut().ok_or("The plugins are busy: try again in a moment")?.look_closely(id)?;
        self.looks.push((id.into(), std::time::Instant::now() + long));
        self.timers = true;
        Ok(())
    }

    /// The looks that are over: at which plugin, and what came of it. None: the plugin is gone or was
    /// started anew meanwhile.
    pub fn looked(&mut self) -> Vec<(String, Option<Sight>)> {
        let now = std::time::Instant::now();
        let Some(rt) = &mut self.rt else { return Vec::new() };
        self.looks.extract_if(.., |(_, until)| *until <= now).map(|(id, _)| (rt.looked(&id), id)).map(|(found, id)| (id, found)).collect()
    }

    /// Some plugin does something at a time of the day.
    pub fn has_alarms(&self) -> bool {
        self.alarms
    }

    /// `Runtime::tick` has something to do now: a timer waits, or the clock on the wall shows a time
    /// that some plugin does something at.
    pub fn has_work(&self) -> bool {
        self.timers || self.alarms && self.runtime().is_some_and(Runtime::alarm_rings)
    }

    /// A plugin has changed something about groups and players (`changed`), also what they may do
    /// (`rights`).
    pub fn perms_told(&mut self, changed: bool, rights: bool) {
        self.perms_told.changed |= changed;
        self.perms_told.rights |= rights;
    }

    /// The plugin commands now: the lookup table and the tree players get.
    fn set_commands(&mut self, list: Vec<CommandInfo>) {
        self.commands.clear();
        self.hidden_trees.clear();
        let mut extra = self.own_commands();
        for c in list {
            extra.push(extra_of(&c, self.shown_level(&c)));
            self.commands.insert(c.name.clone(), Arc::new(c));
        }
        let vanilla = crate::command::tree::tree();
        self.tree = Some(Arc::new(vanilla.with_extra(&extra)));
        extra.retain(|e| self.commands.contains_key(&e.name) && vanilla.command(&e.name).is_none());
        self.quiet_tree = (!extra.is_empty()).then(|| Arc::new(vanilla.with_extra(&extra)));
        self.commands_changed = true;
    }

    /// The commands that are there for plugins and by none of them.
    fn own_commands(&self) -> Vec<Extra> {
        let of_plugins = [plugins_command(), perm_command()].into_iter().filter(|_| self.enabled);
        of_plugins.chain(self.menu_any().then(menu_command)).collect()
    }

    /// Whether there may be something in the server's menu for somebody: of a plugin or a pack.
    pub fn menu_any(&self) -> bool {
        self.server_menu.any() || self.dialogs.any()
    }

    /// Have `/menu` among the commands if there is anything in the server's menu, and not if there
    /// is nothing. True: that has changed.
    pub fn menu_command(&mut self) -> bool {
        let there = self.tree.as_ref().is_some_and(|t| t.command("menu").is_some()) && !self.commands.contains_key("menu");
        if self.commands.contains_key("menu") || there == self.menu_any() {
            return false;
        }
        let list = std::collections::BTreeMap::from_iter(self.commands.drain());
        self.set_commands(list.into_values().map(Arc::unwrap_or_clone).collect());
        self.commands_changed = false;
        true
    }

    /// The tree functions' and command blocks' commands are read with (None: vanilla's).
    pub fn quiet_tree(&self) -> Option<Arc<Tree>> {
        self.quiet_tree.clone()
    }

    /// The plugin command with this name or alias.
    pub fn command(&self, name: &str) -> Option<Arc<CommandInfo>> {
        self.commands.get(name).cloned()
    }

    /// The id of the plugin whose command this is.
    pub fn owner_of(&self, cmd: &CommandInfo) -> &str {
        let name = cmd.own_name();
        let of = |k: &'_ str| k.rsplit_once(':').is_some_and(|(_, n)| n == name);
        let whole = self.commands.iter().find(|(k, c)| c.plugin == cmd.plugin && of(k));
        whole.and_then(|(k, _)| k.rsplit_once(':')).map_or("?", |(id, _)| id)
    }

    /// The command tree players get (None: vanilla's).
    pub fn tree(&self) -> Option<Arc<Tree>> {
        self.tree.clone()
    }

    /// Whether a player may use a plugin command: the permission it names, else the
    /// operator level.
    pub fn may_use(&self, cmd: &CommandInfo, uuid: uuid::Uuid, level: u8) -> bool {
        match &cmd.permission {
            Some(node) => self.perms.has(uuid, level, node),
            None => level >= cmd.op_level,
        }
    }

    /// The operator level the shared command tree shows a command at: its permission's
    /// default level, else its own.
    fn shown_level(&self, cmd: &CommandInfo) -> u8 {
        cmd.permission.as_deref().map_or(cmd.op_level, |node| self.perms.default_level(node))
    }

    /// The vanilla commands a player's permissions give or take (`minecraft.command.*`),
    /// against what their level allows, by name: `+time` given, `-stop` taken. Sorted.
    pub fn vanilla_changes(&self, uuid: uuid::Uuid, level: u8) -> Vec<String> {
        let t = crate::command::tree::tree();
        let mut out = Vec::new();
        for &c in &t.node(crate::command::tree::ROOT).children {
            let n = t.node(c);
            let Some(cmd) = perms::vanilla_command(t, &n.name) else { continue };
            let may = self.perms.has(uuid, level, &format!("{}{cmd}", perms::VANILLA));
            if may != (level >= n.level) {
                out.push(format!("{}{}", if may { '+' } else { '-' }, n.name));
            }
        }
        out.sort();
        out
    }

    /// The levels a tree shows changed vanilla commands at: 0 for one given, above every
    /// level (5) for one taken.
    fn change_levels(changes: &[String]) -> Vec<(String, u8)> {
        changes.iter().map(|c| (c[1..].to_string(), if c.starts_with('+') { 0 } else { 5 })).collect()
    }

    /// The tree a player's own commands are read with (None: vanilla's), when their
    /// permissions give or take vanilla commands.
    pub fn own_tree(&mut self, uuid: uuid::Uuid, level: u8) -> Option<Arc<Tree>> {
        let changes = self.vanilla_changes(uuid, level);
        if changes.is_empty() {
            return None;
        }
        if let Some(t) = self.own_trees.get(&changes) {
            return Some(t.clone());
        }
        let t = Arc::new(crate::command::tree::tree().with_levels(&Self::change_levels(&changes)));
        if self.own_trees.len() >= 64 {
            self.own_trees.clear();
        }
        self.own_trees.insert(changes, t.clone());
        Some(t)
    }

    /// The command tree a player gets: the shared one, or, when their permissions keep
    /// them from commands their level would show (or give them ones it would not), one of
    /// their own, kept for the next player in the same place.
    pub fn tree_for(&mut self, uuid: uuid::Uuid, level: u8) -> Option<Arc<Tree>> {
        let vanilla = self.vanilla_changes(uuid, level);
        let base = match self.tree.clone() {
            Some(t) => t,
            // No plugin commands: vanilla's tree, or its levels changed for this player.
            None => return self.own_tree(uuid, level),
        };
        let mut changed: Vec<String> = Vec::new();
        for c in self.commands.values().filter(|c| c.shown) {
            let shown = level >= self.shown_level(c);
            if c.permission.is_some() && self.may_use(c, uuid, level) != shown {
                changed.push(format!("{}{}", if shown { '-' } else { '+' }, c.name));
            }
        }
        if changed.is_empty() && vanilla.is_empty() {
            return Some(base);
        }
        changed.sort();
        let key: Vec<String> = changed.iter().cloned().chain(vanilla.iter().map(|v| format!("minecraft:{v}"))).collect();
        if let Some(t) = self.hidden_trees.get(&key) {
            return Some(t.clone());
        }
        // The same commands again, each at the level this player has or lacks.
        let mut extra = self.own_commands();
        let mut names: Vec<&String> = self.commands.keys().collect();
        names.sort();
        for name in names {
            let c = &self.commands[name];
            // Above every level (5) for a command this player may not use, 0 for one they may.
            let usual = self.shown_level(c);
            let shown_at = match (self.may_use(c, uuid, level), level >= usual) {
                (false, true) => 5,
                (true, false) => 0,
                _ => usual,
            };
            extra.push(extra_of(c, shown_at));
        }
        let vanilla_tree = crate::command::tree::tree().with_levels(&Self::change_levels(&vanilla));
        let t = Arc::new(vanilla_tree.with_extra(&extra));
        if self.hidden_trees.len() >= 64 {
            self.hidden_trees.clear();
        }
        self.hidden_trees.insert(key, t.clone());
        Some(t)
    }

    /// Forget the trees made for players' permissions (they changed).
    pub fn permissions_changed(&mut self) {
        self.hidden_trees.clear();
        self.own_trees.clear();
    }

    /// Ids, names and versions of the loaded plugins, and whether each still runs.
    pub fn list(&self) -> Vec<(String, String, bool)> {
        self.rt.as_ref().map(|rt| rt.list()).unwrap_or_default()
    }

    /// The plugins themselves, for what `/plugins` tells of them.
    pub fn runtime(&self) -> Option<&Runtime> {
        self.rt.as_deref()
    }

    /// What is wrong with the plugins, one line each, for the owner: those that do not run
    /// though they should, and files that are no use.
    pub fn troubles(&self) -> Vec<String> {
        let Some(rt) = &self.rt else { return strangers::lines() };
        let mut out: Vec<String> =
            rt.standings().into_iter().filter(|p| !p.runs && !p.off).map(|p| format!("{} does not run: {}", p.info.id, p.why.unwrap_or_else(|| "it has not started".into()))).collect();
        out.extend(rt.unused().iter().map(|(file, why)| format!("{file} is not used: {why}")));
        let runs = |t: &&String| rt.standings().iter().any(|p| p.runs && t.strip_prefix(&p.info.id).is_some_and(|t| t.starts_with(' ')));
        out.extend(rt.pack_troubles().iter().filter(runs).cloned());
        out.extend(strangers::lines());
        let here = ids_of(Some(rt));
        out.extend(missing_plugins(|id| here.iter().any(|h| h == id)));
        out
    }
}

/// The plugins the world has blocks of and that are not there, one line each for the owner.
fn missing_plugins(here: impl Fn(&str) -> bool) -> Vec<String> {
    let gone = crate::world::missing::whose().into_iter().filter(|id| !here(id));
    gone.map(|id| format!("The world has blocks of {id}, which is not here: they stand as bedrock and come back with it")).collect()
}

/// Switch a plugin on or off, from the next time the plugins are loaded.
pub fn switch(s: &Settings, id: &str, on: bool) -> Result<(), String> {
    runtime::switch(s, id, on).map_err(|e| format!("cannot write the list of plugins that are switched off: {e}"))
}

impl Ev {
    /// What it is in words, to tell the owner what a plugin did not allow.
    pub fn said(self) -> &'static str {
        match self {
            Ev::Chat => "a chat message",
            Ev::BlockBreak => "breaking a block",
            Ev::BlockPlace => "placing a block",
            Ev::Interact => "using an item or a block",
            Ev::Move => "a step",
            Ev::Damage => "a player being hurt",
            Ev::Login => "a login",
            Ev::PlayerCommand => "a command",
            Ev::InteractEntity => "clicking on an entity",
            Ev::SwapHands => "swapping hands",
            Ev::Emote => "an emote",
            Ev::DropItem => "dropping an item",
            Ev::PickupItem => "picking up an item",
            Ev::Consume => "eating or drinking",
            Ev::GameModeChange => "a change of game mode",
            Ev::EntitySpawn => "an entity appearing",
            Ev::EntityDamage => "an entity being hurt",
            Ev::Explode => "an explosion",
            Ev::BlockChange => "a block changing",
            Ev::BlockHit => "hitting a block",
            Ev::BookSign => "signing a book",
            Ev::Portal => "going through a portal",
            Ev::Piston => "a piston moving",
            Ev::Dispense => "a dispenser firing",
            Ev::Announce => "an announcement",
            Ev::ToggleFlight => "taking off or landing",
            Ev::ToggleGlide => "gliding",
            Ev::GetUp => "getting up",
            Ev::Effect => "an effect",
            Ev::Heal => "healing",
            Ev::Experience => "experience",
            Ev::Launch => "a shot",
            Ev::BlockDrops => "what a block drops",
            Ev::EntityDrops => "what a mob drops",
            Ev::PlayerDrops => "what a dying player drops",
            Ev::TreeGrow => "a tree growing",
            Ev::MoveItems => "moving items on a screen",
            Ev::PrepareResult => "what a grid or a work block makes",
            Ev::HopperMove => "a hopper moving an item",
            Ev::ItemWear => "an item wearing down",
            Ev::PrepareEnchant => "what an enchanting table offers",
            Ev::PrepareMake => "what a machine makes",
            Ev::Transform => "a mob turning into another",
            Ev::ItemDespawn => "a dropped item vanishing",
            Ev::Ban => "a ban",
            Ev::Allow => "the allow list",
            Ev::Operator => "an operator's rights",
            Ev::Bell => "a bell",
            Ev::Note => "a note block",
            Ev::Raid => "a raid",
            Ev::Suspicion => "something the anti-cheat had against a player",
            Ev::Loot => "what is in a chest",
            Ev::NightSkip => "the end of a night",
            Ev::SetSpawn => "where a player comes back",
            Ev::PickItem => "picking a block's item",
            Ev::MobPickup => "a mob picking up an item",
            Ev::Splash => "a potion reaching somebody",
            Ev::MobEffect => "an effect on a mob",
            Ev::MobTeleport => "a mob teleporting",
            Ev::VillagerJob => "a villager's job",
            Ev::Offers => "what a villager sells",
            Ev::Beacon => "a beacon",
            Ev::ConsoleCommand => "a command in the console",
            Ev::GameRule => "a game rule",
            Ev::RecipeUnlock => "a recipe somebody learns",
            Ev::Fuel => "a machine's fuel",
            Ev::Barter => "what a piglin gives",
            Ev::Mend => "an item being repaired",
            Ev::Split => "a slime falling apart",
            Ev::Hatch => "an egg that breaks",
            Ev::Sounds => "what players hear",
            Ev::PortalOpen => "a new portal",
            Ev::Push => "a blast's push",
            Ev::Lead => "a lead",
            Ev::Lightning => "a lightning bolt",
            Ev::Dying => "somebody about to die",
            Ev::Knockback => "a knockback",
            Ev::Ignite => "somebody catching fire",
            Ev::Arrive => "a mob on its way",
            _ => "something else",
        }
    }
}

/// The built-in `/plugins` command (list for everyone; reload for level 4).
fn plugins_command() -> Extra {
    let description = "The server's plugins: list, check, reload, get, update, switch on and off".into();
    Extra { name: "plugins".into(), level: 0, description, shown: true, forms: typed::plugins_forms() }
}

/// (A plugin's own `/menu` goes before it.)
fn menu_command() -> Extra {
    Extra { name: "menu".into(), level: 0, description: "What there is to do on this server".into(), shown: true, forms: Default::default() }
}

fn perm_command() -> Extra {
    Extra { name: "perm".into(), level: 4, description: "See and change who has which permission".into(), shown: true, forms: typed::perm_forms() }
}

/// A plugin's command for a command tree, for players from this level on.
fn extra_of(c: &CommandInfo, level: u8) -> Extra {
    Extra { name: c.name.clone(), level, description: c.description.clone(), shown: c.shown, forms: c.forms.clone() }
}

/// The simulation, lent to a plugin for the length of one call.
///
/// SAFETY (how it is used): the runtime is taken out of the simulation before a call
/// (`Plugins::begin`), so the simulation is not borrowed by it. The pointer is made from
/// the `&mut` the caller holds, set just before calling into the plugin and cleared right
/// after; the caller does not touch its `&mut` in between. Plugin calls never nest (a
/// busy runtime cannot be lent again), so there is never more than one live path to the
/// simulation.
#[derive(Default)]
pub struct HostPtr(Option<std::ptr::NonNull<dyn Host>>);

// SAFETY: the pointer is only set during a call on the game thread, and only used from it.
unsafe impl Send for HostPtr {}

impl HostPtr {
    pub fn set(&mut self, host: &mut (dyn Host + 'static)) {
        self.0 = Some(std::ptr::NonNull::from(host));
    }
    pub fn clear(&mut self) {
        self.0 = None;
    }
    /// Whether there is a server yet. Before that nothing may read what data packs can change:
    /// it would stay as it is without them.
    pub fn there(&self) -> bool {
        self.0.is_some()
    }
    pub fn get(&mut self) -> &mut (dyn Host + 'static) {
        match self.0 {
            // SAFETY: see the type's documentation.
            Some(p) => unsafe { &mut *p.as_ptr() },
            // Not inside a call from the game: a plugin's `info` and `content` run before
            // there is one. (`NoServer` has no size, so this allocates nothing.)
            None => Box::leak(Box::new(NoServer)),
        }
    }
}

/// The server a plugin talks to while there is none yet (its `info` and `content` run
/// before the world opens): nobody is online and nothing happens.
pub struct NoServer;

impl Host for NoServer {
    fn server_info(&self) -> ServerInfo {
        ServerInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            java_version: crate::java::VERSION_NAME.into(),
            bedrock_version: crate::bedrock::VERSION_NAME.into(),
            max_players: 0,
            seed: 0,
            view_distance: 0,
            online_mode: false,
        }
    }
    fn players(&self) -> Vec<Player> {
        Vec::new()
    }
    fn player(&self, _id: i32) -> Option<Player> {
        None
    }
    fn find_player(&self, _name: &str) -> Option<Player> {
        None
    }
    fn broadcast(&mut self, _msg: &str) {}
    fn send_message(&mut self, _id: i32, _msg: &str) {}
    fn send_action_bar(&mut self, _id: i32, _msg: &str) {}
    fn send_title(&mut self, _id: i32, _title: &str, _subtitle: &str, _times: [u32; 3]) {}
    fn reply(&mut self, _to: &CommandSender, _msg: &str) {}
    fn kick(&mut self, _id: i32, _reason: &str) {}
    fn teleport(&mut self, id: i32, _to: Location) -> Result<i32, String> {
        Ok(id)
    }
    fn set_game_mode(&mut self, _id: i32, _mode: GameMode) {}
    fn set_health(&mut self, _id: i32, _health: f32) {}
    fn set_food(&mut self, _id: i32, _food: u8) {}
    fn give_item(&mut self, _id: i32, _item: &ItemStack) -> Result<(), String> {
        Err("there is no game here: the server has not started yet, or this is a job".into())
    }
    fn inventory(&self, _id: i32) -> Vec<Option<ItemStack>> {
        Vec::new()
    }
    fn set_slot(&mut self, _id: i32, _slot: u8, _item: Option<&ItemStack>) -> Result<(), String> {
        Err("there is no game here: the server has not started yet, or this is a job".into())
    }
    fn get_block(&mut self, _pos: BlockPos) -> String {
        "minecraft:air".into()
    }
    fn set_block(&mut self, _pos: BlockPos, _block: &str) -> Result<(), String> {
        Err("there is no game here: the server has not started yet, or this is a job".into())
    }
    fn spawn_location(&self) -> Location {
        Location { dimension: Dimension::Overworld, x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0 }
    }
    fn run_command(&mut self, _line: &str) -> Vec<String> {
        Vec::new()
    }
    fn run_command_as(&mut self, _id: i32, _line: &str) {}
}

/// Check a plugin or command name: lowercase letters, digits, `-` and `_`.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
