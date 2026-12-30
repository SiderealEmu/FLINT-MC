# Zero-Downtime Live Updates

Flint can hand off a running server to a new binary without disconnecting Java or Bedrock players. Players experience a brief pause (typically 1–2 ticks, ~15 ms) and continue playing with no disconnect or respawn. *(If plugins or data packs changed registries or packs, affected players see a short loading screen; see below.)*

## How to Run a Live Update

1. Stage the new binary:
   - **Linux / macOS:** replace the binary atomically in place (`mv new-flint flint` or `install`). The running process keeps using its unlinked executable until handoff.
   - **Windows:** place the new `.exe` alongside the running one (Windows locks active executables) and pass its path to `upgrade <path>` or `[upgrade] binary`.
2. Trigger the update using any of these:
   - Type `upgrade` (or `upgrade <path>`) in the console, or send `upgrade` over RCON.
   - Send `SIGHUP` on Linux/macOS (e.g., `systemctl reload flint`).
   - Set `[upgrade] watch = true` in `flint.toml` to automatically upgrade a few seconds after the binary finishes updating on disk.

Example console output:

```text
Updating to /srv/flint/flint (version 0.9.1) without disconnecting anyone
Game saved and paused for the update (12 player(s) carried over)
Taking over from the running server: 12 player(s) stay connected
Flint took over in 3.2 ms (world 0 ms, game 0 ms, Java listener 2 ms, Bedrock listener 0 ms)
Updated to version 0.9.1 (process 48213); 12 player(s) stayed connected, paused 14 ms: 0 ms
to stop the connections, 10 ms to save (1 chunk(s)), 3 ms for the new version to open the
world. Before the pause the new version took 358 ms to get ready.
```

The pause stays tiny because all slow startup work — parsing `flint.toml`, loading vanilla data, compiling plugins, initializing terrain generators, and flushing dirty chunks — runs **before** the game pauses. A live update also reloads `flint.toml` and `plugins/`, so you can apply restart-only settings without kicking players.

**Automatic rollback on failure:** Before pausing anything, Flint runs `flint --upgrade-check` on the new binary and starts it in the background. If the new binary crashes, rejects `flint.toml`, or fails to open the world within 60 seconds, the upgrade aborts cleanly and players stay on the old process uninterrupted.

### Audit log (`live-updates.log`)

Every upgrade attempt, failure reason, and shutdown signal is logged to `live-updates.log` (UTC timestamps, auto-trimmed) so scripts and operators can inspect what happened after the terminal closes:

```text
2026-12-24 00:29:03 UTC [812] Asked to update to /srv/flint/flint
2026-12-24 00:29:04 UTC [812] Updated to version 0.9.1 (process 871); 3 player(s) stayed connected, paused 14 ms
```

A failed upgrade never stops the server. Closing a terminal sends `SIGHUP` (not shutdown), and stalled terminal output (`Ctrl+S` or unread pipes) buffers up to 1 MB instead of blocking the server.

### When Plugins or Data Packs Change <a id="when-plugins-or-data-packs-changed"></a>

