# Record & Replay a Whole Game

Flint can write down everything that reaches a running game from outside, and play the same game again from that file: the same ticks, the same mobs, the same dice. If a single mob stands a hair's breadth elsewhere, the replay stops and says at which tick.

This is not the in-game [replay feature](replays.md), which records what a player *saw*. A journal records what the game was *given*, and runs the real game again. It is meant for two things:

- **Finding bugs.** A game that went wrong can be run again, as often as you like, until the cause is found.
- **Several machines for one world.** A partner machine that has a copy of the land and the journal since then can take over when the first one fails. See [elastic scaling](elastic-scaling.md).

It is off unless you ask for it, and a server that keeps no journal runs as fast as before.

## Using It

```sh
flint --journal game.journal          # run the server and write its game down
flint --replay-journal game.journal   # play it again, and compare
```

- The journal ends with the server. An existing file is never overwritten: the next one gets `-2`, `-3` and so on.
- The replay unpacks the world as it was at the beginning into `game.journal-again/`, plays as fast as it can and opens no ports. It ends with exit code `0` if the same world came of it and `2` if not.
- The world is compared every 20 ticks: every entity's place, speed and health, every set of dice, the players with what they carry.
- Settings such as `tick_threads` may differ between the two: one core and many give the same game.

**What it costs.** With 50 walking players, recording made no difference to tick time or CPU that could be told from noise, and the file grew by about 120 kB a second. New land is most of a journal: 12 players flying over land nobody had seen wrote about 0.8 MB a second. (Measured on a cloud machine with 4 vCPUs.)

> [!WARNING]
> A journal holds what players said and did, and their IP addresses. Passwords and keys from `flint.toml` are left out, but give the file only to people you trust.

## What Is Not Covered

| What | What happens |
| --- | --- |
| Plugins | The journal ends, with a line in the log, as soon as plugins run: what they do cannot be played again yet |
| A chat filter service (`text_filtering_config`) | No journal is kept |
| `/rollback` | The journal ends there |
| A live update (`upgrade`) | The journal ends there |
| Backups made meanwhile | Passed over; they change nothing in the world |
| Data packs edited on disk before a `/reload` | The replay has the packs as they were at the start, so it can differ |
| What players are sent | Not compared yet, only the world |

Use the same Flint build for both. Another version, or another kind of processor, may calculate something differently.

## How It Works

The game is a row of *turns*: a message from a player, a tick, and a few smaller ones in between. Whatever comes from outside is let in only at known places, and written down there (`src/journal`, `src/game/sim/journaled.rs`):

- **Messages** from players and the console, in the order the game took them.
- **Land.** Chunks are read and generated on other threads and finish at any time. With a journal they wait in a hall (`src/world/gate.rs`) until the next turn begins. A chunk the game must have at once is written down with the turn that asked for it.
- **Structures** of chunks that are not in memory (`src/world/sites.rs`), and mobs read from disk.
- **The clock.** Each turn has one time of day and one reading of the running clock, and everything in it sees those.
- **Dice.** The seed is written down once. All dice follow from it, UUIDs included.
- **What hangs on how long things took.** Levels and areas tick one after another for a while when they kept waiting for each other, and new mobs get other numbers then. Each tick's decision is written down.
- **Answers from outside**, such as whether a joining player was still there when the game answered.

In a replay the same turns are played with the same things handed in at the same places. Chunks come from the journal, so nothing is generated again.

Game code that adds a new source of time, chance or outside answers has to go through `crate::journal` (`date`, `outside`, `told`), or a replay will differ. The tests in `src/game/sim/journaled_tests.rs` play games twice and name the first thing that is not the same. With `KEEP=/tmp/x` set they compare after every turn and write both states to files.
