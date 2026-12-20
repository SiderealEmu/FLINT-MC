//! Write plugins for the [Flint](https://github.com/SiderealEmu/FLINT-MC) Minecraft server.
//!
//! A Flint plugin is a WebAssembly component that runs on the server only. Everything it
//! does works the same for Java and Bedrock players: Flint turns it into each edition's
//! packets, so players need no mods or resource packs. The same `.wasm` file runs on
//! Windows, macOS and Linux.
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
//!     fn on_join(&mut self, player: Player) -> Outcome {
//!         player.send_message(&format!("§aWelcome, {}!", player.name));
//!         Outcome::Allow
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
    });
}

pub use bindings::flint::plugin::types::{
    BlockPos, ChatOutcome, CommandSender, CommandSpec, Edition, GameMode, Hand, ItemStack, Location, LogLevel, Outcome, Player, PluginInfo,
};

/// What a plugin can ask of the server.
pub mod server {
    pub use crate::bindings::flint::plugin::server::*;
}

/// Everything a plugin usually needs.
pub mod prelude {
    pub use crate::server;
    pub use crate::{BlockPos, ChatOutcome, Command, CommandSender, Edition, GameMode, Hand, ItemStack, Location, Outcome, Player, Plugin};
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
}

/// A Flint plugin. Implement the events you need; the rest are left out for you.
///
/// Flint calls a plugin from its game loop, one call at a time, so a plugin needs no locks.
/// Keep each call short: a call that runs too long is stopped and the plugin is disabled.
#[allow(unused_variables)]
pub trait Plugin: 'static {
    /// Start up: register commands, schedule tasks, read the config. An error stops the
    /// plugin from loading.
    fn enable() -> Result<Self, String>
    where
        Self: Sized;
    /// The server is stopping or the plugin is being reloaded.
    fn disable(&mut self) {}

    /// A player finished joining.
    fn on_join(&mut self, player: Player) -> Outcome {
        Outcome::Unhandled
    }
    /// A player left (still listed online during this call).
    fn on_quit(&mut self, player: Player) -> Outcome {
        Outcome::Unhandled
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
    /// Java tab completion: candidates for the last word of `args`.
    fn on_complete(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
        None
    }
    /// A player is breaking a block (cancellable).
    fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is placing a block (cancellable).
    fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A player used an item or right-clicked a block (cancellable).
    fn on_interact(&mut self, player: Player, hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        Outcome::Unhandled
    }
    /// A player moved (cancellable: they are put back). Called very often.
    fn on_move(&mut self, player: Player, from: Location, to: Location) -> Outcome {
        Outcome::Unhandled
    }
    /// A player is about to take damage (cancellable).
    fn on_damage(&mut self, player: Player, amount: f32, cause: String, attacker: Option<i32>) -> Outcome {
        Outcome::Unhandled
    }
    /// A player died.
    fn on_death(&mut self, player: Player, message: String) -> Outcome {
        Outcome::Unhandled
    }
    /// A player respawned.
    fn on_respawn(&mut self, player: Player) -> Outcome {
        Outcome::Unhandled
    }
    /// A task from [`server::schedule`] is due.
    fn on_timer(&mut self, task: u32) -> Outcome {
        Outcome::Unhandled
    }
}

/// Builds a [`CommandSpec`] and registers it.
pub struct Command(CommandSpec);

impl Command {
    pub fn new(name: &str) -> Command {
        Command(CommandSpec { name: name.to_string(), description: String::new(), usage: format!("/{name}"), aliases: Vec::new(), op_level: 0 })
    }
    pub fn description(mut self, d: &str) -> Command {
        self.0.description = d.to_string();
        self
    }
    pub fn usage(mut self, u: &str) -> Command {
        self.0.usage = u.to_string();
        self
    }
    pub fn alias(mut self, a: &str) -> Command {
        self.0.aliases.push(a.to_string());
        self
    }
    /// The operator level needed (0: everyone, the default).
    pub fn op_level(mut self, level: u8) -> Command {
        self.0.op_level = level;
        self
    }
    pub fn register(self) -> Result<(), String> {
        server::register_command(&self.0)
    }
}

