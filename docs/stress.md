# Stress scenes

Big machines, blasts, floods and crowds on Flint and other servers. This page is written
by [`bench/stress.py`](../bench/stress.py); the numbers behind it, with memory and data sent, are in
[`stress/`](stress). How the servers do with many players is on the [benchmark page](benchmarks.md).

Measured on 2026-12-24, Minecraft 26.4.1, 3 rounds (the tables show the median):

- **Flint:** development build of commit 5118cfde
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 88 (beta), Java 25.0.5.1
- **Pumpkin:** nightly build of commit 782b55bc

A server keeps up with the game as long as a tick takes less than 50 ms. The best of each row that
kept up is bold.

## Redstone and other machines

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Nothing built, 10 players in the air | **0.3 ms** | 2.3 ms | 2.6 ms | 1.3 ms |
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers) | **10.9 ms** | 22.6 ms | 16.9 ms | 29.7 ms |
| 225 squares of 64 redstone dust, switched on and off 3 times a second | 70.2 ms (10.1 ticks a second) | 174 ms (3.4 ticks a second) | 176 ms (4.4 ticks a second) | 171 ms (2.5 ticks a second) |
| 12,400 repeaters passing signals on | **10.9 ms** | 14.1 ms | 14.2 ms | 21.2 ms |
| 517 pistons moving rows of 10 slime blocks | 14.2 ms | 14.6 ms | **12.4 ms** | 23.8 ms |
| 961 copper bulbs going on and off | 8.1 ms | 4.5 ms | **4.0 ms** | 9.3 ms |
| 15,376 hoppers passing items round | **2.5 ms** | 7.2 ms | 7.0 ms | 10.6 ms |
| Storage hall at rest: 17,672 hoppers between 35,344 chests | **0.6 ms** | 14.7 ms | 15.8 ms | 11.0 ms |
| 11,844 furnaces smelting | **3.8 ms** | 8.3 ms | 8.1 ms | 3.8 ms (work not done) |
| 3,100 stacks of items in running water | **7.7 ms** | 24.4 ms | 17.2 ms | 24.1 ms |
| 529 minecarts going round | **3.3 ms** | 6.2 ms | 6.0 ms | 5.9 ms |
| 35,344 wheat plants, growing 33 times as fast | **9.7 ms** | 18.6 ms | 10.9 ms | 10.3 ms |

## Crowds of mobs

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| 1,000 animals on a meadow | **4.8 ms** | 20.1 ms | 14.7 ms | 16.5 ms |
| 400 cows in a pen of 20 by 20 | **3.2 ms** | 10.6 ms | 7.1 ms | 9.6 ms |
| 300 zombies after 16 villagers behind glass | **2.4 ms** | 9.4 ms | 6.7 ms | 9.0 ms |
| 150 villagers with beds and work | **2.5 ms** | 10.4 ms | 9.3 ms | 5.3 ms |

## Blasts, sand and floods

The slowest tick of all, which is the hitch players feel. The second table has the CPU over the first 12 seconds.

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **42.5 ms** | 218 ms | 99.8 ms | 168 ms |
| 1,000 TNT in a hill, setting each other off | **60.3 ms** | 254 ms | 28.3 ms (not finished) | 184 ms |
| 5,000 blocks of sand falling | **71.1 ms** | 663 ms | 105 ms | 1,854 ms |
| 225 springs flooding the land | **78.7 ms** | 386 ms | 268 ms | 219 ms |

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **4 %** | 26 % | 31 % | 14 % |
| 1,000 TNT in a hill, setting each other off | **8 %** | 50 % | 41 % (not finished) | 43 % |
| 5,000 blocks of sand falling | **6 %** | 50 % | 37 % | 39 % |
| 225 springs flooding the land | **6 %** | 42 % | 33 % | 17 % |

## Building

CPU in percent of one core. (Flint carries out commands and clicks between its ticks and the others within them, so times per tick would not be fair here.)

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| 32,768 blocks changed twice a second | **16 %** | 58 % | 34 % | 32 % |
| 50 players placing and breaking 10 blocks a second each | **18 %** | 102 % | 105 % | 19 % |

## Did they all do the same work?

Two kinds of proof: machines are run tick by tick and their blocks compared with vanilla's after
each of 64 ticks, and what is left at the end of a scene is counted. Blasts and mobs have chance
in them, so small differences there are normal.

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers): ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 60 of 64 |
| 225 squares of 64 redstone dust, switched on and off 3 times a second: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 12,400 repeaters passing signals on: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 59 of 64 |
| 517 pistons moving rows of 10 slime blocks: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 961 copper bulbs going on and off: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 15,376 hoppers passing items round: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 11,844 furnaces smelting: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 11,844 furnaces smelting: furnaces that made 3 or 4 ingots in 30 seconds | 49 of 49 | 49 of 49 | 49 of 49 | 0 of 49 |
| 3,100 stacks of items in running water: still there | 3,100 | 3,100 | 3,100 | 3,100 |
| 529 minecarts going round: still there | 529 | 529 | 529 | 529 |
| 100 TNT going off at once in a hill: TNT still to go off | 0 | 0 | 0 | 0 |
| 100 TNT going off at once in a hill: blocks there at the end | 19,351 | 19,351 | 19,336 | 19,368 |
| 1,000 TNT in a hill, setting each other off: TNT still to go off | 0 | 0 | 216 | 0 |
| 1,000 TNT in a hill, setting each other off: blocks there at the end | 13,138 | 13,521 | 14,294 | 14,245 |
| 5,000 blocks of sand falling: blocks still falling | 0 | 0 | 0 | 0 |
| 5,000 blocks of sand falling: blocks there at the end | 5,000 | 5,000 | 5,000 | 5,000 |
| 225 springs flooding the land: blocks there at the end | 26,775 | 26,775 | 26,775 | 26,775 |
| 1,000 animals on a meadow: still there | 1,000 | 1,000 | 1,000 | 1,000 |
| 400 cows in a pen of 20 by 20: still there | 400 | 400 | 400 | 400 |
| 300 zombies after 16 villagers behind glass: still there | 300 | 300 | 300 | 300 |
| 150 villagers with beds and work: still there | 150 | 150 | 150 | 150 |
| 35,344 wheat plants, growing 33 times as fast: plants that have grown after 30 seconds | 200 of 256 | 217 of 256 | 218 of 256 | 224 of 256 |
| 32,768 blocks changed twice a second: blocks there at the end | 0 | 0 | 0 | 0 |
| 50 players placing and breaking 10 blocks a second each: blocks there at the end | 208 | 200 | 216 | 209 |

## How it is measured

- Every scene is built by commands on a superflat world around the spawn point, while the game is
  frozen, and ten players in creative mode hover 45 blocks over it.
- Lasting scenes run for 9 seconds and are then measured for 12. A blast or a flood is done
  once to warm up, and measured from its first tick the second time.
- Times per tick come from each server's own `tick query`, CPU from the system.
- One server runs all scenes in a row, so Java has compiled most of what it needs. All servers use
  their default settings. Paper's leave out some of the work for mobs far from players and set
  off at most 100 TNT a tick, which spreads a big blast out.
- "Work not done": the check above found less than half of what vanilla got done.
- **Not here:** Folia and Canvas have no `tick` command to freeze and step the game with, and Minestom
  has no redstone, mobs or blasts of its own.
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.10GHz), 16 GB of memory, a virtual machine in the cloud.
  Players and server share it.

To run it yourself: `bench/compare.py setup`, then `bench/stress.py check`, `run` and `report`.
