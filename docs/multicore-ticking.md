# Multi-Core World Ticking

**Status: Implemented and enabled by default (since 0.9).** Mob AI, redstone, fluids, all three dimensions, and spatially separated areas within a single world tick across multiple CPU cores while producing the exact same result as a single-threaded vanilla tick.

To disable it, set `multi_core_ticking = false` in `flint.toml`. Use `tick_threads` to cap the worker thread count (`0` = auto-tuned, max 12). World behavior is identical either way.

## Why Flint Takes a Different Approach

Region-based multi-threaded servers like Folia partition a world into independent chunk regions, each with its own tick counter and loop. That scales well, but cross-region interactions happen a tick late and regions drift out of sync — breaking global redstone timing, synchronized farms, and strict vanilla semantics.

| Server | Partitioning | Cross-boundary work | Vanilla-exact? |
| --- | --- | --- | --- |
| **Folia** | Long-lived chunk regions with merge radii; separate tick counters per region | Scheduled onto target region for the next tick | No |
| **ShreddedPaper** | One thread per ticking chunk, locking neighbors within a radius | Fine-grained locking | Not claimed |
| **MultiPaper** | Multi-server chunk ownership with asynchronous chunk sync | Cross-server sync | No |
| **Flint** | Dynamic per-tick spatial areas + speculative parallel mob thinking | Same tick, strict vanilla order | **Yes** (verified tick-for-tick) |

Flint keeps a **single global tick** and guarantees that an N-core tick produces the exact same world state and outbound packet stream as a 1-core tick.

### What "Vanilla-Exact" Means

- Everything with a defined vanilla order keeps that exact order: scheduled ticks `(time, priority, sub_tick_order)`, FIFO block events, entity insertion order, block-entity list order, and neighbor updates.
- Where vanilla itself has no defined order — random ticks (`HashMap` iteration), natural mob spawning (shuffled every tick), and asynchronous lighting (`ThreadedLevelLightEngine`) — Flint picks a deterministic order that parallelizes cleanly.
- Seeded randomness (worldgen, slime chunks, enchanting, loot sequences in `src/game/sequences.rs`) matches vanilla's exact algorithms and call order.

## What Is Built Today <a id="what-is-built"></a>

Flint achieves deterministic multi-core scaling through four shipped layers:

1. **Speculative parallel mob thinking (`src/game/sim/ahead.rs`, `src/game/mob/notes.rs`):**
   Before mobs take their turns, worker threads clone mobs in parallel and compute their AI decisions (pathfinding, targeting, movement) against a read-only snapshot of the world (`Scene` + `Region`), recording every entity cube, POI, and block chunk each mob read. The main thread then commits turns in strict vanilla entity-ID order: if nothing a mob read was modified by an earlier turn, its precomputed state and `Action` list apply immediately; if something changed (e.g., another mob shoved it or stole its target), only that mob re-runs serially. Because AI thinking is the bulk of mob CPU cost, this parallelizes even inside a single crowded mob farm.
2. **Parallel scheduled ticks & deferred lighting (`src/game/crew.rs`, `src/world/due.rs`):**
   Due redstone/fluid ticks and next-tick preparatory work run across worker threads, and `World::set_block` defers light propagation into a single batched pass at the end of the tick (or on demand when light is queried).
3. **Parallel dimensions (`src/game/sim/apart.rs`):**
   The Overworld, Nether, and End tick concurrently whenever no entity is scheduled to cross a portal during that tick.
4. **Parallel spatial areas within a world (`src/game/sim/areas.rs`, `src/world/areas.rs`):**
   Players and active chunks that are far enough apart that they cannot interact within a single tick are grouped into independent areas. Each area ticks its scheduled block/fluid ticks, random ticks, mobs, block entities, and player turns in parallel, then merges global side effects (entity IDs, sub-tick counters, packets, scoreboards, advancements) in canonical order. When two areas come close enough to interact, they automatically run together in the same area with zero region-migration artifacts.
5. **Parallel entity tracking & 8-wide SIMD neighbor culling (`src/game/mob/boxes.rs`):**
   Outbound entity tracking (`track_mobs`) runs across all cores, and mob collision/neighbor queries scan 8 padded single-precision AABBs at a time with per-column entity-type bitmasks so narrow searches (e.g., zombies looking for villagers) skip irrelevant columns completely.

