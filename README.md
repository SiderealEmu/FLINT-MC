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
> **Flint is a beta in heavy development, and there are still lots of issues.** Expect bugs
> and small differences from vanilla, and keep a backup of any world you open with it. The
> [to-do list](TODO.md) shows what's left.

Flint is a Minecraft server built from scratch in Rust. It is made to use as little CPU,
memory and bandwidth as possible. Java Edition and Bedrock Edition players join the same
world directly, with no proxy and no plugins needed.

It runs on Windows, macOS and Linux as a single file (less than 100 MB). You don't need to install
Java.

**Who can join:** Java Edition **1.20 to 26.4.1** and Bedrock Edition **1.26.71**, with nothing
to install.

## Why Flint?

**For players**

- **One world for everyone.** Java and Bedrock players see each other, chat, build and fight
  together. They see [each other's skins](docs/skins.md) and fight by
  [the same rules](docs/combat.md), Java's or Bedrock's, your choice.
- **Older Java versions can join.** Friends still on 1.20, or anything since, play in the same
  world as everyone else, with no mods and no extra plugins. New blocks and mobs show up as the
  closest thing their game has ([how](docs/older-java.md)).
- **Consoles welcome.** Up to four players can share one console in split screen, each as a
  full player.
- **One save on both editions.** Link your Java and Bedrock accounts with `/link` and keep the
  same inventory, place and progress on both ([how](docs/cross-save.md)).
- **See really far.** Turn on [far terrain](docs/technical.md#far-terrain) and players see
  distant land without the server having to run it, as far as their own game can show (96
  chunks on Bedrock for PC, 32 on Java), with no mods.
- **Fits each player's device.** Everyone gets the render distance their own game asks for, and
  lighter updates while their connection is struggling.

**For server owners**

- **Light and fast.** Flint needs a fraction of the memory and CPU that vanilla and Paper use
  for the same players, and it starts in under a second.<!-- benchmark-claim:start --> It is the fastest full Minecraft server [we've tested](#how-it-compares), ahead of vanilla, Fabric with mods for speed, Paper, Purpur, Canvas and Pumpkin.<!-- benchmark-claim:end -->
- **Makes land while it is quiet.** If you like, Flint slowly makes the land around the spawn while
  there is little else to do, so that players find it ready ([how](docs/technical.md#land-made-ahead)).
- **Uses your whole processor.** Mobs, redstone, water and lava work on every core, and so do the
  three dimensions and parts of one world that are far apart, with exactly the same results as on one
  core. On a desktop with 6 cores and 12 threads, a game tick with 100 scripted players spread out over
  one world (much more work than the benchmark below) took 84 ms on one thread, 44 ms on four and 33 ms
  on twelve. It has to stay under 50 ms for the game to run at full speed
  ([how it works](docs/multicore-ticking.md), [all numbers](docs/multicore-ticking.md#how-far-it-goes-with-more-cores)).
- **Your worlds just work.** Bring a vanilla world (1.18 or later) and take it back to vanilla
  26.4.1 any time. Older worlds are upgraded the way vanilla does it. In the folder of a vanilla, Paper or
  Spigot server, Flint also [takes over its settings](docs/getting-started.md#move-here-from-another-server).
- **Careful with your world.** Saving is built so that a crash, a power cut or a full disk doesn't
  leave you with a broken one. We test that by killing the server at random moments.
- **Update without kicking anyone.** Put the new Flint in place and type `upgrade`. Players stay
  connected ([how](docs/live-updates.md)).
- **Instant backups.** `/backup now` while everyone plays on, and `/backup restore` takes the
  world back with nobody disconnected ([how](docs/backups.md)).
- **Undo a griefer.** Flint can keep a history of who changed what. `/rollback player Steve 2h`
  takes back what one player did and leaves everyone else's work alone
  ([how](docs/rollbacks.md)).
- **Replays and spectating.** Record the game with `/replay` and watch it again inside the game, or
  look through a player's eyes live with `/watch` ([how](docs/replays.md)).
- **Built-in anti-cheat.** Flint knows how the game moves players, so flying, speeding and hitting
  through walls are undone, and players who play fair don't notice it. For Bedrock players it only
  writes to the log for now ([how](docs/anti-cheat.md)).

## Plugins

Drop a plugin into the `plugins` folder and it works for Java and Bedrock players alike, with
nothing to install on their side.

- **They can do a lot:** new items, blocks, furniture, mobs, worlds and commands, menus, moving
  structures such as ships and lifts, and much more.
- **They keep working:** update Flint and your plugins run on, without anyone having to build them
  again ([since plugin API 0.51](plugin-sdk/README.md#versions-of-the-api)).
- **Resource packs for both:** put a Java resource pack into the plugins folder, and most of it is there for
  Bedrock players as well ([what is taken](plugin-sdk/guide/packs.md)).
- **They're easy to run:** Flint works out the load order, tells you when something doesn't
  fit, and can install and update plugins from inside the game.
- **They're safe to try:** each one runs in a sandbox, so a broken plugin can't take the server
  down. You can see what each plugin may do, and forbid what you don't like.

The [official plugins](https://github.com/SiderealEmu/FLINT-MC-PLUGINS) include a port of the
Create mod, flying ships, maps, waystones, skills, new biomes and bosses, and server management.
To make your own in Rust, Java, Kotlin, C#, JavaScript, TypeScript, Python or Go, start with the
[plugin SDK](plugin-sdk). For a small one, a single `.js` or `.ts` file in the server's `plugins` folder will do: it
[runs as it is](plugin-sdk/js/README.md#scripts), with nothing to install or build.

Java players who like can add the optional [companion mod](companion) (Fabric or NeoForge), which makes plugin
blocks feel like real ones and can show a server's own lighting and shadows.

## How it compares

<!-- benchmark:start (written by bench/compare.py) -->
**Flint is the fastest full Minecraft server we've tested.** In our benchmark for 26.4.1, on a
desktop computer and a virtual machine in the cloud, it had the shortest ticks and used the least
CPU and memory of all servers that did the whole work. The others were vanilla, Fabric with mods for
speed, Paper, Purpur, Canvas and Pumpkin.

It is our own benchmark, and Flint doesn't win everything:

- In 2 of the 22 [stress scenes](docs/stress.md), measured with vanilla, Fabric with mods for speed,
  Paper, Purpur and Pumpkin, another server is faster: 32,768 blocks changed twice a second (all of
  them); 50 players placing and breaking 10 blocks a second each (Pumpkin).
- [Minestom](docs/benchmarks.md#next-to-a-library-minestom) has shorter ticks on flat land. It is a
  library to build a server with, not one to play vanilla on.

On a desktop computer: 6 cores, 12 threads (AMD Ryzen 5 5500), 31 GB of memory. Measured on December 24, 2026.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up with a new world | **0.02 s** | 7.2 s | 10.4 s | 8.5 s | 9.0 s | 8.6 s | 0.03 s |
| Until the first player is in the new world | **0.16 s** | 8.7 s | 11.8 s | 10.0 s | 10.6 s | 10.2 s | 0.27 s |
| Memory with nobody online | **70 MB** | 1,192 MB | 1,230 MB | 1,462 MB | 1,463 MB | 1,461 MB | 93 MB |
| CPU with 100 players | **19 %** | 504 % | 480 % | 421 % | 420 % | 282 % | 188 % |
| Memory with 100 players | **154 MB** | 1,568 MB | 1,709 MB | 2,393 MB | 2,084 MB | 1,772 MB | 450 MB |
| Time per game tick with 100 players | **4.3 ms** | 78.7 ms | 23.1 ms | 27.7 ms | 26.8 ms | 35.0 ms | 13.4 ms |
| CPU with 10 players flying over new land | **156 %** | 390 % | 311 % | 230 % | 223 % | 243 % | 165 % |

<details>
<summary>On a virtual machine in the cloud: 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.80GHz), 16 GB of memory. Measured on December 24, 2026.</summary>

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up with a new world | **0.06 s** | 18.0 s | 24.4 s | 20.9 s | 25.9 s | 22.3 s | 0.23 s |
| Until the first player is in the new world | **0.68 s** | 21.4 s | 29.9 s | 27.3 s | 31.6 s | 32.0 s | 1.5 s |
| Memory with nobody online | **57 MB** | 1,092 MB | 1,171 MB | 1,388 MB | 1,439 MB | 1,416 MB | 77 MB |
| CPU with 100 players | **38 %** | 316 % | 357 % | 309 % | 303 % | 343 % | 284 % |
| Memory with 100 players | **126 MB** | 1,476 MB | 2,591 MB | 1,875 MB | 1,714 MB | 2,404 MB | 620 MB |
| Time per game tick with 100 players | **8.8 ms** | 89.7 ms | 199 ms | 121 ms | 109 ms | 280 ms | 76.6 ms |
| CPU with 10 players flying over new land | **241 %** | 337 % | 345 % | 202 % (land missing) | 206 % (land missing) | 198 % (land missing) | 277 % |

"Land missing": the server sent flying players less than half of the land that came into view.

</details>

The players are bots on a normal world; 100 % CPU is one core fully busy. No feature of vanilla is
known to be missing from Flint, but small differences remain. The [benchmark page](docs/benchmarks.md)
is updated every week and has more numbers, how they are measured, and which servers are missing.
<!-- benchmark:end -->

## Where it's at

**Everything we know vanilla's Java server can do is in:** its world generation and structures, the
Nether and the End, every mob, redstone, villagers and raids, enchanting and brewing, advancements,
data packs and every command.

That doesn't make Flint identical to vanilla. We play the same things on Flint and on Mojang's own
servers and compare the results, and that still turns up small differences, which we fix as we find
them. Bedrock players play the same game, but a few Java things their game doesn't have, such as
display entities and some particles, look only roughly right there or are missing.

The real games have joined and played too: Java, and Bedrock on an iPhone and an Xbox. But most
of the testing is done by scripted players, so expect surprises, above all on Bedrock. If you
find one, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues). The [to-do list](TODO.md)
shows what's left.

## Getting started

New to running a server? The [setup guide](docs/getting-started.md) goes through every step, from the
download to backups and plugins. In short:

1. **Download** the [latest release](https://github.com/SiderealEmu/FLINT-MC/releases/latest)
   for Windows, Linux or a Mac with Apple silicon. On Linux and macOS, make the file runnable with
   `chmod +x`. If you want what is newest, take the [development build](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build):
   it is made from the newest code that passed every check. You can also build Flint
   yourself with `cargo build --release` (Rust 1.97 or newer).
2. **Run it.** The first start creates a `flint.toml` settings file and downloads Minecraft's
   official server files from Mojang once (about 65 MB). It also measures your machine for a second
   or two and [chooses settings that fit it](docs/technical.md#fitting-the-machine).
3. **Join:**
   - **Java:** connect to `your-server-address` (port 25565).
   - **Bedrock:** add a server with `your-server-address` and port 19132.
   - **Consoles** can't add a server by address, but there are
     [ways to join from anywhere](docs/consoles.md).

On your own network, Flint shows up in both editions' lists by itself. To let Bedrock players
join from the internet, forward port 19132 for both UDP and TCP; for Java players, forward
port 25565 (TCP).

You can type any vanilla command in the server console, like `op <name>`, `list` or `stop`; Tab
completes it, and the arrow keys bring back earlier ones.
Settings are in `flint.toml`, with comments that explain them, and
[this page](docs/technical.md#configuration-flinttoml) tells you more.

## Future additions

The big plans, in roughly this order:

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
- Guides: [setting up a server](docs/getting-started.md),
  [differences between Java and Bedrock](docs/java-and-bedrock.md), [skins](docs/skins.md), [cross-save](docs/cross-save.md), [combat](docs/combat.md),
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
