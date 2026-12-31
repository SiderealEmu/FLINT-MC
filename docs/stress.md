# Stress scenes

Big machines, blasts, floods and crowds on Flint and other servers. This page is written
by [`tools/benchmarks/stress.py`](../tools/benchmarks/stress.py); the numbers behind it, with memory and data sent, are in
[`stress/`](stress). How the servers do with many players is on the [benchmark page](benchmarks.md).
The same on a desktop computer: [stress-desktop.md](stress-desktop.md).

Measured on 2026-12-30, Minecraft 26.4.1, 3 rounds (the tables show the median):

- **Flint:** development build of commit 4515d40b
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Fabric with mods:** 26.4.1, Fabric 0.20.1 with Lithium 0.27.1, Concurrent Chunk Management Engine 0.4.2-alpha.0.175, ScalableLux 0.3.0-alpha.0.11, Very Many Players 0.2.0, FerriteCore 9.0.0, Alternate Current 1.9.0, ServerCore 1.6.2, Fabric API 0.170.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 94 (beta), Java 25.0.5.1
- **Purpur:** 26.4.1 build 2670 (experimental), Java 25.0.5.1
- **Pumpkin:** nightly build of commit b2e8a213

A server keeps up with the game as long as a tick takes less than 50 ms. The best of each row that
kept up is bold.

## Redstone and other machines

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| Nothing built, 10 players in the air | **0.4 ms** | 3.2 ms | 1.6 ms | 3.5 ms | 3.1 ms | 2.8 ms |
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers) | **5.7 ms** | 22.6 ms | 10.6 ms | 19.6 ms | 18.2 ms | 31.8 ms |
| 225 squares of 64 redstone dust, switched on and off 3 times a second | **4.0 ms** | 179 ms (3.8 ticks a second) | 10.3 ms | 183 ms (4.2 ticks a second) | 176 ms (4.4 ticks a second) | 174 ms (2.5 ticks a second) |
| 12,400 repeaters passing signals on | **7.8 ms** | 17.9 ms | 16.2 ms | 19.9 ms | 17.7 ms | 27.2 ms |
| 517 pistons moving rows of 10 slime blocks | **7.7 ms** | 16.8 ms | 11.6 ms | 16.1 ms | 14.6 ms | 27.7 ms |
| 961 copper bulbs going on and off | **2.9 ms** | 5.6 ms | 4.1 ms | 4.8 ms | 4.6 ms | 12.2 ms |
| 15,376 hoppers passing items round | **2.1 ms** | 7.7 ms | 6.1 ms | 8.8 ms | 8.9 ms | 20.6 ms |
| Storage hall at rest: 17,672 hoppers between 35,344 chests | **0.6 ms** | 15.2 ms | 3.5 ms | 17.9 ms | 20.4 ms | 38.5 ms |
| 11,844 furnaces smelting | **1.4 ms** | 9.4 ms | 6.1 ms | 10.3 ms | 11.1 ms | 14.7 ms (work not done) |
| 3,100 stacks of items in running water | **6.9 ms** | 28.3 ms | 22.0 ms | 20.3 ms | 19.6 ms | 39.5 ms |
| 529 minecarts going round | **2.5 ms** | 7.9 ms | 6.8 ms | 7.2 ms | 7.2 ms | 8.8 ms |
| 35,344 wheat plants, growing 33 times as fast | **3.4 ms** | 16.2 ms | 16.0 ms | 12.6 ms | 13.3 ms | 20.7 ms |

## Crowds of mobs

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 1,000 animals on a meadow | **6.0 ms** | 22.3 ms | 19.4 ms | 15.6 ms | 16.0 ms | 20.5 ms |
| 400 cows in a pen of 20 by 20 | **3.3 ms** | 11.4 ms | 9.2 ms | 9.1 ms | 8.7 ms | 13.0 ms |
| 300 zombies after 16 villagers behind glass | **2.8 ms** | 11.9 ms | 7.8 ms | 8.4 ms | 9.2 ms | 12.9 ms |
| 150 villagers with beds and work | **3.1 ms** | 13.2 ms | 8.7 ms | 12.5 ms | 12.6 ms | 9.2 ms |

## Blasts, sand and floods

