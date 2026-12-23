<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/flint-logo-dark.svg">
    <img alt="Flint" src="docs/logo/flint-logo.svg" height="128">
  </picture>
</h1>

**A fast, lightweight Minecraft server where Java and Bedrock players play together, with
true-to-vanilla gameplay, console split screen and plugins that work on both editions.**

> [!WARNING]
> **Flint is in early, heavy development, and there are still lots of issues.** Expect bugs
> and missing features, and keep a backup of any world you open with it. The
> [to-do list](TODO.md) shows what's left.

Flint is a Minecraft server built from scratch in Rust. It is made to use as little CPU,
memory and bandwidth as possible. Java Edition and Bedrock Edition players join the same
world directly, with no proxy and no plugins needed.

Flint runs on Windows, macOS and Linux as a single file (about 50 MB). You don't need to
install Java.

Supports **Java Edition 26.4.1** and **Bedrock Edition 1.26.71**.

## Why Flint?

- **Light on resources.** Flint needs a fraction of the memory and CPU that vanilla and Paper
  use for the same players (numbers below).
- **Fast.** It starts in a fraction of a second, and players join in a few milliseconds.
- **One world for everyone.** Java and Bedrock players see each other, chat and build
  together, and see each other's skins ([how](docs/skins.md)).
- **One save on both editions.** Link your Java and Bedrock accounts with `/link`, and you have
  the same inventory, place and progress whichever you play on ([how](docs/cross-save.md)).
- **Fair fights across editions.** Java and Bedrock fight by different rules in Mojang's
  games. On Flint everyone fights by the same ones, Java's or Bedrock's, your choice
  ([how](docs/combat.md)).
- **Split screen on consoles.** Up to four players sharing one console can join together,
  each as a full player.
- **Your worlds just work.** Flint reads and saves worlds in vanilla's own format, so you
  can bring an existing world and take it back to vanilla any time. Worlds from older versions
  (1.18 and later) are upgraded as vanilla does it, and new land joins their old land smoothly.
- **Tuned to each player's device.** Every player gets the full render distance their own
  game asks for (a phone, a Switch, an Xbox Series X and a gaming PC each have their own
  maximum), without the world running any farther than usual. Flint also watches how each
  connection is coping and sends lighter updates while someone is lagging.
- **Plugins for both editions.** Drop a plugin into the `plugins` folder and it works for Java
  and Bedrock players alike, with nothing to install on their side. There is no load order to
  work out: Flint sorts out what each plugin needs and says plainly when two do not go
  together. Plugins can react to and change players, mobs, blocks, items and the world, add
  items and blocks of their own (Flint builds and sends the resource pack for each edition),
  show menus, forms, boss bars, a sidebar, toasts and books that each edition draws its own
  way, put their own icons into text, draw on maps and on Java players' screens, keep data in a
  database of their own, and call web services and show web pages where the owner allows it.
  They run in a sandbox, so a broken one can't take the server down. Java players who like can
  add the optional [companion mod](companion), which makes plugin blocks dig, sound and light
  like real blocks in their own game.
- **Updates without kicking anyone.** Put a new Flint in place and type `upgrade`: the new
  version takes over the running server, and players of both editions stay connected. If
  the new version fails to start, the old one just carries on. See
  [live updates](docs/live-updates.md).

<!-- benchmark:start (written by bench/compare.py) -->
| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Starting up with a new world | 0.97 s | 11.2 s | 15.6 s | **0.14 s** |
| Memory with nobody online | **77 MB** | 1,083 MB | 1,406 MB | 78 MB |
| CPU with 100 players | **25 %** | 336 % | 313 % | 177 % |
| Memory with 100 players | **245 MB** | 1,685 MB | 1,866 MB | 550 MB |
| Time per game tick with 100 players | **6.7 ms** | 80.9 ms | 51.2 ms | 28.9 ms |
| CPU with 10 players flying over new land | 225 % | 311 % | 199 % | **194 %** |

Measured on December 23, 2026 with bots on a normal world; 100 % CPU is one
core fully busy. Flint does not do everything vanilla does yet. The [benchmark page](docs/benchmarks.md)
is updated every week and has more numbers and how they are measured.
<!-- benchmark:end -->

## Where it's at

