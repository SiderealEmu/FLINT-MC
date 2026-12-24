# Backups

Flint takes backups of its own world, while people play. Each one shows a single moment, is
whole by itself, and costs only the room of what has changed since the one before. Taking one
holds the game for a moment nobody notices (3 to 6 ms in our tests, and about one tick, 40 to
60 ms, while four players flew into new land at full speed on a machine with four cores). Going back to one keeps everybody connected, on Java and
on Bedrock.

## Using it

In the game (for operators of level 4), at the server's console or over RCON:

| Command | What it does |
| --- | --- |
| `/backup now [name]` | takes one; it stays until you delete it |
| `/backup list` | lists them, the newest first (`/backup list all`: every one) |
| `/backup restore <number>` | takes the world back to one, after you confirm it |
| `/backup delete <number>` | deletes one |

A restore takes back everything in the world's folder: the land in all dimensions, mobs, what
players carry and where they are, scores, the time of day. The world as it is just before is
backed up first, so a restore can be taken back as well. Players see the world change around
them and are put where they were at that moment; who was not in it yet starts at the spawn.

With the server off, the same works from a command line:

```
flint --backups                      list them
flint --backup "before the update"   take one
flint --restore 12                   take the world back to number 12
flint --restore 12 --to old-world    make a copy of it in another folder instead
```

## Taking them by itself

In `flint.toml`:

```toml
[backup]
every_minutes = 60     # one an hour while somebody plays; 0 = only when asked
keep_last = 24         # of those taken by themselves: how many of the last stay,
keep_days = 7          # one of each of so many days,
keep_weeks = 4         # and one of each of so many weeks
folder = "backups"     # where they go (a folder in it for each world)
```

It is off at first. Nothing of it runs then, and it costs nothing. Backups you asked for never
go by themselves, and of those made before a restore the last three stay.

Backups on the same disk do not help when the disk breaks. Set `folder` to another disk, or
copy the folder away; it is safe to copy while the server runs.

## Good to know

- A restore into a running server needs the same data packs and terrain settings as now, and a
  backup of the same game version. If they differ, Flint says so and changes nothing: stop the
  server and use `flint --restore`.
- On Windows, stop the server for a restore and use `flint --restore`. A restore into a running
  server hands the players over as a [live update](live-updates.md) does, which works on Windows, but
  the restore itself has not been tried there. Backups are taken all the same.
- Settings (`flint.toml`), operators, bans, the allow list, plugins and their data are not part
  of the world and not in the backup.
- If a restore is interrupted, by a power cut for example, the world is either as it was or the
  restore finishes at the next start.
- With too little space on the disk no backup is taken; the world's own saves come first.

## How it works

- **The moment.** Between two ticks the game writes its small files, marks every chunk that is
  in memory and changed as held, and goes on. Held chunks are copied only when the game next
  changes one. What is on the disk stays readable as it was: before a chunk is written over,
  the old one is kept until the backup has read it.
- **What is new.** Region files note when each chunk was written. A backup looks at those notes
  and reads only chunks written since the last backup; a region nobody has written in is not
  opened at all beyond its first 8 KB.
- **The files.** `backups/<world>/000012.backup` lists what is in a backup, and
  `backups/<world>/data/` holds the chunks and files, each once, with a checksum. A backup's
  own file is written last, so one that was cut short does not exist.
- **Cleaning up.** When backups are deleted, what only they needed goes too, and data files
  that are mostly unused are written anew without it.
- **Going back.** Everything is unpacked beside the world while the game goes on. Then the game
  stops, a new Flint process takes over the connections as in a live update, moves the
  files into place and opens the world.

## How it is checked

- Unit tests (`src/backup`, `src/game/sim/backup_tests.rs`, `src/world/region.rs`): a backup shows
  its moment although the game writes over all of it right after, backups there and back, what is
  deleted and what stays, one that is called off.
- [`tools/backup_bot.py`](../tools/backup_bot.py) with
  [`bbackup.js`](../tools/bedrock_tests/bbackup.js): three Java and two Bedrock players on a real
  server, some of them in the Nether, stay connected while the world goes back to a backup and
  forward again; blocks, chests, mobs, things carried and places are compared.
