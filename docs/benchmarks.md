# Benchmarks

Flint next to Mojang's own server (vanilla) and the fastest other servers for the same version of
Minecraft, measured again every week. This page is written by
[`bench/compare.py`](../bench/compare.py); the numbers behind it are in [`benchmarks/`](benchmarks). Big
redstone machines, blasts, floods and crowds of mobs have a page of their own:
[stress scenes](stress.md).
The same on a desktop computer: [benchmarks-desktop.md](benchmarks-desktop.md).

## 2026-12-24, Minecraft 26.4.1

- **Flint:** development build of commit 9855b4b7 (70 MB download)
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
| Starting up, new superflat world | **0.11 s** | 14.4 s | 20.0 s | 17.2 s | 19.1 s | 17.8 s | 0.20 s |
| Starting up, new normal world | **0.06 s** | 18.0 s | 24.4 s | 20.9 s | 25.9 s | 22.3 s | 0.23 s |
| Until the first player is in the new normal world | **0.68 s** | 21.4 s | 29.9 s | 27.3 s | 31.6 s | 32.0 s | 1.5 s |
| Memory, superflat world | **42 MB** | 1,058 MB | 1,148 MB | 1,378 MB | 1,386 MB | 1,403 MB | 76 MB |
| Memory, normal world | **57 MB** | 1,092 MB | 1,171 MB | 1,388 MB | 1,439 MB | 1,416 MB | 77 MB |
| CPU, normal world | **0.9 %** | 1.5 % | 1.9 % | 4.4 % | 6.1 % | 5.1 % | 1.3 % |

### Normal world, 25 players join a new world at once

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| World around a player loaded after | **2.7 s** | 25.1 s | 19.8 s | 26.7 s | 33.1 s | 28.3 s | 8.2 s |
| CPU | **27 %** | 363 % | 353 % | 318 % | 357 % | 297 % | 113 % |
| Memory | **117 MB** | 1,304 MB | 1,429 MB | 1,572 MB | 1,570 MB | 1,580 MB | 270 MB |
| Time per tick, average | **6.0 ms** | 37.2 ms | 40.6 ms | 31.7 ms | 36.9 ms | 28.3 ms | 17.9 ms |
| Time per tick, slowest 5 % | **12.0 ms** | 89.1 ms | 128 ms | 80.2 ms | 101 ms | n/a | 48.0 ms |
| Sent to the players | 2.7 MB/s | 3.3 MB/s | 3.6 MB/s | 3.6 MB/s | 3.4 MB/s | 3.6 MB/s | 2.9 MB/s |

### Normal world, 100 players near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **38 %** | 316 % | 357 % | 309 % | 303 % | 343 % | 284 % |
| Memory | **126 MB** | 1,476 MB | 2,591 MB | 1,875 MB | 1,714 MB | 2,404 MB | 620 MB |
| Time per tick, average | **8.8 ms** | 89.7 ms | 199 ms | 121 ms | 109 ms | 280 ms | 76.6 ms |
| Time per tick, slowest 5 % | **12.5 ms** | 282 ms | 962 ms | 421 ms | 558 ms | n/a | 648 ms |
| Sent to the players | 13.0 MB/s | 10.6 MB/s | 9.8 MB/s | 12.8 MB/s | 12.4 MB/s | 16.8 MB/s | 13.9 MB/s |

### Normal world, 10 players flying apart over new land (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **241 %** | 337 % | 345 % | 202 % (land missing) | 206 % (land missing) | 198 % (land missing) | 277 % |
| Memory, peak | **323 MB** | 1,725 MB | 2,452 MB | 2,052 MB | 1,923 MB | 2,556 MB | 769 MB |
| Time per tick, average | **15.6 ms** | 29.6 ms | 29.1 ms | 15.4 ms | 15.1 ms | 14.2 ms | 32.4 ms |
| Time per tick, slowest 5 % | **33.7 ms** | 62.1 ms | 62.2 ms | 32.0 ms | 28.5 ms | n/a | 55.0 ms |
| Sent to the players | 1.0 MB/s | 0.9 MB/s | 1.1 MB/s | 0.7 MB/s | 0.7 MB/s | 0.7 MB/s | 1.0 MB/s |
| Chunks sent | 181 a second | 76 a second | 92 a second | 18 a second | 24 a second | 20 a second | 145 a second |

