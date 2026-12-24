<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/flint-logo-dark.svg">
    <img alt="Flint" src="docs/logo/flint-logo.svg" height="128">
  </picture>
</h1>

**A fast, lightweight Minecraft server where Java and Bedrock players play together, with
true-to-vanilla gameplay, console split screen and plugins that work on both editions.**

Website: **[flintmc.app](https://flintmc.app)**

> [!WARNING]
> **Flint is in early, heavy development, and there are still lots of issues.** Expect bugs
> and missing features, and keep a backup of any world you open with it. The
> [to-do list](TODO.md) shows what's left.

Flint is a Minecraft server built from scratch in Rust. It is made to use as little CPU,
memory and bandwidth as possible. Java Edition and Bedrock Edition players join the same
world directly, with no proxy and no plugins needed.

It runs on Windows, macOS and Linux as a single file (45 to 65 MB). You don't need to install
Java.

Supports **Java Edition 26.4.1** and **Bedrock Edition 1.26.71**. Java players on 1.20 to 26.4
can join too, with nothing to install ([how](docs/older-java.md)).

## Why Flint?

- **Light and fast.** Flint needs a fraction of the memory and CPU that vanilla and Paper use
  for the same players, and it starts in under a second.
- **One world for everyone.** Java and Bedrock players see each other, chat, build and fight
  together. They see [each other's skins](docs/skins.md) and fight by
  [the same rules](docs/combat.md), Java's or Bedrock's, your choice.
- **One save on both editions.** Link your Java and Bedrock accounts with `/link` and keep the
  same inventory, place and progress on both ([how](docs/cross-save.md)).
- **Consoles welcome.** Up to four players can share one console in split screen, each as a
  full player.
- **Your worlds just work.** Bring a vanilla world (1.18 or later) and take it back to vanilla
  26.4.1 any time. Older worlds are upgraded the way vanilla does it.
- **Fits each player's device.** Everyone gets the render distance their own game asks for, and
  lighter updates while their connection is struggling.
- **See really far.** Turn on [far terrain](docs/technical.md#far-terrain) and players see
  distant land without the server having to run it, as far as their own game can show (96
  chunks on Bedrock for PC, 32 on Java), with no mods.
- **Update without kicking anyone.** Put the new Flint in place and type `upgrade`. Players stay
  connected ([how](docs/live-updates.md)).
- **Instant backups.** `/backup now` while everyone plays on, and `/backup restore` takes the
  world back with nobody disconnected ([how](docs/backups.md)).
- **Undo a griefer.** Flint can keep a history of who changed what. `/rollback player Steve 2h`
  takes back what one player did and leaves everyone else's work alone
  ([how](docs/rollbacks.md)).
- **Built-in anti-cheat.** Flint knows how the game moves players, so flying, speeding and hitting
  through walls are undone, and players who play fair don't notice it. For Bedrock players it only
  writes to the log for now ([how](docs/anti-cheat.md)).

## Plugins

Drop a plugin into the `plugins` folder and it works for Java and Bedrock players alike, with
nothing to install on their side.

- **They can do a lot:** new items, blocks, mobs, worlds and commands, menus, moving
  structures such as ships and lifts, and much more.
- **They're easy to run:** Flint works out the load order, tells you when something doesn't
  fit, and can install and update plugins from inside the game.
- **They're safe to try:** each one runs in a sandbox, so a broken plugin can't take the server
  down.

The [official plugins](https://github.com/SiderealEmu/FLINT-MC-PLUGINS) include a port of the
Create mod, flying ships, maps, waystones, skills, new biomes and bosses, and server management.
To make your own in Rust, JavaScript, TypeScript or Python, start with the
[plugin SDK](plugin-sdk).

Java players who like can add the optional [companion mod](companion), which makes plugin
blocks feel like real ones and can show a server's own lighting and shadows.

## How it compares

<!-- benchmark:start (written by bench/compare.py) -->
| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Starting up with a new world | **0.02 s** | 9.5 s | 12.0 s | 0.04 s |
| Until the first player is in the new world | **0.30 s** | 11.7 s | 15.4 s | 0.76 s |
| Memory with nobody online | **57 MB** | 1,095 MB | 1,414 MB | 82 MB |
| CPU with 100 players | **24 %** | 335 % | 323 % | 166 % |
| Memory with 100 players | **137 MB** | 1,728 MB | 1,726 MB | 540 MB |
| Time per game tick with 100 players | **5.5 ms** | 56.5 ms | 43.9 ms | 27.1 ms |
| CPU with 10 players flying over new land | **123 %** | 293 % | 206 % | 168 % |

Measured on December 24, 2026 with bots on a normal world; 100 % CPU is one
core fully busy. Flint does not do everything vanilla does yet. The [benchmark page](docs/benchmarks.md)
is updated every week and has more numbers and how they are measured.
<!-- benchmark:end -->

## Where it's at

**The goal right now is vanilla parity:** everything vanilla Minecraft does, on both editions.

Most of it is in: vanilla's world generation and structures, the Nether and the End, every
mob, redstone, villagers and raids, enchanting and brewing, advancements, data packs and every
vanilla command. We check it by playing the same thing on Flint and on Mojang's own servers and
comparing the results.

Most of that testing is done by scripted players, so expect surprises in the real games,
above all on Bedrock. If you find one, please
[open an issue](https://github.com/SiderealEmu/FLINT-MC/issues). The [to-do list](TODO.md)
shows what's left.

## Getting started

New to running a server? The [setup guide](docs/getting-started.md) goes through every step, from the
download to backups and plugins. In short:

1. **Download** the [development build](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build)
   for Windows, Linux or a Mac with Apple silicon. It is the newest version that passed every
   check. On Linux and macOS, make the file runnable with `chmod +x`. You can also build Flint
   yourself with `cargo build --release` (Rust 1.97 or newer).
2. **Run it.** The first start creates a `flint.toml` settings file and downloads Minecraft's
   official server files from Mojang once (about 61 MB). It also measures your machine for a second
   or two and [chooses settings that fit it](docs/technical.md#fitting-the-machine).
3. **Join:**
   - **Java:** connect to `your-server-address` (port 25565).
   - **Bedrock:** add a server with `your-server-address` and port 19132.
   - **Consoles** can't add a server by address, but there are
     [ways to join from anywhere](docs/consoles.md).

On your own network, Flint shows up in both editions' lists by itself. To let Bedrock players
join from the internet, forward port 19132 for both UDP and TCP; for Java players, forward
port 25565 (TCP).

You can type any vanilla command in the server console, like `op <name>`, `list` or `stop`.
Settings are in `flint.toml`, and [this page](docs/technical.md#configuration-flinttoml)
explains each one.

## Future additions

These come after vanilla parity, in roughly this order:

- **Multi-core ticking.** The world runs on every CPU core, with exactly the same results as
  vanilla. This one is already being built: mobs, redstone, water and lava use every core today, and the overworld,
  the Nether and the End tick side by side ([the design](docs/multicore-ticking.md)).
- **Elastic scaling.** One world shared across several machines, where everyone still sees
  everyone. It's optional: Flint will run just as well on one small machine.
- **Automatic TPS-target scaling.** Pick a tick rate, and Flint adjusts its own settings to
  hold it.

## Learn more

- [Technical details](docs/technical.md): how Flint works, everything it does, how it's tested
  and all settings.
- [Benchmarks](docs/benchmarks.md): all the numbers, measured again every week, and the
  [stress scenes](docs/stress.md): big redstone machines, blasts, floods and crowds of mobs.
- [To-do list](TODO.md): what's done and what's left.
- Guides: [setting up a server](docs/getting-started.md), [skins](docs/skins.md), [cross-save](docs/cross-save.md), [combat](docs/combat.md),
  [anti-cheat](docs/anti-cheat.md), [replays](docs/replays.md), [consoles](docs/consoles.md),
  [live updates](docs/live-updates.md), [backups](docs/backups.md),
  [history and rollbacks](docs/rollbacks.md) and
  [writing plugins](plugin-sdk/README.md).

## License

Flint is free and open source, under the [GNU AGPL, version 3](LICENSE). You can run it for
anything. If you change it and let others play on your version, offer them its source code too.

**Plugins can have any license.** The [plugin SDK](plugin-sdk) and the [companion mod](companion)
are under your choice of the MIT or Apache 2.0 license. [Licensing](LICENSING.md) has the details,
and [Contributing](CONTRIBUTING.md) what you agree to when you send a change.

Flint doesn't include Mojang's game files: it reads what it needs from Mojang's official server
download on first start, and data from Minecraft stays under Mojang's terms.

Minecraft is a trademark of Mojang Studios. Flint is not affiliated with Mojang or
Microsoft.
