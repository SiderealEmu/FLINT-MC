# Flint: Technical Architecture & Reference

This document covers how Flint works under the hood: performance architecture, protocol and world compatibility, server configuration, CLI flags, automatic machine/device tuning, testing methodology, and repository layout. For remaining work, see [TODO.md](TODO.md).

| Client | Supported Version | Protocol |
| --- | --- | --- |
| Java Edition (native) | 26.4.1 | 779 |
| Java Edition (older clients) | 1.20 – 26.4 ([details](older-java.md)) | 763 – 778 |
| Bedrock Edition | 1.26.71 | 2259 (NetherNet & RakNet) |

## Performance

Flint is benchmarked weekly against vanilla and other high-performance servers for the same Minecraft version, using identical bot workloads on the same hardware. Full numbers, hardware specs, and historical runs live on the [benchmark page](benchmarks.md) and [stress scenes](stress.md).

<!-- benchmark:start (written by tools/benchmarks/compare.py) -->
On a desktop computer: 6 cores, 12 threads (AMD Ryzen 5 5500), 31 GB of memory. Measured on December 30, 2026.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up with a new world | **0.03 s** | 7.5 s | 10.4 s | 8.6 s | 8.9 s | 8.6 s | **0.03 s** |
| Until the first player is in the new world | **0.12 s** | 8.7 s | 11.8 s | 9.8 s | 10.4 s | 9.9 s | 0.25 s |
| Memory with nobody online | **40 MB** | 1,190 MB | 1,239 MB | 1,452 MB | 1,480 MB | 1,445 MB | 112 MB |
| CPU with 100 players | **16 %** | 506 % | 480 % | 431 % | 426 % | 291 % | 132 % |
| Memory with 100 players | **122 MB** | 1,565 MB | 1,921 MB | 2,214 MB | 2,257 MB | 1,741 MB | 480 MB |
| Time per game tick with 100 players | **3.5 ms** | 79.0 ms | 22.7 ms | 28.1 ms | 28.0 ms | 34.7 ms | 16.4 ms |
| CPU with 10 players flying over new land | **78 %** | 384 % | 332 % | 235 % | 206 % | 242 % | 210 % |

<details>
<summary>On a virtual machine in the cloud: 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.10GHz), 16 GB of memory. Measured on December 30, 2026.</summary>

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up with a new world | **0.04 s** | 10.7 s | 16.7 s | 14.8 s | 15.0 s | 14.5 s | 0.05 s |
| Until the first player is in the new world | **0.25 s** | 14.8 s | 18.3 s | 18.0 s | 18.2 s | 20.5 s | 0.77 s |
| Memory with nobody online | **26 MB** | 1,086 MB | 1,174 MB | 1,396 MB | 1,420 MB | 1,380 MB | 87 MB |
| CPU with 100 players | **27 %** | 329 % | 354 % | 319 % | 314 % | 326 % | 170 % |
| Memory with 100 players | **101 MB** | 1,529 MB | 2,528 MB | 1,832 MB | 1,911 MB | 2,501 MB | 532 MB |
| Time per game tick with 100 players | **5.9 ms** | 73.6 ms | 57.4 ms | 64.9 ms | 47.3 ms | 75.3 ms | 38.9 ms |
| CPU with 10 players flying over new land | **96 %** | 307 % | 342 % | 210 % | 217 % | 220 % | 226 % |

</details>
<!-- benchmark:end -->

> Note: Benchmarks run in offline mode (with `online_mode = true`, Java servers spend additional CPU on per-connection AES-CFB8 encryption). No vanilla feature is known to be missing from Flint, though minor behavioral edge cases remain (see [TODO.md](TODO.md)).

## Architecture & Performance Optimizations <a id="why-it-is-cheap"></a>

Flint is built in Rust with `mimalloc`, fat LTO, and `panic = "abort"`, keeping the binary under 100 MB and idle heap usage around 55–70 MB. Beyond the lack of JVM overhead, most of Flint's speed and low RAM footprint comes from targeted data-layout, compression, and simulation optimizations:

### Memory & Chunk Storage

- **Compact paletted sections & 4×4×4 sub-cubes (`src/world/bricks.rs`):** Active chunks are packed into deduplicated 4×4×4 block cubes stored in a single contiguous buffer per chunk (2 bytes for uniform cubes, 12 bytes for two-state cubes), cutting block, biome, and light RAM by roughly two-thirds while keeping O(1) random block reads. Sections expand back to vanilla paletted arrays only while being actively edited and re-pack a few seconds later.
- **Geometry vs. stone-variant separation (`src/world/veil.rs`):** After 50 seconds without edits, a section's collision/terrain shape is separated from its underground rock composition (granite, diorite, ore veins). Mob spawning, random ticks, and fluid checks query only the compact shape; exact block variants unpack on demand when a player digs or inspects them.
- **Pre-Voronoi biome storage (`src/world/zoomed.rs`):** Instead of storing frayed per-block biome borders all the way to build height (2.4 KB/chunk), Flint recovers the underlying 4×4×4 biome grid (~0.5 KB/chunk) wherever the seed's Voronoi step reproduces every block identically, falling back to full storage for `/fillbiome` or plugin-painted areas.
- **Cold-chunk compression & direct Anvil I/O (`src/memory/`, `src/world/written.rs`):** Idle loaded chunks are compressed in memory, and chunk serialization writes sections directly to raw NBT bytes rather than building massive intermediate tag trees (~0.45 ms save, ~0.20 ms load per chunk).
- **Contiguous static tables (`src/data/frozen.rs`):** Vanilla's ~10,000 data-pack entries and translations are packed into flat, immutable byte slabs with offset tables rather than pointer-heavy hash maps.
- **Copy-on-write data structures:** Items, NBT command storage, text components, and saved entities share immutable buffers until mutated.

