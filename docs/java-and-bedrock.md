# Java & Bedrock: Edition Differences

Java and Bedrock players share one world on Flint, with identical server-side mechanics. This page documents every remaining difference players may notice, why it exists, and whether it can be changed.

*Updated December 30, 2026 for Java Edition 26.4.1 and Bedrock Edition 1.26.71.*

**Legend:**
- **Client limit** — controlled by the Minecraft client itself; a server can't override it.
- **Intentional** — Flint chose one consistent behavior so both editions play fairly.
- **Planned** — tracked on [TODO.md](TODO.md).
- **Approximate** — works roughly; no closer client workaround is currently planned.

## Summary

- **Identical for everyone:** World generation, mobs, redstone, loot, villager trades, combat damage/knockback/reach, hunger, and commands. Use [`/link`](cross-save.md) to share one save across both editions.
- **Unified combat:** The server picks one combat ruleset — Java (default) or Bedrock — and enforces it equally for everyone.
- **What stays different:** Client-side UI, controls, block reach, and rendering capabilities that differ between the two games.

## Under Java Combat Rules (Default)

`[combat] rules = "java"` in `flint.toml`. Weapons recharge after every swing, swords sweep, and axes deal heavy single-target damage. Bedrock players used to spam-clicking should wait for the sword cooldown indicator to fill before swinging again.

| Feature | Java | Bedrock | Notes |
| --- | --- | --- | --- |
| Attack cooldown indicator | Native crosshair sword | Crosshair sword via Flint's resource pack (beside hotbar on touch controls) | Added by Flint's pack |
| Fallback if pack is declined | Native | 10 filling dots above the hotbar | **Client limit** without pack |
| Weapon tooltip damage | Accurate | Shows Bedrock's default numbers (e.g., iron sword says 7, deals 6) | **Planned** |
| Sweep / crit visuals & hit sounds | Native | Matched via Flint's resource pack (fallback: standard hit/miss sounds) | Added by Flint's pack |
| Custom armor stand poses | Any pose | Any pose with pack (without pack: nearest of 13 poses, always with arms) | **Client limit** without pack |
| Illusioners, killer rabbits, spectral arrows | Native | Matched via pack (without pack: fallback mob/arrow textures) | **Client limit** without pack |

## Under Bedrock Combat Rules

`[combat] rules = "bedrock"` in `flint.toml`. No attack cooldown, faster sword spam, no sweeping edge.

| Feature | Java | Bedrock | Notes |
| --- | --- | --- | --- |
| Cooldown meter, sweeps, dark hearts | Disabled | Native (none) | **Intentional** |
| Weapon tooltip damage | Rewritten to Bedrock format ("+7 Attack Damage", no attack speed) | Native | Accurate on both (creative inventory picker still shows Java defaults — **Client limit**) |
| UI & water colors | Bedrock UI elements & biome water colors via pack (`[looks] style`) | Native | **Intentional** (can be turned off via `style`) |
| Shield raise delay | 0.25 s (5 ticks) | 0.25 s (slightly faster than BDS) | **Intentional** (uses Java timing under both rulesets) |

### Combat Rules Comparison

| Mechanic | Java rules | Bedrock rules |
| --- | --- | --- |
| Attack cooldown | Sword ~0.6 s, axe 1–1.25 s (early hits deal 20–100 % damage) | None |
| Sword damage (wood/gold, stone/copper, iron, diamond, netherite) | 4, 5, 6, 7, 8 | 5, 6, 7, 8, 9 |
| Axe damage (same order) | 7, 9, 9, 9, 10 | 4, 5, 6, 7, 8 |
| Trident / mace / fist | 9 / 6 / 1 | 9 / 6 / 1 |
| Sharpness | +1 at I, +0.5 per extra level | +1.25 per level (rounded down) |
| Critical hit | Falling, not sprinting; ×1.5 base damage | Falling (sprinting allowed); ×1.5 total incl. enchantments |
| Sweeping | Recharged sword hits adjacent mobs | None |
| Knockback | Minimal extra lift if airborne | Also lifts airborne targets |
| Hitting a raised shield | No recoil | Attacker knocked back |
| Eggs & ender pearls hitting players | No knockback | Apply knockback (like snowballs) |

Individual rules can also be mixed — see [Combat & reach](combat.md).

## Differences Under Both Rulesets

### Audio, Skins & Joining

