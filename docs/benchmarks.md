# Benchmarks

Flint next to Mojang's own server (vanilla) and the fastest other servers for the same version of
Minecraft, measured again every week. This page is written by
[`tools/benchmarks/compare.py`](../tools/benchmarks/compare.py); the numbers behind it are in [`benchmarks/`](benchmarks). Big
redstone machines, blasts, floods and crowds of mobs have a page of their own:
[stress scenes](stress.md).
The same on a desktop computer: [benchmarks-desktop.md](benchmarks-desktop.md).

## 2026-12-30, Minecraft 26.4.1

- **Flint:** development build of commit 4515d40b (88 MB download)
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Fabric with mods:** 26.4.1, Fabric 0.20.1 with Lithium 0.27.1, Concurrent Chunk Management Engine 0.4.2-alpha.0.175, ScalableLux 0.3.0-alpha.0.11, Very Many Players 0.2.0, FerriteCore 9.0.0, Alternate Current 1.9.0, ServerCore 1.6.2, Fabric API 0.170.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 94 (beta), Java 25.0.5.1
- **Purpur:** 26.4.1 build 2670 (experimental), Java 25.0.5.1
- **Canvas:** 26.4.1 build 1073 (beta), Java 25.0.5.1
- **Pumpkin:** nightly build of commit b2e8a213
- **Minestom:** 2026.12.17a-26.4.1, Java 25.0.5.1

CPU is in percent of one core, so 100 % is one core fully busy. A server keeps up with the game
as long as a tick takes less than 50 ms. The best of each row is bold.
Chunks are 16 blocks wide. "Land missing": the server sent travelling players less than half of the
chunks that came into their view (131 a second for the 10 who fly, 656 a second for the 50 who run),
so they moved into nothing. That saves a server most of the work, so it cannot be the best of such a row.

### Starting up, with nobody online

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up, new superflat world | **0.08 s** | 9.7 s | 14.8 s | 12.6 s | 14.1 s | 12.3 s | 0.17 s |
| Starting up, new normal world | **0.04 s** | 10.7 s | 16.7 s | 14.8 s | 15.0 s | 14.5 s | 0.05 s |
| Until the first player is in the new normal world | **0.25 s** | 14.8 s | 18.3 s | 18.0 s | 18.2 s | 20.5 s | 0.77 s |
| Memory, superflat world | **21 MB** | 1,042 MB | 1,142 MB | 1,372 MB | 1,370 MB | 1,336 MB | 81 MB |
| Memory, normal world | **26 MB** | 1,086 MB | 1,174 MB | 1,396 MB | 1,420 MB | 1,380 MB | 87 MB |
| CPU, normal world | **1.0 %** | 1.5 % | 2.3 % | 4.3 % | 4.9 % | 1.7 % | 2.8 % |

### Normal world, 25 players join a new world at once

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| World around a player loaded after | **0.1 s** | 15.2 s | 12.8 s | 16.5 s | 15.2 s | 17.1 s | 4.0 s |
| CPU | **15 %** | 241 % | 245 % | 194 % | 184 % | 196 % | 58 % |
| Memory | **93 MB** | 1,339 MB | 1,468 MB | 1,566 MB | 1,590 MB | 1,559 MB | 292 MB |
| Time per tick, average | **3.9 ms** | 22.6 ms | 21.8 ms | 18.8 ms | 17.2 ms | 20.2 ms | 15.2 ms |
| Time per tick, slowest 5 % | **5.4 ms** | 75.2 ms | 78.1 ms | 61.1 ms | 55.1 ms | n/a | 29.3 ms |
| Sent to the players | 1.1 MB/s | 3.9 MB/s | 4.1 MB/s | 4.3 MB/s | 4.2 MB/s | 4.2 MB/s | 3.0 MB/s |

