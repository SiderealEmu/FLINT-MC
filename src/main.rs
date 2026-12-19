//! Flint: a from-scratch, performance-first Minecraft server for Java and Bedrock.

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Returns the calling thread's freed memory to the OS. mimalloc only does that as the
/// thread keeps allocating, so threads that go idle after a burst (world generation)
/// call this, or the memory stays counted against the process.
pub fn release_free_memory() {
    #[cfg(feature = "mimalloc")]
    // SAFETY: mi_collect only touches the calling thread's heap and is safe to call at any time.
    unsafe {
        libmimalloc_sys::mi_collect(true)
    };
}

mod bedrock;
mod config;
mod data;
mod game;
mod java;
mod logger;
mod nbt;
mod net;
mod world;

use std::path::PathBuf;
use std::sync::Arc;

fn main() {
    logger::init();
    let path = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("flint.toml"));
    let cfg = match config::Config::load(&path) {
        Ok(c) => c,
        Err(e) => {
            log::error!("config error: {e}");
            std::process::exit(1);
        }
    };
    let mut rt = tokio::runtime::Builder::new_multi_thread();
    if cfg.worker_threads > 0 {
        rt.worker_threads(cfg.worker_threads);
    }
    let rt = rt.enable_all().thread_name("flint-worker").build().expect("tokio runtime");
    rt.block_on(run(cfg));
}

async fn run(cfg: config::Config) {
    let started = std::time::Instant::now();
    let gen_opts = world::GenOptions { level_type: cfg.level_type.clone(), seed: cfg.seed.clone(), threads: cfg.generation_threads };
    let world = match world::World::open_with(std::path::Path::new(&cfg.world), cfg.compression_level, cfg.java.compression_threshold, &gen_opts) {
        Ok(w) => w,
        Err(e) => {
            log::error!("cannot open world \"{}\": {e}", cfg.world);
            return;
        }
    };
    // Background upkeep: unload chunks no player is near every 10 s, autosave every 5 minutes.
    {
        let world = world.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(std::time::Duration::from_secs(10));
            t.tick().await;
            let mut n = 0u32;
            loop {
                t.tick().await;
                n += 1;
                let w = world.clone();
                let autosave = n % 30 == 0;
                let _ = tokio::task::spawn_blocking(move || {
                    if autosave {
                        let saved = w.save_all();
                        if saved > 0 {
                            log::info!("Autosaved {saved} chunk(s)");
                        }
                    }
                    w.unload_idle(20);
                })
                .await;
            }
        });
    }
    let world_for_save = world.clone();
    let settings = game::Settings {
        max_players: cfg.max_players,
        view_distance: cfg.view_distance as i32,
        gamemode: cfg.gamemode_id(),
        difficulty: cfg.difficulty_id(),
        pvp: cfg.pvp,
        ..Default::default()
    };
    let game = game::spawn(world, settings);
    let cfg = Arc::new(cfg);

    if cfg.java.enabled {
        match java::listen(cfg.clone(), game.clone()).await {
            Ok(addr) => log::info!("Java Edition listening on {addr} (protocol {})", java::PROTOCOL),
            Err(e) => log::error!("Java listener failed: {e}"),
        }
    }
    if cfg.bedrock.enabled {
        match bedrock::listen(cfg.clone(), game.clone()).await {
            Ok(addr) => log::info!("Bedrock Edition listening on {addr} (protocol {})", bedrock::PROTOCOL),
            Err(e) => log::error!("Bedrock listener failed: {e}"),
        }
    }
    log::info!("Flint ready in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    // Stop on Ctrl+C or a "stop" line on the console.
    let console = async {
        use tokio::io::AsyncBufReadExt;
        let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            match line.trim() {
                "stop" | "exit" => return,
                "list" => log::info!("{} player(s) online", game.online()),
                "" => {}
                other => log::info!("Unknown console command: {other} (try: list, stop)"),
            }
        }
        // stdin closed (e.g. running as a service): wait for a signal instead.
        std::future::pending::<()>().await
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = console => {}
    }
    log::info!("Shutting down");
    world_for_save.stop_generation();
    game.save().await;
    let w = world_for_save.clone();
    let saved = tokio::task::spawn_blocking(move || w.save_all()).await.unwrap_or(0);
    log::info!("Saved {saved} chunk(s)");
}