Flint is in early, heavy development. **The goal right now is vanilla parity:** everything
vanilla Minecraft does, on both editions.

A lot already works: survival and creative, vanilla world generation, the Nether and the
End (including the ender dragon fight), crafting, chests and furnaces, enchanting, potions,
redstone, water and lava, crops, animals and many mobs, and vanilla's commands. Some mobs,
commands and smaller features are still being finished. The
[technical details](docs/technical.md#what-works) have the full list, and the
[to-do list](TODO.md) shows what's left.

## Getting started

1. Download Flint for your system from the
   [development build](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build) (the
   newest version that passed every check), or build it yourself with `cargo build --release`.
   On Linux and macOS, make the file runnable with `chmod +x`.
2. Run `flint`. The first start creates a `flint.toml` settings file and downloads
   Minecraft's official server files from Mojang once (about 61 MB).
3. Join:
   - **Java:** connect to `your-server-address` (port 25565). On your own network, Flint also
     shows up in the multiplayer screen by itself.
   - **Bedrock:** add a server with `your-server-address` and port 19132. On your own
     network, Flint also shows up under LAN games. To let players join from the internet,
     forward port 19132 for both UDP and TCP (Bedrock 1.26.60 and newer use both).
   - **Consoles** can't add a server by address, but there are
     [ways to join from anywhere](docs/consoles.md).

You can type any vanilla command in the server console, like `op <name>`, `list` or `stop`.
To change settings, edit `flint.toml`. The [technical details](docs/technical.md#configuration-flinttoml)
list every option.

## Future additions

These come after vanilla parity, in roughly this order. Live updates (updating Flint while
players stay connected) were on this list and are done.

- **Multi-core ticking.** Different parts of the world run in parallel on every CPU core,
  with exactly the same results as vanilla. The first part is in: mobs think on every core.
  The design and what is built are in [docs/multicore-ticking.md](docs/multicore-ticking.md).
- **Elastic scaling.** One world shared across several machines, built on multi-core
  ticking. Everyone still sees everyone, and you can add or remove machines as your player
  count changes. It's optional: Flint runs just as well on one small machine.
- **Instant backups and rollbacks.** Quick snapshots, and undoing one player's or one area's
  changes, built in.
- **Built-in anti-cheat.** Movement and actions are checked against exact vanilla physics,
  for both editions.
- **Replays and spectating.** Record games on the server and watch them back, or spectate
  live.
- **Tiny footprint.** A small download that runs on a Raspberry Pi or a $5 server, and scales
  up to more than 1,000 players.
- **Automatic TPS-target scaling.** Pick a tick rate to hold, and Flint adjusts its own
  settings while it runs to keep it. This comes after the work on raw speed, so it has less
  to do.

## Learn more

- [Benchmarks](docs/benchmarks.md): Flint next to vanilla, Paper and Pumpkin, measured again
  every week.
- [Technical details](docs/technical.md): performance, how Flint works, how it's tested, all
  settings and the repository layout.
- [Live updates](docs/live-updates.md): updating a running server without disconnecting
  players, and how that works.
- [Skins across editions](docs/skins.md): how Java and Bedrock players see each other's
  skins, and the one setting Bedrock skins need.
- [Cross-save](docs/cross-save.md): one save for a player's Java and Bedrock accounts.
- [Joining from a console](docs/consoles.md): Xbox, PlayStation and Switch, from any network.
- [To-do list](TODO.md): what's left before vanilla parity, and what comes after.
- [Official plugins](https://github.com/SiderealEmu/FLINT-MC-PLUGINS): ready-made plugins for Flint, such as
  a port of the Create mod, maps, waystones, skills, server management and new world
  generation.
- [Plugin SDK](plugin-sdk): write your own plugins, in Rust, JavaScript, TypeScript or Python.
- [Companion mod](companion): the optional Fabric mod for Java players.

## License

Flint is free and open source, under your choice of the [MIT](LICENSE-MIT) or
[Apache 2.0](LICENSE-APACHE) license. Flint doesn't include Mojang's game files: it reads
what it needs from Mojang's official server download on first start, and data from
Minecraft stays under Mojang's terms. Contributions are licensed the same way unless you say
otherwise.

Minecraft is a trademark of Mojang Studios. Flint is not affiliated with Mojang or
Microsoft.
