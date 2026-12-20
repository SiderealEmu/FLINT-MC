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

mod runtime;
pub use runtime::Runtime;

use crate::command::tree::{Extra, Tree};
use std::collections::HashMap;
use std::sync::Arc;

/// The plugin API's types, generated from the WIT file.
pub use runtime::bindings::flint::plugin::types::*;

/// Plugin settings (`[plugins]` in flint.toml).
#[derive(Clone, Debug)]
pub struct Settings {
    pub enabled: bool,
    /// Folder holding `*.wasm` plugins and their data folders.
    pub folder: std::path::PathBuf,
    pub max_memory_mb: u32,
    pub timeout_ms: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: true, folder: "plugins".into(), max_memory_mb: 64, timeout_ms: 1000 }
    }
}

/// Kinds of events, as bits of a mask: which ones some plugin wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ev {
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
}

pub const ALL_EVENTS: u32 = (1 << 11) - 1;

impl Ev {
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// What plugins may do to the game. The simulation implements it; every method works the
/// same for both editions.
pub trait Host {
    fn players(&self) -> Vec<Player>;
    fn player(&self, id: i32) -> Option<Player>;
    fn find_player(&self, name: &str) -> Option<Player>;
    fn broadcast(&mut self, msg: &str);
    fn send_message(&mut self, id: i32, msg: &str);
    fn send_action_bar(&mut self, id: i32, msg: &str);
    fn send_title(&mut self, id: i32, title: &str, subtitle: &str, times: [u32; 3]);
    /// A line of output for the console command being run.
    fn console_reply(&mut self, msg: &str);
    fn kick(&mut self, id: i32, reason: &str);
    fn teleport(&mut self, id: i32, to: Location);
    fn set_game_mode(&mut self, id: i32, mode: GameMode);
    fn set_health(&mut self, id: i32, health: f32);
    fn set_food(&mut self, id: i32, food: u8);
    fn give_item(&mut self, id: i32, item: &ItemStack) -> Result<(), String>;
    fn inventory(&self, id: i32) -> Vec<Option<ItemStack>>;
    fn set_slot(&mut self, id: i32, slot: u8, item: Option<&ItemStack>) -> Result<(), String>;
    fn get_block(&self, pos: BlockPos) -> String;
    fn set_block(&mut self, pos: BlockPos, block: &str) -> Result<(), String>;
    fn spawn_location(&self) -> Location;
    fn run_command(&mut self, line: &str) -> Vec<String>;
    fn run_command_as(&mut self, id: i32, line: &str);
}

/// An event that happened while plugins were busy, delivered once they return.
#[derive(Debug)]
pub enum Queued {
    Join(i32),
    Death(i32, String),
    Respawn(i32),
    /// A plugin command run from inside a plugin call: who ran it and the line.
    Command(Option<i32>, String),
}

/// A command some plugin added.
#[derive(Clone, Debug)]
pub struct CommandInfo {
    pub name: String,
    pub plugin: usize,
    pub usage: String,
    pub description: String,
    pub op_level: u8,
}

/// The game's handle on its plugins.
#[derive(Default)]
pub struct Plugins {
    /// None when there are no plugins, and while a call is running (the runtime is lent
    /// out so the simulation can be lent to it).
    rt: Option<Box<Runtime>>,
    busy: bool,
    /// Events some plugin wants (bits of `Ev`).
    wanted: u32,
    /// Plugin commands and aliases by name.
    commands: HashMap<String, Arc<CommandInfo>>,
    /// Vanilla's command tree with the plugin commands added (None: no plugin commands).
    tree: Option<Arc<Tree>>,
    /// Set when the commands changed: players get their command lists again.
    pub commands_changed: bool,
    pub timers: bool,
    /// Events that happened while plugins were busy.
    pub queue: Vec<Queued>,
    /// The `/plugins` command exists (plugins are switched on).
    pub enabled: bool,
}

impl Plugins {
    /// Load every plugin in the folder (not enabled yet: see `Runtime::enable_all`).
    pub fn load(s: &Settings) -> Plugins {
        let mut p = Plugins { enabled: s.enabled, ..Default::default() };
        if s.enabled {
            p.rt = Runtime::load(s).map(Box::new);
            p.set_commands(Vec::new());
        }
        p.refresh();
        p
    }

    /// Whether any plugin wants this kind of event and can take it now (false while
    /// plugins are busy).
    #[inline]
    pub fn wants(&self, ev: Ev) -> bool {
        self.subscribed(ev) && !self.busy
    }

    /// A plugin wants this event (it may have to wait in the queue while a call runs).
    pub fn subscribed(&self, ev: Ev) -> bool {
        self.wanted & ev.bit() != 0
    }

    pub fn busy(&self) -> bool {
        self.busy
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

    /// Replace the runtime (reload). The old one must have been disabled.
    pub fn replace(&mut self, rt: Option<Box<Runtime>>) {
        self.rt = rt;
        self.busy = false;
        self.set_commands(Vec::new());
        self.refresh();
    }

    /// Look at the runtime again: wanted events, timers, commands.
    fn refresh(&mut self) {
        match &mut self.rt {
            Some(rt) => {
                self.wanted = rt.wanted();
                self.timers = rt.has_timers();
                if let Some(list) = rt.take_commands() {
                    self.set_commands(list);
                }
            }
            None => {
                self.wanted = 0;
                self.timers = false;
            }
        }
    }

    /// The plugin commands now: the lookup table and the tree players get.
    fn set_commands(&mut self, list: Vec<CommandInfo>) {
        self.commands.clear();
        let mut extra = vec![plugins_command()];
        for c in list {
            extra.push(Extra { name: c.name.clone(), level: c.op_level, description: c.description.clone() });
            self.commands.insert(c.name.clone(), Arc::new(c));
        }
        self.tree = Some(Arc::new(crate::command::tree::tree().with_extra(&extra)));
        self.commands_changed = true;
    }

    /// The plugin command with this name or alias.
    pub fn command(&self, name: &str) -> Option<Arc<CommandInfo>> {
        self.commands.get(name).cloned()
    }

    /// The command tree players get (None: vanilla's).
    pub fn tree(&self) -> Option<Arc<Tree>> {
        self.tree.clone()
    }

    /// Ids, names and versions of the loaded plugins, and whether each still runs.
    pub fn list(&self) -> Vec<(String, String, bool)> {
        self.rt.as_ref().map(|rt| rt.list()).unwrap_or_default()
    }
}

/// The built-in `/plugins` command (list for everyone; reload for level 4).
fn plugins_command() -> Extra {
    Extra { name: "plugins".into(), level: 0, description: "List the server's plugins, or reload them".into() }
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
    pub fn get(&mut self) -> &mut dyn Host {
        let p = self.0.expect("plugin called the server outside a call");
        // SAFETY: see the type's documentation.
        unsafe { &mut *p.as_ptr() }
    }
}

/// Check a plugin or command name: lowercase letters, digits, `-` and `_`.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
