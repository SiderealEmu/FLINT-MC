# Benchmarks

Flint next to Mojang's own server (vanilla), Paper and Pumpkin, measured again every week. This
page is written by [`bench/compare.py`](../bench/compare.py); the numbers behind it are in
[`benchmarks/`](benchmarks).

## 2026-12-23, Minecraft 26.4.1

- **Flint:** development build of commit 7d395c39 (52 MB download)
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 83 (alpha), Java 25.0.5.1
- **Pumpkin:** nightly build of commit b8198bc7

CPU is in percent of one core, so 100 % is one core fully busy. A server keeps up with the game
as long as a tick takes less than 50 ms. The best of each row is bold.
Chunks are 16 blocks wide; a server that sends more of them to running or flying players shows
them more of the world on the way.

### Starting up, with nobody online

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Starting up, new superflat world | 0.19 s | 9.0 s | 12.1 s | **0.09 s** |
| Starting up, new normal world | 0.97 s | 11.2 s | 15.6 s | **0.14 s** |
| Memory, superflat world | **57 MB** | 1,038 MB | 1,362 MB | 77 MB |
| Memory, normal world | **77 MB** | 1,083 MB | 1,406 MB | 78 MB |
| CPU, normal world | **0.5 %** | 1.6 % | 4.3 % | 1.1 % |

### Normal world, 25 players join a new world at once

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| World around a player loaded after | **2.4 s** | 14.2 s | 18.8 s | 4.7 s |
| CPU | **18 %** | 226 % | 206 % | 62 % |
| Memory | **230 MB** | 1,340 MB | 1,570 MB | 277 MB |
| Time per tick, average | **5.2 ms** | 21.2 ms | 17.4 ms | 11.6 ms |
| Time per tick, slowest 5 % | **12.6 ms** | 79.5 ms | 52.0 ms | 24.1 ms |
| Sent to the players | 3.3 MB/s | 3.8 MB/s | 4.1 MB/s | 2.9 MB/s |

### Normal world, 100 players near spawn

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| CPU | **25 %** | 336 % | 313 % | 177 % |
| Memory | **245 MB** | 1,685 MB | 1,866 MB | 550 MB |
| Time per tick, average | **6.7 ms** | 80.9 ms | 51.2 ms | 28.9 ms |
| Time per tick, slowest 5 % | **8.5 ms** | 319 ms | 241 ms | 46.8 ms |
| Sent to the players | 16.4 MB/s | 16.2 MB/s | 22.8 MB/s | 14.7 MB/s |

### Normal world, 10 players flying apart over new land (10 blocks a second)

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| CPU | 225 % | 311 % | 199 % | **194 %** |
| Memory, peak | **738 MB** | 1,768 MB | 2,103 MB | 773 MB |
| Time per tick, average | **16.3 ms** | 29.9 ms | 16.5 ms | 20.5 ms |
| Time per tick, slowest 5 % | 32.2 ms | 57.4 ms | **28.8 ms** | 41.8 ms |
| Sent to the players | 1.1 MB/s | 1.1 MB/s | 0.8 MB/s | 1.1 MB/s |
| Chunks sent | 175 a second | 124 a second | 57 a second | 180 a second |

### Superflat world, 100 players walking near spawn

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Joining takes (median) | **2.0 ms** | 167 ms | 826 ms | 17.0 ms |
| CPU | **22 %** | 220 % | 277 % | 133 % |
| Memory | **74 MB** | 1,336 MB | 1,570 MB | 313 MB |
| Time per tick, average | **5.2 ms** | 18.1 ms | 18.3 ms | 27.2 ms |
| Time per tick, slowest 5 % | **6.6 ms** | 42.5 ms | 42.9 ms | 36.3 ms |
| Sent to the players | 7.2 MB/s | 7.3 MB/s | 12.3 MB/s | 6.6 MB/s |

### Superflat world, 50 players running apart (10 blocks a second)

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| CPU | **35 %** | 165 % | 172 % | 150 % |
| Memory | **82 MB** | 1,466 MB | 1,703 MB | 386 MB |
| Time per tick, average | **14.9 ms** | 35.5 ms | 34.9 ms | 76.9 ms |
| Time per tick, slowest 5 % | **27.2 ms** | 54.1 ms | 80.4 ms | 168 ms |
| Sent to the players | 1.6 MB/s | 1.5 MB/s | 2.4 MB/s | 1.4 MB/s |
| Chunks sent | 879 a second | 431 a second | 881 a second | 893 a second |

Left out, because the server did not keep up with the bots or failed:

- Vanilla, round 2, near100: sent the bots back 2863 times

## Week by week

100 players near spawn on a normal world: CPU, memory and average time per tick.

| Date | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| [2026-12-23](benchmarks/2026-12-23.json) | 25 % · 245 MB · 6.7 ms | 336 % · 1,685 MB · 80.9 ms | 313 % · 1,866 MB · 51.2 ms | 177 % · 550 MB · 28.9 ms |
| [2026-12-21](benchmarks/2026-12-21.json) | 33 % · 350 MB · 9.0 ms | 327 % · 1,771 MB · 34.2 ms | 324 % · 2,186 MB · 31.7 ms | 137 % · 524 MB · 22.0 ms |

## How it is measured

- **Same work for everyone.** Bots join over the network like real Java players, get every chunk
  in view and move around. All servers run in offline mode with view and simulation distance
  10 and the same seed, and each run starts on a new world. The other settings are the
  servers' own defaults, apart from the ones that would throw out or slow down a crowd of bots.
- **The builds people download:** Flint's development build, Paper's newest build, Pumpkin's
  nightly build. Vanilla and Paper run with `-Xms1G -Xmx4G`.
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.10GHz), 16 GB of memory.
  It is a virtual machine in the cloud, and the bots run on it too. Each server was measured 3 times, taking turns, and the tables show the median.
  From one week to the next the machine can be faster or slower, so compare the servers within a
  week first, and a server's own weeks only roughly.
- **A small machine.** A server at 300 % CPU or more has used up what the bots leave of the
  machine. Its ticks take long because of that, and would take less on a bigger machine.
- **Not the same amount of game.** Flint and Pumpkin are still being built and leave out parts of
  what vanilla and Paper do ([what is left for Flint](../TODO.md)). The bots only move: they do
  not fight, build or run farms, so this says little about big redstone machines or mob farms.

To run it yourself: `bench/compare.py setup`, `run` and `report` (its first lines say what it needs).