### Superflat world, 100 players walking near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Joining takes (median) | **5.0 ms** | 792 ms | 2,484 ms | 1,992 ms | 2,306 ms | 2,606 ms | 30.0 ms |
| CPU | **30 %** | 278 % | 319 % | 302 % | 303 % | 294 % | 179 % |
| Memory | **65 MB** | 1,360 MB | 1,466 MB | 1,601 MB | 1,583 MB | 1,593 MB | 314 MB |
| Time per tick, average | **6.6 ms** | 23.9 ms | 33.6 ms | 47.1 ms | 52.9 ms | 92.1 ms | 36.0 ms |
| Time per tick, slowest 5 % | **9.9 ms** | 65.3 ms | 165 ms | 252 ms | 280 ms | n/a | 49.9 ms |
| Sent to the players | 4.3 MB/s | 5.8 MB/s | 5.4 MB/s | 10.1 MB/s | 8.8 MB/s | 10.7 MB/s | 6.6 MB/s |

### Superflat world, 50 players running apart (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **60 %** | 191 % | 259 % | 211 % | 214 % | 188 % | 173 % |
| Memory | **72 MB** | 1,539 MB | 1,834 MB | 1,708 MB | 1,719 MB | 1,754 MB | 388 MB |
| Time per tick, average | **9.7 ms** | 37.9 ms | 51.9 ms | 43.7 ms | 47.3 ms | 45.8 ms | 116 ms |
| Time per tick, slowest 5 % | **17.6 ms** | 67.7 ms | 116 ms | 107 ms | 120 ms | n/a | 279 ms |
| Sent to the players | 1.1 MB/s | 1.4 MB/s | 1.5 MB/s | 2.3 MB/s | 2.3 MB/s | 2.4 MB/s | 1.2 MB/s |
| Chunks sent | 891 a second | 416 a second | 682 a second | 865 a second | 855 a second | 868 a second | 873 a second |

Too busy to follow its players, so that it kept moving them back to where it last saw them:

- Vanilla, 100 players on a normal world: about 29 times per player
- Fabric with mods, 100 players on a superflat world: about 10 times per player (in 1 of 3 rounds)
- Fabric with mods, 100 players on a normal world: about 16 times per player (in 1 of 3 rounds)
- Paper, 100 players on a normal world: about 11 times per player (in 1 of 3 rounds)
- Paper, 100 players on a superflat world: about 11 times per player (in 1 of 3 rounds)
- Purpur, 100 players on a normal world: about 14 times per player
- Canvas, 10 players flying: about 39 times per player

## Next to a library: Minestom

[Minestom](https://minestom.net) is not a server to play vanilla on but a library to build one of your
own with, and it is known for being light. It brings no mobs, no crafting, no redstone, no terrain, no
furnaces or chests that work and no saved worlds: whoever uses it writes what their game needs. So it
stands apart here, with a [server of 80 lines](../bench/minestom/Flat.java) that has vanilla's
superflat world and nothing else, and only with players who walk about on it. Flint runs its whole
game meanwhile, mobs included.

| | Flint | Minestom |
|---|---:|---:|
| Starting up, new superflat world | **0.11 s** | 3.5 s |
| Memory with nobody online | **42 MB** | 364 MB |
| CPU, 100 players walking | **30 %** | 40 % |
| Memory, 100 players walking | **65 MB** | 880 MB |
| Time per tick, average, 100 players walking | 6.6 ms | **1.9 ms** |
| Time per tick, slowest 5 %, 100 players walking | 9.9 ms | **3.0 ms** |
| Sent to the players, 100 players walking | 4.3 MB/s | 5.2 MB/s |
| CPU, 50 players running apart | **60 %** | 208 % |
| Memory, 50 players running apart | **72 MB** | 940 MB |
| Time per tick, average, 50 players running apart | **9.7 ms** | 74.9 ms |
| Time per tick, slowest 5 %, 50 players running apart | **17.6 ms** | 182 ms |
| Sent to the players, 50 players running apart | 1.1 MB/s | 0.6 MB/s |

## Not measured

What a table does not show, it says nothing about. Missing for Minecraft 26.4.1:

- **Folia:** no build for 26.4.1 yet.
- **Leaf, Pufferfish, Leaves, Gale, DivineMC** (made from Paper) and **Luminol** (made from Folia): none has
  a build for 26.4 yet.
- **Horizon** (made from Purpur by one person) has a build; the servers it is made from stand for it.
- **SteelMC** (written in Rust, like Flint): its newest build is for 26.3, and it says itself that
  survival mode is not finished.
- **Forge and NeoForge:** made for mods that add to the game, not for speed.

## Over time

100 players near spawn on a normal world: CPU, memory and average time per tick. The cloud lends out
machines with different processors, so only the servers within a row can be compared.

| Date | Processor | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---|---:|---:|---:|---:|---:|---:|---:|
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
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.80GHz), 16 GB of memory, Ubuntu 24.04.5 LTS, kernel 6.18.44.
  It is a virtual machine in the cloud, and the bots run on it too. Each server was measured 3 times, taking turns, and the tables show the median.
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
