# Replays & Live Spectating

Flint can record server-side replays and play them back inside the Minecraft client, or let operators spectate any player's live perspective. Both Java and Bedrock players can be recorded and can watch replays with zero client mods.

## Recording

Requires operator level 2+ (or console):
- `/replay start` — record all online players (and anyone who joins later).
- `/replay start duel Ann Bob` — record only `Ann` and `Bob` under the name `duel`.
- `/replay stop` — stop recording.

For continuous automatic recording whenever players are online, set `[replays] automatic = true` in `flint.toml`. Flint rotates files hourly and prunes old automatic recordings by age/size limits without ever deleting manual recordings.

## Watching Replays

Run `/replay` to open the recording menu (rendered as a native form on Bedrock for phones/controllers). Selecting a recording puts you in a spectator copy of the recorded world; when you leave (or disconnect/restart), you return to your original position and game mode.

While watching, `/replay` opens playback controls, or use commands directly:

| Command | Description |
| --- | --- |
| `/replay play <name>` | Start watching a recording |
| `/replay pause` / `resume` | Pause or resume playback |
| `/replay speed <0.1–20>` | Change playback speed (e.g. `0.5`) |
| `/replay back <time>` / `skip <time>` | Seek backward or forward (e.g. `10`, `1:00`) |
| `/replay jump <time>` | Jump to a timestamp (e.g. `12:30`) |
| `/replay restart` | Jump to the start |
| `/replay follow <player>` | Lock camera to a player's perspective (sneak to free-fly; Java can also click a player) |
| `/replay join <player>` | Sync playback with another viewer |
| `/replay leave` | Exit replay and return to the game |
| `/replay list` / `delete <name>` | Manage saved recordings |

## Live Spectating

Run `/watch <player>` to view a player's live perspective across dimensions (invisible to non-spectators). Sneak to detach and fly around nearby; run `/watch stop` to return to where you were.

## What Is Recorded & Overhead

- **Captured:** Chunks within `chunks` radius (default 8) of recorded players, block changes, players (skins, armor, movement), mobs, items, sounds, particles, time, weather, and public chat.
- **Not captured:** Private messages, open containers/inventories, boss bars, world border, and scoreboards.
- **Storage & compatibility:** Saved under `replays/` and flushed every few seconds (crash-resilient). Replays play back on servers running the same Minecraft version. Recordings contain public chat and player activity, so restrict folder access accordingly.
- **Performance:** Zero overhead when idle. Recording 100 walking players on a superflat world (4 cores) added ~1–2 % of one core, 11 MB RAM, and ~6 MB/min of disk (natural terrain uses more disk).

## Configuration

```toml
[replays]
folder = "replays"
chunks = 8            # chunk radius around recorded players (2–32)
automatic = false     # auto-record hourly while anyone is online
keep_days = 7         # delete automatic recordings after N days (0 = never)
max_size_mb = 10240   # total size cap for automatic recordings (0 = unlimited)
```
