# Stress scenes: a desktop computer

Big machines, blasts, floods and crowds on Flint and other servers. This page is written
by [`tools/benchmarks/stress.py`](../tools/benchmarks/stress.py); the numbers behind it, with memory and data sent, are in
[`stress/desktop/`](stress/desktop). How the servers do with many players is on the [benchmark page](benchmarks-desktop.md).
The same on a virtual machine in the cloud: [stress.md](stress.md).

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
| Nothing built, 10 players in the air | **0.1 ms** | 1.6 ms | 0.8 ms | 1.3 ms | 1.2 ms | 0.7 ms |
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers) | **3.6 ms** | 14.7 ms | 6.0 ms | 11.3 ms | 11.4 ms | 15.6 ms |
| 225 squares of 64 redstone dust, switched on and off 3 times a second | **2.5 ms** | 178 ms (4.7 ticks a second) | 7.0 ms | 169 ms (5.3 ticks a second) | 165 ms (5.5 ticks a second) | 164 ms (5.3 ticks a second) |
| 12,400 repeaters passing signals on | **5.2 ms** | 10.4 ms | 10.2 ms | 11.6 ms | 12.5 ms | 13.9 ms |
| 517 pistons moving rows of 10 slime blocks | **5.1 ms** | 11.4 ms | 7.2 ms | 8.4 ms | 8.6 ms | 13.4 ms |
| 961 copper bulbs going on and off | **1.7 ms** | 4.3 ms | 2.4 ms | 2.9 ms | 2.9 ms | 5.3 ms |
| 15,376 hoppers passing items round | **1.2 ms** | 4.7 ms | 4.0 ms | 4.8 ms | 5.0 ms | 9.1 ms |
| Storage hall at rest: 17,672 hoppers between 35,344 chests | **0.2 ms** | 10.9 ms | 1.8 ms | 10.9 ms | 13.3 ms | 19.9 ms |
| 11,844 furnaces smelting | **0.6 ms** | 5.3 ms | 4.0 ms | 5.8 ms | 6.2 ms | 7.1 ms (work not done) |
| 3,100 stacks of items in running water | **5.0 ms** | 53.3 ms (16.8 ticks a second) | 16.4 ms | 13.4 ms | 13.7 ms | 9.4 ms |
| 529 minecarts going round | **1.5 ms** | 6.2 ms | 3.5 ms | 3.6 ms | 3.6 ms | 3.1 ms |
| 35,344 wheat plants, growing 33 times as fast | **2.0 ms** | 11.2 ms | 9.8 ms | 7.2 ms | 7.3 ms | 10.0 ms |

## Crowds of mobs

Average time per tick. A server that cannot keep up runs slower than the 20 ticks a second the game should have: then the speed it reached stands behind.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 1,000 animals on a meadow | **2.8 ms** | 17.6 ms | 12.0 ms | 8.3 ms | 8.8 ms | 10.3 ms |
| 400 cows in a pen of 20 by 20 | **1.9 ms** | 14.6 ms | 6.0 ms | 5.2 ms | 5.4 ms | 5.0 ms |
| 300 zombies after 16 villagers behind glass | **1.4 ms** | 7.1 ms | 4.5 ms | 4.0 ms | 4.2 ms | 5.9 ms |
| 150 villagers with beds and work | **1.6 ms** | 8.2 ms | 4.7 ms | 6.0 ms | 6.2 ms | 3.8 ms |

## Blasts, sand and floods

The slowest tick of all, which is the hitch players feel. The second table has the CPU over the first 12 seconds.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **20.6 ms** | 156 ms | 73.7 ms | 65.2 ms | 80.3 ms | 88.8 ms |
| 1,000 TNT in a hill, setting each other off | **15.6 ms** | 250 ms | 52.1 ms | 22.5 ms (not finished) | 24.5 ms (not finished) | 111 ms |
| 5,000 blocks of sand falling | **27.3 ms** | 358 ms | 44.6 ms | 80.2 ms | 85.6 ms | 1,405 ms |
| 225 springs flooding the land | **22.7 ms** | 231 ms | 104 ms | 182 ms | 174 ms | 139 ms |

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 100 TNT going off at once in a hill | **2 %** | 30 % | 21 % | 17 % | 20 % | 16 % |
| 1,000 TNT in a hill, setting each other off | **4 %** | 69 % | 28 % | 34 % (not finished) | 33 % (not finished) | 29 % |
| 5,000 blocks of sand falling | **4 %** | 60 % | 25 % | 33 % | 32 % | 31 % |
| 225 springs flooding the land | **3 %** | 34 % | 16 % | 21 % | 21 % | 17 % |

