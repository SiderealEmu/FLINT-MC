# Stress scenes

Big machines, blasts, floods and crowds on Flint and other servers. This page is written
by [`bench/stress.py`](../bench/stress.py); the numbers behind it, with memory and data sent, are in
[`stress/`](stress). How the servers do with many players is on the [benchmark page](benchmarks.md).

Measured on 2026-12-24, Minecraft 26.4.1, 3 rounds (the tables show the median):

- **Flint:** development build of commit 9855b4b7
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Fabric with mods:** 26.4.1, Fabric 0.20.1 with Lithium 0.27.1, Concurrent Chunk Management Engine 0.4.2-alpha.0.175, ScalableLux 0.3.0-alpha.0.11, Very Many Players 0.2.0, FerriteCore 9.0.0, Alternate Current 1.9.0, ServerCore 1.6.2, Fabric API 0.170.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 90 (beta), Java 25.0.5.1
- **Purpur:** 26.4.1 build 2668 (experimental), Java 25.0.5.1
- **Pumpkin:** nightly build of commit a8c53eb2

A server keeps up with the game as long as a tick takes less than 50 ms. The best of each row that
kept up is bold.

## Redstone and other machines

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| Nothing built, 10 players in the air | **0.4 ms** | 5.3 ms | 2.0 ms | 4.8 ms | 5.0 ms | 2.2 ms |
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers) | **15.0 ms** | 42.2 ms | 17.1 ms | 34.0 ms | 33.5 ms (17.7 ticks a second) | 45.5 ms |
| 225 squares of 64 redstone dust, switched on and off 3 times a second | **7.4 ms** | 175 ms (2.0 ticks a second) | 17.9 ms | 188 ms (2.1 ticks a second) | 192 ms (2.4 ticks a second) | 168 ms (2.0 ticks a second) |
| 12,400 repeaters passing signals on | **21.1 ms** | 28.4 ms | 26.6 ms | 33.2 ms | 32.4 ms | 32.7 ms |
| 517 pistons moving rows of 10 slime blocks | **17.9 ms** | 28.1 ms | 19.8 ms | 23.6 ms | 23.9 ms | 37.8 ms |
| 961 copper bulbs going on and off | **5.2 ms** | 8.5 ms | 5.8 ms | 7.2 ms | 7.0 ms | 14.0 ms |
| 15,376 hoppers passing items round | **4.5 ms** | 11.4 ms | 7.0 ms | 12.4 ms | 12.7 ms | 18.8 ms |
| Storage hall at rest: 17,672 hoppers between 35,344 chests | **0.8 ms** | 23.6 ms | 5.8 ms | 24.8 ms | 25.4 ms | 31.2 ms |
| 11,844 furnaces smelting | **7.2 ms** | 13.7 ms | 8.2 ms | 16.4 ms | 15.9 ms | 8.5 ms (work not done) |
| 3,100 stacks of items in running water | **16.7 ms** | 37.9 ms (15.4 ticks a second) | 50.1 ms | 35.5 ms | 30.9 ms | 39.0 ms |
| 529 minecarts going round | **6.5 ms** | 10.7 ms | 8.2 ms | 10.7 ms | 10.5 ms | 9.5 ms |
| 35,344 wheat plants, growing 33 times as fast | **13.8 ms** | 25.9 ms | 25.2 ms | 17.3 ms | 17.3 ms | 15.9 ms |

## Crowds of mobs

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 1,000 animals on a meadow | **8.4 ms** | 33.8 ms | 26.6 ms | 25.2 ms | 21.6 ms | 29.0 ms |
| 400 cows in a pen of 20 by 20 | **5.5 ms** | 15.2 ms | 13.1 ms | 11.8 ms | 10.7 ms | 16.0 ms |
| 300 zombies after 16 villagers behind glass | **3.0 ms** | 16.9 ms | 10.7 ms | 12.4 ms | 11.9 ms | 17.0 ms |
| 150 villagers with beds and work | **4.8 ms** | 17.2 ms | 11.2 ms | 14.3 ms | 14.1 ms | 10.0 ms |

## Blasts, sand and floods

