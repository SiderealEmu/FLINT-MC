<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/flint-logo-animated-dark.svg">
    <img alt="Flint" src="docs/logo/flint-logo-animated.svg" height="144">
  </picture>
</h1>

<h3 align="center">The fastest Minecraft server for Java and Bedrock</h3>

Built from scratch in Rust, Flint lets Java and Bedrock players join the same world natively — with vanilla-accurate gameplay, console split-screen, and cross-edition plugins.

Website: **[flintmc.app](https://flintmc.app)**

> [!WARNING]
> **Flint is an early public beta under heavy development.** Expect bugs and occasional differences from vanilla. Back up any world you care about before opening it with Flint. See the [0.10 release notes](docs/releases/0.10-notes.md#known-gaps) for known gaps and the [to-do list](docs/TODO.md) for remaining work.

Flint compiles to a single native binary (under 100 MB) for Windows, macOS, and Linux — no JVM required. Java Edition and Bedrock Edition clients connect directly to the same world without Geyser, Floodgate, or any proxy layer.

**Supported clients:** Java Edition **1.20 – 26.4.1** and Bedrock Edition **1.26.71** (unmodified clients, nothing to install).

## Try it on our public server

Anyone can join **Flint Public Testing** with an unmodified game. Java and Bedrock players share one creative world, and live server speed figures show on your screen when you join.

| Your game | Address | Port |
| --- | --- | --- |
| **Java Edition** 1.20 – 26.4.1 | `play.flintmc.app` | `25565` (the default) |
| **Bedrock Edition** 1.26.71, on a phone or PC | `play.flintmc.app` | `19132` |

Up to 100 players, PvP off. This is a test server on a development build, so it can be newer than the latest release.

## Why Flint?

### For players

- **Native cross-play:** Java and Bedrock players share one world, see [each other's skins](docs/skins.md), chat, build, and fight under a [single unified combat ruleset](docs/combat.md) (Java or Bedrock rules, configured by the server).
- **No mods or add-ons to install:** Everything — including custom blocks, items, mobs, and gameplay features from plugins — is handled server-side, so Java and Bedrock players join with their normal unmodified game. Java 26.4.1 players can optionally install the [Flint companion mod](companion) for native client-side block feel, custom animations, and server shaders, though it's never required.
- **Backwards-compatible Java support:** Players on older Java versions (1.20 through 26.4.1) can join directly with no proxy or ViaVersion plugin. Newer blocks, items, and mobs map to the closest equivalent their client supports, and plugin-added content renders for them too ([details](docs/older-java.md)).
- **Console split-screen:** Up to four players can join from one console, signed in or as guests, each with their own inventory, chunks, and player state. Flint is the only custom Bedrock server we've found that documents support for both.
- **Cross-edition save linking:** Run `/link` to tie your Java and Bedrock accounts together so you keep one shared inventory, location, and progression across both editions ([how it works](docs/cross-save.md)).
- **Extended view distance (far terrain):** Beyond the chunks where the world runs, players see [far terrain](docs/technical.md#far-terrain): lightweight surface-only chunks, up to each client's maximum render distance (96 chunks on Bedrock PC, 32 on Java) with no client mods.
- **Adaptive per-player networking:** Each player gets their requested render distance, faster joins, and automatic detail scaling if their connection or device starts falling behind ([details](docs/technical.md#device-aware-tuning)).

### For server owners

- **Fast and lightweight:** Starts in a fraction of a second and uses far less CPU and RAM than JVM-based servers.<!-- benchmark-claim:start --> It is the fastest full Minecraft server [we've tested](#how-it-compares), ahead of vanilla, Fabric with mods for speed, Paper, Purpur, Canvas and Pumpkin.<!-- benchmark-claim:end -->
- **No client modpacks to maintain:** Because plugins and resource packs run entirely on the server, you can add, update, or remove features without asking players to install mods, update modpacks, or keep their clients in sync.
- **Built-in anti-X-ray & smaller chunks:** Completely buried blocks are masked as plain stone before chunk packets go out, cutting chunk bandwidth by ~33 % on Java and ~40 % on Bedrock while blocking X-ray resource packs and mods ([details](docs/technical.md#why-it-is-cheap)).
- **Idle chunk pre-generation:** Optionally pre-generate chunks around spawn in the background when the server is quiet, pausing automatically whenever players need the CPU ([details](docs/technical.md#land-made-ahead)).
- **Deterministic multi-core ticking:** Mob AI, redstone, fluids, all three dimensions, and distant areas within the same world tick across multiple CPU cores while producing the exact same result as single-threaded vanilla. On a 6-core / 12-thread desktop (Ryzen 5 5500), a tick with 100 spread-out scripted players dropped from 84 ms on 1 thread to 44 ms on 4 threads and 33 ms on 12 (staying well under the 50 ms budget for 20 TPS) ([architecture](docs/multicore-ticking.md), [benchmarks](docs/multicore-ticking.md#how-far-it-goes-with-more-cores)).
- **Vanilla world & script compatibility:** Open existing vanilla Java worlds (1.18+) and take them back to vanilla 26.4.1 anytime. [Bedrock worlds](docs/getting-started.md#bring-a-bedrock-world) (`.mcworld` files or a Bedrock Dedicated Server's folder) are turned into one, and `--export-bedrock` [takes your world to Bedrock](docs/getting-started.md#take-your-world-to-bedrock); the original is left as it is. Older worlds are upgraded using vanilla's datafix rules. Drop Flint into an existing vanilla, Paper, or Spigot directory and it [imports `server.properties`](docs/getting-started.md#move-here-from-another-server), accepts standard vanilla CLI flags (`--nogui`, `--port`, `--world`), and supports RCON and Query.
- **Crash-safe persistence:** Atomic writes and copy-on-write region updates protect worlds against crashes, power loss, and full disks — verified by fuzz-killing the server at random points during saves.
- **Zero-downtime live updates:** Replace the Flint binary and run `upgrade` (or enable automatic file watching) to hand active Java and Bedrock connections over to the new process without disconnecting players ([details](docs/live-updates.md)).
- **Live incremental backups:** Run `/backup now` while players stay online, schedule automatic backups in `flint.toml`, and run `/backup restore` to roll the whole world back without kicking anyone ([details](docs/backups.md)).
- **Block history & rollbacks:** Enable `[history]` in `flint.toml` to log block, container, and entity changes. Inspect blocks with `/history inspect` and revert a single player's griefing with `/rollback player Steve 2h` without touching anyone else's builds ([details](docs/rollbacks.md)).
- **Built-in replays & live spectating:** Record sessions on the server with `/replay` and watch them back in-game on either edition, or spectate a player's live perspective with `/watch` ([details](docs/replays.md)).
- **Physics-based anti-cheat:** Validates movement, combat reach, and block digging against vanilla game physics and silently corrects impossible actions without bothering legitimate players. Enabled in enforce mode for Java and log-only mode for Bedrock for now ([details](docs/anti-cheat.md)).

## Plugins

Drop a `.wasm` plugin into `plugins/` and it works for both Java and Bedrock players with nothing to install client-side.

> **Compatibility note:** Flint uses its own WebAssembly plugin API. Bukkit/Spigot/Paper plugins (`.jar`), Fabric/Forge mods, and Bedrock add-ons do not run on Flint.

- **Broad server-side capabilities:** Add custom items, blocks, furniture, mobs, dimensions, commands, menus, custom HUDs/screens, player animations, custom shaders/looks, and moving structures like ships and elevators.
- **Stable backwards compatibility:** Plugins compiled against any API version since [0.51](plugin-sdk/README.md#versions-of-the-api) continue running on newer Flint releases without recompiling. Run `flint --check-plugins` before upgrading to verify plugin and data pack compatibility.
- **Cross-edition resource & data packs:** Drop a Java resource pack `.zip` (or a combined resource + data pack `.zip`) into `plugins/` and Flint automatically translates most assets for Bedrock clients as well ([supported features](plugin-sdk/guide/packs.md)).
- **Easy management & hot-reloading:** Flint resolves plugin dependencies automatically, hot-reloads modified plugins without restarting unaffected ones (`/plugins reload changed`), and includes an in-game `/plugins menu` for browsing, installing, configuring, and updating plugins (works cleanly on phones and controllers too).
- **Sandboxed by default:** Every plugin runs in an isolated WebAssembly sandbox with configurable memory/timeout limits and fine-grained permission controls (`/plugins forbid`), so a buggy plugin can't crash the server or touch host files.

The [official plugins repository](https://github.com/SiderealEmu/FLINT-MC-PLUGINS) includes a Create mod port, flying ships, maps, waystones, skills, custom biomes and bosses, and server administration tools.

Write plugins in **Rust, Java, Kotlin, C#, JavaScript, TypeScript, Python, or Go** using `flint --new-plugin` and the [Plugin SDK](plugin-sdk). For small tweaks, drop a single `.js` or `.ts` file straight into `plugins/` — Flint [runs scripts directly](plugin-sdk/js/README.md#scripts) with no build step.

Java 26.4.1 players can optionally install the [Flint companion mod](companion) (a single `.jar` for both Fabric and NeoForge). It gives custom plugin blocks native client-side mining speed, hitboxes, and sounds, plays custom player animations, supports first-person body rendering and loading-screen-free Nether transitions, and renders server-defined shaders/lighting via Iris and Sodium.

## How it compares

<!-- benchmark:start (written by tools/benchmarks/compare.py) -->
**Flint is the fastest full Minecraft server we've tested.** In our benchmark for 26.4.1, on a
desktop computer and a virtual machine in the cloud, it had the shortest ticks and used the least
CPU and memory of all servers that did the whole work. The others were vanilla, Fabric with mods for
speed, Paper, Purpur, Canvas and Pumpkin.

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

The players are bots on a normal world; 100 % CPU is one core fully busy. No feature of vanilla is
known to be missing from Flint, but small differences remain. The [benchmark page](docs/benchmarks.md)
is updated every week and has more numbers, how they are measured, and which servers are missing.
<!-- benchmark:end -->

## Current status

**All core vanilla Java server features are implemented:** terrain and structure generation, the Nether and the End, every mob, redstone, villagers and raids, enchanting and brewing, advancements, data packs (all 1,148 Modrinth data packs for 26.4.1 load cleanly), and every vanilla command.

Parity is tested continuously by running identical scenarios against both Flint and Mojang's official servers ([how close Flint is, in numbers](docs/vanilla-parity.md)), though subtle edge-case differences still turn up and get fixed as we find them. On Bedrock, a few Java-only visuals (such as some display entities and Java-exclusive particles) are approximated or unavailable due to client limitations ([full edition comparison](docs/java-and-bedrock.md)).

**Real-client testing so far:** Java Edition (survival with a real account and online mode), Bedrock on iPhone and Xbox (including split-screen), and internet connections through a router have all been tested. Bedrock on Windows and Android, PlayStation, Nintendo Switch, and long sessions with groups of real players have not been thoroughly tested yet — most testing is still automated, so expect occasional surprises, especially on Bedrock. If you hit a bug, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues).

## Getting started

If you've never hosted a Minecraft server before, the [setup guide](docs/getting-started.md) walks through everything step by step. The short version:

1. **Download Flint** from the [latest release](https://github.com/SiderealEmu/FLINT-MC/releases/latest) for Windows (`x86_64`), Linux (`x86_64` or `arm64`), or macOS (Apple silicon). Prebuilt binaries are not currently provided for Intel Macs or Windows ARM, and downloads are unsigned so your OS may show a security prompt on first run. On Linux and macOS, run `chmod +x` on the binary.
   - Want the newest passing commit on `main`? Grab the [development build](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build).
   - Building from source: `cargo build --release` (requires Rust 1.97 or newer).
2. **Start the server.** On first launch, Flint generates a commented `flint.toml`, downloads Mojang's official server jar once (~65 MB) to extract vanilla assets/data, and runs a quick 1–2 second hardware benchmark to pick sensible thread counts and view distance ([details](docs/technical.md#fitting-the-machine)). Run `flint --help` to see CLI flags (`--check-plugins`, `--backups`, `--new-plugin`, and standard vanilla flags).
3. **Connect:**
   - **Java Edition:** connect to `your-server-address` (port `25565`).
   - **Bedrock Edition:** add a server using `your-server-address` and port `19132`.
   - **Consoles:** Flint appears automatically under LAN games on your local network. For joining over the internet, see [Joining from a console](docs/consoles.md).

On a LAN, Flint advertises itself automatically to both editions. For internet access, forward port `25565` (TCP) for Java and port `19132` (**both UDP and TCP**, since Bedrock 1.26.60+ uses NetherNet HTTP signaling over TCP and WebRTC over UDP) for Bedrock.

The server console supports all vanilla commands (`op <name>`, `list`, `stop`, etc.) with Tab completion and command history. Configuration lives in `flint.toml` — see the [configuration reference](docs/technical.md#configuration-flinttoml) for all options.

## Future additions

Planned major features, roughly in order:

- **Elastic multi-machine scaling:** Distribute a single world across multiple machines while keeping players visible to each other across machine borders. Completely optional — single-machine setups stay zero-overhead. A first part [can be tried](docs/elastic-scaling.md) as an experiment: places far apart run on machines of their own, without plugins.
- **Automatic TPS-target scaling:** Set a target tick rate and let Flint dynamically adjust server parameters to hold it under heavy load.

## Documentation

- [Technical details](docs/technical.md) — architecture, performance optimizations, configuration reference, testing, and repo layout.
- [Benchmarks](docs/benchmarks.md) & [stress scenes](docs/stress.md) — weekly automated comparisons against vanilla, Fabric, Paper, Purpur, Canvas, and Pumpkin.
- [Multi-core ticking](docs/multicore-ticking.md) — how Flint parallelizes ticks deterministically without breaking vanilla behavior.
- [Vanilla parity](docs/vanilla-parity.md) — everything compared with Mojang's servers: worlds, redstone and contraptions, mobs, loot, commands, with the results and the known differences.
- [0.10 release notes](docs/releases/0.10-notes.md) & [to-do list](docs/TODO.md) — known gaps and remaining work.
- **Guides:** [Getting started](docs/getting-started.md), [Java vs. Bedrock differences](docs/java-and-bedrock.md), [Older Java versions](docs/older-java.md), [Skins](docs/skins.md), [Cross-save (`/link`)](docs/cross-save.md), [Combat & reach](docs/combat.md), [Anti-cheat](docs/anti-cheat.md), [Replays & spectating](docs/replays.md), [Joining from consoles](docs/consoles.md), [Behind Velocity or WaterdogPE](docs/proxies.md), [Live updates](docs/live-updates.md), [Backups](docs/backups.md), [History & rollbacks](docs/rollbacks.md), [Record & replay a game](docs/record-and-replay.md), [Plugin SDK](plugin-sdk/README.md), and the [optional Java companion mod](companion/README.md).

## License

Flint is open source under the [GNU AGPL v3](LICENSE). You can run it freely for any purpose; if you modify Flint and host a server for others, you must offer them your modified source code.

**Plugins can use any license.** The [Plugin SDK](plugin-sdk) and [companion mod](companion) are dual-licensed under MIT or Apache 2.0, and Flint includes an AGPL Section 7 additional permission clarifying that plugins are not bound by Flint's AGPL license. See [LICENSING.md](docs/LICENSING.md) for details and [CONTRIBUTING.md](CONTRIBUTING.md) for contributor terms.

Flint does not redistribute Mojang's game files; it extracts vanilla data from Mojang's official server jar on first startup, and Minecraft's data remains subject to Mojang's terms.

Minecraft is a trademark of Mojang Studios. Flint is not affiliated with Mojang or Microsoft.
