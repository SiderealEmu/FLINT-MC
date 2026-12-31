# Live Incremental Backups

Flint includes built-in incremental backups that run while players are online. Every backup captures a consistent point-in-time snapshot of the entire world, stores only blocks/chunks changed since the previous backup, and pauses the game for only a few milliseconds (typically 3–6 ms; ~40–60 ms under heavy 4-player terrain generation). Restoring a backup keeps both Java and Bedrock players connected.

## Commands

Available to level-4 operators in-game (with `/`), in the server console, or over RCON:

| Command | Description |
| --- | --- |
| `/backup now [name]` | Take a manual backup (kept until you delete it) |
| `/backup list [all]` | List recent backups (`all` shows every backup) |
| `/backup restore <id>` | Restore a backup live after confirmation |
| `/backup delete <id>` | Delete a backup and reclaim unused space |

A restore reverts the entire world folder (all dimensions, entities, player inventories/positions, scoreboards, time). Flint automatically takes a safety backup of the current world right before restoring so you can undo a restore.

### Offline CLI commands

When the server is stopped:

```sh
flint --backups                      # list backups
flint --backup "before-update"       # take an offline backup
flint --restore 12                   # restore backup #12 in place
flint --restore 12 --to old-world    # extract backup #12 into a separate folder
```

## Automatic Scheduled Backups

Automatic backups are disabled by default (`every_minutes = 0`) and have zero overhead when off. Configure retention in `flint.toml`:

```toml
[backup]
every_minutes = 60     # interval while players are online; 0 = manual only
keep_last = 24         # keep the 24 most recent automatic backups
keep_days = 7          # plus 1 daily backup for 7 days
keep_weeks = 4         # plus 1 weekly backup for 4 weeks
folder = "backups"     # output directory (grouped per world)
```

Manual backups are never pruned automatically, and the last three pre-restore safety backups are retained.

> **Off-site copies:** Local backups won't protect against disk failure. Point `folder` at another volume or sync it off-machine (safe to copy while Flint is running). Note that `flint.toml`, `plugins/`, `ops.json`/`whitelist.json`/`banned-*.json`, `linked-accounts.json`, and `nethernet-key.pem` live outside the world folder and are not included in world backups.

## Good to Know

- Live restores require matching Minecraft version, terrain settings, and data packs. If those differ, Flint refuses safely and tells you to stop the server and use `flint --restore`.
- Restores are crash-safe: if power cuts mid-restore, the world stays intact or finishes restoring cleanly on next boot.
- Backups skip automatically if disk space runs low so normal world saves always take priority.

## How It Works

- **Consistent snapshot:** Between two ticks, Flint flushes small metadata files and marks dirty in-memory chunks as copy-on-write, then immediately resumes ticking. On-disk chunks about to be overwritten are preserved until the backup reader copies them.
- **Deduplicated storage:** Region headers record per-chunk timestamps, so backups only read chunks modified since the last snapshot (unchanged regions read only their 8 KB header). Manifests live in `backups/<world>/NNNNNN.backup` (written last so interrupted backups never appear) pointing to checksummed content blobs in `backups/<world>/data/`.
- **Live restore:** Files unpack beside the active world while players keep playing; once ready, Flint swaps the world in via the same handoff path used by [live updates](live-updates.md).

## How It Is Tested <a id="how-it-is-checked"></a>

Unit tests (`src/backup/`, `src/game/sim/backup_tests.rs`, `src/world/region.rs`), cross-edition live-restore bots (`tools/backup_bot.py` + `tools/bedrock_tests/bbackup.js` with 3 Java and 2 Bedrock players across dimensions), and cross-platform CI checks (`.github/scripts/restore.sh` on Linux, macOS, and Windows).