The slowest tick of all, which is the hitch players feel. The second table has the CPU over the first 12 seconds.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **81.7 ms** | 377 ms | 171 ms | 233 ms | 206 ms | 322 ms |
| 1,000 TNT in a hill, setting each other off | **176 ms** | 492 ms (15.2 ticks a second) | 191 ms | 51.0 ms (not finished) | 63.0 ms (not finished) | 404 ms (15.8 ticks a second) |
| 5,000 blocks of sand falling | **94.4 ms** | 236 ms (16.6 ticks a second) | 125 ms | 174 ms | 210 ms | 4,623 ms (12.4 ticks a second) |
| 225 springs flooding the land | **181 ms** | 553 ms | 371 ms | 535 ms (18.3 ticks a second) | 515 ms (18.6 ticks a second) | 400 ms |

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **6 %** | 52 % | 50 % | 49 % | 41 % | 22 % |
| 1,000 TNT in a hill, setting each other off | **18 %** | 86 % (15.2 ticks a second) | 69 % | 76 % (not finished) | 70 % (not finished) | 68 % (15.8 ticks a second) |
| 5,000 blocks of sand falling | **12 %** | 111 % (16.6 ticks a second) | 50 % | 77 % | 63 % | 75 % (12.4 ticks a second) |
| 225 springs flooding the land | **11 %** | 65 % | 35 % | 58 % (18.3 ticks a second) | 53 % (18.6 ticks a second) | 27 % |

## Building

CPU in percent of one core. (Flint carries out commands and clicks between its ticks and the others within them, so times per tick would not be fair here.)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 32,768 blocks changed twice a second | 28 % (16.9 ticks a second) | 100 % | 52 % | 68 % | 64 % | **48 %** |
| 50 players placing and breaking 10 blocks a second each | 36 % | 219 % | 175 % | 237 % | 229 % | **29 %** |

## Did they all do the same work?

Two kinds of proof: machines are run tick by tick and their blocks compared with vanilla's after
each of 64 ticks, and what is left at the end of a scene is counted. Blasts and mobs have chance
in them, so small differences there are normal.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers): ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 56 of 64 |
| 225 squares of 64 redstone dust, switched on and off 3 times a second: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 12,400 repeaters passing signals on: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 49 of 64 |
| 517 pistons moving rows of 10 slime blocks: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 61 of 64 |
| 961 copper bulbs going on and off: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 15,376 hoppers passing items round: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 11,844 furnaces smelting: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 63 of 64 |
| 11,844 furnaces smelting: furnaces that made 3 or 4 ingots in 30 seconds | 49 of 49 | 49 of 49 | 49 of 49 | 49 of 49 | 49 of 49 | 0 of 49 |
| 3,100 stacks of items in running water: still there | 3,100 | 3,100 | 3,100 | 3,100 | 3,100 | 3,100 |
| 529 minecarts going round: still there | 529 | 529 | 529 | 529 | 529 | 529 |
| 100 TNT going off at once in a hill: TNT still to go off | 0 | 0 | 0 | 0 | 0 | 0 |
| 100 TNT going off at once in a hill: blocks there at the end | 19,348 | 19,365 | 19,363 | 19,343 | 19,333 | 19,354 |
| 1,000 TNT in a hill, setting each other off: TNT still to go off | 0 | 0 | 0 | 220 | 218 | 0 |
| 1,000 TNT in a hill, setting each other off: blocks there at the end | 12,646 | 13,086 | 13,495 | 13,892 | 14,414 | 12,794 |
| 5,000 blocks of sand falling: blocks still falling | 0 | 0 | 0 | 0 | 0 | 0 |
| 5,000 blocks of sand falling: blocks there at the end | 5,000 | 5,000 | 5,000 | 5,000 | 5,000 | 5,000 |
| 225 springs flooding the land: blocks there at the end | 26,775 | 26,775 | 26,775 | 26,775 | 26,775 | 26,775 |
| 1,000 animals on a meadow: still there | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 |
| 400 cows in a pen of 20 by 20: still there | 400 | 400 | 400 | 400 | 400 | 400 |
| 300 zombies after 16 villagers behind glass: still there | 300 | 300 | 300 | 300 | 300 | 300 |
| 150 villagers with beds and work: still there | 150 | 150 | 150 | 150 | 150 | 150 |
| 35,344 wheat plants, growing 33 times as fast: plants that have grown after 30 seconds | 204 of 256 | 215 of 256 | 212 of 256 | 205 of 256 | 213 of 256 | 217 of 256 |
| 32,768 blocks changed twice a second: blocks there at the end | 0 | 0 | 0 | 0 | 0 | 0 |
| 50 players placing and breaking 10 blocks a second each: blocks there at the end | 180 | 189 | 210 | 202 | 194 | 201 |

What went wrong:

- Pumpkin, round 2, pistons: the server died: 22:06:27  INFO Flushing chunk data to disk for world...
22:06:27  INFO Flushing entity data to disk for world...
22:06:27  INFO Completed worlds
22:06:27  INFO Completed save!
22:06:27  INFO The server has stopped.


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
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.80GHz), 16 GB of memory, Ubuntu 24.04.5 LTS, kernel 6.18.44, a virtual machine in the cloud.
  Players and server share it.

To run it yourself: `bench/compare.py setup`, then `bench/stress.py check`, `run` and `report`.