### Normal world, 100 players near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **27 %** | 329 % | 354 % | 319 % | 314 % | 326 % | 170 % |
| Memory | **101 MB** | 1,529 MB | 2,528 MB | 1,832 MB | 1,911 MB | 2,501 MB | 532 MB |
| Time per tick, average | **5.9 ms** | 73.6 ms | 57.4 ms | 64.9 ms | 47.3 ms | 75.3 ms | 38.9 ms |
| Time per tick, slowest 5 % | **8.0 ms** | 216 ms | 297 ms | 300 ms | 289 ms | n/a | 60.9 ms |
| Sent to the players | 6.2 MB/s | 15.5 MB/s | 22.3 MB/s | 25.5 MB/s | 27.6 MB/s | 29.2 MB/s | 14.7 MB/s |

### Normal world, 10 players flying apart over new land (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **96 %** | 307 % | 342 % | 210 % | 217 % | 220 % | 226 % |
| Memory, peak | **204 MB** | 1,814 MB | 2,321 MB | 2,019 MB | 2,140 MB | 2,593 MB | 793 MB |
| Time per tick, average | **8.4 ms** | 33.1 ms | 33.5 ms | 21.4 ms | 21.4 ms | 18.0 ms | 30.2 ms |
| Time per tick, slowest 5 % | **26.1 ms** | 63.2 ms | 61.6 ms | 37.8 ms | 32.8 ms | n/a | 52.9 ms |
| Sent to the players | 0.6 MB/s | 1.0 MB/s | 1.5 MB/s | 1.0 MB/s | 0.9 MB/s | 0.9 MB/s | 1.1 MB/s |
| Chunks sent | 160 a second | 116 a second | 243 a second | 70 a second | 70 a second | 74 a second | 181 a second |

### Superflat world, 100 players walking near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Joining takes (median) | **2.0 ms** | 315 ms | 1,024 ms | 631 ms | 417 ms | 853 ms | 12.0 ms |
| CPU | **24 %** | 234 % | 249 % | 285 % | 256 % | 234 % | 100 % |
| Memory | **60 MB** | 1,352 MB | 1,470 MB | 1,590 MB | 1,569 MB | 1,540 MB | 330 MB |
| Time per tick, average | **4.7 ms** | 18.9 ms | 20.8 ms | 22.2 ms | 19.1 ms | 37.3 ms | 30.0 ms |
| Time per tick, slowest 5 % | **6.2 ms** | 52.8 ms | 62.6 ms | 52.9 ms | 38.9 ms | n/a | 38.8 ms |
| Sent to the players | 4.0 MB/s | 7.0 MB/s | 7.0 MB/s | 12.2 MB/s | 12.7 MB/s | 12.6 MB/s | 6.5 MB/s |

### Superflat world, 50 players running apart (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **50 %** | 171 % (land missing) | 234 % | 169 % | 160 % | 145 % | 151 % |
| Memory | **64 MB** | 1,515 MB | 1,727 MB | 1,714 MB | 1,700 MB | 1,641 MB | 439 MB |
| Time per tick, average | **8.4 ms** | 40.3 ms | 47.3 ms | 36.2 ms | 35.1 ms | 36.1 ms | 83.3 ms |
| Time per tick, slowest 5 % | **13.2 ms** | 65.6 ms | 91.0 ms | 78.4 ms | 73.7 ms | n/a | 176 ms |
| Sent to the players | 1.0 MB/s | 1.5 MB/s | 1.6 MB/s | 2.3 MB/s | 2.3 MB/s | 2.4 MB/s | 1.4 MB/s |
| Chunks sent | 787 a second | 327 a second | 782 a second | 872 a second | 892 a second | 872 a second | 870 a second |

Too busy to follow its players, so that it kept moving them back to where it last saw them:

- Vanilla, 100 players on a normal world: about 11 times per player (in 2 of 3 rounds)

## Next to a library: Minestom

