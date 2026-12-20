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
    /// Permission level `/op` gives (1-4), like vanilla's op-permission-level.
    pub op_permission_level: u8,
    /// Permission level of functions (1-4).
    pub function_permission_level: u8,
    /// Only players on the whitelist may join.
    pub white_list: bool,
    /// Kick players who are not on the whitelist when it is reloaded or turned on.
    pub enforce_whitelist: bool,
    /// Show commands run from the console / RCON to online operators.
    pub broadcast_console_to_ops: bool,
    pub broadcast_rcon_to_ops: bool,
    /// `/defaultgamemode` also changes the game mode of everyone online.
    pub force_gamemode: bool,
    /// With nobody online the game keeps running this many seconds, then pauses (vanilla's
    /// pause-when-empty-seconds); 0 never pauses, so force-loaded chunks keep working.
    pub pause_when_empty_seconds: u32,
    pub rcon: RconConfig,
    pub plugins: PluginsConfig,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PluginsConfig {
    /// Load WebAssembly plugins (`*.wasm`) from `folder`.
    pub enabled: bool,
    /// Holds the plugins and, inside it, each plugin's data folder.
    pub folder: String,
    /// Memory each plugin may use (MB).
    pub max_memory_mb: u32,
    /// A plugin call running longer than this (ms) is stopped and the plugin disabled.
    pub timeout_ms: u32,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self { enabled: true, folder: "plugins".into(), max_memory_mb: 64, timeout_ms: 1000 }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RconConfig {
    pub enabled: bool,
    pub bind: String,
    /// RCON stays off while this is empty.
    pub password: String,
}

impl Default for RconConfig {
    fn default() -> Self {
        Self { enabled: false, bind: "0.0.0.0:25575".into(), password: String::new() }
    }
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
    /// Accept NetherNet (WebRTC) connections, the only kind Bedrock 1.26.60+ makes: HTTP
    /// signaling on the same port over TCP, game traffic on the UDP socket RakNet uses.
    pub nethernet: bool,
    /// Answer LAN discovery (UDP 7551) so the server shows in LAN games lists.
    pub lan_visibility: bool,
    /// Public IP address(es) to give NetherNet clients, comma-separated, for servers behind
    /// NAT or a proxy. Empty: the address the client reached and the local address.
    pub public_address: String,
    /// PEM certificate chain and private key for HTTPS signaling (no trust prompt).
    pub tls_cert: String,
    pub tls_key: String,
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
            op_permission_level: 4,
            function_permission_level: 2,
            white_list: false,
            enforce_whitelist: false,
            broadcast_console_to_ops: true,
            broadcast_rcon_to_ops: true,
            force_gamemode: false,
            pause_when_empty_seconds: 60,
            rcon: RconConfig::default(),
            plugins: PluginsConfig::default(),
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
        Self {
            enabled: true,
            bind: "0.0.0.0:19132".into(),
            compression_threshold: 256,
            nethernet: true,
            lan_visibility: true,
            public_address: String::new(),
            tls_cert: String::new(),
            tls_key: String::new(),
        }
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

# Operators, the whitelist and bans live in vanilla's files next to this one (ops.json,
# whitelist.json, banned-players.json, banned-ips.json). Type commands on the console.
# Permission level /op gives: 1 bypass spawn protection, 2 cheats and command blocks,
# 3 multiplayer management (kick, ban, op), 4 everything (stop, save).
op_permission_level = 4
function_permission_level = 2
# Only players on the whitelist may join; enforce_whitelist kicks the rest when it changes.
white_list = false
enforce_whitelist = false
# Show console and RCON commands to online operators.
broadcast_console_to_ops = true
broadcast_rcon_to_ops = true
# /defaultgamemode also switches everyone online.
force_gamemode = false
# With nobody online the game keeps running this many seconds, then pauses until someone
# joins. 0 never pauses (force-loaded farms keep working), like vanilla.
pause_when_empty_seconds = 60

[java]
enabled = true
bind = "0.0.0.0:25565"
# Packets at least this many bytes are compressed. -1 disables compression (best on a LAN).
compression_threshold = 256

[bedrock]
enabled = true
# Forward this port for both UDP and TCP: Bedrock 1.26.60+ connects over NetherNet (WebRTC),
# which first contacts the server over TCP (HTTP) on the same port, then plays over UDP.
bind = "0.0.0.0:19132"
compression_threshold = 256
# NetherNet, the only way Bedrock 1.26.60 and newer join servers. Older clients use RakNet,
# which always stays on.
nethernet = true
# Show the server in the LAN games list of Bedrock players on the same network (UDP 7551).
lan_visibility = true
# Behind NAT, clients are told to use the address they connected to. Set the public IP
# here (comma-separated for several) if they reach the server some other way, like a proxy.
public_address = ""
# Optional HTTPS for signaling, so players are not asked to trust the server the first time:
# a certificate for the domain players type (PEM, full chain) and its private key.
tls_cert = ""
tls_key = ""

# Remote console (the Source RCON protocol vanilla uses). Stays off without a password.
[rcon]
enabled = false
bind = "0.0.0.0:25575"
password = ""

# Plugins: drop Flint plugins (*.wasm) into the folder and they load at start-up, or with
# /plugins reload. They run on the server only and work for Java and Bedrock players alike.
[plugins]
enabled = true
folder = "plugins"
# Memory each plugin may use, in MB.
max_memory_mb = 64
# A plugin call that runs longer than this many milliseconds is stopped and the plugin
# switched off.
timeout_ms = 1000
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
