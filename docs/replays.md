# Replays and spectating

Flint can record the game on the server and play it back inside the game, and an operator can look
through another player's eyes live. Java and Bedrock players can both be recorded, and both can
watch. Nobody installs anything.

## Record

- `/replay start` records everyone who is online, and whoever joins later.
- `/replay start duel Ann Bob` records only Ann and Bob, under the name `duel`.
- `/replay stop` ends the recording.

The server console can do this too. To have Flint record by itself whenever somebody is online, set
`automatic = true` under `[replays]` in `flint.toml`. It then starts a new file every hour and
deletes its own old files by the limits you set. It never deletes a recording you started yourself.

## Watch

Type `/replay` for a menu with all recordings. On Bedrock it is a normal form, so it works on
phones and with a controller. You then stand in a copy of the world as it was, as a spectator, while
the recording plays around you. When you leave, you are back where you were, with the game mode you
had. That also holds if you disconnect or the server stops in the middle.

While you watch, `/replay` opens the controls. The same as commands:

| Command | What it does |
| --- | --- |
| `/replay play <name>` | Watch a recording |
| `/replay pause`, `resume` | Stop and go on |
| `/replay speed 0.5` | Slower or faster, from 0.1 to 20 |
| `/replay back 10`, `skip 1:00` | Wind back or ahead by a time |
| `/replay jump 12:30` | Go to a time |
| `/replay restart` | Go to the beginning |
| `/replay follow <player>` | See what that player saw; sneak to fly about again |
| `/replay join <player>` | Watch together with somebody, at the same moment |
| `/replay leave` | Go back to the game |
| `/replay list`, `delete <name>` | See or delete recordings |

On Java you can also click a player in the recording to see through their eyes.

## Watch somebody live

`/watch <player>` shows you what that player sees right now, also when they go to another dimension.
Players who are not spectators themselves can't see you. Sneak to fly about near them, and
`/watch stop` takes you back to where you were.

## Who may use it

Operators of level 2 and higher. Recordings hold public chat and everything people did, so keep the
folder to those who should see it.

## What is in a recording

The land around each recorded player (8 chunks each way unless you change it), every block that
changes in it, players with their skins, armour and movements, mobs, items, sounds, particles, the
time, the weather and public chat. Private messages, inventories, open chests, boss bars, the world
border and scoreboards are not recorded.

Recordings are files in the `replays` folder. Each one is written a few seconds at a time, so if the
server crashes, only the last seconds are missing. A recording can be watched by a server of the same
Minecraft version it was made with.

## What it costs

With no recording running, nothing measurable. Measured with 100 walking players on a flat world and
4 cores (December 24, 2026): recording all of them took 1 to 2% of one core and 11 MB of memory on
top, and about 6 MB of disk a minute. Land with hills and caves takes more room than flat land.

## Settings

```toml
[replays]
folder = "replays"
chunks = 8            # land kept around each recorded player, in chunks (2 to 32)
automatic = false     # record by itself while anyone is online
keep_days = 7         # automatic recordings are deleted after this many days (0: never)
max_size_mb = 10240   # and when all of them take more room than this (0: no limit)
```
