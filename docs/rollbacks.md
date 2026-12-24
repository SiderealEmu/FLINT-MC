# History and rollbacks

Flint can keep a history of who changed what in the world, show it, and take back what one player
did or what happened in an area. Everything else stays as it is, everybody plays on, and it works
the same for players on Java and on Bedrock.

It is off at first, and costs nothing then. To turn it on, in `flint.toml`:

```toml
[history]
enabled = true
keep_days = 30         # what is older goes; 0 = nothing ever does
folder = "history"     # where it is kept (a file in it for each world)
```

Only what happens from then on is in it.

## Using it

In the game (for operators of level 3 and up); those that need no place also at the server's
console and over RCON:

| Command | What it does |
| --- | --- |
| `/history inspect` | from now on, clicking a block tells what happened to it and leaves it as it is; the same again to stop. With a block in your hand, a right click asks about the place it would go to. |
| `/history near [blocks]` | the latest changes around you (10 blocks if you say nothing) |
| `/history player <name>` | the latest changes of one player |
| `/rollback player <name> <time>` | takes back what a player did in that time, everywhere |
| `/rollback player <name> <time> <blocks>` | the same, but only so many blocks around you |
| `/rollback area <blocks> <time>` | takes back everything around you, whoever did it |
| `/rollback undo` | puts back what the last rollback took away |

A time is written like `30m`, `2h` or `1d12h`. What did it can be asked for like a player, with a
`#`: `/history player #creeper`, `/rollback player #fire 1h`.

## What is in it

- Blocks placed, broken and changed by players: by hand, with buckets, flint and steel or bone
  meal, and with commands such as `/fill`. What a broken chest, sign or banner held comes back
  with it.
- Things put into chests, barrels, hoppers and other containers, or taken out.
- What was written on signs.
- What explosions broke. TNT counts as the doing of whoever lit it, a creeper as its own
  (`#creeper`).
- What fire burned (`#fire`), and what endermen carried off and other mobs broke.
- Animals, villagers and golems that were killed, and by whom; paintings, item frames and what is
  in them, armor stands, boats and minecarts that were put up or broken.

Not in it are things that go on by themselves: water and lava flowing, plants growing, falling
sand, redstone, doors opening, hoppers moving things.

## Good to know

- Where somebody else has changed a place since, taking back what one player did leaves that place
  alone. Flint says how many such places there were. `/rollback area` takes back everybody's.
  (A chest others have used since is no such place: only what that player took or put in counts.)
- Stolen things go back into the chest, but are not taken out of the thief's pockets, and what
  dropped out of a broken chest is not gathered up.
- A rollback changes up to 1,000 places in a tick, so that nobody notices it in the game's speed.
  Chunks far from everybody are loaded for it.
- One rollback takes back up to two million changes. For more, take a shorter time or fewer blocks.
- After going back to a [backup](backups.md), the history says of everything later that it was
  taken back, because the world no longer shows it.
- [Live updates](live-updates.md) keep it: the new version goes on in the same file.

## How it works

The game notes down each change with whoever is acting at that moment, and hands it to a thread of
its own, which writes what comes in a second together into an SQLite file (about 60 bytes for a
block). The game itself never waits for that file. For a rollback the same thread works out how
each place was before, from the last change to the first, and the game then makes it so, a part of
it in each tick. What a rollback changes is noted as well, which is what makes `/rollback undo`
possible.