The slowest tick of all, which is the hitch players feel. The second table has the CPU over the first 12 seconds.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **23.7 ms** | 192 ms | 95.2 ms | 129 ms | 108 ms | 159 ms |
| 1,000 TNT in a hill, setting each other off | **20.6 ms** | 277 ms | 91.1 ms | 30.0 ms (not finished) | 31.0 ms (not finished) | 252 ms |
| 5,000 blocks of sand falling | **41.1 ms** | 959 ms | 75.7 ms | 191 ms | 119 ms | 2,059 ms |
| 225 springs flooding the land | **37.7 ms** | 358 ms | 187 ms | 262 ms | 312 ms | 209 ms |

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **5 %** | 30 % | 23 % | 32 % | 36 % | 17 % |
| 1,000 TNT in a hill, setting each other off | **7 %** | 63 % | 41 % | 50 % (not finished) | 51 % (not finished) | 38 % |
| 5,000 blocks of sand falling | **8 %** | 66 % | 29 % | 49 % | 45 % | 42 % |
| 225 springs flooding the land | **6 %** | 47 % | 26 % | 37 % | 39 % | 20 % |

## Building

CPU in percent of one core. (Flint carries out commands and clicks between its ticks and the others within them, so times per tick would not be fair here.)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 32,768 blocks changed twice a second | **8 %** | 66 % | 32 % | 41 % | 46 % | 38 % |
| 50 players placing and breaking 10 blocks a second each | **17 %** | 175 % | 117 % | 129 % | 168 % | 25 % |

## Did they all do the same work?

Two kinds of proof: machines are run tick by tick and their blocks compared with vanilla's after
each of 64 ticks, and what is left at the end of a scene is counted. Blasts and mobs have chance
in them, so small differences there are normal.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers): ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 60 of 64 |
| 225 squares of 64 redstone dust, switched on and off 3 times a second: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 12,400 repeaters passing signals on: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 57 of 64 |
| 517 pistons moving rows of 10 slime blocks: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 961 copper bulbs going on and off: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 15,376 hoppers passing items round: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 11,844 furnaces smelting: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 63 of 64 |
| 11,844 furnaces smelting: furnaces that made 3 or 4 ingots in 30 seconds | 49 of 49 | 49 of 49 | 49 of 49 | 49 of 49 | 49 of 49 | 0 of 49 |
| 3,100 stacks of items in running water: still there | 3,100 | 3,100 | 3,100 | 3,100 | 3,100 | 3,100 |
| 529 minecarts going round: still there | 529 | 529 | 529 | 529 | 529 | 529 |
| 100 TNT going off at once in a hill: TNT still to go off | 0 | 0 | 0 | 0 | 0 | 0 |
| 100 TNT going off at once in a hill: blocks there at the end | 19,353 | 19,310 | 19,345 | 19,361 | 19,347 | 19,329 |
| 1,000 TNT in a hill, setting each other off: TNT still to go off | 0 | 0 | 0 | 226 | 208 | 0 |
| 1,000 TNT in a hill, setting each other off: blocks there at the end | 12,659 | 12,854 | 13,355 | 15,538 | 14,575 | 13,232 |
| 5,000 blocks of sand falling: blocks still falling | 0 | 0 | 0 | 0 | 0 | 0 |
| 5,000 blocks of sand falling: blocks there at the end | 5,000 | 5,000 | 5,000 | 5,000 | 5,000 | 5,000 |
| 225 springs flooding the land: blocks there at the end | 26,775 | 26,775 | 26,775 | 26,775 | 26,775 | 26,775 |
| 1,000 animals on a meadow: still there | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 |
| 400 cows in a pen of 20 by 20: still there | 400 | 400 | 400 | 400 | 400 | 400 |
| 300 zombies after 16 villagers behind glass: still there | 300 | 300 | 300 | 300 | 300 | 300 |
| 150 villagers with beds and work: still there | 150 | 150 | 150 | 150 | 150 | 150 |
| 35,344 wheat plants, growing 33 times as fast: plants that have grown after 30 seconds | 214 of 256 | 211 of 256 | 213 of 256 | 218 of 256 | 207 of 256 | 213 of 256 |
| 32,768 blocks changed twice a second: blocks there at the end | 0 | 0 | 0 | 0 | 0 | 0 |
| 50 players placing and breaking 10 blocks a second each: blocks there at the end | 197 | 175 | 195 | 200 | 209 | 201 |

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
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.10GHz), 16 GB of memory, Ubuntu 24.04.5 LTS, kernel 6.18.44, a virtual machine in the cloud.
  Players and server share it.

To run it yourself: `tools/benchmarks/compare.py setup`, then `tools/benchmarks/stress.py check`, `run` and `report`.
