# Built-In Anti-Cheat

Flint validates player movement, combat reach, and block interactions directly against vanilla game physics. Impossible actions are silently corrected — flyers/speeders are set back, hits through walls don't register, and fast-broken blocks stay until their real dig time finishes.

It is **enabled by default** with no client mods required:
- **Java players:** enforced (`correct` mode).
- **Bedrock players:** log-only (`watch` mode) by default until validated against a wider range of real phones and consoles.

Flint's primary design rule is **zero false positives for legitimate players**:
- Checks enforce the maximum legal envelope vanilla allows, not heuristic guesses.
- Network jitter, unloaded chunks, and pending knockback/teleports are always credited in the player's favor.
- Violations accumulate with decay so isolated packet hiccups do nothing (~1 block of excess error on Java, ~3 on Bedrock before correcting).
- Nobody is kicked or banned unless you explicitly configure `kick_after`.

*(Because it prioritizes never disrupting legitimate players, very subtle micro-cheats can still slip past. It stops disruptive hacks rather than acting as an aggressive tournament-grade anti-cheat.)*

## Configuration

```toml
[anticheat]
enabled = true
movement = "correct"      # "correct" (undo), "watch" (log only), or "off"
combat = "correct"
blocks = "correct"
bedrock = "watch"         # max enforcement level for Bedrock: "watch", "correct", or "off"
tolerance = 1.0           # higher = more lenient
tell_operators = true     # notify ops in chat (rate-limited to 1/min per player & category)
kick_after = 0            # kick after N corrections in 60s; 0 = never
```

To toggle it without restarting, edit `flint.toml` and run `upgrade` in the console (or `/gamerule player_movement_check false` to disable movement checks immediately).

**Testing in watch mode:** Set `movement`, `combat`, and `blocks` to `"watch"` to monitor logs without interfering:

```text
Anti-cheat: Steve moves faster than the game allows (3 times): moved 0.600 0.000 0.000 in 1 tick(s) to ...
```

If an honest player ever triggers a correction, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues) with that log line.

**Exemptions:** Creative/spectator players, plugin/command-enabled flight, servers with `allow_flight = true`, `player_movement_check = false`, or modified `/tick` rates, and movement adjacent to per-player fake plugin blocks.

Plugins can subscribe to anti-cheat detections (`on_suspicion`) to log, override, or act on them (see the `staff` example in `plugin-sdk/`).

## What Is Checked

### Movement (`src/game/sim/guard_moves.rs`)

| Check | Mechanism |
| --- | --- |
| **Speed** | Bounds horizontal acceleration and friction tick-by-tick across ground, ice, air, water, and elytra. |
| **Flight / hover / step / wall-climb** | Enforces gravity unless supported by ground, ladders, water, elytra, levitation, bounce blocks, or knockback. |
| **Timer / speed-hack** | Compares client tick count against wall-clock time while allowing catch-up after packet stalls. |
| **No-fall spoofing** | Verifies claimed ground state against actual collision and rejects unexplained upward velocity resets. |
| **Phase / clip** | Full vanilla collision checks on Java; solid full-block collision checks on Bedrock. |

### Combat & Blocks (`src/game/sim/guard_blows.rs`)

- **Combat:** Rejects hits beyond reach, through solid walls, or against multiple targets in a single client tick. Uses lag-compensated target position history so high-latency players don't lose fair hits.
- **Mining & interaction:** Enforces tool mining duration, blocks digging/interacting with completely enclosed blocks, and rejects impossible backface clicks on Java.

## How It Avoids False Positives

- **Client tick accounting:** Uses Java's tick-end packets (1.21.2+) and Bedrock's per-tick input packets to know exactly how many ticks a move spanned even during lag spikes. (Java <1.21.2 gets looser bounds.)
- **Ping-confirmed state transitions:** After knockback, teleports, expired effects, or nearby block changes, Flint pings the client and accepts both old and new physics states until acknowledged.
- **Stateless recovery:** Each corrected move resets cleanly rather than cascading into false violations on subsequent ticks.

CPU overhead is negligible — typical ticks finish in a handful of arithmetic ops, querying world blocks only when movement requires justification.
