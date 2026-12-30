# Benchmarks: a desktop computer

Flint next to Mojang's own server (vanilla) and the fastest other servers for the same version of
Minecraft, on a desktop computer. This page is written by
[`bench/compare.py`](../bench/compare.py); the numbers behind it are in [`benchmarks/desktop/`](benchmarks/desktop). Big
redstone machines, blasts, floods and crowds of mobs have a page of their own:
[stress scenes](stress.md).
The same on a virtual machine in the cloud: [benchmarks.md](benchmarks.md).

## 2026-12-24, Minecraft 26.4.1

- **Flint:** development build of commit c67d1124 (70 MB download)
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Fabric with mods:** 26.4.1, Fabric 0.20.1 with Lithium 0.27.1, Concurrent Chunk Management Engine 0.4.2-alpha.0.175, ScalableLux 0.3.0-alpha.0.11, Very Many Players 0.2.0, FerriteCore 9.0.0, Alternate Current 1.9.0, ServerCore 1.6.2, Fabric API 0.170.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 90 (beta), Java 25.0.5.1
- **Purpur:** 26.4.1 build 2668 (experimental), Java 25.0.5.1
- **Canvas:** 26.4.1 build 1068 (alpha), Java 25.0.5.1
- **Pumpkin:** nightly build of commit a8c53eb2
- **Minestom:** 2026.12.17a-26.4.1, Java 25.0.5.1

CPU is in percent of one core, so 100 % is one core fully busy. A server keeps up with the game
as long as a tick takes less than 50 ms. The best of each row is bold.
Chunks are 16 blocks wide. "Land missing": the server sent travelling players less than half of the
chunks that came into their view (131 a second for the 10 who fly, 656 a second for the 50 who run),
so they moved into nothing. That saves a server most of the work, so it cannot be the best of such a row.

### Starting up, with nobody online

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up, new superflat world | **0.02 s** | 6.1 s | 9.4 s | 7.6 s | 8.1 s | 7.7 s | 0.03 s |
| Starting up, new normal world | **0.02 s** | 7.2 s | 10.4 s | 8.5 s | 9.0 s | 8.6 s | 0.03 s |
| Until the first player is in the new normal world | **0.16 s** | 8.7 s | 11.8 s | 10.0 s | 10.6 s | 10.2 s | 0.27 s |
| Memory, superflat world | **54 MB** | 1,095 MB | 1,197 MB | 1,409 MB | 1,444 MB | 1,418 MB | 91 MB |
| Memory, normal world | **70 MB** | 1,192 MB | 1,230 MB | 1,462 MB | 1,463 MB | 1,461 MB | 93 MB |
| CPU, normal world | **0.2 %** | 0.6 % | 0.6 % | 1.7 % | 2.1 % | 2.1 % | 1.3 % |

### Normal world, 25 players join a new world at once

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| World around a player loaded after | **0.1 s** | 5.8 s | 3.9 s | 5.7 s | 5.7 s | 5.9 s | 0.9 s |
| CPU | **12 %** | 197 % | 153 % | 105 % | 100 % | 94 % | 54 % |
| Memory | **146 MB** | 1,481 MB | 1,557 MB | 1,605 MB | 1,630 MB | 1,662 MB | 307 MB |
| Time per tick, average | **2.5 ms** | 12.6 ms | 7.4 ms | 8.0 ms | 8.0 ms | 11.2 ms | 6.0 ms |
| Time per tick, slowest 5 % | **3.1 ms** | 22.9 ms | 14.3 ms | 15.0 ms | 16.3 ms | n/a | 9.7 ms |
| Sent to the players | 2.8 MB/s | 4.3 MB/s | 4.7 MB/s | 4.6 MB/s | 4.7 MB/s | 4.7 MB/s | 3.2 MB/s |

