# Benchmarks: a desktop computer

Flint next to Mojang's own server (vanilla) and the fastest other servers for the same version of
Minecraft, on a desktop computer. This page is written by
[`tools/benchmarks/compare.py`](../tools/benchmarks/compare.py); the numbers behind it are in [`benchmarks/desktop/`](benchmarks/desktop). Big
redstone machines, blasts, floods and crowds of mobs have a page of their own:
[stress scenes](stress-desktop.md).
The same on a virtual machine in the cloud: [benchmarks.md](benchmarks.md).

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
| Starting up, new superflat world | **0.03 s** | 6.0 s | 9.3 s | 7.6 s | 8.2 s | 7.5 s | **0.03 s** |
| Starting up, new normal world | **0.03 s** | 7.5 s | 10.4 s | 8.6 s | 8.9 s | 8.6 s | **0.03 s** |
| Until the first player is in the new normal world | **0.12 s** | 8.7 s | 11.8 s | 9.8 s | 10.4 s | 9.9 s | 0.25 s |
| Memory, superflat world | **34 MB** | 1,095 MB | 1,208 MB | 1,416 MB | 1,444 MB | 1,380 MB | 110 MB |
| Memory, normal world | **40 MB** | 1,190 MB | 1,239 MB | 1,452 MB | 1,480 MB | 1,445 MB | 112 MB |
| CPU, normal world | **0.3 %** | 0.5 % | 0.6 % | 1.9 % | 2.1 % | 0.5 % | 2.6 % |

### Normal world, 25 players join a new world at once

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| World around a player loaded after | **0.0 s** | 5.7 s | 3.9 s | 5.7 s | 5.6 s | 5.8 s | 0.9 s |
| CPU | **8.3 %** | 192 % | 155 % | 104 % | 103 % | 88 % | 44 % |
| Memory | **116 MB** | 1,498 MB | 1,576 MB | 1,615 MB | 1,627 MB | 1,622 MB | 339 MB |
| Time per tick, average | **2.1 ms** | 12.2 ms | 7.3 ms | 8.2 ms | 8.1 ms | 10.7 ms | 6.0 ms |
| Time per tick, slowest 5 % | **3.0 ms** | 25.1 ms | 13.7 ms | 14.6 ms | 14.0 ms | n/a | 10.2 ms |
| Sent to the players | 1.1 MB/s | 4.3 MB/s | 4.6 MB/s | 4.7 MB/s | 4.7 MB/s | 4.7 MB/s | 3.2 MB/s |

### Normal world, 100 players near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **16 %** | 506 % | 480 % | 431 % | 426 % | 291 % | 132 % |
| Memory | **122 MB** | 1,565 MB | 1,921 MB | 2,214 MB | 2,257 MB | 1,741 MB | 480 MB |
| Time per tick, average | **3.5 ms** | 79.0 ms | 22.7 ms | 28.1 ms | 28.0 ms | 34.7 ms | 16.4 ms |
| Time per tick, slowest 5 % | **4.0 ms** | 134 ms | 29.6 ms | 54.4 ms | 47.7 ms | n/a | 22.8 ms |
| Sent to the players | 6.1 MB/s | 18.8 MB/s | 34.3 MB/s | 37.8 MB/s | 38.0 MB/s | 39.2 MB/s | 14.8 MB/s |

### Normal world, 10 players flying apart over new land (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **78 %** | 384 % | 332 % | 235 % | 206 % | 242 % | 210 % |
| Memory, peak | **206 MB** | 2,346 MB | 2,210 MB | 2,381 MB | 2,400 MB | 2,281 MB | 648 MB |
| Time per tick, average | **3.9 ms** | 22.0 ms | 17.7 ms | 19.0 ms | 17.1 ms | 15.7 ms | 13.9 ms |
| Time per tick, slowest 5 % | **9.0 ms** | 42.1 ms | 35.7 ms | 33.3 ms | 31.2 ms | n/a | 26.1 ms |
| Sent to the players | 0.6 MB/s | 1.2 MB/s | 1.6 MB/s | 1.2 MB/s | 1.2 MB/s | 1.3 MB/s | 1.1 MB/s |
| Chunks sent | 158 a second | 169 a second | 274 a second | 178 a second | 179 a second | 180 a second | 180 a second |