## Building

CPU in percent of one core. (Flint carries out commands and clicks between its ticks and the others within them, so times per tick would not be fair here.)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 32,768 blocks changed twice a second | **4 %** | 62 % | 23 % | 27 % | 27 % | 28 % |
| 50 players placing and breaking 10 blocks a second each | **7 %** | 245 % | 150 % | 125 % | 123 % | 18 % |

## Did they all do the same work?

Two kinds of proof: machines are run tick by tick and their blocks compared with vanilla's after
each of 64 ticks, and what is left at the end of a scene is counted. Blasts and mobs have chance
in them, so small differences there are normal.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|
| 162 redstone machines (counters, 2,268 pistons, 1,944 lamps, hoppers): ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 62 of 64 |
| 225 squares of 64 redstone dust, switched on and off 3 times a second: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 12,400 repeaters passing signals on: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 517 pistons moving rows of 10 slime blocks: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 961 copper bulbs going on and off: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 15,376 hoppers passing items round: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 11,844 furnaces smelting: ticks just as in vanilla | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 | 64 of 64 |
| 11,844 furnaces smelting: furnaces that made 3 or 4 ingots in 30 seconds | 49 of 49 | 49 of 49 | 49 of 49 | 49 of 49 | 49 of 49 | 0 of 49 |
| 3,100 stacks of items in running water: still there | 3,100 | 3,100 | 3,100 | 3,100 | 3,100 | 3,100 |
| 529 minecarts going round: still there | 529 | 529 | 529 | 529 | 529 | 529 |
| 100 TNT going off at once in a hill: TNT still to go off | 0 | 0 | 0 | 0 | 0 | 0 |
| 100 TNT going off at once in a hill: blocks there at the end | 19,330 | 19,370 | 19,350 | 19,362 | 19,354 | 19,352 |
| 1,000 TNT in a hill, setting each other off: TNT still to go off | 0 | 0 | 0 | 209 | 220 | 0 |
| 1,000 TNT in a hill, setting each other off: blocks there at the end | 13,403 | 12,513 | 12,997 | 14,584 | 14,704 | 12,639 |
| 5,000 blocks of sand falling: blocks still falling | 0 | 0 | 0 | 0 | 0 | 0 |
| 5,000 blocks of sand falling: blocks there at the end | 5,000 | 5,000 | 5,000 | 5,000 | 5,000 | 5,000 |
| 225 springs flooding the land: blocks there at the end | 26,775 | 26,775 | 26,775 | 26,775 | 26,775 | 26,775 |
| 1,000 animals on a meadow: still there | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 |
| 400 cows in a pen of 20 by 20: still there | 400 | 400 | 400 | 400 | 400 | 400 |
| 300 zombies after 16 villagers behind glass: still there | 300 | 300 | 300 | 300 | 300 | 300 |
| 150 villagers with beds and work: still there | 150 | 150 | 150 | 150 | 150 | 150 |
| 35,344 wheat plants, growing 33 times as fast: plants that have grown after 30 seconds | 207 of 256 | 210 of 256 | 200 of 256 | 215 of 256 | 209 of 256 | 201 of 256 |
| 32,768 blocks changed twice a second: blocks there at the end | 0 | 0 | 0 | 0 | 0 | 0 |
| 50 players placing and breaking 10 blocks a second each: blocks there at the end | 226 | 214 | 199 | 180 | 211 | 202 |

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
- **Same machine:** 6 cores, 12 threads (AMD Ryzen 5 5500), 31 GB of memory, Bazzite, kernel 7.3.9, CPU governor "powersave", a desktop computer.
  Players and server share it.

To run it yourself: `tools/benchmarks/compare.py setup`, then `tools/benchmarks/stress.py check`, `run` and `report`.
