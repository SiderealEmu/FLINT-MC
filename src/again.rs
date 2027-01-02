//! `--journal` and `--replay-journal`: a server whose game is written down (`crate::journal`), and that
//! game once more.

use crate::config::Config;
use crate::game::{self, journaled};
use crate::journal::{self, Head, Log};
use crate::world::{World, Worlds};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Every so many ticks a number for the whole world goes into a journal.
const CHECKED_EVERY: u64 = 20;

/// Have the game written down in `file`. None, and a word in the log, where that cannot be.
pub fn wanted(file: &Path, cfg: &Config, settings: &game::Settings) -> Option<journaled::Wanted> {
    let refuse = |why: &str| {
        log::error!("No journal is kept: {why}");
        None
    };
    if settings.text_filter.is_some() {
        return refuse("what the chat filter says is not in it yet");
    }
    let text = match cfg.without_secrets() {
        Ok(t) => t,
        Err(e) => return refuse(&format!("the settings cannot be read: {e}")),
    };
    let head = Head {
        settings: text,
        view_distance: cfg.view_distance,
        far_view: cfg.far_terrain.fitting,
        difficulty: cfg.difficulty.clone(),
        demo: settings.cmd.demo,
        initial_packs: settings.cmd.initial_packs.clone(),
        bonus_chest: settings.cmd.bonus_chest,
        first_entity_id: settings.first_entity_id,
        first_tick: settings.first_tick,
    };
    match journal::into_file(file) {
        Ok((sink, path)) => {
            log::info!("The game is written down in {}. What players say and their addresses are in it, too: give it only to people you trust", path.display());
            Some(journaled::Wanted::new(sink, head, CHECKED_EVERY))
        }
        Err(e) => refuse(&format!("{}: {e}", file.display())),
    }
}

/// A game that is to be played again.
pub struct Again {
    log: Log<'static>,
    pub opening: journaled::Opening,
    /// What it began with is here.
    dir: PathBuf,
}

/// Open a journal, and put what it begins with into a new folder beside it.
pub fn open(file: &Path) -> Result<Again, String> {
    let all = std::fs::read(file).map_err(|e| e.to_string())?;
    // (It is needed to the end.)
    let mut log = Log::new(all.leak())?;
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push("-again");
    let dir = file.with_file_name(name);
    // (Somebody may want to look at the one from before.)
    std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let opening = journaled::unpack(&mut log, &dir)?;
    if opening.version != env!("CARGO_PKG_VERSION") {
        log::warn!("The journal is from Flint {}: with this version another world may come of it", opening.version);
    }
    let _ = game::LISTS_ELSEWHERE.set(dir.join("server"));
    Ok(Again { log, opening, dir })
}

impl Again {
    /// The server's settings then. Nothing is done beside the game.
    pub fn settings(&mut self) -> Result<Config, String> {
        let head = &self.opening.head;
        let mut cfg = Config::parse(&head.settings)?;
        cfg.world = self.dir.join("world").to_string_lossy().into_owned();
        cfg.view_distance = head.view_distance;
        cfg.far_terrain.fitting = head.far_view;
        cfg.difficulty = head.difficulty.clone();
        cfg.plugins.enabled = false;
        cfg.replays.automatic = false;
        cfg.replays.folder = self.dir.join("replays").to_string_lossy().into_owned();
        Ok(cfg)
    }

    /// Play it. What the program ends with: 0 if the same world came of it.
    pub fn play(mut self, world: Arc<World>, mut settings: game::Settings) -> i32 {
        let head = &self.opening.head;
        settings.cmd.demo = head.demo;
        settings.cmd.initial_packs = head.initial_packs.clone();
        settings.cmd.bonus_chest = head.bonus_chest;
        (settings.first_entity_id, settings.first_tick) = (head.first_entity_id, head.first_tick);
        log::info!("Playing the game again in {}", self.dir.display());
        match journaled::play(&mut self.log, self.opening, Worlds::new(world), settings) {
            Ok(p) => {
                let secs = p.took.as_secs_f64();
                log::info!("The same world came of it: {} ticks and {} other turns in {secs:.1} s, {:.2} ms a tick, compared {} times", p.ticks, p.turns - p.ticks, secs * 1000.0 / p.ticks.max(1) as f64, p.checks);
                0
            }
            Err(e) => {
                log::error!("{e}");
                2
            }
        }
    }
}