### Multi-Core Scaling Benchmarks <a id="how-far-it-goes-with-more-cores"></a>

Measured on a 6-core / 12-thread desktop (AMD Ryzen 5 5500, Linux, build `4c90d058`, no plugins, December 26, 2026). Median tick time in milliseconds across three runs (must stay under **50 ms** for full 20 TPS):

| Tick threads | 100 players spread out | 30 players far apart | 5 players together |
| ---: | ---: | ---: | ---: |
| 1 | 84 ms | 23.2 ms | 1.6 ms |
| 2 | 61 ms | 12.8 ms | — |
| 4 | 44 ms | 8.9 ms | 1.6 ms |
| 6 | 36 ms | 7.7 ms | 1.5 ms |
| 8 | 37 ms | 7.0 ms | — |
| 12 | 33 ms | 6.8 ms | 1.6 ms |

Key takeaways:
- A single core cannot hold 20 TPS for 100 spread-out players (84 ms); 4 threads easily can (44 ms), and 6–12 threads bring it down to 33–36 ms.
- Small servers (5 players together) pay zero overhead — the scheduler runs inline when there isn't enough parallel work to justify waking workers.
- **Plugin caveat:** Plugins that subscribe to every global block-change event (such as naive land-claim listeners) serialize cross-area block edits and reduce multi-core gains; plugins should say which changes they need (`hear-changes`). A few plugin calls put all areas of a world together; the [plugin guide](../plugin-sdk/guide/events.md#players-far-apart-on-several-cores) lists them, with what to use instead.

### A Crowd in One Place <a id="a-crowd-in-one-place"></a>

When all players and entities are packed into a single area, Flint still parallelizes first-pass mob thinking, but mobs invalidated by collisions/shoves must re-think serially.

We tested whether a **speculative second-thoughts pass** (inspired by Block-STM / Calvin — re-running invalidated mobs in parallel once collision dependencies are known) was worth shipping, benchmarking a dense farm of 156 pens × 50 animals (7,800 mobs, 4 vCPUs):

- **Serial fallout before:** 10–13 % of turns in settled pens; 35–40 % in newly spawned, jostling pens.
- **With second-thoughts:** Dropped serial turns to 1–3 %, **but** wall-clock tick time was unchanged in settled pens and a 1,200-zombie horde, and only 8–10 % faster in restless pens. Cloning state and cross-core cache traffic made a speculative turn cost ~2× an in-place serial turn, and the implementation added ~800 lines to the core mob tick loop.
- **What shipped instead:** Keeping the simpler first-pass speculation and optimizing neighbor lookups directly with **8-wide SIMD AABB checks** and **per-column entity-type bitmasks** (`src/game/mob/boxes.rs`), which speeds up both single-core and multi-core ticks with a fraction of the complexity.

## Architectural Design (Including Future Elastic Scaling)

The codebase was structured around concepts borrowed from deterministic databases (Calvin), optimistic parallel execution (Block-STM), and physics simulation islands so that the same architecture extends to multi-machine scaling later:

1. **Canonical ticket order:** Every unit of work has a deterministic ordering key `(phase, round, sequence)`. Output buffers, new entity IDs, and sub-tick counters are always assigned in ticket order at merge points.
2. **Think-then-apply separation:** Read-heavy phases (mob AI, natural spawn proposals, entity tracking, packet encoding) run freely against immutable snapshots; writes and cap checks commit sequentially in canonical order.
3. **Deterministic spatial partitioning & wired circuits:** Unordered per-chunk passes (random ticks, weather) use 9-color checkerboard ordering `(x mod 3, z mod 3)` so chunks in the same color are always ≥3 chunks apart and never overlap. Connected redstone chunks stay grouped so circuits execute intact in vanilla order.
4. **Keyed randomness:** Deterministic parallel work derives RNG streams from `(level_salt, game_time, phase, key)` rather than thread-local global RNG, making ticks reproducible regardless of worker scheduling.
5. **Path to multi-machine elastic scaling:** Because ticks are deterministic functions of initial state + ordered inputs, a world can later be split across machine "shards" with read-only ghost rims around shard borders. If an active area straddles two shards, ownership of the smaller side's chunks migrates before the phase runs, and a separate front-tier holds client sockets so shard handoffs are invisible to players. Single-machine deployments remain zero-overhead (one shard, in-memory channels).

## Verification

Multi-core correctness is checked continuously via:
- **Serial equivalence tests:** Run identical worlds and recorded inputs on 1 thread vs. N threads (with randomized worker scheduling) and assert matching per-chunk state hashes and client packet streams on every tick.
- **Vanilla parity (`tools/parity/`):** Runs redstone, pistons, TNT, hoppers, fluids, and mob scenarios across chunk and area boundaries against vanilla 26.4.1.

## Contributor Threading Rules <a id="coding-rules-for-every-thread-starting-now"></a>

All new code in `src/game/` must follow these rules so multi-core determinism stays intact:

1. **Randomness:** Use each mob's own `rng` in mob code. Elsewhere, only call `fastrand::` directly inside `impl Sim` methods (pass RNG values or `&mut mob::Rng` into helpers). Never let random calls or thread timing affect iteration order.
2. **Deterministic iteration:** Never let `HashMap` or `HashSet` iteration order decide mutations, packet order, or ID assignment. Sort by ID/position or use `BTreeMap`. (Pure reads/counts/`any`/`all` are fine.)
3. **Game time, not wall clocks:** Simulation logic must use `self.tick` / world game time — never `Instant::now()` or `SystemTime`. (Profiling and network timeouts are fine.)
4. **Use the simulation entry points:** Modify blocks via `Sim::set_block*`, spawn via `spawn_entity`/`spawn_mob`/`summon`, allocate IDs via `alloc_id`, schedule ticks via `schedule_block`/`schedule_fluid`, and send packets via `broadcast*`/`Player::send` (no raw `tx.send`).
5. **Mobs think, `Sim` mutates:** Code under `src/game/mob/` reads through `Cx` (`view`, `scene`) and emits `Action`s rather than mutating the world directly. New goals/sensors must implement `Clone`, and new `Mob` fields must be added to `clone_fields!`.
6. **Keep handlers local (or document far reach):** If a feature accesses distant chunks, players, or global state (e.g., portals, beacons, lightning rods, raids, POI searches, plugins), isolate the far-reaching logic in a clearly named function and ensure it integrates with area boundaries.
7. **No mutable global state:** Do not add `static` or `thread_local!` state mutated during ticks (immutable caches are fine). Per-dimension state belongs in `Level` (`src/game/sim/levels.rs`).
8. **Route global table edits through their owners:** Scoreboards, statistics, advancements, time, weather, and game rules should be mutated through their owning module functions, not direct field edits.
9. **Respect per-level isolation:** While dimensions tick in parallel, level-scoped code only sees its own players (`self.players.all()` is only valid outside per-level ticks). Call `enter` or `reach` before touching another dimension, and wrap cross-level shared fields on `Sim` in `Baton` (or snapshot hot reads into `Seen`).

## Vanilla 26.4.1 Invariants Relied Upon

Verified against the vanilla 26.4.1 server implementation:
- `ServerLevel.tick` order: world border → weather → sleep → time → block ticks → fluid ticks → raids → spawning & chunk ticks → block events → dragon fight → entities → block entities.
- `ScheduledTick.DRAIN_ORDER`: trigger time, then priority, then sub-tick order.
- `ServerLevel.runBlockEvents`: FIFO linked set; newly queued events append to the tail.
- `ServerChunkCache.tickChunks`: spawning chunks shuffle each tick; random-tick chunks iterate in hash order.
- `EntityTickList`: insertion-ordered; `Mob.serverAiStep` uses `tickCount + getId()` to schedule full vs. light AI ticks (which is why entity IDs must match vanilla order).
- `ThreadedLevelLightEngine`: queues lighting asynchronously off the main tick thread.

## References

- Folia: [Region Logic](https://docs.papermc.io/folia/reference/region-logic) & [Overview](https://docs.papermc.io/folia/reference/overview)
- [ShreddedPaper](https://github.com/MultiPaper/ShreddedPaper) & [MultiPaper](https://github.com/PureGero/MultiPaper)
- Thomson et al., [Calvin: Fast Distributed Transactions for Partitioned Database Systems](https://www.cs.princeton.edu/courses/archive/fall19/cos418/papers/calvin.pdf)
- Gelashvili et al., [Block-STM](https://arxiv.org/abs/2203.06871)
- Blelloch et al., [Internally Deterministic Parallel Algorithms Can Be Fast](https://jshun.csail.mit.edu/determ.pdf)