[Minestom](https://minestom.net) is not a server to play vanilla on but a library to build one of your
own with, and it is known for being light. It brings no mobs, no crafting, no redstone, no terrain, no
furnaces or chests that work and no saved worlds: whoever uses it writes what their game needs. So it
stands apart here, with a [server of 80 lines](../tools/benchmarks/minestom/Flat.java) that has vanilla's
superflat world and nothing else, and only with players who walk about on it. Flint runs its whole
game meanwhile, mobs included.

| | Flint | Minestom |
|---|---:|---:|
| Starting up, new superflat world | **0.08 s** | 2.3 s |
| Memory with nobody online | **21 MB** | 368 MB |
| CPU, 100 players walking | **24 %** | 40 % |
| Memory, 100 players walking | **60 MB** | 810 MB |
| Time per tick, average, 100 players walking | 4.7 ms | **1.6 ms** |
| Time per tick, slowest 5 %, 100 players walking | 6.2 ms | **2.2 ms** |
| Sent to the players, 100 players walking | 4.0 MB/s | 5.2 MB/s |
| CPU, 50 players running apart | **50 %** | 194 % |
| Memory, 50 players running apart | **64 MB** | 922 MB |
| Time per tick, average, 50 players running apart | **8.4 ms** | 35.5 ms |
| Time per tick, slowest 5 %, 50 players running apart | **13.2 ms** | 110 ms |
| Sent to the players, 50 players running apart | 1.0 MB/s | 0.6 MB/s |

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

100 players near spawn on a normal world: CPU, memory and average time per tick. The cloud lends out
machines with different processors, so only the servers within a row can be compared.

| Date | Processor | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| [2026-12-30](benchmarks/2026-12-30.json) | Intel Xeon @ 2.10GHz | 27 % · 101 MB · 5.9 ms | 329 % · 1,529 MB · 73.6 ms | 354 % · 2,528 MB · 57.4 ms | 319 % · 1,832 MB · 64.9 ms | 314 % · 1,911 MB · 47.3 ms | 326 % · 2,501 MB · 75.3 ms | 170 % · 532 MB · 38.9 ms |
| [2026-12-24](benchmarks/2026-12-24.json) | Intel Xeon @ 2.80GHz | 38 % · 126 MB · 8.8 ms | 316 % · 1,476 MB · 89.7 ms | 357 % · 2,591 MB · 199 ms | 309 % · 1,875 MB · 121 ms | 303 % · 1,714 MB · 109 ms | 343 % · 2,404 MB · 280 ms | 284 % · 620 MB · 76.6 ms |
| [2026-12-23](benchmarks/2026-12-23.json) | Intel Xeon @ 2.10GHz | 25 % · 245 MB · 6.7 ms | 336 % · 1,685 MB · 80.9 ms | n/a | 313 % · 1,866 MB · 51.2 ms | n/a | n/a | 177 % · 550 MB · 28.9 ms |
| [2026-12-21](benchmarks/2026-12-21.json) | unknown | 33 % · 350 MB · 9.0 ms | 327 % · 1,771 MB · 34.2 ms | n/a | 324 % · 2,186 MB · 31.7 ms | n/a | n/a | 137 % · 524 MB · 22.0 ms |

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
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.10GHz), 16 GB of memory, Ubuntu 24.04.5 LTS, kernel 6.18.44.
  It is a virtual machine in the cloud, and the bots run on it too. Each server was measured 3 times, taking turns, and the tables show the median.
  Whatever else ran on it used less than a quarter of one core meanwhile; if it was more, the
  server was measured again.
  Machines and days differ: compare the servers within one table first, and a server's own numbers
  from different days hardly at all.
- **A small machine.** A server that uses about as much CPU as the bots leave of the machine is
  out of breath. Its ticks take long because of that, and would take less on a bigger machine.
- **Not exactly the same game.** No feature of vanilla is known to be missing from Flint, but small
  differences remain ([what is left](TODO.md)). Pumpkin lists parts of vanilla as still
  [in progress](https://github.com/Pumpkin-MC/Pumpkin#features). Paper and what is made from it
  change some of vanilla's rules to save time. The bots on this
  page only move: they do not fight, build or run farms. The [stress scenes](stress.md) show how
  the servers do with big machines, building and crowds of mobs.

To run it yourself: `tools/benchmarks/compare.py setup`, `run` and `report` (its first lines say what it needs).