### Bandwidth & Networking

- **Anti-X-ray / buried block masking (`plain_buried_rock = true`, `src/world/buried.rs`):** Blocks completely enclosed by at least two layers of solid rock are replaced with the section's most common opaque stone before serialization. This shrinks natural Overworld chunk packets by ~33 % on Java (5.9 → 4.0 KB) and ~40 % on Bedrock (5.1 → 3.1 KB) while blocking X-ray cheats. Nothing within 12 blocks of a player's eyes is hidden (for fast mining and spectators), and newly exposed blocks are sent right before a block breaks or moves.
- **High-altitude biome simplification (`src/world/high_air.rs`, `src/world/frays.rs`):** Empty air sections high above terrain omit noisy biome borders until a player climbs or builds there (matching Bedrock Dedicated Server's behavior on Bedrock and saving 5–11 % chunk bandwidth on Java).
- **Far biome borders (`src/world/tinted.rs`):** Java looks at biomes around its own player and wherever grass, leaves, or water take a colour from them. In far terrain, only the layers with such a block in sight (and four above and below) keep their frayed borders. A far chunk is replaced by the real one, with all its borders, when the player comes near. Joining with a view of 32 chunks takes about 12 % fewer bytes, flying over new land about 9 %.
- **Shared pre-compressed chunk & mob packets (`src/net/pack.rs`):** Chunk bodies are compressed once with a custom LZ compressor and reused across clients by splicing only the X/Z coordinates. Mob movement updates for a tick are encoded into shared buffers once per tick, and zlib state lives in a shared server pool rather than per connection.
- **Pipelined joins (`quick_join = true`, `src/java/conn/ahead.rs`, `src/bedrock/conn/ahead.rs`):** On Java, non-blocking login and configuration packets are pipelined rather than waiting on 5–7 sequential round trips (cutting high-latency join time to first chunks from ~1.9 s to ~1.1 s at 250 ms RTT). On Bedrock, initial chunks stream immediately after `StartGame` (before the 70 KB recipe list), with RFC 9959 Careful Resume remembering recent link capacity for returning players. Incompatible proxies/clients automatically fall back to step-by-step handshakes.
- **Optional Bedrock client chunk cache (`client_cache = true`, off by default, `src/bedrock/parts.rs`):** Sends XXH64 hashes of sub-chunks and biomes so returning Bedrock clients only download parts they haven't cached locally (cutting 16-chunk rejoin traffic from ~5.3 MB to ~304 KB). Off by default until verified on real devices.
- **Shared Bedrock transport & custom SCTP sender (`src/bedrock/`, `vendor/sctp-proto/`):** RakNet and NetherNet (WebRTC over ICE-lite/DTLS/SCTP) share one UDP socket and thread pool. Flint patches `sctp-proto` with a custom congestion/retransmission sender so single lost packets don't stall WebRTC streams for seconds.

### Simulation & Tick Efficiency

- **Deterministic multi-core ticking (`multi_core_ticking = true`):** Mobs think speculatively in parallel, distant regions of a world and all three dimensions tick concurrently, and 8-wide SIMD AABB culling (`src/game/mob/boxes.rs`) accelerates neighbor lookups — all while staying bit-for-bit identical to single-threaded vanilla. See [Multi-core world ticking](multicore-ticking.md).
- **Deferred batched lighting (`src/world/due.rs`, `src/world/light.rs`):** Block changes queue light updates, which run in a batched pass propagating up to 256 blocks per step. What could not go into a chunk that is not loaded goes on as soon as that chunk comes (`src/world/owed.rs`).
- **Idle-skipping & smart redstone:** Idle hoppers, furnaces, and brewing stands sleep until woken by a neighbor or inventory change. Redstone dust and repeaters track active listeners directly instead of broadcasting redundant neighbor updates, and explosions cast rays in 8-wide batches.
- **Pre-parsed data packs & zero-allocation function execution:** Data pack commands are compiled to numeric structures at load time, `/reload` only re-parses modified files, and functions execute in vanilla order without heap-allocating per-command queue frames.
- **Event-driven idle loop:** When nobody is online (after `pause_when_empty_seconds`), the tick loop sleeps completely instead of burning CPU at 20 Hz.

## Core Capabilities Summary

Flint implements full vanilla Java Edition 26.4.1 server gameplay across both Java and Bedrock clients:

- **Cross-edition networking:** Java 1.20–26.4.1 (online/offline mode, AES-CFB8 encryption, X25519 + HKDF-SHA256 key exchange, signed chat, LAN multicast on UDP 4445) and Bedrock 1.26.71 (NetherNet WebRTC + HTTP/HTTPS signaling on TCP/UDP 19132, RakNet fallback, LAN discovery on UDP 7551, split-screen sub-clients, touch interaction prompts). All 37,840 Java block states map to Bedrock states.
- **Worlds, migration & crash safety:** Reads and writes vanilla 26.4.1 Anvil worlds with `session.lock`, upgrades Java 1.18+ worlds automatically (`src/world/datafix/`), imports Paper/Spigot world layouts (`world_nether`, `world_the_end`) and `server.properties`, makes Java-form worlds out of Bedrock ones and Bedrock worlds out of its own without touching either (`src/world/crossing/`, with its own LevelDB), and supports vanilla terrain blending at old-to-new chunk borders. All file and region writes are atomic (`src/files.rs`, `src/world/region.rs`), with background serialization so autosaves hold the tick for ~10 ms instead of 300+ ms.
- **Gameplay parity:** Full Overworld/Nether/End generation and structures, all mobs and AI (villagers, raids, trials, warden, creaking, happy ghasts, nautiluses, copper golems, sulfur cubes, frostbites, ender dragon, wither), redstone, fluids, sculk vibrations, enchanting/brewing/crafting/workstations (all 1,815 vanilla recipes and 1,686 items), server-authoritative Bedrock inventory, advancements, statistics, loot tables, every vanilla command, and data packs (all 1,148 Modrinth 26.4.1 data packs load cleanly).
- **Built-in server tooling:** [Live zero-downtime updates](live-updates.md), [incremental live backups](backups.md), [SQLite block/container history & rollbacks](rollbacks.md), [server-side replays & live spectating](replays.md), [unified Java/Bedrock combat rules & resource packs](combat.md), [cross-edition skins](skins.md), [cross-save account linking](cross-save.md), [physics-based anti-cheat](anti-cheat.md), RCON, GS4 Query, and vanilla's JSON-RPC WebSocket management server (`src/management/`).
- **Sandboxed WebAssembly plugin runtime (`src/plugin/`):** Powered by Wasmtime (Cranelift AOT compiled and cached in `cache/plugins/`). Supports Rust, Java/Kotlin (TeaVM), JavaScript/TypeScript (compiled or zero-build single-file scripts via QuickJS-ng), Python, Go, and C# (.NET/Mono), plus Java resource/data pack `.zip` translation for Bedrock. Plugins built for older API versions (since 0.51) are automatically wrapped with generated compatibility adapters (`src/plugin/older.rs`).

## Running & Configuration

Download the [latest release](https://github.com/SiderealEmu/FLINT-MC/releases/latest) or the [development build](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build), or compile from source (Rust 1.97+):

```sh
cargo build --release
./target/release/flint   # writes flint.toml with defaults on first run
```

The downloads are made with `python3 tools/profiled_build.py` instead: it builds a server that counts which code runs how often, has bots play on it for some minutes, and then builds the real one with what was seen, so that busy code lies close together. Ticks are about a tenth shorter that way, and the whole server needs about a tenth less CPU. It takes half an hour on four cores (`rustup component add llvm-tools` first).

### Vanilla Asset Extraction

Flint ships none of Mojang's files. On first start, it downloads Mojang's official 26.4.1 server jar (~65 MB, once, SHA-1 verified), extracts what it needs into `cache/vanilla-26.4.1/` (~6 MB: structure templates, vanilla data pack, English strings), and deletes the jar. Built-in default player skins (~1 KB each) and vanilla item models (~0.9 MB, for translating resource packs to Bedrock) are fetched lazily from Mojang's client jar when needed.

Environment variables:
- `FLINT_SERVER_JAR=/path/to/server.jar` — use a local vanilla server jar instead of downloading.
- `FLINT_CLIENT_JAR=/path/to/client.jar` — use a local vanilla client jar for skins/models.
- `FLINT_VANILLA_DIR=/path/to/cache` — override the vanilla cache directory.
- `FLINT_LOG=debug` — enable verbose logging.

### Networking & Ports

- **Java Edition:** TCP `25565`. Announces itself on local networks via IPv4 multicast (`224.0.2.60`, UDP `4445`).
- **Bedrock Edition:** Forward **both UDP and TCP** on port `19132`. Bedrock 1.26.60+ performs NetherNet signaling over HTTP/HTTPS on TCP `19132` and streams WebRTC game traffic over UDP `19132`. LAN discovery listens on UDP `7551`.
- **NetherNet identity & TLS:** First start generates `nethernet-key.pem`, which Bedrock clients use to verify server identity (keep this file when migrating hosts so clients aren't re-prompted to trust the server). To remove the trust prompt entirely — and to support consoles joining over the internet ([Consoles guide](consoles.md)) — configure `tls_cert` and `tls_key` with a valid certificate for your domain. Flint reloads renewed certificates automatically within a minute.
- **Port conflicts:** If neither edition's port can bind, Flint prints an error and exits with code 1. If only one port is taken, Flint starts for the other edition and logs a warning.

### Console & Logs

In an interactive terminal, Flint renders a pinned input line at the bottom with Tab completion (commands, players, items, plugins), persistent command history (`.console_history`, readable only by the server user, automatically skipping password commands and lines starting with a space), standard readline shortcuts (`Ctrl+A/E/W/U/K/Y/L`), and colored warnings/errors (respects `NO_COLOR`). Non-interactive environments (systemd, pipes, hosting panels) automatically fall back to plain line I/O (`console_editing = false` forces plain mode everywhere).

`op`, `whitelist`, and `ban` resolve Java usernames asynchronously via Mojang even if the player has never joined. Because Bedrock has no public username-to-XUID lookup API, Bedrock players must attempt to join once first (the log prints the exact command to add them). Disambiguate colliding names with `java:Name` or `bedrock:Name`.

Logs are written to `logs/latest.log` and rotated on startup, daily (UTC), and at 16 MB into `logs/YYYY-MM-DD-N.log.gz`, pruning the oldest files once total size exceeds 100 MB (`[log]` in `flint.toml`). Log writes never block the game loop if the disk stalls or fills up.

### Configuration (`flint.toml`)

Flint validates `flint.toml` on startup and warns about unknown keys (suggesting close matches, including `server.properties` equivalents). A typo on `white_list = true` or `enforce_whitelist = true` aborts startup so you never accidentally expose a private server. Commands like `/whitelist on`, `/setidletimeout`, `/difficulty`, and `/defaultgamemode` update `flint.toml` in place while preserving your formatting and comments.

If you start Flint in a directory that has a `server.properties` but no `flint.toml`, Flint automatically imports non-default vanilla settings into a fresh `flint.toml` (`src/config/vanilla.rs`) and warns about any options it can't map.

Below are Flint's own settings and the most commonly edited vanilla options. All remaining vanilla `server.properties` keys (`spawn_protection`, `hardcore`, `resource_pack`, `enable_query`, `management_server_*`, etc.) are also supported using `snake_case` names and documented directly in the generated `flint.toml`.

```toml
motd = "A Flint server"
max_players = 100
fit_to_machine = true     # run a quick startup benchmark once to auto-tune "auto" / 0 values
view_distance = "auto"    # max chunk view distance; each client still gets what it requests
simulation_distance = 10  # active ticking radius around players, in chunks
gamemode = "survival"     # survival | creative | adventure | spectator
difficulty = "easy"       # peaceful | easy | normal | hard
pvp = true
world = "world"           # vanilla Java world folder
level_type = "normal"     # normal | flat (applies to new worlds)
seed = ""                 # empty = random seed (applies to new worlds)
generation_threads = 0    # 0 = auto
multi_core_ticking = true # deterministic multi-core ticking (identical results to 1 core)
tick_threads = 0          # 0 = auto (capped at 12)
online_mode = true        # Mojang / Xbox Live authentication & encryption
cross_save = true         # allow /link to share saves between Java and Bedrock accounts
enforce_secure_profile = true # require signed chat keys on Java
compression_level = 4     # 1–9 (chunks are pre-compressed separately; mainly affects other packets)
plain_buried_rock = true  # mask completely buried blocks as stone (smaller chunks + anti-X-ray)
worker_threads = 0        # network threads; 0 = auto
op_permission_level = 4   # 1–4
white_list = false
enforce_whitelist = false # kick non-whitelisted players when whitelist changes
console_editing = true    # interactive terminal input line with Tab completion & history
broadcast_console_to_ops = true
broadcast_rcon_to_ops = true

[java]
enabled = true
bind = "0.0.0.0:25565"
compression_threshold = 256   # -1 disables compression (useful on LAN)
lan_visibility = true         # LAN multicast announcements (UDP 4445)
oldest_version = "1.20"       # minimum allowed Java version (docs/older-java.md)
quick_join = true             # pipeline login/config packets
plain_high_air = true         # simplify biome borders high in the air and in far terrain

[bedrock]
enabled = true
bind = "0.0.0.0:19132"        # forward both UDP and TCP
compression_threshold = 256
nethernet = true              # WebRTC transport (Bedrock 1.26.60+); RakNet remains enabled
quick_join = true             # stream initial chunks immediately after StartGame
lan_visibility = true         # LAN discovery on UDP 7551
split_screen = true           # allow up to 4 console split-screen players per connection
display_entity = false        # experimental custom item-display entity (untested on real devices)
whole_hulls = true            # draw moving structures in whole pieces (needs the plugins' pack)
client_cache = false          # experimental Bedrock chunk blob cache (untested on real devices)
public_address = ""           # comma-separated public IPs for ICE candidates; empty = auto
tls_cert = ""                 # PEM cert chain for HTTPS NetherNet signaling
tls_key = ""                  # matching private key

[combat]                  # unified combat rules for both editions (docs/combat.md)
rules = "java"            # java | bedrock (individual rules can also be overridden)
entity_reach_buffer = 3.0 # extra reach tolerance for latency (blocks)
block_reach_buffer = 1.0
bedrock_cooldown_indicator = "actionbar" # fallback when pack is declined: actionbar | title | off
bedrock_offhand = "bedrock"  # "java": Bedrock players hold anything in the off hand

[anticheat]               # physics-based anti-cheat (docs/anti-cheat.md)
enabled = true
movement = "correct"      # correct | watch | off
combat = "correct"
blocks = "correct"
bedrock = "watch"         # max action on Bedrock players: watch | correct | off
tolerance = 1.0           # higher = more lenient
tell_operators = true
kick_after = 0            # kick after N corrections per minute; 0 = never

[looks]                   # cross-edition UI/combat resource packs
style = "rules"           # rules | java | bedrock | off
require_pack = true
attack_indicator = "auto" # Bedrock placement under Java rules: auto | crosshair | hotbar

[rcon]
enabled = false
bind = "0.0.0.0:25575"
password = ""             # required to enable RCON; tightens file permissions on flint.toml

[proxy]                   # behind Velocity or WaterdogPE (docs/proxies.md)
velocity_secret = ""      # text of Velocity's forwarding.secret; Java players then join only through it
waterdog_addresses = ""   # where WaterdogPE connects from; Bedrock players then join only from there
java_pack_address = ""    # where games behind Velocity download this server's packs ("host:port")

[link]                    # an experiment: doors on other machines (docs/elastic-scaling.md)
bind = ""                 # where they reach this server; empty: none
secret = ""               # the same text at both ends
machines = false          # other machines may run a part of this world (flint --join)
stands_in = false         # with --join: keep a copy of the world, and go on with it if the first machine dies

[replays]                 # /replay and /watch (docs/replays.md)
folder = "replays"
chunks = 8                # capture radius around recorded players
automatic = false         # auto-record hourly files while anyone is online
keep_days = 7             # 0 = keep forever
max_size_mb = 10240       # 0 = unlimited

[plugins]                 # WebAssembly plugins (plugin-sdk/README.md)
enabled = true
folder = "plugins"
max_memory_mb = 64        # per plugin
timeout_ms = 1000         # max time per event handler
restarts = 3              # auto-restarts per 10 minutes after crash/timeout; 0 = disable
job_threads = 0           # async plugin job pool; 0 = half of CPU cores
job_seconds = 60          # max duration for background jobs
require_pack = false
java_pack_url = ""        # custom URL for plugin pack; empty = served on Java port
database_max_mb = 256     # SQLite limit per plugin
watch = false             # auto-reload plugins on file change (for development)
downloads = "console"     # who can run /plugins get: console | operators | nobody

[plugins.network]         # outbound host allowlist per plugin id (none by default)
# webhooks = ["discord.com", "api.example.org:8443"]

[plugins.web]             # HTTP bind address per plugin id (disabled by default)
# maps = "0.0.0.0:8123"

[tuning]                  # device-aware & adaptive tuning
enabled = true            # false: everybody is always sent everything
adaptive = true           # adjust detail dynamically to each player's connection
low_view_distance = 0     # optional cap for low-RAM devices (<2 GB); 0 = none
mid_view_distance = 0     # optional cap for mid-range devices; 0 = none
min_view_distance = 4     # floor for adaptive scaling

[far_terrain]             # lightweight surface chunks beyond real view distance
enabled = true
real_distance = "auto"    # loaded, ticking, full-depth chunks; "auto" = simulation_distance, at least 10
view_distance = "auto"    # max total view distance including surface chunks; "auto" = the number in the
                          # view_distance above, or if that is "auto" too, up to 96

[idle_terrain]            # background chunk pre-generation around spawn
enabled = false
radius = 1000             # blocks from spawn (~150 MB on disk at 1000)
cpu_percent = 20          # max percentage of one core

[upgrade]                 # zero-downtime live updates (docs/live-updates.md)
watch = false             # auto-upgrade when binary on disk changes
binary = ""               # path to replacement binary; empty = current executable
bedrock_rejoin = true     # transfer Bedrock clients automatically if registries change

[log]                     # optional (defaults shown; not written to default flint.toml)
enabled = true
max_mb = 100

[backup]                  # live incremental backups (docs/backups.md)
every_minutes = 0         # 0 = manual only
keep_last = 24
keep_days = 7
keep_weeks = 4
folder = "backups"

[history]                 # block/container history & rollbacks (docs/rollbacks.md)
enabled = false
keep_days = 30            # 0 = keep forever
folder = "history"

[live_stats]              # /stats: live server figures in the sidebar
who = "operators"         # who may see them: operators | everyone | nobody
on_join = false           # show them to everyone who may see them as soon as they join

[skins]                   # cross-edition skins (docs/skins.md)
java_to_bedrock = true
bedrock_to_java = true
mineskin_key = ""         # MineSkin API key for signing Bedrock skins
geyser_lookup = true      # fallback lookup against api.geysermc.org
offline_lookup = false    # lookup Java skins by username when online_mode = false
cache = "cache/skins"
```

### Live Server Stats (`/stats`) <a id="live-stats"></a>

`/stats` puts the server's own figures in the sidebar of whoever types it, on Java and Bedrock, and takes them off again. They are updated once a second:

| Line | What it says |
| --- | --- |
| TPS | Ticks per second, counted by the clock over the last 10 seconds (not worked out from how long ticks take) |
| Tick time | How long a tick took on average over the last 10 seconds, and how long it may take |
| Slowest tick | The longest of the last 1,200 ticks (a minute) |
| CPU | Cores kept busy by the whole Flint process over the last 10 seconds, and how many it may use |
| Memory | Memory the whole process has in use, as the operating system counts it |
| Players, Entities, Chunks | Of all dimensions together; chunks are those loaded in full |

Only operators (level 2) may use it at first. To let everybody on a public server see for themselves, set `who = "everyone"` under `[live_stats]`, and `on_join = true` to have the figures on their screen right away. Typed on the console, `stats` prints them once. If a plugin has a `/stats` of its own, Flint's is called `/livestats`. Code: `src/game/sim/live_stats.rs`.

### Command-Line Options <a id="options-at-the-start"></a>

Run `flint --help` for the full list. In addition to Flint's own subcommands (`--version`, `--check-plugins`, `--measure`, `--backups`, `--backup`, `--restore`, `--import`, `--export-bedrock`, `--door`, `--new-plugin`, `--test-plugin`), Flint parses every standard vanilla server flag (`src/start.rs`) with single/double dashes, `=` or space separators, and unambiguous prefixes so existing start scripts and hosting panels work unchanged:

- `--port`, `--world`, `--universe` — override `flint.toml` for the current run.
- `--forceUpgrade` — upgrade every chunk of an older world across all cores before startup; `--eraseCache` also clears cached heightmaps and lighting; `--recreateRegionFiles` rewrites region files cleanly without fragmentation using `region_file_compression` (`src/world/optimize.rs`).
- `--bonusChest`, `--demo`, `--safeMode`, `--initSettings` (writes `flint.toml` and exits), `--pidFile`, `--nogui`. (`--serverId` and `--jfrProfile` are accepted with an informational notice.)

### Hardware Auto-Tuning <a id="fitting-the-machine"></a>

On first startup on a host, Flint inspects available CPU cores and memory (respecting container cgroup limits) and runs a 1–2 second single-core vs. multi-core chunk-generation benchmark in a subprocess. It uses the measured throughput — rather than trusting nominal vCPU counts on throttled cloud hosts — to fill in open (`"auto"` / `0`) settings:

| Setting | Default trigger | Auto-tuned value |
| --- | --- | --- |
| `view_distance` | `"auto"` | Up to 36; lowered (never below 10) if a player's initial view would take >30 s to generate or if 8 spread-out players wouldn't fit in RAM |
| `[far_terrain] view_distance` | `"auto"`, with the main one `"auto"` too | Up to 96; lowered (never below 10) if a player's whole view would take >60 s to generate or if 8 spread-out players wouldn't fit in RAM |
| `generation_threads` | `0` | Effective cores minus 1 |
| `tick_threads` | `0` | Effective cores (max 12) |
| `worker_threads` | `0` | Effective cores (min 2) |

Results are cached in `cache/machine.toml` and automatically re-measured if CPU/RAM changes. Run `flint --measure` to benchmark again, or set `fit_to_machine = false` to disable. Explicit values in `flint.toml` are never overwritten.

### Device-Aware & Adaptive Tuning <a id="device-aware-tuning"></a>

Flint tailors view distance, chunk pacing, far-mob update frequency, particle density, and compression per connection (`src/net/tune.rs`). Simulation rules and tick behavior never change — only outbound network detail.

1. **Device classification:** Bedrock clients report OS, model, and memory tier at login (`low`: <2 GB RAM / Fire / Gear VR; `mid`: <4 GB / phones & Switch without tier info; `high`: ≥4 GB / PC / Xbox / PlayStation; all Java clients count as `high`). By default every client gets its own requested render distance up to `view_distance`, unless you set `low_view_distance` or `mid_view_distance`.
2. **Adaptive throttling:** Every 2 seconds, Flint checks RTT (Java keep-alive; Bedrock `NetworkStackLatency`) and chunk acknowledgement/drain rate. It also watches how much data is stuck before the line, since answers over a line that is full come too late to go by. After 4 seconds of sustained congestion, detail steps down; after 30 stable seconds, it steps back up (with exponential backoff if the higher step fails):

| Step | View distance | Distant mob updates | Particles |
| --- | --- | --- | --- |
| 0 | 100 % | Full rate | 100 % |
| 1 | 80 % (100 % if latency-only) | >32 blocks: every 6 ticks | 50 % |
| 2 | 60 % | >24 blocks: every 9 ticks | 25 % |
| 3 | 45 % | >16 blocks: every 12 ticks | 10 % |

3. **Line or game:** A game that draws slowly (shaders, thousands of lit TNT) answers late as well, over the best of connections. Flint therefore also asks the transport itself (SCTP and RakNet acknowledgements, Linux's `TCP_INFO`) how long the line takes and whether data is stuck before it. If the line has been good for 12 seconds and only the game is slow, mobs, TNT and plugins' blocks keep their full rate; only particles and, from the second step on, view distance (80 %, then 60 %) go down.
4. **More on good lines:** Bedrock players whose line has been quick and empty for 6 seconds are told of mobs within 22 blocks in every tick instead of every third, as Mojang's Bedrock server does. It goes only into room that nothing else needs: it pauses while data waits, and a line that falls behind has to be good for twice as long before it comes back. Java players get vanilla's rate.

Held-back mob movements are merged rather than dropped, so positions stay exact, and the client is told how long to take for them, so mobs glide instead of stopping between updates. Localhost/LAN connections drop to compression level 1 to save CPU, while congested remote links bump compression up by 2 levels.

**Switching it off:** with `enabled = false` under `[tuning]`, every player is always sent everything at the full rate, whatever their device and connection: full view distance, every mob movement, all particles, and the extra updates of point 4 from the start. On a line that can't carry it, updates pile up: that player sees everything later and later, and may be disconnected. With only `adaptive = false`, connections don't count either, but weak devices (`low`) still get less. Either way, land is still sent in pieces, so that it doesn't hold up everything else, and blocks plugins show that changed several times meanwhile are told once, as they look now. Changes take effect after a restart or a [live update](live-updates.md).

### Java Players on Bad Connections <a id="java-on-bad-connections"></a>

Linux's default sender (CUBIC) treats every lost packet as a full line and slows down, so on Wi-Fi and mobile connections land can arrive many times slower than the line allows. When packets get lost while a Java player is being sent land or a resource pack, Flint asks Linux for **BBR** on that one connection (`src/net/line.rs`): it goes by measured speed and round-trip time, like Flint's own sender for Bedrock. Once the land is there the connection goes back to the default, which is better for single small packets. Connections that lose nothing never change, nor does anything where the system default is something other than `cubic` or `reno`.

BBR must be loaded in the kernel. Linux does that by itself when Flint runs as root; as an ordinary user or in a container, load it once on the host:

```bash
sudo modprobe tcp_bbr
echo tcp_bbr | sudo tee /etc/modules-load.d/bbr.conf   # keep it after a restart
```

Flint notices within a minute, without a restart. If BBR is missing and a player's connection loses more than 1 % of its packets, the log says so once. Windows and macOS keep their own senders.

### Far Terrain <a id="far-terrain"></a>

On by default (`[far_terrain] enabled = false` turns it off). Chunks within `real_distance` (default: `simulation_distance`, at least 10) are fully loaded and ticking, while Overworld chunks out to `view_distance` (up to 96) are streamed as lightweight **surface chunks**: accurate Overworld terrain height (>99 % column match), biomes, water, trees, and surface structures, with plain stone underneath and no caves, ores, ticking, or region files. Surface chunks take ~2.5 ms to generate vs. ~10 ms for full chunks and are 50–80 % smaller on the wire. The thread that makes one also encodes its packet and compresses it, so what stays in memory is about 1.5 KB per chunk, and the packet is dropped as soon as the only player who sees the chunk has it (`src/world/far.rs`). Surface chunks nobody sees any more stay in the cache file on the disk for an hour (at most 40,000, about 60 MB), so a player who comes back from the Nether or joins again finds them there: for a view of 32 chunks that costs a third of the CPU time of making them again. The file goes when the server stops.

If you set the main `view_distance` to a number, far terrain keeps to it too, so `view_distance = 10` still means nobody is sent more than 10 chunks. The Nether, the End, and flat worlds always use real chunks out to the main `view_distance`. Mobs, items, and other players are shown only on real chunks. A `flint.toml` written before far terrain was on by default has `enabled = false` in it; change that line to turn it on.

Previously visited chunks show player-built structures from afar using only skylight-exposed blocks (`src/world/hollow.rs`). When a Bedrock player walks into `real_distance`, Flint sends block diffs (`src/world/reveal.rs`) instead of replacing the entire chunk, avoiding Bedrock's chunk-reload flash. The diffs of a section go out in one packet, as soon as the blocks can be seen, be it through the chunk beside; rock that lies deep behind other rock is told of only within 12 blocks of the player's eyes or when something lays it bare, as in whole chunks (`src/world/buried.rs`).

### Idle Chunk Pre-Generation <a id="land-made-ahead"></a>

When `[idle_terrain] enabled = true`, a single low-priority background thread pre-generates unvisited Overworld chunks outward from spawn up to `radius` blocks (`src/world/ahead.rs`), capped at `cpu_percent` of one core and yielding within milliseconds whenever players need terrain or tick time exceeds 25 % of budget. Chunks write directly to region files (keeping RAM flat at ~75 MB) and are tagged `flint:unseen` (ignored by vanilla) until a player visits them so map plugins don't reveal unexplored terrain. Stops automatically if free disk space drops below 2 GB.

### Console Split-Screen <a id="split-screen"></a>

Consoles run 2–4 split-screen players over a single Bedrock connection (`src/bedrock/conn/split.rs`). Extra players authenticate with `SubClientLogin`, and every subsequent packet encodes target/source sub-client IDs in bits 10–13 of the packet header. Flint gives each sub-client full independent player state (inventory, chunks, events) while multiplexing batches over the primary connection. In online mode, sub-clients must present a Microsoft-signed `PrimaryPlayFabId` bound to the primary player; local guests ("Name(2)") retain persistent per-guest saves.

## Verification & Parity Testing <a id="how-it-was-checked"></a>

Flint relies heavily on differential testing against Mojang's official servers rather than unit tests alone. What came out, in numbers, is on the [vanilla parity](vanilla-parity.md) page. The tools:

- **Java protocol & chunk parity:** Unit tests compare flat chunks byte-for-byte against vanilla 26.4.1 (`src/test_data`). [`tools/validator`](../tools/validator) decodes recorded Flint packet streams using vanilla 26.4.1's own codecs with zero leftover bytes, and [`tools/chunk_compare.py`](../tools/chunk_compare.py) diffs chunk packets field-by-field against vanilla (0 mismatches across 4.8M block states, biomes, heightmaps, lighting, and block entities).
- **World round-trips & datafix:** Automated tests open Flint-edited worlds in vanilla 26.4.1 (and Paper) and back again with zero chunk errors, and verify 1.18+ world upgrades across 20,000+ records and nine historical server versions (`tools/parity/old_worlds.py`).
- **Gameplay parity (`tools/parity/`, `tools/*_bot.py`):** Headless Java bots and differential harnesses run identical redstone, mob AI, villager, raid, fluid, combat, container, workstation, command, and data-pack scenarios against both Flint and vanilla 26.4.1 and assert matching outcomes. Older Java clients (1.20–26.4) are tested with both historical packet decoders and automated real clients (`tools/java_client/`).
- **Bedrock parity (`tools/bedrock_diff/`, `tools/nethernet_bot/`, `tools/bedrock_tests/`):** Plays scripted sessions side-by-side against Mojang's Bedrock Dedicated Server 1.26.71 and Flint, decoding every packet strictly and diffing every field in CI (known intentional differences are tracked in [`expected_diffs.txt`](../tools/bedrock_diff/expected_diffs.txt)).
- **Resilience & operational tests:** Crash/power-loss/full-disk fuzzing (`tools/crash/`), live-upgrade and live-restore tests across Java, RakNet, NetherNet, and 3-player split-screen bots on Linux/macOS/Windows CI, simulated lossy/high-latency network benchmarks (`tools/link_bench.py`), and anti-cheat tests (`tools/anticheat_bot.py`).
- **Plugin testing:** Built-in `flint --test-plugin`, backwards-compatibility tests against every WIT API version since 0.51, and automated packet validation. Most plugin additions have been verified in the real Java client, though not yet on a real Bedrock device.
- **Real clients tested:** Official Java 26.4.1 (including survival with a real account and `online_mode = true`), Bedrock 1.26.71 on iPhone and Xbox (including online mode, LAN discovery, and split-screen), and internet connections through a router on both editions. Bedrock on Windows/Android and PlayStation/Switch have not been tested yet.

## Repository Layout

```text
src/
  main.rs, config.rs, config/, start.rs, logger.rs, logfile.rs, files.rs, rcon.rs, query.rs
  watchdog.rs, wall.rs
  terminal/          interactive console editor, Tab completion, command history
  command/           vanilla command tree, Brigadier parser, selectors, SNBT
  text.rs            text components and vanilla English translations
  textfilter/        chat text filtering
  nbt.rs             NBT reader/writer (disk and network)
  game/              core simulation (sim/, mob/, wire/, place/, menu/, dialog/, loot/, ...)
  world/             chunks, region files, light engine, worldgen, datafix, packet encoders
  memory/            memory arena and cold-chunk compression
  net/               buffers, deflate splicing, shared zlib pool, adaptive tuning
  java/              Java TCP framing, login/config/play state machine
    older/           protocol translation for Java 1.20–26.4
  bedrock/           RakNet, NetherNet (WebRTC, signaling, LAN discovery), Bedrock play loop
  data/              generated IDs and block/item mappings
  vanilla/           vanilla server/client/Bedrock asset fetcher and cache
  plugin/            Wasmtime component runtime, sandbox, host API, adapters
  replay/            server-side recording and playback (docs/replays.md)
  backup/            live incremental backups and restores (docs/backups.md)
  history/           SQLite block/entity change log and rollbacks (docs/rollbacks.md)
  journal/           the game written down so exactly that it can be played again (docs/record-and-replay.md)
  cluster/, link/    one world on several machines, and what they say to each other (docs/elastic-scaling.md)
  upgrade/           zero-downtime process handoff and relays (docs/live-updates.md)
  management/        vanilla JSON-RPC WebSocket management server
  playtest/          headless plugin test runner (flint --test-plugin)
  skin/, looks/      cross-edition skins and UI/combat resource packs
  machine/           startup hardware benchmark
  assets/            generated binary lookup tables embedded in the binary
  test_data/         what unit tests compare with
  build.rs           takes in what is made of other languages before Flint is built
vendor/sctp-proto/   patched SCTP library for NetherNet WebRTC (see its FLINT.md)
plugin-sdk/          WIT interface (wit/flint.wit), SDKs (Rust, Java/Kotlin, JS/TS, Python,
                     Go, C#), guides (guide/), older API snapshots (older/), examples
companion/           optional Java 26.4.1 companion mod (Fabric & NeoForge)
docs/                user guides, technical docs, weekly benchmarks, stress scenes, release notes
tools/               data generators (gen_*.py), packet validator, parity harnesses,
                     flint-bench, bedrock_diff, nethernet_bot, crash fuzzers, bot suites
  benchmarks/        weekly benchmark & stress scripts (compare.py, stress.py, run_bench.py, minestom/)
```

### Regenerating Embedded Data

Static mapping tables in `src/assets/` and `src/data/` can be regenerated from vanilla reports and upstream mappings using scripts in `tools/` (paths configurable via environment variables):

- `tools/gen_assets.py` — `src/assets/` and `src/data/generated.rs` (uses `VANILLA_REPORTS`, `JAVA_CAPTURE` from `tools/java_capture.py`, `MINECRAFT_DATA` + `tools/bedrock_states.py`, and `DRAGONFLY`).
- `tools/gen_items.py` — `src/data/items_gen.rs` and item tags (`VANILLA_REPORTS`, `VANILLA_DATA`, `VANILLA_LANG`, `GEYSER_MAPPINGS`, `DRAGONFLY`).
- `tools/gen_interact.py` — `src/data/interact_gen.rs` (composter, flower pots, music discs).
- `tools/gen_voxel_shapes.py` — `src/assets/bedrock_voxel_shapes.bin` (from Dragonfly's `voxel_shapes.nbt`).
- `tools/gen_bedrock_creative.py` & `tools/gen_bedrock_item_blocks.py` — Bedrock creative inventory and block-item state IDs from `bedrock_diff` captures of Mojang's Bedrock Dedicated Server.
- `tools/gen_item_looks.py` — `src/assets/item_looks.txt` from the vanilla client jar.
- Bedrock block and biome definitions via [`tools/nethernet_bot`](../tools/nethernet_bot) against an offline Bedrock Dedicated Server:

```sh
DUMP=bds.txt ./nethernet_bot join http://127.0.0.1:19132 3
./nethernet_bot blocks bds.txt src/assets/bedrock_block_definitions.bin
./nethernet_bot payload bds.txt 122 src/assets/bedrock_biome_definitions.bin
```

## Credits & Licensing

- **Protocol references:** [gophertunnel](https://github.com/Sandertv/gophertunnel) (MIT) for Bedrock, vanilla 26.4.1 classes for Java, and [dragonfly](https://github.com/df-mc/dragonfly) (MIT) for Bedrock server-side inventory and death flow. Pumpkin was consulted as documentation only; no code was copied.
- **Mapping data:** [PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data) (MIT), [GeyserMC/mappings](https://github.com/GeyserMC/mappings) (MIT), [dragonfly](https://github.com/df-mc/dragonfly) (MIT), and Mojang's official data generator.
- **License:** Flint is licensed under GNU AGPL v3 (with an additional permission for plugins; see [LICENSING.md](LICENSING.md)). Players can run `/source` in-game to view the server's source URL. Third-party notices are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) (release archives include full Rust crate licenses generated by `.github/scripts/library_licenses.py`).
- Minecraft is a trademark of Mojang Studios. Flint is not affiliated with Mojang or Microsoft.