### Superflat world, 100 players walking near spawn

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Joining takes (median) | **1.0 ms** | 113 ms | 184 ms | 106 ms | 103 ms | 157 ms | 9.0 ms |
| CPU | **14 %** | 420 % | 298 % | 288 % | 282 % | 181 % | 83 % |
| Memory | **79 MB** | 1,398 MB | 1,623 MB | 1,608 MB | 1,621 MB | 1,577 MB | 365 MB |
| Time per tick, average | **2.7 ms** | 30.1 ms | 11.8 ms | 11.7 ms | 11.6 ms | 24.0 ms | 14.6 ms |
| Time per tick, slowest 5 % | **3.2 ms** | 39.6 ms | 19.4 ms | 19.1 ms | 20.8 ms | n/a | 17.1 ms |
| Sent to the players | 4.0 MB/s | 6.8 MB/s | 7.5 MB/s | 13.0 MB/s | 13.0 MB/s | 13.0 MB/s | 6.5 MB/s |

### Superflat world, 50 players running apart (10 blocks a second)

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU | **36 %** | 203 % | 189 % | 130 % | 134 % | 102 % | 145 % |
| Memory | **80 MB** | 1,537 MB | 1,774 MB | 1,710 MB | 1,728 MB | 1,701 MB | 426 MB |
| Time per tick, average | **4.6 ms** | 32.5 ms | 28.6 ms | 23.6 ms | 23.5 ms | 22.4 ms | 40.9 ms |
| Time per tick, slowest 5 % | **7.6 ms** | 50.2 ms | 52.9 ms | 39.7 ms | 41.7 ms | n/a | 77.0 ms |
| Sent to the players | 1.0 MB/s | 1.7 MB/s | 1.7 MB/s | 2.4 MB/s | 2.4 MB/s | 2.4 MB/s | 1.5 MB/s |
| Chunks sent | 793 a second | 573 a second | 1,018 a second | 885 a second | 886 a second | 886 a second | 886 a second |

## Next to a library: Minestom

[Minestom](https://minestom.net) is not a server to play vanilla on but a library to build one of your
own with, and it is known for being light. It brings no mobs, no crafting, no redstone, no terrain, no
furnaces or chests that work and no saved worlds: whoever uses it writes what their game needs. So it
stands apart here, with a [server of 80 lines](../tools/benchmarks/minestom/Flat.java) that has vanilla's
superflat world and nothing else, and only with players who walk about on it. Flint runs its whole
game meanwhile, mobs included.

| | Flint | Minestom |
|---|---:|---:|
| Starting up, new superflat world | **0.03 s** | 1.5 s |
| Memory with nobody online | **34 MB** | 450 MB |
| CPU, 100 players walking | **14 %** | 30 % |
| Memory, 100 players walking | **79 MB** | 851 MB |
| Time per tick, average, 100 players walking | 2.7 ms | **0.8 ms** |
| Time per tick, slowest 5 %, 100 players walking | 3.2 ms | **1.0 ms** |
| Sent to the players, 100 players walking | 4.0 MB/s | 5.3 MB/s |
| CPU, 50 players running apart | **36 %** | 128 % |
| Memory, 50 players running apart | **80 MB** | 944 MB |
| Time per tick, average, 50 players running apart | 4.6 ms | **1.4 ms** |
| Time per tick, slowest 5 %, 50 players running apart | 7.6 ms | **4.2 ms** |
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

100 players near spawn on a normal world: CPU, memory and average time per tick.

| Date | Processor | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| [2026-12-30](benchmarks/desktop/2026-12-30.json) | AMD Ryzen 5 5500 | 16 % · 122 MB · 3.5 ms | 506 % · 1,565 MB · 79.0 ms | 480 % · 1,921 MB · 22.7 ms | 431 % · 2,214 MB · 28.1 ms | 426 % · 2,257 MB · 28.0 ms | 291 % · 1,741 MB · 34.7 ms | 132 % · 480 MB · 16.4 ms |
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
- **Same machine:** 6 cores, 12 threads (AMD Ryzen 5 5500), 31 GB of memory, Bazzite, kernel 7.3.9, CPU governor "powersave".
  It is a desktop computer, and the bots run on it too. Each server was measured 3 times, taking turns, and the tables show the median.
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
  page only move: they do not fight, build or run farms. The [stress scenes](stress-desktop.md) show how
  the servers do with big machines, building and crowds of mobs.

To run it yourself: `tools/benchmarks/compare.py setup`, `run` and `report` (its first lines say what it needs).
