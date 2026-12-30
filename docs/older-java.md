# Older Java Edition Support

Players running older Java Edition versions (**1.20 through 26.4**) can join a Flint 26.4.1 server directly — no ViaVersion plugin, proxy, or client mod required.

| Java Versions | Supported |
| --- | --- |
| 1.20 – 26.4.1 | Yes |
| 1.19 and older | Not planned |

Flint runs all simulation natively on 26.4.1 and translates packets on the fly (`src/java/older/`) only for older clients. Connections on 26.4.1 pay virtually zero overhead (a single branch check per packet).

## What Older Clients Experience

- **Same gameplay rules:** Combat, mobs, redstone, recipes, and loot all run on 26.4.1 server rules.
- **Nearest-equivalent fallback:** Blocks, items, mobs, sounds, and particles added in newer versions map to the closest look/behavior available in the player's version (e.g., newer wood planks appear as oak planks). Items retain their true server data and names — moving or trading them never loses data.
- **Client UI limits:** Client-side features added in later versions (new menus, movement mechanics, non-elytra gliding before 1.21.2, multi-pack stacking before 1.20.3) aren't present in older clients.

## Plugin Content on Older Java Clients <a id="what-plugins-add"></a>

Custom blocks, items, models, and mobs added by Flint plugins also render on older Java versions automatically — Flint generates version-appropriate pack overlays with no extra work from plugin authors. Minor visual differences by client version:

| Client older than | Difference |
| --- | --- |
| 26.1 | Baby mobs don't render armor (vanilla client behavior) |
| 1.21.11 | Multi-axis rotated model elements approximate to the closest single-axis rotation |
| 1.21.9 | Custom panes, chains, lanterns, and wall boards fall back to vanilla appearance |
| 1.21.6 | Rotated model elements snap to 22.5° increments |
| 1.21.4 | Items with separate inventory icons and 3D hand models show the icon everywhere; held connected fences/panes look vanilla |
| 1.21.2 | Custom plugin armor isn't rendered on worn bodies (helmets show as icons) |
| 1.20.3 | Custom copper doors and trapdoors look vanilla |

*(The optional [companion mod](../companion/README.md) is for Java 26.4.1 only and is not needed here.)*

## Configuration

Set the minimum allowed version in `flint.toml`:

```toml
[java]
oldest_version = "1.20"   # set to "26.4.1" to allow only the newest version
```

Clients below `oldest_version` see the standard version-mismatch indicator in the server list and cannot join.