Clients receive biome, enchantment, block, and item registries during join:
- **Code-only changes** (plugin logic, worldgen tweaks): invisible to connected players.
- **Registry changes** (added/removed enchantments, biomes, plugin blocks/items):
  - **Java** clients briefly re-enter the configuration phase (`start_configuration`) on their existing TCP connection, receive updated registries/tags, and return to their exact spot with a short loading screen.
  - **Bedrock** clients receive a `Transfer` packet to reconnect automatically to the same address while Flint holds their slot for 2 minutes (other players don't see leave/join messages).
- **Java plugin resource packs:** If plugins add or remove items, blocks, sounds, or menus, Java clients that accepted the pack automatically receive the updated pack (brief loading screen). Players who previously declined the pack aren't prompted again.
- **Companion mod:** Clients running the [companion mod](../companion/README.md) receive updated block/animation tables live without rejoining.
- **When live registry updates aren't possible:** Java 1.20.1 clients, active multi-player Bedrock split-screen sessions, Bedrock clients without a return address, or servers with `[upgrade] bedrock_rejoin = false` cannot reload registries live. In those cases, Flint refuses the update with a clear explanation (and if `watch = true`, retries automatically once those players log off).

### Running Under `systemd` or `tmux`/`screen`

For a direct `systemd` unit, enable `NotifyAccess=all` so Flint updates `MAINPID` after handoff and old processes exit cleanly once their relayed players disconnect:

```ini
[Service]
ExecStart=/srv/flint/flint
WorkingDirectory=/srv/flint
ExecReload=/bin/kill -HUP $MAINPID
NotifyAccess=all
KillMode=control-group
```

Inside `tmux` or `screen` (where Flint isn't the unit's `MAINPID`), omit `NotifyAccess` and trigger `upgrade` via `tmux send-keys -t flint "upgrade" Enter` or `watch = true`. On Linux, Flint sets itself as a child subreaper so at most one tiny `--upgrade-wait` process remains to keep the pane attached.

## What Players Notice

- A brief freeze (~15 ms), then normal play resumes with identical position, inventory, health, effects, active mining progress, eating/bow draw, and moving pistons.
- Open containers/crafting screens close; mobs keep their saved state and recompute active pathfinding.
- Plugins shut down and start up again (they can check `player.carried_over()` to skip join announcements).
- Split-screen console sub-clients transfer together with their primary connection.
- Players mid-login get up to 15 seconds to finish before handoff; new connections queue in the OS backlog and are accepted by the new process.
- If the new binary targets a newer Minecraft protocol version, incompatible clients are disconnected cleanly with an update message while compatible players stay online.

## How the Handoff Works Internally

1. **Preflight (`--upgrade-check`):** Verifies the new binary's version, handoff protocol (`HANDOFF`), and Minecraft protocol versions.
2. **Pre-warm:** Spawns the new process with inherited TCP/UDP listening sockets (`src/upgrade/sockets.rs`). While the old process stays live and flushes dirty chunks, the new process initializes assets, plugins, and generators, then connects back over loopback with a one-time token.
3. **Park:** Listeners stop accepting new connections; active Java/Bedrock connections pause and serialize their session state (entity ID, tracked entities/chunks, compression, cipher state).
4. **Freeze & switch:** Old process saves world/players/plugins and releases `session.lock` (staying alive in case rollback is needed). New process opens the world and starts plugins.
5. **Commit (or rollback):** Once the new process confirms world ownership, the old process commits permanently. Any failure before commit kills the new process and resumes the old one.
6. **Resume & relay (`src/upgrade/relay.rs`):** Because Bedrock RakNet/NetherNet (ICE/DTLS/SCTP) transport state cannot be serialized across processes, the old process stays alive as a thin ciphertext relay for connections it originally accepted, exiting once its last carried-over player disconnects. New connections go straight to the new process.

## Limitations

- Both binaries must share a compatible world format and `HANDOFF` version.
- Sign editors open at the exact instant of handoff won't submit edits; reopen the sign.
- Cosmetic-only resource pack tweaks to existing entries wait for Java players to rejoin (added/removed plugin items, blocks, sounds, or menus push immediately).
- RCON connections close during handoff and must reconnect.
- Same-host only (not for migrating across physical machines).
- On Windows, `SIGHUP` doesn't exist and running `.exe` files can't be overwritten in place — use `upgrade <path>`, `[upgrade] binary`, RCON, or `watch`.

## How It Is Tested <a id="how-it-is-checked"></a>

Automated CI suites (`tools/upgrade_bot.py`, `tools/upgrade_stop.py`, `tools/upgrade_packs_bot.py`, `tools/bedrock_tests/bupgrade.js`, `brejoin.js`, `tools/nethernet_bot`, `tools/upgrade_watch.py`) test back-to-back live updates, mid-upgrade signals, aborted/crashing new binaries, registry & pack changes, encrypted RakNet, NetherNet WebRTC, and 3-player split-screen across Linux, macOS, and Windows.
