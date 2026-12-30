# Block History & Rollbacks

Flint can log who changed what in the world, let staff inspect individual blocks, and selectively revert a single player's actions or an entire area — while leaving everyone else's builds intact and keeping players online across both editions.

History logging is **off by default** (zero overhead when disabled). Enable it in `flint.toml`:

```toml
[history]
enabled = true
keep_days = 30         # auto-prune entries older than N days (0 = keep forever)
folder = "history"     # one SQLite database per world
```

Only events occurring after you enable `[history]` are recorded.

## Commands

Available to level-3+ operators in-game (non-spatial commands also work in the console and RCON):

| Command | Description |
| --- | --- |
| `/history inspect` | Toggle inspector mode — left-click a block to inspect it, or right-click with a block to inspect the adjacent space |
| `/history near [radius]` | Show recent changes near you (default radius: 10 blocks) |
| `/history player <name>` | Show a player's recent changes |
| `/rollback player <name> <time> [radius]` | Revert one player's changes within `<time>` (optionally limited to `<radius>` blocks) |
| `/rollback area <radius> <time>` | Revert all changes within `<radius>` blocks regardless of who made them |
| `/rollback undo` | Undo the most recent rollback |

Durations use formats like `30m`, `2h`, or `1d12h`. Non-player causes use a `#` prefix, such as `/history player #creeper` or `/rollback player #fire 1h`.

## What Is Logged

- **Blocks:** Placed, broken, and modified blocks (by hand, buckets, flint & steel, bone meal, `/fill`, etc.), including full chest, sign, and banner contents.
- **Containers:** Items added to or removed from chests, barrels, hoppers, and other storage blocks.
- **Signs:** Text edits.
- **Explosions, fire & mobs:** TNT (attributed to whoever ignited it), `#creeper` blasts, `#fire`, enderman pickups, and mob griefing.
- **Entities:** Killed animals, villagers, and golems; placed/broken paintings, item frames (with contents), armor stands, boats, and minecarts.

Passive world mechanics (flowing fluids, crop growth, falling sand, redstone, doors, hopper transfers) are not logged.

## Behavior & Limits

- **Conflict-safe player rollbacks:** `/rollback player` skips blocks modified by someone else afterward and reports how many were skipped. (Container transactions are tracked per item delta, so another player using the same chest won't block reverting a theft.) Use `/rollback area` to overwrite everything unconditionally.
- **No inventory duplication cleanup:** Reverted chest thefts restore items to the container without removing them from the thief's inventory or picking up dropped items.
- **Lag-free execution:** Rollbacks apply up to 1,000 changes per tick (loading unloaded chunks as needed) and cap at 2 million changes per command (split larger rollbacks by time or radius).
- **Backups & live updates:** After a [backup restore](backups.md), newer history entries are marked reverted automatically. [Live updates](live-updates.md) continue writing to the same database without interruption.

## How It Works

Gameplay threads emit lightweight change events to a dedicated background worker that batches writes into SQLite once per second (~60 bytes per block) so disk I/O never stalls ticks. Rollbacks compute prior state on that worker thread and feed batched edits back to the game loop, logging rollback edits too so `/rollback undo` works reliably.
