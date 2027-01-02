//! Flint: a from-scratch, performance-first Minecraft server for Java and Bedrock.

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: memory::Alloc = memory::Alloc;

/// Keeps Linux from backing this process with 2 MB pages. mimalloc asks for them for all its
/// memory, and then a page that is a tenth used, or that got some of its memory freed, counts
/// in full: 40 to 50 MB more on a server that uses 40. World generation, the one part that
/// could gain from them, takes the same CPU time either way.
///
/// It runs before `main` and the start of the standard library: what they allocate would
/// be in such a page already, which then stays (3 MB of zeros).
#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".init_array.00099")]
static USE_SMALL_PAGES: extern "C" fn() = {
    extern "C" fn use_small_pages() {
        // SAFETY: sets a flag of this process; the other arguments must be 0.
        unsafe {
            libc::prctl(libc::PR_SET_THP_DISABLE, 1, 0, 0, 0);
        }
    }
    use_small_pages
};

mod backup;
mod bedrock;
mod cluster;
mod command;
mod config;
mod data;
mod files;
mod game;
mod history;
mod java;
mod again;
mod journal;
mod link;
mod logfile;
mod logger;
mod looks;
mod machine;
mod management;
mod memory;
mod nbt;
mod net;
mod open_files;
mod own_code;
mod playtest;
mod plugin;
mod query;
mod rcon;
mod replay;
// (With SSE4.1 allowed the compiler has an instruction for it.)
#[cfg(all(target_arch = "x86_64", target_os = "linux", not(target_feature = "sse4.1")))]
mod rounding;
mod skin;
mod start;
mod terminal;
mod text;
mod textfilter;
mod upgrade;
mod vanilla;
mod wall;
mod watchdog;
mod world;

use std::path::PathBuf;
use std::sync::Arc;

/// What `run` returns when the program is to start once more (`Welcome::goes_on`).
const AGAIN: i32 = i32::MIN;

/// The program starts again, as the lead or as somebody else's helper (`Welcome::goes_on`).
fn once_more() -> ! {
    let code = upgrade::sockets::once_more(cluster::helper::JOINS.get().map(String::as_str)).unwrap_or_else(|e| {
        eprintln!("cannot start again: {e}");
        1
    });
    std::process::exit(code)
}

/// Who stops a helper, if nobody does here.
const LEADS: &str = "the machine with the world";
/// So long a helper waits until everybody has gone on there.
const RETIRES: std::time::Duration = std::time::Duration::from_secs(60);

/// The land is saved at least this often while there is something to save, whether the game asks
/// for it or not.
const AUTOSAVE_AT_LAST: std::time::Duration = std::time::Duration::from_secs(360);
/// The `[plugins]` section of the settings.
fn plugin_settings(cfg: &config::Config) -> plugin::Settings {
    plugin::Settings {
        enabled: cfg.plugins.enabled,
        folder: cfg.plugins.folder.clone().into(),
        max_memory_mb: cfg.plugins.max_memory_mb,
        timeout_ms: cfg.plugins.timeout_ms,
        job_threads: cfg.plugins.job_threads,
        job_seconds: cfg.plugins.job_seconds,
        database_max_mb: cfg.plugins.database_max_mb,
        network: std::sync::Arc::new(plugin::net::Policy::parse(&cfg.plugins.network)),
        restarts: cfg.plugins.restarts,
        watch: cfg.plugins.watch,
        downloads: cfg.plugins.downloads,
        ..Default::default()
    }
}

/// What the program was started with.
fn args() -> Vec<String> {
    // (A server that a test starts is the tests' own program, which is told this way.)
    #[cfg(test)]
    if let Ok(arg) = std::env::var(playtest::TOLD) {
        return vec!["flint".into(), arg];
    }
    std::env::args().collect()
}

/// What `flint --version` says. The builds people download also name the commit they were made
/// from (GitHub's workflow sets FLINT_COMMIT): several of them can have the same number.
pub fn version() -> String {
    let commit = option_env!("FLINT_COMMIT").and_then(|c| c.get(..8)).map_or_else(String::new, |c| format!("commit {c}, "));
    format!("Flint {} ({commit}plugin API {})", env!("CARGO_PKG_VERSION"), plugin::API_VERSION)
}