### Normal world, 100 players near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **19 %** | 504 % | 480 % | 421 % | 420 % | 282 % | 188 % |
| Memory | **154 MB** | 1,568 MB | 1,709 MB | 2,393 MB | 2,084 MB | 1,772 MB | 450 MB |
| Time per tick, average | **4.3 ms** | 78.7 ms | 23.1 ms | 27.7 ms | 26.8 ms | 35.0 ms | 13.4 ms |
| Time per tick, slowest 5 % | **4.8 ms** | 131 ms | 31.1 ms | 46.7 ms | 51.1 ms | n/a | 18.2 ms |
| Sent to the players | 13.0 MB/s | 18.8 MB/s | 34.0 MB/s | 38.0 MB/s | 38.4 MB/s | 39.1 MB/s | 14.7 MB/s |

### Normal world, 10 players flying apart over new land (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **156 %** | 390 % | 311 % | 230 % | 223 % | 243 % | 165 % |
| Memory, peak | **364 MB** | 2,141 MB | 1,946 MB | 2,426 MB | 2,288 MB | 2,324 MB | 609 MB |
| Time per tick, average | **5.0 ms** | 22.6 ms | 15.6 ms | 17.5 ms | 18.2 ms | 14.7 ms | 12.6 ms |
| Time per tick, slowest 5 % | **17.0 ms** | 44.0 ms | 31.4 ms | 30.8 ms | 30.5 ms | n/a | 23.8 ms |
| Sent to the players | 1.0 MB/s | 1.2 MB/s | 1.6 MB/s | 1.2 MB/s | 1.2 MB/s | 1.2 MB/s | 1.1 MB/s |
| Chunks sent | 180 a second | 171 a second | 268 a second | 185 a second | 180 a second | 170 a second | 180 a second |

### Superflat world, 100 players walking near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Joining takes (median) | **1.0 ms** | 126 ms | 195 ms | 107 ms | 105 ms | 152 ms | 9.0 ms |
| CPU | **15 %** | 416 % | 298 % | 283 % | 283 % | 177 % | 126 % |
| Memory | **80 MB** | 1,406 MB | 1,656 MB | 1,609 MB | 1,621 MB | 1,623 MB | 336 MB |
| Time per tick, average | **3.0 ms** | 30.5 ms | 11.3 ms | 12.0 ms | 11.7 ms | 24.6 ms | 12.4 ms |
| Time per tick, slowest 5 % | **4.0 ms** | 39.1 ms | 21.0 ms | 20.0 ms | 18.4 ms | n/a | 15.1 ms |
| Sent to the players | 4.4 MB/s | 6.8 MB/s | 7.4 MB/s | 13.1 MB/s | 13.1 MB/s | 13.1 MB/s | 6.5 MB/s |

### Superflat world, 50 players running apart (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **36 %** | 202 % | 195 % | 131 % | 134 % | 107 % | 166 % |
| Memory | **89 MB** | 1,511 MB | 1,799 MB | 1,710 MB | 1,720 MB | 1,727 MB | 369 MB |
| Time per tick, average | **4.7 ms** | 32.1 ms | 29.5 ms | 23.2 ms | 23.3 ms | 23.4 ms | 45.8 ms |
| Time per tick, slowest 5 % | **7.6 ms** | 48.4 ms | 54.8 ms | 47.6 ms | 41.0 ms | n/a | 86.8 ms |
| Sent to the players | 1.1 MB/s | 1.6 MB/s | 1.7 MB/s | 2.3 MB/s | 2.5 MB/s | 2.4 MB/s | 1.4 MB/s |
| Chunks sent | 896 a second | 533 a second | 1,016 a second | 885 a second | 875 a second | 887 a second | 881 a second |

## Next to a library: Minestom

