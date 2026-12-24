# Benchmarks

Flint next to Mojang's own server (vanilla), Paper and Pumpkin, measured again every week. This
page is written by [`bench/compare.py`](../bench/compare.py); the numbers behind it are in
[`benchmarks/`](benchmarks). Big redstone machines, blasts, floods and crowds of mobs have a page of
their own: [stress scenes](stress.md).

## 2026-12-24, Minecraft 26.4.1

- **Flint:** development build of commit db2236f0 (62 MB download)
- **Vanilla:** 26.4.1, Java 25.0.5.1
- **Paper:** 26.4.1 build 88 (beta), Java 25.0.5.1
- **Pumpkin:** nightly build of commit 782b55bc

CPU is in percent of one core, so 100 % is one core fully busy. A server keeps up with the game
as long as a tick takes less than 50 ms. The best of each row is bold.
Chunks are 16 blocks wide; a server that sends more of them to running or flying players shows
them more of the world on the way.

### Starting up, with nobody online

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Starting up, new superflat world | **0.04 s** | 7.9 s | 10.3 s | 0.14 s |
| Starting up, new normal world | **0.02 s** | 9.5 s | 12.0 s | 0.04 s |
| Until the first player is in the new normal world | **0.30 s** | 11.7 s | 15.4 s | 0.76 s |
| Memory, superflat world | **42 MB** | 1,030 MB | 1,362 MB | 77 MB |
| Memory, normal world | **57 MB** | 1,095 MB | 1,414 MB | 82 MB |
| CPU, normal world | **0.6 %** | 1.5 % | 3.8 % | 1.1 % |

### Normal world, 25 players join a new world at once

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| World around a player loaded after | **0.9 s** | 12.9 s | 12.7 s | 3.6 s |
| CPU | **17 %** | 204 % | 160 % | 49 % |
| Memory | **130 MB** | 1,349 MB | 1,575 MB | 276 MB |
| Time per tick, average | **4.1 ms** | 19.0 ms | 14.0 ms | 10.7 ms |
| Time per tick, slowest 5 % | **5.6 ms** | 64.7 ms | 51.0 ms | 19.4 ms |
| Sent to the players | 2.8 MB/s | 4.0 MB/s | 4.4 MB/s | 3.1 MB/s |

### Normal world, 100 players near spawn

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| CPU | **24 %** | 335 % | 323 % | 166 % |
| Memory | **137 MB** | 1,728 MB | 1,726 MB | 540 MB |
| Time per tick, average | **5.5 ms** | 56.5 ms | 43.9 ms | 27.1 ms |
| Time per tick, slowest 5 % | **6.6 ms** | 177 ms | 249 ms | 39.5 ms |
| Sent to the players | 12.6 MB/s | 20.7 MB/s | 29.8 MB/s | 14.8 MB/s |

### Normal world, 10 players flying apart over new land (10 blocks a second)

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| CPU | **123 %** | 293 % | 206 % | 168 % |
| Memory, peak | **339 MB** | 1,725 MB | 2,059 MB | 787 MB |
| Time per tick, average | **10.4 ms** | 31.2 ms | 21.8 ms | 20.5 ms |
| Time per tick, slowest 5 % | **25.0 ms** | 55.5 ms | 39.3 ms | 36.8 ms |
| Sent to the players | 1.0 MB/s | 1.2 MB/s | 1.0 MB/s | 1.1 MB/s |
| Chunks sent | 178 a second | 151 a second | 86 a second | 178 a second |

### Superflat world, 100 players walking near spawn

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| Joining takes (median) | **3.0 ms** | 174 ms | 247 ms | 11.0 ms |
| CPU | **19 %** | 196 % | 247 % | 135 % |
| Memory | **64 MB** | 1,336 MB | 1,566 MB | 312 MB |
| Time per tick, average | **3.7 ms** | 15.6 ms | 16.9 ms | 25.3 ms |
| Time per tick, slowest 5 % | **5.6 ms** | 41.8 ms | 30.8 ms | 29.9 ms |
| Sent to the players | 4.3 MB/s | 7.3 MB/s | 12.8 MB/s | 6.5 MB/s |

### Superflat world, 50 players running apart (10 blocks a second)

| | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| CPU | **37 %** | 163 % | 147 % | 145 % |
| Memory | **72 MB** | 1,457 MB | 1,685 MB | 385 MB |
| Time per tick, average | **8.1 ms** | 40.5 ms | 32.2 ms | 67.5 ms |
| Time per tick, slowest 5 % | **11.8 ms** | 61.5 ms | 60.5 ms | 144 ms |
| Sent to the players | 1.2 MB/s | 1.5 MB/s | 2.4 MB/s | 1.4 MB/s |
| Chunks sent | 896 a second | 359 a second | 870 a second | 877 a second |

## Week by week

100 players near spawn on a normal world: CPU, memory and average time per tick.

| Date | Flint | Vanilla | Paper | Pumpkin |
|---|---:|---:|---:|---:|
| [2026-12-24](benchmarks/2026-12-24.json) | 24 % · 137 MB · 5.5 ms | 335 % · 1,728 MB · 56.5 ms | 323 % · 1,726 MB · 43.9 ms | 166 % · 540 MB · 27.1 ms |
| [2026-12-23](benchmarks/2026-12-23.json) | 25 % · 245 MB · 6.7 ms | 336 % · 1,685 MB · 80.9 ms | 313 % · 1,866 MB · 51.2 ms | 177 % · 550 MB · 28.9 ms |
| [2026-12-21](benchmarks/2026-12-21.json) | 33 % · 350 MB · 9.0 ms | 327 % · 1,771 MB · 34.2 ms | 324 % · 2,186 MB · 31.7 ms | 137 % · 524 MB · 22.0 ms |

## How it is measured

- **Same work for everyone.** Bots join over the network like real Java players, get every chunk
  in view and move around. All servers run in offline mode with view and simulation distance
  10 and the same seed, and each run starts on a new world. The other settings are the
  servers' own defaults, apart from the ones that would throw out or slow down a crowd of bots.
- **Starting up** ends when the server says that it is ready. That does not mean the same
  everywhere: some servers are ready while they still look for a new world's spawn point. The
  row for the first player is the time from the start until somebody who joins at once is in.
- **The builds people download:** Flint's development build, Paper's newest build, Pumpkin's
  nightly build. Vanilla and Paper run with `-Xms1G -Xmx4G`.
- **Same machine:** 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.10GHz), 16 GB of memory.
  It is a virtual machine in the cloud, and the bots run on it too. Each server was measured 3 times, taking turns, and the tables show the median.
  From one week to the next the machine can be faster or slower, so compare the servers within a
  week first, and a server's own weeks only roughly.
- **A small machine.** A server at 300 % CPU or more has used up what the bots leave of the
  machine. Its ticks take long because of that, and would take less on a bigger machine.
- **Not exactly the same game.** No feature of vanilla is known to be missing from Flint, but small
  differences remain ([what is left](../TODO.md)). Pumpkin lists parts of vanilla as still
  [in progress](https://github.com/Pumpkin-MC/Pumpkin#features). The bots on this
  page only move: they do not fight, build or run farms. The [stress scenes](stress.md) show how
  the servers do with big machines, building and crowds of mobs.

To run it yourself: `bench/compare.py setup`, `run` and `report` (its first lines say what it needs).
