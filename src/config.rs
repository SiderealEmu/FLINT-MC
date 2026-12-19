//! `flint.toml` configuration. A commented default file is written on first start.

use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub motd: String,
    pub max_players: usize,
    /// Chunk radius sent to clients (clients may ask for less).
    pub view_distance: u32,
    pub java: JavaConfig,
    pub bedrock: BedrockConfig,
    /// Tokio worker threads; 0 = one per CPU core.
    pub worker_threads: usize,
    /// zlib level for network compression (1 = fastest, 9 = smallest).
    pub compression_level: u32,
    pub gamemode: String,
    /// peaceful | easy | normal | hard
    pub difficulty: String,
    /// Players can hurt each other.
    pub pvp: bool,
    /// Verify accounts with Mojang (Java) and Xbox Live (Bedrock), and encrypt connections.
    pub online_mode: bool,
    /// World folder (vanilla format). Created if it does not exist.
    pub world: String,
    /// Terrain of new worlds: "normal" (vanilla) or "flat".
    pub level_type: String,
    /// Seed of new worlds; empty = random.
    pub seed: String,
    /// Threads generating terrain; 0 = one fewer than the CPU cores.
    pub generation_threads: usize,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct JavaConfig {
    pub enabled: bool,
    pub bind: String,
    /// Packets at least this large are compressed; -1 disables compression (best for LAN).
    pub compression_threshold: i32,
    /// Mojang session server (only changed for testing).
    pub session_server: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BedrockConfig {
    pub enabled: bool,
    pub bind: String,
    /// Batches at least this large are compressed.
    pub compression_threshold: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            motd: "A Flint server".into(),
            max_players: 100,
            view_distance: 10,
            java: JavaConfig::default(),
            bedrock: BedrockConfig::default(),
            worker_threads: 0,
            compression_level: 4,
            gamemode: "survival".into(),
            difficulty: "easy".into(),
            pvp: true,
            world: "world".into(),
            level_type: "normal".into(),
            seed: String::new(),
            generation_threads: 0,
            online_mode: true,
        }
    }
}

impl Default for JavaConfig {
    fn default() -> Self {
        Self { enabled: true, bind: "0.0.0.0:25565".into(), compression_threshold: 256, session_server: "https://sessionserver.mojang.com".into() }
    }
}

impl Default for BedrockConfig {
    fn default() -> Self {
        Self { enabled: true, bind: "0.0.0.0:19132".into(), compression_threshold: 256 }
    }
}

pub const DEFAULT_FILE: &str = r#"# Flint server configuration

motd = "A Flint server"
max_players = 100
# Chunk radius sent to clients (clients may request less).
view_distance = 10
# survival | creative | adventure | spectator
gamemode = "survival"
# peaceful | easy | normal | hard
difficulty = "easy"
# Whether players can hurt each other.
pvp = true
# World folder in vanilla's format: point this at an existing Java world to use it.
world = "world"
# Terrain for a new world: "normal" (vanilla's) or "flat" (superflat).
level_type = "normal"
# Seed for a new world: a number or any text, like vanilla. Empty picks a random one.
seed = ""
# Threads that generate terrain; 0 = one fewer than the CPU cores.
generation_threads = 0
# Check accounts with Mojang (Java) and Xbox Live (Bedrock) and encrypt traffic, like
# vanilla. Set to false only on a LAN or behind a proxy that authenticates players.
online_mode = true
# Tokio worker threads; 0 = one per CPU core.
worker_threads = 0
# Network compression level, 1 (fastest) .. 9 (smallest).
compression_level = 4

[java]
enabled = true
bind = "0.0.0.0:25565"
# Packets at least this many bytes are compressed. -1 disables compression (best on a LAN).
compression_threshold = 256

[bedrock]
enabled = true
bind = "0.0.0.0:19132"
compression_threshold = 256
"#;

impl Config {
    pub fn gamemode_id(&self) -> u8 {
        match self.gamemode.to_ascii_lowercase().as_str() {
            "creative" => 1,
            "adventure" => 2,
            "spectator" => 3,
            _ => 0,
        }
    }

    pub fn difficulty_id(&self) -> u8 {
        match self.difficulty.to_ascii_lowercase().as_str() {
            "peaceful" => 0,
            "normal" => 2,
            "hard" => 3,
            _ => 1,
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let _ = std::fs::write(path, DEFAULT_FILE);
                Ok(Self::default())
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}