[Minestom](https://minestom.net) is not a server to play vanilla on but a library to build one of your
own with, and it is known for being light. It brings no mobs, no crafting, no redstone, no terrain, no
furnaces or chests that work and no saved worlds: whoever uses it writes what their game needs. So it
stands apart here, with a [server of 80 lines](../bench/minestom/Flat.java) that has vanilla's
superflat world and nothing else, and only with players who walk about on it. Flint runs its whole
game meanwhile, mobs included.

| | Flint | Minestom |
|---|---:|---:|
| Starting up, new superflat world | **0.02 s** | 1.5 s |
| Memory with nobody online | **54 MB** | 456 MB |
| CPU, 100 players walking | **15 %** | 30 % |
| Memory, 100 players walking | **80 MB** | 857 MB |
| Time per tick, average, 100 players walking | 3.0 ms | **0.8 ms** |
| Time per tick, slowest 5 %, 100 players walking | 4.0 ms | **1.0 ms** |
| Sent to the players, 100 players walking | 4.4 MB/s | 5.3 MB/s |
| CPU, 50 players running apart | **36 %** | 129 % |
| Memory, 50 players running apart | **89 MB** | 944 MB |
| Time per tick, average, 50 players running apart | 4.7 ms | **1.4 ms** |
| Time per tick, slowest 5 %, 50 players running apart | 7.6 ms | **3.7 ms** |
| Sent to the players, 50 players running apart | 1.1 MB/s | 0.6 MB/s |

## Not measured

What a table does not show, it says nothing about. Missing for Minecraft 26.4.1:

- **Folia:** no build for 26.4.1 yet.
- **Leaf, Pufferfish, Leaves, Gale, DivineMC** (made from Paper) and **Luminol** (made from Folia): none had a
  build for 26.4 on December 24, 2026.
- **Horizon** (made from Purpur by one person) has a build; the servers it is made from stand for it.
- **SteelMC** (written in Rust, like Flint): its newest build is for 26.3, and it says itself that
  survival mode is not finished.
- **Forge and NeoForge:** made for mods that add to the game, not for speed.

## Over time

100 players near spawn on a normal world: CPU, memory and average time per tick.

| Date | Processor | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| [2026-12-24](benchmarks/desktop/2026-12-24.json) | AMD Ryzen 5 5500 | 19 % · 154 MB · 4.3 ms | 504 % · 1,568 MB · 78.7 ms | 480 % · 1,709 MB · 23.1 ms | 421 % · 2,393 MB · 27.7 ms | 420 % · 2,084 MB · 26.8 ms | 282 % · 1,772 MB · 35.0 ms | 188 % · 450 MB · 13.4 ms |

## How it is measured

- **Same work for everyone.** Bots join over the network like real Java players, get every chunk
  in view and move around. All servers run in offline mode with view and simulation distance
  10 and the same seed, and each run starts on a new world. The other settings are the
  servers' own defaults, apart from the ones that would throw out or slow down a crowd of bots.
- **Starting up** ends when the server says that it is ready. That does not mean the same
  everywhere: some servers are ready while they still look for a new world's spawn point. The
  row for the first player is the time from the start until somebody who joins at once is in.
- **The builds people download:** Flint's development build, Pumpkin's nightly build and the newest
  build of the others, on Java with `-Xms1G -Xmx4G`. "Fabric with mods" is Mojang's server with the
  mods people add to make it faster, all that have a build for this version and work together.
- **Same machine:** 6 cores, 12 threads (AMD Ryzen 5 5500), 31 GB of memory, Bazzite, kernel 7.3.9-ogc1.1.fc45.x86_64, CPU governor "powersave".
  It is a desktop computer, and the bots run on it too. Each server was measured 3 times, taking turns, and the tables show the median.
  Whatever else ran on it used less than a quarter of one core meanwhile; if it was more, the
  server was measured again.
  Machines and days differ: compare the servers within one table first, and a server's own numbers
  from different days hardly at all.
- **A small machine.** A server that uses about as much CPU as the bots leave of the machine is
  out of breath. Its ticks take long because of that, and would take less on a bigger machine.
- **Not exactly the same game.** No feature of vanilla is known to be missing from Flint, but small
  differences remain ([what is left](../TODO.md)). Pumpkin lists parts of vanilla as still
  [in progress](https://github.com/Pumpkin-MC/Pumpkin#features). Paper and what is made from it
  change some of vanilla's rules to save time. The bots on this
  page only move: they do not fight, build or run farms. The [stress scenes](stress.md) show how
  the servers do with big machines, building and crowds of mobs.

To run it yourself: `bench/compare.py setup`, `run` and `report` (its first lines say what it needs).
