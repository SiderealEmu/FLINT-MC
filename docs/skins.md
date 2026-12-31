# Cross-Edition Skins

Flint displays Java skins to Bedrock players and Bedrock skins to Java players. Because the two editions handle skin verification differently, each direction works a little differently.

## What Players See

| Viewer | Target | Result |
| --- | --- | --- |
| Bedrock | Java player | Java skin (classic or slim arms) + cape, respecting skin layer toggles |
| Bedrock | Java player (default skin) | Matching built-in skin (Steve, Alex, Zuri, etc.) |
| Java | Bedrock player (classic skin) | Exact skin (once signed) |
| Java | Bedrock player (character creator / 3D) | Flattened onto the standard Steve/Alex model |
| Bedrock | Bedrock player | Full native skin (3D geometry, animations, character-creator parts) |
| Bedrock | Player head block | Rendered with the head's texture (nearest 128 within 32 blocks) |

Live Bedrock skin swaps propagate immediately. Bedrock capes cannot be shown to Java clients because Java only renders Mojang-issued capes.

## Setup <a id="setting-it-up"></a>

- **Java → Bedrock:** Works automatically with zero setup.
- **Bedrock → Java:** Java clients **refuse unsigned skin textures** — every texture must be signed by Mojang. To enable full Bedrock-to-Java skins, create a free API key at [MineSkin](https://account.mineskin.org/keys) and add it to `flint.toml`:

```toml
[skins]
mineskin_key = "your-api-key"
```

Each unique skin is uploaded once (unlisted, with no player name or ID attached) and cached permanently in `cache/skins/`. Uploads only run when a Java player is online to see the skin and respect MineSkin's rate limits. The same key also signs custom skins provided by plugins.

### Without a MineSkin key

With `geyser_lookup = true` (default) in online mode, Flint queries Geyser's public API (`api.geysermc.org`) using the Bedrock player's public XUID to see if a signed skin already exists. Set `geyser_lookup = false` to disable third-party lookups completely.

### Offline mode

When `online_mode = false`, Java players have no verified skin data. Set `offline_lookup = true` to fetch Java skins from Mojang by username for both editions.

### All `[skins]` settings

```toml
[skins]
java_to_bedrock = true    # show Java skins & capes to Bedrock players
bedrock_to_java = true    # show Bedrock skins to Java players
mineskin_key = ""         # MineSkin API key; empty = no uploads
geyser_lookup = true      # fallback lookup on api.geysermc.org
offline_lookup = false    # lookup Java skins by name in offline mode
cache = "cache/skins"     # local skin cache directory
```

## External Network Calls

- `textures.minecraft.net` — downloads Java skins/capes (once per texture).
- `piston-data.mojang.com` — fetches built-in default skins from Mojang's client jar (once each, no player info sent).
- `mineskin.org` (if `mineskin_key` is set) — uploads unlisted Bedrock skin PNGs for signing (no player names/IDs).
- `api.geysermc.org` (if `geyser_lookup = true`) — queries public Bedrock XUIDs.
- Mojang API (if `offline_lookup = true`) — looks up Java usernames.

## Implementation & Testing

Implemented in `src/skin/` (PNG codec, 64×32 → 64×64 conversion, 3D Bedrock geometry flattener, disk cache) and `src/bedrock/skin.rs` (Bedrock wire format, keeping own-skin unforced so Bedrock clients keep rendering their full local skin). Verified by unit tests and `tools/skin_bot.py` against local mock Mojang/MineSkin endpoints.