fn main() {
    let args = args();
    let first = args.get(1).map(String::as_str);
    // A running server asks the binary it is about to hand over to what it is.
    if first == Some(upgrade::CHECK_ARG) {
        println!("{}", upgrade::check_reply());
        return;
    }
    // An old process with nobody left to carry after a live update: wait for the server.
    if first == Some(upgrade::WAIT_ARG) {
        let pid = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0);
        std::process::exit(upgrade::sockets::wait_for(pid));
    }
    match first {
        Some("-h") => return println!("{}", start::HELP),
        Some("--version" | "-V") => return println!("{}", version()),
        Some(machine::NUMBERS_ARG) => std::process::exit(machine::print_numbers()),
        Some(start::NEW_PLUGIN) => {
            let made = args.get(2).ok_or(format!("flint {} <folder>: which folder?", start::NEW_PLUGIN)).and_then(|f| plugin::starter::make(f.as_ref(), args.get(3).map(String::as_str)));
            return match made {
                Ok(said) => println!("{said}"),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1)
                }
            };
        }
        Some(playtest::ARG) => std::process::exit(playtest::run(args[2..].to_vec())),
        _ => {}
    }
    logger::init();
    if upgrade::taking_over() {
        // Until it has taken over, the running server wants to know what goes wrong here.
        upgrade::journal::listen();
        terminal::shared(upgrade::shares_terminal());
    }
    open_files::allow_many();
    // A request to update that comes while the server still starts waits until it runs.
    #[cfg(unix)]
    upgrade::sockets::note_early(false);
    // One of the servers of `--test-plugin`.
    let mut test = (first == Some(playtest::PLAY_ARG)).then(|| {
        logger::keep();
        playtest::ordered().unwrap_or_else(|e| {
            log::error!("{e}");
            std::process::exit(1)
        })
    });
    // Take in the processes that later live updates leave behind, so that an old process
    // can end instead of waiting in a chain (the oldest one that does this stays as the
    // waiter for the server).
    upgrade::sockets::adopt_orphans();
    // flint [flint.toml] [--safeMode | --check-plugins | --measure | --backup...]
    let mut args = args;
    let backups = if test.is_none() { backup::shell::take_args(&mut args) } else { None };
    let import = if test.is_none() { world::crossing::shell::take_args(&mut args) } else { None };
    let export = if test.is_none() { world::crossing::shell::take_export_args(&mut args) } else { None };
    args.retain(|a| a != playtest::PLAY_ARG);
    let start = start::read(&args[1..]).unwrap_or_else(|e| {
        eprintln!("{e}\n`flint --help` lists what there is.");
        std::process::exit(1)
    });
    if start.help {
        return println!("{}", start::HELP);
    }
    if !start.plugins.is_empty() {
        std::process::exit(playtest::check(&start.plugins));
    }
    // (What a journal begins with is there before anything looks for the server's files.)
    let mut again = start.replay_journal.as_ref().map(|file| {
        again::open(file).unwrap_or_else(|e| {
            log::error!("cannot play {} again: {e}", file.display());
            std::process::exit(1)
        })
    });
    let path = start.config.clone().unwrap_or_else(|| "flint.toml".into());
    let mut cfg = match again.as_mut().map_or_else(|| config::Config::load(&path), |a| a.settings()) {
        Ok(c) => c,
        Err(e) => {
            logger::to_file(&Default::default(), !upgrade::taking_over());
            log::error!("config error: {e}");
            std::process::exit(1);
        }
    };
    if cfg.console_editing {
        terminal::colour();
    }
    cfg.news.iter().for_each(|n| log::info!("{n}"));
    cfg.remarks.iter().chain(&start.remarks).for_each(|r| log::warn!("{r}"));
    if cfg.holds_secrets() {
        config::keep_private();
    }
    if start.init_settings {
        return log::info!("Initialized '{}'", std::path::absolute(&path).unwrap_or(path).display());
    }
    start.settle(&mut cfg);
    // (What the lead says holds from here on, and its files have to be there before anything looks for them.)
    let cannot = |e: String| -> ! {
        log::error!("{e}");
        std::process::exit(1)
    };
    let goes_on = start.join.as_ref().and_then(|_| cluster::twin::goes_on(&cluster::twin::folder(), &cfg).unwrap_or_else(|e| cannot(format!("cannot go on with the copy of the world: {e}"))));
    let helps = match (goes_on, &start.join) {
        (Some(c), _) => {
            cfg = c;
            let _ = game::LISTS_ELSEWHERE.set(cluster::twin::folder().join("server"));
            log::warn!("This machine took over from the first one, and goes on with its copy of the world ({}). To have it help again: docs/elastic-scaling.md", cfg.world);
            None
        }
        (None, Some(to)) => {
            let to = std::env::var(cluster::helper::JOIN).unwrap_or(to.clone());
            Some(cluster::helper::start(&to, &mut cfg).unwrap_or_else(|e| cannot(format!("cannot help with the world at {to}: {e}"))))
        }
        (None, None) => None,
    };
    if let Some(wanted) = backups {
        std::process::exit(match wanted.and_then(|w| backup::shell::run(w, &cfg.backup, std::path::Path::new(&cfg.world))) {
            Ok(said) => {
                println!("{said}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
    }
    if let Some((part, _)) = &mut test {
        playtest::settle(&mut cfg, part);
    }
    if start.check_plugins {
        let (lines, good) = if cfg.plugins.enabled { plugin::check_folder_and_packs(&plugin_settings(&cfg), cfg.world.as_ref()) } else { (Vec::new(), true) };
        lines.iter().for_each(|l| println!("{l}"));
        std::process::exit(!good as i32);
    }
    if test.is_none() && again.is_none() {
        logger::to_file(&cfg.log, !upgrade::taking_over());
    }
    // vanilla data Flint does not ship (structure templates, data pack, English text)
    if let Err(e) = vanilla::ensure() {
        log::error!("{e}");
        std::process::exit(1);
    }
    let world_folder = std::path::Path::new(&cfg.world);
    let crossed = import.map(|w| w.and_then(|w| world::crossing::shell::run(w, world_folder)));
    let crossed = crossed.or_else(|| export.map(|w| w.and_then(|w| world::crossing::shell::export(w, world_folder))));
    if let Some(done) = crossed {
        std::process::exit(match done {
            Ok(said) => {
                println!("{said}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
    }
    if start.measure {
        std::process::exit(machine::measure_again(&cfg));
    }
    if start.join.is_none() && start.door.is_none() && again.is_none() && !upgrade::taking_over() {
        cluster::twin::at_start(&cfg).unwrap_or_else(|e| cannot(e));
    }
    // (Players wait during a live update, and a server for a test lives for a moment.)
    if again.is_none() {
        machine::fit(&mut cfg, !upgrade::taking_over() && test.is_none());
    }
    // Plugins load first: what they add to the game (their own items) has to be known
    // before the world opens and before anyone can connect.
    memory::lie_in(std::path::Path::new("cache"));
    memory::begin();
    let mut plugins = plugin_settings(&cfg);
    if let Some((_, code)) = &test {
        (plugins.code_folder, plugins.code_shared) = (code.clone(), true);
    }
    plugin::web::configure(&cfg.plugins.web);
    bedrock::hand::configure(cfg.bedrock.display_entity);
    bedrock::hull::configure(cfg.bedrock.whole_hulls);
    // (Before the plugins: the skins of heads go into the pack that Bedrock's players get.)
    skin::init(&cfg);
    let collected = plugin::collect(&plugins);
    // The data packs' files (the plugins' among them) that are read once, before anything
    // else looks at the game's data: world generation, dimensions, enchantments...
    if start.safe_mode {
        log::warn!("Safe mode active, only vanilla datapack will be loaded");
        game::start_packs::set_safe_mode();
    }
    let world_dir = std::path::Path::new(&cfg.world);
    // (In a live update the old server still runs the world: `run` does it later.)
    // (A door has no world of its own.)
    let own_world = !upgrade::taking_over() && start.door.is_none();
    if own_world
        && let Err(e) = backup::restore::go_on(world_dir)
    {
        log::error!("cannot finish taking \"{}\" back to a backup: {e}", cfg.world);
        std::process::exit(1);
    }
    if own_world
        && let Err(e) = world::crossing::shell::at_start(world_dir)
    {
        log::error!("cannot take over the world: {e}");
        std::process::exit(1);
    }
    if own_world
        && let Err(e) = world::datafix::folder::upgrade_world(world_dir)
    {
        log::error!("cannot open world \"{}\": {e}", cfg.world);
        std::process::exit(1);
    }
    // (They help with reading the packs.)
    game::crew::set_threads(if cfg.multi_core_ticking { cfg.tick_threads } else { 1 });
    let initial = (!world_dir.join("level.dat").exists()).then(|| (config::pack_list(&cfg.initial_enabled_packs), config::pack_list(&cfg.initial_disabled_packs)));
    let initial = again.as_ref().map_or(initial, |a| a.opening.head.initial_packs.clone());
    let broken_packs = |e: String| -> ! {
        log::error!("{e}");
        if e.contains(game::plugin_packs::PREFIX) {
            log::error!("A plugin's files are among them: to start without that plugin, write its id into off.txt in the plugins folder");
        }
        log::error!("Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with {}", start::SAFE_MODE);
        std::process::exit(1);
    };
    let notes = game::start_packs::read(world_dir, initial.as_ref().map(|(e, d)| (&e[..], &d[..])));
    collected.install(&plugins, notes);
    game::start_packs::check().unwrap_or_else(|e| broken_packs(e));
    // Vanilla region-file-compression and sync-chunk-writes, before any chunk is saved.
    world::region::configure(&cfg.region_file_compression, cfg.sync_chunk_writes);
    // (Not again in a live update.)
    if !upgrade::taking_over() && (start.force_upgrade || start.recreate_region_files) {
        let want = world::optimize::Wanted { erase_cache: start.erase_cache, recreate: start.recreate_region_files };
        if let Err(e) = world::optimize::force_upgrade(world_dir, &want) {
            log::error!("cannot upgrade world \"{}\": {e}", cfg.world);
            std::process::exit(1);
        }
    }
    let mut rt = tokio::runtime::Builder::new_multi_thread();
    if cfg.worker_threads > 0 {
        rt.worker_threads(cfg.worker_threads);
    }
    let rt = rt.enable_all().thread_name("flint-worker").on_thread_park(memory::rest).build().expect("tokio runtime");
    if let Some(to) = &start.door {
        let code = rt.block_on(link::program::run(cfg, to));
        logger::finish();
        std::process::exit(code);
    }
    let code = rt.block_on(run(cfg, start, plugins, test.map(|(part, _)| Arc::new(part)), again, helps));
    logger::finish();
    if code == AGAIN {
        rt.shutdown_background();
        once_more();
    }
    if code != 0 {
        std::process::exit(code);
    }
    // Don't wait for what still runs on a blocking thread.
    rt.shutdown_background();
}

async fn run(mut cfg: config::Config, start: start::Start, plugins: plugin::Settings, test: Option<Arc<playtest::Part>>, again: Option<again::Again>, helps: Option<cluster::helper::Welcome>) -> i32 {
    let started = std::time::Instant::now();
    // What can be built without touching the saved game is built first: the terrain
    // generator and the packets every Bedrock player gets. In a live update the old server
    // is still running the game meanwhile, and nobody waits for this.
    // Vanilla reads generator-settings at startup whatever the level type, and will not
    // start when it is not a JSON object.
    let generator_settings = {
        let text = if cfg.generator_settings.trim().is_empty() { "{}" } else { cfg.generator_settings.as_str() };
        match serde_json::from_str::<serde_json::Value>(text) {
            Ok(v) if v.is_object() => v,
            Ok(_) => {
                log::error!("Failed to start the server: generator_settings must be a JSON object");
                return 1;
            }
            Err(e) => {
                log::error!("Failed to start the server: generator_settings is not valid JSON: {e}");
                return 1;
            }
        }
    };
    let mut gen_opts = world::GenOptions {
        structures: cfg.generate_structures,
        level_type: cfg.level_type.clone(),
        seed: cfg.seed.clone(),
        threads: cfg.generation_threads,
        far: cfg.far(),
        generator_settings: Some(generator_settings),
    };
    if start.demo {
        gen_opts.of_the_demo();
    }
    let prepared = world::World::prepare(std::path::Path::new(&cfg.world), &gen_opts);
    // Otherwise nobody waits for the last bits but the first player: what takes a moment is
    // made on threads of its own while the rest starts.
    let aside = !upgrade::taking_over();
    if cfg.bedrock.enabled {
        bedrock::warm(&cfg, aside);
    }
    looks::prepare(&cfg, aside);
    // Started by a running server to replace it (a live update)? Then that server holds the
    // ports and the players, and hands both over now that this process is ready: it pauses
    // its game, saves, and says who is online.
    let takeover = match upgrade::takeover(cfg.console_editing).await {
        Some(Ok(t)) => Some(t),
        Some(Err(e)) => {
            log::error!("cannot take over from the running server: {e}");
            return 1;
        }
        None => None,
    };
    // (For tests: a new version that fails once the old one has paused for it.)
    if takeover.is_some() && std::env::var_os("FLINT_TEST_UPGRADE_FAIL").is_some() {
        log::error!("FLINT_TEST_UPGRADE_FAIL is set: giving up the takeover");
        return 3;
    }
    // (In a live update it is the old process's until it has let go.)
    if takeover.is_none()
        && again.is_none()
        && let Err(e) = start.write_pid()
    {
        log::error!("{e}");
        return 1;
    }
    // From here players are waiting, if this is a takeover.
    let taking = std::time::Instant::now();
    if takeover.is_some()
        && let Err(e) = backup::restore::go_on(std::path::Path::new(&cfg.world))
    {
        log::error!("cannot finish taking \"{}\" back to a backup: {e}", cfg.world);
        return 1;
    }
    if takeover.is_some()
        && let Err(e) = world::datafix::folder::upgrade_world(std::path::Path::new(&cfg.world))
    {
        log::error!("cannot open world \"{}\": {e}", cfg.world);
        return 1;
    }
    // A world made now takes server.properties' hardcore; an existing one keeps its own.
    let fresh = !std::path::Path::new(&cfg.world).join("level.dat").exists();
    let world = match world::World::open_prepared(std::path::Path::new(&cfg.world), cfg.compression_level, cfg.java.compression_threshold, &gen_opts, prepared) {
        Ok(w) => w,
        Err(e) => {
            log::error!("cannot open world \"{}\": {e}", cfg.world);
            return 1;
        }
    };
    // (Before anything of it is loaded.)
    let seat = match &helps {
        Some(w) => Some(w.seat.clone()),
        None if cfg.link.machines && !cfg.link.bind.is_empty() => match cluster::lead::Basis::of(&cfg, plugins.any()) {
            Ok(b) => Some(cluster::lead::Lead::seat(b)),
            Err(e) => {
                log::error!("No other machine can help with this world: {e}");
                None
            }
        },
        None => None,
    };
    if let Some(s) = &seat {
        s.take(&world);
    }
    // (Whoever asks the settings hears how far players see in this world.)
    cfg.far_terrain.enabled &= world.far_options().is_some();
    world.bury(cfg.plain_buried_rock);
    world.plain_high_air(cfg.java.plain_high_air);
    // A new world's spawn is looked for while the rest starts; the game waits for it.
    {
        let world = world.clone();
        std::thread::Builder::new().name("spawn-search".into()).spawn(move || world.search_spawn()).expect("a thread for the spawn search");
    }
    cfg.hardcore = world::level_hardcore(std::path::Path::new(&cfg.world), fresh.then_some(cfg.hardcore && !start.demo));
    // The experiments: a world made now takes them from its initial packs, and keeps them.
    let features = game::features::level_features(std::path::Path::new(&cfg.world), fresh.then(|| config::pack_list(&cfg.initial_enabled_packs)).as_deref());
    game::features::set_world(features);
    if start.demo && fresh {
        cfg.difficulty = "normal".into();
    }
    if cfg.hardcore {
        cfg.difficulty = "hard".into();
    }
    // (The demo's world has one, too.)
    let bonus_chest = fresh && (start.bonus_chest || start.demo);
    if bonus_chest && let Err(e) = world::note_bonus_chest(std::path::Path::new(&cfg.world)) {
        log::warn!("could not save that the world has a bonus chest: {e}");
    }
    // Vanilla goes on without a filter when its settings are wrong.
    let text_filter = textfilter::TextFilter::from_config(&cfg.text_filtering_config, cfg.text_filtering_version).unwrap_or_else(|e| {
        log::warn!("Could not set up the chat filter: {e}");
        None
    });
    let mut settings = game::Settings {
        max_players: cfg.max_players,
        view_distance: cfg.view_distance as i32,
        simulation_distance: cfg.simulation_distance.clamp(2, cfg.real_view().max(2)) as i32,
        gamemode: cfg.gamemode_id(),
        difficulty: cfg.difficulty_id(),
        pvp: cfg.pvp,
        combat: cfg.combat.rules().unwrap_or_default(),
        guard: cfg.anticheat.rules().unwrap_or_default(),
        replays: cfg.replays.clone(),
        live_stats: cfg.live_stats.clone(),
        cmd: game::CmdSettings {
            op_permission_level: cfg.op_permission_level.clamp(1, 4),
            function_permission_level: cfg.function_permission_level.clamp(1, 4),
            white_list: cfg.white_list,
            enforce_whitelist: cfg.enforce_whitelist,
            broadcast_console_to_ops: cfg.broadcast_console_to_ops,
            broadcast_rcon_to_ops: cfg.broadcast_rcon_to_ops,
            force_gamemode: cfg.force_gamemode,
            online_mode: cfg.online_mode,
            services_server: cfg.java.services_server.clone(),
            bug_report_link: cfg.bug_report_link.trim().into(),
            cross_save: cfg.cross_save,
            pause_when_empty_seconds: cfg.pause_when_empty_seconds,
            spawn_protection: cfg.spawn_protection,
            player_idle_timeout: cfg.player_idle_timeout,
            max_world_size: cfg.max_world_size,
            hardcore: cfg.hardcore,
            difficulty_locked: world::level_difficulty_locked(std::path::Path::new(&cfg.world), None),
            log_ips: cfg.log_ips,
            allow_flight: cfg.allow_flight,
            chat_spam_threshold_seconds: cfg.chat_spam_threshold_seconds,
            command_spam_threshold_seconds: cfg.command_spam_threshold_seconds,
            initial_packs: fresh.then(|| (config::pack_list(&cfg.initial_enabled_packs), config::pack_list(&cfg.initial_disabled_packs))),
            max_chained_neighbor_updates: cfg.max_chained_neighbor_updates,
            entity_broadcast_range_percentage: cfg.entity_broadcast_range_percentage.clamp(10, 1000),
            demo: start.demo,
            bonus_chest,
            ..Default::default()
        },
        plugins,
        seat: seat.clone(),
        first_entity_id: takeover.as_ref().map_or_else(|| link::program::first_entity_id(&cfg, seat.as_ref().map(|s| s.me())), |t| t.first_entity_id()),
        first_tick: takeover.as_ref().map_or(0, |t| t.first_tick()),
        features,
        text_filter,
        playtest: test,
        ..Default::default()
    };
    // (Nor do any come later: they would see one machine only.)
    settings.plugins.enabled &= seat.is_none();
    if let Some(w) = &helps {
        settings.first_tick = w.tick();
    }
    if let Some(a) = again {
        return a.play(world, settings);
    }
    if start.journal.is_some() && seat.is_some() {
        log::error!("What happens in a world on several machines cannot be written down yet: there is no journal");
    } else if let Some(file) = &start.journal {
        settings.journal = again::wanted(file, &cfg, &settings);
    }
    let world_at = taking.elapsed();
    let worlds = world::Worlds::new(world.clone());
    if let Some(s) = &seat {
        s.know(&worlds);
    }
    let game = game::spawn(worlds.clone(), settings);
    game.control.set_listing(&cfg);
    let game_at = taking.elapsed();
    // The management server (vanilla's JSON-RPC API). Vanilla makes and saves a secret when
    // there is none, and will not start with a malformed one.
    if cfg.management_server_enabled {
        if cfg.management_server_secret.is_empty() {
            cfg.management_server_secret = management::generate_secret();
            config::keep_private();
            config::save_setting("management_server_secret", &config::toml_string(&cfg.management_server_secret));
        }
        if !management::valid_secret(&cfg.management_server_secret) {
            log::error!("Invalid management server secret, must be 40 alphanumeric characters");
            return 1;
        }
        let _ = game.control.notify.set(management::Notifier::new(cfg.status_heartbeat_interval));
        if let Err(e) = management::listen(&cfg, game.clone()).await {
            log::error!("{e}");
            return 1;
        }
    }
    watchdog::start(game.control.clone(), cfg.max_tick_time, game.online.clone());
    // Background upkeep: unload chunks no player is near every 10 s, autosave when the game has
    // saved the players, every 5 minutes (unless /save-off). A live update takes `io` for good: once the next process owns the
    // world, this one must not write to it again.
    let io = Arc::new(tokio::sync::Mutex::new(()));
    {
        let io = io.clone();
        let worlds = worlds.clone();
        let control = game.control.clone();
        tokio::spawn(async move {
            let notify = control.notify().clone();
            let mut t = tokio::time::interval(std::time::Duration::from_secs(5));
            t.tick().await;
            let mut n = 0u32;
            let mut saved = std::time::Instant::now();
            loop {
                let asked = tokio::select! {
                    _ = t.tick() => false,
                    _ = control.save_chunks.notified() => true,
                };
                let _io = io.lock().await;
                n += 1;
                let open = worlds.open();
                // (The game stands still when nobody is there, and asks for nothing.)
                let due = asked || saved.elapsed() >= AUTOSAVE_AT_LAST;
                let autosave = due && !control.no_autosave.load(std::sync::atomic::Ordering::Relaxed);
                let notify = notify.clone();
                let saver = control.clone();
                if due {
                    saved = std::time::Instant::now();
                }
                let _ = tokio::task::spawn_blocking(move || {
                    // Vanilla's autosave goes through `saveAllChunks`, which tells management
                    // connections.
                    if autosave {
                        notify.send_bare("server/saving");
                        // (When it asked, it had just done so.)
                        if !asked {
                            saver.await_containers();
                        }
                    }
                    let low = open.first().is_some_and(|w| world::disk::low(&w.dir));
                    for w in open {
                        if autosave {
                            let saved = w.save_all();
                            if saved > 0 {
                                log::info!("Autosaved {saved} chunk(s) of {}", w.dim().key());
                            }
                        }
                        let unloaded = if n % 2 == 0 { w.unload_idle(20) } else { 0 };
                        if unloaded + w.stow_idle() > 0 {
                            w.release_memory();
                        }
                        w.forget_idle();
                    }
                    world::region::forget_idle();
                    memory::put_away();
                    // (Ten seconds after the start: nothing of it goes on by then.)
                    if n == 2 {
                        memory::settle();
                        // (Of the program's own code, too, the start needed most.)
                        let _ = std::env::current_exe().and_then(|exe| memory::let_go(&exe, false));
                        plugin::let_go_of_code(false);
                    }
                    if n % 4 == 0 {
                        world::worldgen::structure::template::tidy();
                        memory::release();
                    }
                    // (Once more a minute after the start, and now and then for what a reload brought.)
                    if n % 120 == 12 {
                        plugin::let_go_of_code(false);
                    }
                    if autosave && low {
                        saver.low_disk.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    if autosave {
                        notify.send_bare("server/saved");
                    }
                })
                .await;
            }
        });
    }
    let cfg = Arc::new(cfg);

    // The editions whose players can join, and those that were meant to and why not.
    let (mut open, mut shut) = (Vec::new(), Vec::new());
    if cfg.java.enabled {
        match java::listen(cfg.clone(), game.clone()).await {
            Ok(addr) => {
                log::info!("Java Edition listening on {addr} (protocol {})", java::PROTOCOL);
                open.push("Java Edition");
            }
            Err(e) => shut.push(("Java Edition", upgrade::no_port(&cfg.java.bind, "TCP", "[java]", &e))),
        }
    }
    if cfg.plugins.enabled {
        plugin::web::listen().await;
    }
    let java_at = taking.elapsed();
    if cfg.bedrock.enabled {
        match bedrock::listen(cfg.clone(), game.clone()).await {
            Ok(addr) => {
                log::info!("Bedrock Edition listening on {addr} (protocol {})", bedrock::PROTOCOL);
                open.push("Bedrock Edition");
            }
            Err(e) => shut.push(("Bedrock Edition", upgrade::no_port(&cfg.bedrock.bind, "UDP", "[bedrock]", &e))),
        }
    }
    if !cfg.link.bind.is_empty() {
        match link::program::listen(&cfg, game.clone(), seat.as_ref().and_then(|s| s.lead().cloned()), helps.is_some()).await {
            Ok(addr) => {
                log::info!("Doors to this world can be opened through {addr} (an experiment)");
                if let Some(h) = seat.as_ref().and_then(|s| s.helper()) {
                    h.lets_doors_in(addr.port());
                }
                if let Some(w) = helps.as_ref().filter(|_| cfg.link.stands_in)
                    && let Err(e) = w.stands_in()
                {
                    log::error!("This machine cannot stand in for the first one: {e}");
                }
            }
            Err(e) => log::error!("No door can be opened to this world: {e}"),
        }
    }
    let nobody = open.is_empty() && !shut.is_empty();
    if nobody {
        log::error!("Nobody could join this server, so it stops:");
    }
    for (edition, why) in &shut {
        log::error!("{edition} players cannot join: {why}");
    }
    if nobody {
        // (In a live update the world is still the old server's, which goes on with it.)
        if takeover.is_none() {
            for w in worlds.open() {
                w.stop_generation();
            }
            game.stop().await;
        }
        return 1;
    }
    let bedrock_at = taking.elapsed();
    if cfg.rcon.enabled {
        if cfg.rcon.password.is_empty() {
            log::warn!("RCON is enabled but has no password, so it stays off");
        } else {
            match rcon::listen(&cfg.rcon.bind, cfg.rcon.password.clone(), game.clone()).await {
                Ok(addr) => log::info!("RCON listening on {addr}"),
                Err(e) => log::error!("RCON listener failed: {e}"),
            }
        }
    }
    if cfg.enable_query {
        let port = cfg.java.bind.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(25565);
        let info = query::Info { motd: cfg.motd.clone(), world: cfg.world.clone(), max_players: cfg.max_players, port, host_ip: String::new() };
        let _ = query::listen(&cfg.java.bind, cfg.query_port, info, game.clone()).await;
    }
    // (Kept until the end: then it waits until all is written.)
    let mut history = None;
    if cfg.history.enabled {
        match history::open(&history::file(&cfg.history, std::path::Path::new(&cfg.world)), &cfg.history) {
            Ok(h) => {
                game.send(game::ToGame::KeepHistory(h.pen()));
                history = Some(h);
            }
            Err(e) => log::error!("The history of the world is not kept: {e}"),
        }
    }
    let for_backups = backup::Ctx { game: game.clone(), io: io.clone(), settings: cfg.backup.clone(), seat: seat.clone() };
    let for_land = io.clone();
    upgrade::init(upgrade::Ctx {
        game: game.clone(),
        cfg: cfg.clone(),
        io,
        args: std::env::args_os().skip(1).collect(),
        seat: seat.clone(),
        exe: if cfg.upgrade.binary.is_empty() { upgrade::own_file() } else { PathBuf::from(&cfg.upgrade.binary) },
    });
    match takeover {
        Some(t) => {
            // Listeners the new configuration no longer has are closed; then the old process
            // lets go and every player carries on here.
            upgrade::close_unclaimed();
            if let Err(e) = t.commit(cfg.clone(), game.clone()).await {
                log::error!("could not take over from the running server: {e}");
                return 1;
            }
            start.write_pid().unwrap_or_else(|e| log::error!("{e}"));
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
            log::info!(
                "Flint took over in {:.1} ms (world {:.0} ms, game {:.0} ms, Java listener {:.0} ms, Bedrock listener {:.0} ms)",
                ms(taking.elapsed()),
                ms(world_at),
                ms(game_at - world_at),
                ms(java_at - game_at),
                ms(bedrock_at - java_at)
            );
        }
        None => {
            log::info!("Flint ready in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
            if let (Some((edition, _)), Some(other)) = (shut.first(), open.first()) {
                log::warn!("Only {other} players can join. {edition} is off until its port is free and Flint is started again (see above)");
            }
            game.control.notify().send_bare("server/started");
        }
    }
    own_code::read_ahead();
    // (A server that took over: once it has the world for good.)
    if let Some(h) = &history {
        h.begin(backup::came_from(&cfg.backup, std::path::Path::new(&cfg.world)));
    }
    if helps.is_none() {
        backup::init(for_backups);
    }
    world::ahead::start(&cfg.idle_terrain, worlds.clone(), game.control.clone(), for_land);
    files::write_later();
    // The console runs every vanilla command as the server (level 4); /stop or Ctrl+C stops.
    // `upgrade` hands the server to a new binary without disconnecting anyone. After that the
    // terminal is shared with the new process, so lines read here are passed on to it.
    {
        let game = game.clone();
        let begun = upgrade::typed();
        // (An older process that keeps the terminal reads whole lines there.)
        let edit = cfg.console_editing && (begun.is_some() || !upgrade::taking_over());
        let asked = game.clone();
        let mut lines = terminal::start(edit, begun, move |line| asked.complete(line));
        tokio::spawn(async move {
            let console = upgrade::Console::new(game);
            while let Some(line) = lines.recv().await {
                if line.is_empty() || upgrade::console_line(&line) {
                    continue;
                }
                console.run(line);
            }
            // stdin closed (e.g. running as a service): signals stop the server instead.
        });
    }
    // Ctrl+C or a service manager's stop request (SIGTERM); SIGHUP asks for a live update
    // (`systemctl reload`).
    let (stop_tx, mut stop_rx) = tokio::sync::mpsc::unbounded_channel::<&str>();
    {
        let tx = stop_tx.clone();
        tokio::spawn(async move {
            while tokio::signal::ctrl_c().await.is_ok() {
                let _ = tx.send("Ctrl+C");
            }
        });
    }
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            let tx = stop_tx.clone();
            tokio::spawn(async move {
                while term.recv().await.is_some() {
                    let _ = tx.send("a terminate signal");
                }
            });
        }
        if let Ok(mut hup) = signal(SignalKind::hangup()) {
            tokio::spawn(async move {
                while hup.recv().await.is_some() {
                    // After an update the request goes to the process that runs the
                    // server now (a service manager may still signal this one).
                    if upgrade::console_line("upgrade") {
                        continue;
                    }
                    log::info!("Reload requested (SIGHUP): updating to the binary on disk");
                    tokio::spawn(upgrade::run(None));
                }
            });
        }
        // (Asked for while this process was still starting.)
        if upgrade::sockets::came_early(true) {
            let _ = stop_tx.send("a signal while it started");
        } else if upgrade::sockets::came_early(false) {
            log::info!("Reload requested (SIGHUP): updating to the binary on disk");
            tokio::spawn(upgrade::run(None));
        }
    }
    if cfg.upgrade.watch {
        tokio::spawn(upgrade::watch_binary());
    }
    // Who told the server to stop, or none: a new process took over.
    let stop = tokio::select! {
        by = stop_rx.recv() => Some(by.unwrap_or("nobody")),
        _ = game.control.stop.notified() => Some(upgrade::stopped_by()),
        _ = upgrade::handed_over() => None,
        _ = async { helps.as_ref().expect("it helps").ends().await }, if helps.is_some() => Some(LEADS),
        _ = async { seat.as_ref().and_then(|s| s.lead()).expect("it leads").yields().await }, if seat.as_ref().is_some_and(|s| s.lead().is_some()) => Some("the one that took over"),
    };
    if stop == Some(LEADS)
        && let Some(w) = &helps
        && w.goes_on(&cfg).await
    {
        // (Where a program can take the place of this one nothing has to end first. The game must not be left without
        // its runtime: that is a panic.)
        if cfg!(unix) {
            logger::finish();
            once_more();
        }
        game.stop().await;
        return AGAIN;
    }
    // (A stop in the middle of an update ends that first.)
    let handed = match stop {
        Some(by) => upgrade::call_off(by).await,
        None => true,
    };
    if handed {
        if let Some(by) = stop {
            let _ = stop_tx.send(by);
        }
        // The new process runs the server. This one keeps the connections it holds and
        // passes their traffic on; it saves nothing and leaves when it can.
        let open = worlds.open();
        drop(game);
        drop(worlds);
        let _ = tokio::task::spawn_blocking(move || {
            open.iter().for_each(|w| w.let_go());
            drop(open);
            memory::release();
        })
        .await;
        return upgrade::relay_until_done(stop_rx).await;
    }
    if let Some(h) = seat.as_ref().and_then(|s| s.helper()).filter(|_| stop != Some(LEADS)) {
        log::info!("Everybody here goes on at the machine with the world");
        tokio::select! {
            _ = h.retire() => {}
            _ = stop_rx.recv() => log::warn!("Told to stop once more: whoever is still here goes back to what was saved last"),
            _ = tokio::time::sleep(RETIRES) => log::warn!("Not everybody could go on at the machine with the world"),
        }
    }
    log::info!("Shutting down (told to by {})", stop.unwrap_or("nobody"));
    game.control.notify().send_bare("server/stopping");
    if let Some(l) = seat.as_ref().and_then(|s| s.lead()) {
        l.farewell().await;
    }
    for w in worlds.open() {
        w.stop_generation();
    }
    // (A backup that is being made is given up.)
    let _none = backup::hold_off().await;
    game.stop().await;
    let open = worlds.open();
    let saved = tokio::task::spawn_blocking(move || open.iter().map(|w| w.save_all()).sum::<usize>()).await.unwrap_or(0);
    files::settle(true);
    log::info!("Saved {saved} chunk(s)");
    if let Some(h) = seat.as_ref().and_then(|s| s.helper()) {
        h.leave();
    }
    link::machine::leave().await;
    upgrade::until_all_left().await;
    0
}
