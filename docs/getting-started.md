# Getting Started with Flint

This guide walks you through setting up a Flint server from scratch so both Java and Bedrock players can join, with backups enabled and basic troubleshooting covered. Plan on about 15 minutes (most of it is router port forwarding if you're hosting from home).

> [!WARNING]
> Flint is a public beta and still has bugs. Turn on [backups](#6-turn-on-backups) before building anything you'd hate to lose.

**Requirements:** A 64-bit machine running Windows (`x86_64`), Linux (`x86_64` or `arm64`), or macOS (Apple silicon, M1 or newer). Prebuilt binaries aren't available for Intel Macs or Windows ARM. You do not need Java installed.

1. [Download Flint](#1-download-flint)
2. [Start the server](#2-start-the-server)
3. [Connect to the server](#3-connect-to-the-server)
4. [Make yourself an operator](#4-make-yourself-an-operator)
5. [Configure settings](#5-configure-settings)
6. [Turn on backups](#6-turn-on-backups)
7. [Open your server to the internet](#7-open-your-server-to-the-internet)
8. [Enable block history and rollbacks](#8-enable-block-history-and-rollbacks)
9. [Add plugins](#9-add-plugins)
10. [Update Flint](#10-update)
11. [Troubleshooting](#11-troubleshooting)

## 1. Download Flint

Create a dedicated folder for your server (e.g., `~/Flint`). Flint stores its world, config, logs, plugins, and backups inside this directory.

On macOS, skip ahead to [Step 2 (macOS)](#mac) — downloading via Terminal avoids macOS quarantine warnings. On Windows or Linux, grab the binary from the [latest release](https://github.com/SiderealEmu/FLINT-MC/releases/latest) under **Assets**:

| Platform | File |
| --- | --- |
| Windows (Intel/AMD) | `flint-windows-x86_64.exe` |
| Linux (Intel/AMD) | `flint-linux-x86_64` |
| Linux (ARM64) | `flint-linux-arm64` |

Move it into your server folder and rename it to `flint.exe` (Windows) or `flint` (Linux).

## 2. Start the server

### Windows

Double-click `flint.exe` to open the server console.
- If Windows SmartScreen blocks it (binaries are unsigned), click **More info → Run anyway**.
- If Windows Defender Firewall prompts you, allow network access so other players can join.

### macOS <a id="mac"></a>

Open **Terminal** and run:

```sh
cd ~/Flint
curl -L -o flint https://github.com/SiderealEmu/FLINT-MC/releases/latest/download/flint-macos-arm64
chmod +x flint
./flint
```

Allow incoming connections / local network access if macOS asks. *(If you download the file in a browser instead of using `curl`, macOS Gatekeeper quarantines unsigned binaries; use the `curl` command above instead.)*

### Linux

```sh
cd ~/Flint
chmod +x flint
./flint
```

### First startup

On first launch, Flint downloads Mojang's official server jar once (~65 MB) to extract vanilla data, runs a 1–2 second hardware check to [auto-tune settings](technical.md#fitting-the-machine), generates a world, and prints:

```text
[06:12:23 INFO] Flint ready in 13.2 ms
```

Keep this console window open while the server runs. Type commands without a leading `/`:
- `list` — shows who's online.
- `stop` — saves the world cleanly and shuts down (Ctrl+C does the same). **Always stop the server this way** rather than killing the window.

## 3. Connect to the server

Supported clients: **Java Edition 1.20 – 26.4.1** ([older Java details](older-java.md)) and **Bedrock Edition 1.26.71**.

On the same local network, Flint shows up automatically under LAN games in both editions. Otherwise, connect by address:
- `localhost` — playing on the same machine as the server.
- Local IP (e.g. `192.168.1.20`) — playing on the same Wi-Fi/LAN. Find it with `ipconfig` (Windows), `ipconfig getifaddr en0` (macOS), or `hostname -I` (Linux).
- Public IP / domain — playing over the internet (requires [Step 7](#7-open-your-server-to-the-internet)).

| Edition | How to join |
| --- | --- |
| **Java** | **Multiplayer → Add Server**, enter the address (port `25565` is default). |
| **Bedrock (PC / mobile)** | **Play → Servers → Add Server**, enter the address and port `19132`. Accept the server trust prompt on first join. |
| **Xbox / PlayStation / Switch** | Join from LAN games on the same network. To join over the internet, see [Joining from a console](consoles.md). |

Bedrock players may be prompted to download a small server resource pack on join; Flint generates it so combat visuals match Java's rules.

## 4. Make yourself an operator

In the server console, run:

```text
op Steve
```

Console tips: **Tab** autocompletes commands, player names, and items; **Up/Down** scrolls through command history.

- **Bedrock players** must try to join once before being opped or whitelisted (Bedrock has no public username lookup API). If a Bedrock name could match a Java name, prefix it with `bedrock:` (e.g. `op bedrock:Steve`). Names with spaces don't need quotes: `op Two Words`.
- Remove operator status with `deop Steve`.
- Once at least one operator exists, vanilla's 16-block spawn protection turns on for non-ops. Set `spawn_protection = 0` in `flint.toml` to disable it.

### Restrict access with a whitelist <a id="only-let-in-people-you-know"></a>

Before opening your server to the internet, lock it down:

1. Add yourself and Java friends: `whitelist add Steve`
2. Enable it: `whitelist on` (persisted automatically to `flint.toml`)
3. Have Bedrock friends try to join — they'll be denied, and the console will log the exact `whitelist add` command to allow them.

Disable anytime with `whitelist off`. Ban/unban players with `ban Alex` and `pardon Alex`.

## 5. Configure settings

Stop the server, edit `flint.toml` in any text editor, save, and restart. Every setting includes an inline comment. Common options:

| Setting | Description |
| --- | --- |
| `motd = "A Flint server"` | Server list description |
| `max_players = 100` | Player cap |
| `gamemode = "survival"` | `survival`, `creative`, `adventure`, or `spectator` |
| `difficulty = "easy"` | `peaceful`, `easy`, `normal`, or `hard` |
| `pvp = true` | Set `false` to disable PvP |
| `view_distance = "auto"` | Max render distance in chunks (`"auto"` fits your hardware; lower values like `10` save RAM/bandwidth) |
| `world = "world"` | Active world folder name |
| `seed = ""` | World seed (new worlds only) |

Keep `online_mode = true` so accounts are verified with Mojang and Xbox Live. Flint checks `flint.toml` on startup and warns about typos or unknown keys. See the [full configuration reference](technical.md#configuration-flinttoml) for every option.

### The server count

Every half hour, Flint tells [bStats](https://bstats.org) that your server is running, so that we can see how many servers use Flint. It sends a random ID, the number of players online, Flint's version, and your operating system, processor type and core count. bStats works out the country from the address the message comes from. Player names, their IP addresses, chat and your world are never sent. To turn it off, set `enabled = false` under `[bstats]` in `flint.toml`. [More about it](technical.md#bstats).

### Use an existing world

Copy a Java Edition world folder (1.18 or newer) into your Flint folder and set `world = "folder-name"` in `flint.toml`. **Work on a copy** — older Minecraft versions won't be able to open the world once upgraded to 26.4.1.

### Bring a Bedrock world <a id="bring-a-bedrock-world"></a>

Flint takes over worlds of Bedrock Edition and of Mojang's Bedrock Dedicated Server. It makes a new world out of them; the Bedrock world itself is only read and stays as it is.

- **From a phone, console or PC:** export the world in the game (*Edit world → Export world*), put the `.mcworld` file next to Flint, and with the server stopped run:

  ```sh
  ./flint --import "My World.mcworld" --owner Steve
  ```

  The new world goes where `world` in `flint.toml` points, which must not exist yet; `--to <folder>` puts it elsewhere. `--owner` is the name of the player whose world it was: a world somebody played alone doesn't say who that was. Without it, the first operator who joins and has never been on the server gets their place, items and bed. Pets only know their owner again if that player has been on this Flint server before the import (or if you give their UUID).
- **From a Bedrock Dedicated Server:** stop it, copy its whole folder, put Flint into the copy and start it. Flint takes the settings from `server.properties`, players from `allowlist.json` and operators from `permissions.json`, keeps the world as `<name>_bedrock` and opens the new one.
- **A world folder** (one with `level.dat` and `db`) works with `--import` too, or simply as the folder `world` names.

Carried over: all explored land in the three dimensions with its biomes, the contents of chests and other blocks, mobs, pets, villagers and their trades, dropped items, item frames, maps, players with their items, ender chests, levels and beds, the seed, game rules, difficulty, time, weather and spawn point. New land grows from the same seed and is blended into the old at the edges.

Not carried over: scoreboards, add-ons and what they added, villages' reputation and raids in progress, structure blocks' saved structures, statistics and achievements, and blocks and mobs only Bedrock has (Flint lists them at the end). Land last saved by a Bedrock from before 2018 comes out empty: open the world in today's game and visit it first. Bedrock players are known by their Xbox account; whoever goes on in Java Edition gets their things by [linking the two accounts](cross-save.md).

### Take your world to Bedrock <a id="take-your-world-to-bedrock"></a>

The other way works as well. With the server stopped:

```sh
./flint --export-bedrock "My World.mcworld" --owner Steve
```

Flint writes its world as a Bedrock world and leaves its own as it is. Open the `.mcworld` file on a phone, console or PC to import it into the game. For a Bedrock Dedicated Server name a folder instead (`--export-bedrock "worlds/Bedrock level"`): it is ready to go under `worlds`. `--owner` is the player whose place, items and pets whoever opens the world in the game gets; if only one player has ever been in the world, it is them.

It carries over what the import does, in the other direction. Bedrock knows players by their Xbox account: Bedrock players, and Java players who [linked theirs](cross-save.md), find their things again on a Bedrock server, other Java players start anew. Not in the Bedrock world are blocks above the Nether's roof (Bedrock's Nether is 128 high), display entities and markers, plugins' data and advancements; Flint lists what it had to leave out. New land comes from the same seed, but is not blended into the old at the edges.

### Migrate from Vanilla, Paper, or Spigot <a id="move-here-from-another-server"></a>

1. Stop your old server and copy its entire directory.
2. Put the Flint binary into the copied folder next to `server.properties` and start it.

Flint automatically brings over your Overworld/Nether/End (including Paper/Spigot's `world_nether` and `world_the_end`), player data, ops, whitelist, bans, and data packs, and converts `server.properties` into a new `flint.toml`. Existing start scripts using vanilla flags (`--nogui`, `--port`, `--world`, etc.) continue to work (`./flint --help` lists all flags).

The same works in the folder of a Bedrock Dedicated Server, see [Bring a Bedrock world](#bring-a-bedrock-world).

Paper/Spigot `.jar` plugins and `bukkit.yml`/`spigot.yml` don't transfer; Flint lists any `.jar` files it sees and points to built-in or Flint equivalents ([see the Paper migration guide](../plugin-sdk/guide/paper.md#where-the-well-known-plugins-work-is)). Permissions and groups are built in. *(Proxy setups like Velocity/BungeeCord aren't supported yet.)*

## 6. Turn on backups

Automatic backups are off by default (`every_minutes = 0`). To back up hourly while players are online, edit `[backup]` in `flint.toml` and restart:

```toml
[backup]
every_minutes = 60
```

Backups are incremental and take only a few milliseconds of pause time. Manual commands (console or op `/backup`):

| Command | Action |
| --- | --- |
| `backup now before-update` | Take a named manual backup (never auto-deleted) |
| `backup list` | List backups with their IDs |
| `backup restore 2` | Restore backup #2 live (prompts to confirm; backs up current state first; players stay connected) |

Offline CLI commands if the server won't start (`.\flint.exe` on Windows):

```sh
./flint --backups
./flint --restore 2
```

Periodically copy `backups/`, `flint.toml`, `plugins/`, `*.json`, and `nethernet-key.pem` to another drive or machine. See [Backups](backups.md) for details.

## 7. Open your server to the internet

To let friends join from outside your home network, configure **port forwarding** on your router to your server machine's local IP:

| Port | Protocol | Used by |
| --- | --- | --- |
| `25565` | TCP | Java Edition |
| `19132` | **TCP and UDP** | Bedrock Edition (NetherNet signaling + WebRTC) |

Allow the same ports through your server's OS firewall, then share your public IP (or domain name) with trusted friends — and make sure your [whitelist](#only-let-in-people-you-know) is enabled first. *(Note: if your ISP uses CGNAT, home port forwarding won't work; a VPS or hosted server avoids this.)*

## 8. Enable block history and rollbacks

Enable `[history]` in `flint.toml` **before** you need it (it only records changes from when it's turned on):

```toml
[history]
enabled = true
```

After restarting, operators (level 3+) can use:

| Command | Action |
| --- | --- |
| `/history inspect` | Toggle inspector mode — click any block to view its history |
| `/history player Alex` | Show Alex's recent actions |
| `/rollback player Alex 2h` | Revert Alex's changes from the last 2 hours |
| `/rollback area 20 1h` | Revert all changes within 20 blocks from the last hour |
| `/rollback undo` | Undo the last rollback |

See [History & rollbacks](rollbacks.md) for details.

## 9. Add plugins

Flint plugins work for both Java and Bedrock players with no client mods. Drop any of these into `plugins/`:
- Compiled WebAssembly plugins (`.wasm`)
- Single-file JavaScript/TypeScript scripts (`.js`, `.ts`)
- Java resource packs and/or data packs (`.zip`)

*(Paper/Spigot/Bukkit `.jar` plugins, Fabric/Forge mods, and Bedrock add-ons don't work on Flint.)*

After adding a file, run `plugins reload changed` in the console (other running plugins stay undisturbed; plugins that register new blocks/items will tell you if a restart is needed). Run `plugins` to verify status.

You can also search, install, and update plugins directly from GitHub or URLs:

```text
plugins find shop
plugins get github:someone/shop
plugins updates
plugins update all
```

In-game operators can run `/plugins menu` for a button-based UI (ideal on phones and controllers). Disable or remove plugins with `plugins off <id>` and `plugins remove <id>`. Official plugins live at [FLINT-MC-PLUGINS](https://github.com/SiderealEmu/FLINT-MC-PLUGINS); see the [plugin guide](../plugin-sdk/README.md#running-plugins) for all commands.

## 10. Update Flint <a id="10-update"></a>

When Minecraft updates on players' devices, update Flint so they can keep joining:

1. Run `backup now before-update`, then `stop`.
2. Rename the old binary (e.g., `flint-old` / `flint-old.exe`) so you can roll back if needed.
3. Download the new binary into the server folder (on macOS, use the `curl` + `chmod` commands from [Step 2](#mac)).
4. Optional: check plugin/data-pack compatibility with `./flint --check-plugins` (`.\flint.exe --check-plugins` on Windows).
5. Start the server. Your world and settings remain intact.

**Zero-downtime live updates:** On Linux and macOS, overwrite the binary atomically (`mv new-flint flint`) and run `upgrade` in the console — players stay connected. On Windows, put the new `.exe` next to the running one and run `upgrade new-flint.exe`. See [Live updates](live-updates.md).

## 11. Troubleshooting

Check `ERROR` lines in the console or in `logs/latest.log` (older logs are gzipped alongside it).

| Problem | Fix |
| --- | --- |
| `cannot download ... server.jar` | Check internet connectivity and firewall access to Mojang's servers. |
| `config error: flint.toml: ...` | Fix the syntax error at the reported line, or rename `flint.toml` to regenerate a clean one. |
| `another program already uses port ...` | Stop the other Minecraft or Flint process holding that port. |
| `world is in use by another server` | Another Flint instance is still running. Stop it via `pkill flint` (macOS/Linux) or Task Manager (Windows). |
| `Permission denied` (macOS/Linux) | Run `chmod +x flint`. |
| `That player does not exist` | Misspelled Java name, or a Bedrock player who hasn't tried joining yet. |
| Works on LAN, not over internet | Verify port forwarding (`25565` TCP; `19132` **both TCP & UDP**) and OS firewall rules. |
| Server lags / stutters | Lower `view_distance` in `flint.toml` (e.g., `10`). If using plugins, run `plugins times` in the console to spot slow ones. |

### Reporting bugs <a id="tell-us-about-it"></a>

If you hit a bug, [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues) and include:
- Steps to reproduce, what happened, and what you expected
- Output of `./flint --version` (`.\flint.exe --version` on Windows)
- Server OS, plus the player's edition and device
- Relevant lines from `logs/latest.log` *(strip any IPs or private chat first)*