impl Player {
    pub fn send_message(&self, message: &str) {
        server::send_message(self.id, message)
    }
    pub fn send_action_bar(&self, message: &str) {
        server::send_action_bar(self.id, message)
    }
    pub fn send_title(&self, title: &str, subtitle: &str) {
        server::send_title(self.id, title, subtitle, 10, 70, 20)
    }
    pub fn teleport(&self, to: Location) {
        server::teleport(self.id, to)
    }
    pub fn kick(&self, reason: &str) {
        server::kick(self.id, reason)
    }
    pub fn give(&self, item: &str, count: u8) -> Result<(), String> {
        server::give_item(self.id, &ItemStack { id: item.to_string(), count })
    }
    pub fn set_game_mode(&self, mode: GameMode) {
        server::set_game_mode(self.id, mode)
    }
    /// Whether the player has at least this operator level.
    pub fn is_op(&self, level: u8) -> bool {
        self.op_level >= level
    }
    /// The block position the player stands in.
    pub fn block_pos(&self) -> BlockPos {
        BlockPos { x: self.location.x.floor() as i32, y: self.location.y.floor() as i32, z: self.location.z.floor() as i32 }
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

impl Location {
    pub fn new(x: f64, y: f64, z: f64) -> Location {
        Location { x, y, z, yaw: 0.0, pitch: 0.0 }
    }
    pub fn distance(&self, o: &Location) -> f64 {
        ((self.x - o.x).powi(2) + (self.y - o.y).powi(2) + (self.z - o.z).powi(2)).sqrt()
    }
}

impl BlockPos {
    pub fn new(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }
}

/// The plugin's own folder on the server (`plugins/<id>/`), seen from inside the plugin.
/// Read and write files there with `std::fs`; nothing outside it is reachable.
pub fn data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from("/")
}

/// The text of the plugin's `config.toml`, written with `default` first if it is missing.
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
/// The plugin's id, name, version, description and authors come from its `Cargo.toml`.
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
            $crate::PluginInfo {
                id: ::core::env!("CARGO_PKG_NAME").to_string(),
                name: ::core::env!("CARGO_PKG_NAME").to_string(),
                version: ::core::env!("CARGO_PKG_VERSION").to_string(),
                description: ::core::env!("CARGO_PKG_DESCRIPTION").to_string(),
                authors: ::core::env!("CARGO_PKG_AUTHORS").split(':').filter(|a| !a.is_empty()).map(|a| a.to_string()).collect(),
            }
        }
        #[doc(hidden)]
        use $crate::rt::Shim as __FlintPluginShim;
        $crate::bindings::__export_plugin_world!(__FlintPluginShim);
    };
}

#[doc(hidden)]
pub mod rt {
    use super::*;
    use crate::bindings::exports::flint::plugin::events;
    use std::cell::RefCell;

    unsafe extern "Rust" {
        safe fn __flint_plugin_enable() -> Result<Box<dyn Plugin>, String>;
        safe fn __flint_plugin_info() -> PluginInfo;
    }

    thread_local! {
        static PLUGIN: RefCell<Option<Box<dyn Plugin>>> = const { RefCell::new(None) };
    }

    fn with<R>(unhandled: R, f: impl FnOnce(&mut dyn Plugin) -> R) -> R {
        PLUGIN.with(|p| match p.borrow_mut().as_deref_mut() {
            Some(p) => f(p),
            None => unhandled,
        })
    }

    pub struct Shim;

    impl crate::bindings::Guest for Shim {
        fn info() -> PluginInfo {
            __flint_plugin_info()
        }
        fn enable() -> Result<(), String> {
            let p = __flint_plugin_enable()?;
            PLUGIN.with(|s| *s.borrow_mut() = Some(p));
            Ok(())
        }
        fn disable() {
            if let Some(mut p) = PLUGIN.with(|s| s.borrow_mut().take()) {
                p.disable();
            }
        }
    }

    impl events::Guest for Shim {
        fn on_join(player: Player) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_join(player))
        }
        fn on_quit(player: Player) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_quit(player))
        }
        fn on_chat(player: Player, message: String) -> ChatOutcome {
            with(ChatOutcome::Unhandled, |p| p.on_chat(player, message))
        }
        fn on_command(sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_command(sender, command, args))
        }
        fn on_complete(sender: CommandSender, command: String, args: Vec<String>) -> Option<Vec<String>> {
            with(None, |p| p.on_complete(sender, command, args))
        }
        fn on_block_break(player: Player, pos: BlockPos, block: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_block_break(player, pos, block))
        }
        fn on_block_place(player: Player, pos: BlockPos, block: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_block_place(player, pos, block))
        }
        fn on_interact(player: Player, hand: Hand, item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_interact(player, hand, item, block))
        }
        fn on_move(player: Player, from: Location, to: Location) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_move(player, from, to))
        }
        fn on_damage(player: Player, amount: f32, cause: String, attacker: Option<i32>) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_damage(player, amount, cause, attacker))
        }
        fn on_death(player: Player, message: String) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_death(player, message))
        }
        fn on_respawn(player: Player) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_respawn(player))
        }
        fn on_timer(task: u32) -> Outcome {
            with(Outcome::Unhandled, |p| p.on_timer(task))
        }
    }
}