- **Off hand:** Java players hold anything in it. Bedrock players hold what their game lets them (shields, totems, arrows, maps, fireworks), or anything with [`bedrock_offhand = "java"`](combat.md#the-off-hand-on-bedrock).
- **Audio:** Containers (chests/barrels/shulkers) play sounds as the lid animates on Bedrock vs. immediately on Java, and sound falloff/assets follow each client's native sound definitions (**Client limit**).
- **Skins:** Bedrock sees Java skins and capes natively. Java sees Bedrock skins once the server configures a free [MineSkin API key](skins.md#setting-it-up) (character-creator 3D models are flattened to the standard Steve/Alex model; Bedrock capes can't render on Java — **Client limit**).
- **Versions & ports:** Java **1.20 – 26.4.1** on TCP `25565` (older Java clients see newer blocks, mobs, and [plugin additions](older-java.md#what-plugins-add) mapped as closely as their client allows); Bedrock **1.26.71** on TCP+UDP `19132`.
- **View distance:** Capped by each client's slider (32 chunks on Java, up to 96 on Bedrock PC, 16–36 on consoles).
- **Consoles & split-screen:** Consoles join via LAN or a [helper app](consoles.md) and support up to 4-player split-screen.
- **Ops / whitelist:** Java names resolve via Mojang anytime; Bedrock players must try joining once first (**Client limit** — no public Bedrock username lookup).
- **Worlds & mods:** Opens Java 1.18+ worlds, and [makes one out of a Bedrock world](getting-started.md#bring-a-bedrock-world), or [a Bedrock world out of yours](getting-started.md#take-your-world-to-bedrock). Java supports client mods including Flint's optional [companion mod](../companion/README.md).
- **Anti-cheat:** Enforced on Java; log-only (`watch`) by default on Bedrock until verified on more real devices (**Planned** — override with `[anticheat] bedrock = "correct"`).

## On Servers With Plugins

Plugins work for both editions without client mods, with a few client-imposed differences:

| Feature | Java | Bedrock | Notes |
| --- | --- | --- | --- |
| Custom blocks | Disguised vanilla states (F3 shows carrier block unless using companion mod) | Native custom blocks | **Client limit** without companion mod |
| Chest-style menus | Exact row count | Always 3 or 6 rows | **Client limit** |
| Custom zoom / spyglass | Spyglass strength (1.21.5+), binoculars up to 10× | Fixed spyglass; binoculars ~2× | **Client limit** / **Planned** |
| Camera shake (earthquakes) | Hit-tilt approximations | Smooth camera shake | **Client limit** |
| Moving ships & lifts | Carried via invisible collision blocks | Ride moving blocks directly | Edition-specific |
| Forced crawling / lying down | Crawling works on half-slabs; lying renders prone/supine | Crawling requires full-block ceiling | **Client limit** |
| Plugin beds while sleeping | Custom texture | Nearest vanilla bed color while sleeping | **Client limit** |
| Custom mob armor & enchantments | Native visuals (no trims/glint on custom-model mobs) | Native mob armor; custom enchants shown as lore (no gravity/step changes) | **Approximate** / **Client limit** |
| Java resource packs in `plugins/` | Full support | Most textures, sounds, lang, fonts, custom item models; no custom blockstates/GUIs/shaders | **Approximate** |
| Snowstorm particle files | Server-driven particles (max 96/effect, no block bounce) | Native client playback with bounce | **Approximate** |

Most plugin features have been verified in the real Java client, but not yet on a real Bedrock device.

## Note for Bedrock Players: Where World Mechanics Follow Java

Apart from combat rules, world simulation follows **Java Edition mechanics** intentionally so both editions see the exact same behavior:
- Java redstone, mob spawning/AI/drops, villager trades, dispenser behavior, and spectator chest viewing.
- Hay bales reduce fall damage by 80 % (not 100 %), boats are slightly slower, campfires aren't extinguished by flowing water, rain fades gradually, and items left in crafting tables/anvils return on close.
- 3-second join invulnerability; goat horn cooldown starts on use (7 s).
- Advancements (`/advancements`) and statistics (`/statistics`) replace Bedrock achievements; permissions use standard member/operator levels rather than Bedrock Visitor ranks.

## Still on the To-Do List

Tracked in [TODO.md](TODO.md):
- Accurate weapon damage tooltips on Bedrock under Java rules
- Missing Java-exclusive particles on Bedrock
- Enabling experimental `display_entity`, `hull_entity`, and `client_cache` after real-device testing
- Bedrock-only `/dialogue` and `/camera ... play_spline` commands
- Evaluating Bedrock's `server_authoritative_sound` flag and default-on Bedrock anti-cheat on real hardware

## Not Yet Verified on Real Bedrock Hardware <a id="not-yet-seen-on-a-real-bedrock-device"></a>

Real-device testing so far covers iPhone and Xbox (LAN + split-screen). The following have only been verified with automated clients so far:
- Bedrock on Windows, Android, PlayStation, and Nintendo Switch
- Java-style combat pack visuals/sounds on Bedrock (attack sword, sweeps, dark hearts, armor stand poses)
- World border, mannequins, custom player heads, and most [plugin features](#on-servers-with-plugins)
- Scaled players (`scale` attribute; repaired in 0.9.1 against scripted clients)
- Command autocomplete suggestions and remote console connections via helper apps

If you spot a bug or unlisted difference, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues).
