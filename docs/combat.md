# Combat & Reach: Unified Rules for Both Editions

Vanilla Java and Bedrock use completely different combat mechanics (attack cooldowns, sweeping, weapon damage, crits, knockback). Letting each client play by its own rules would make cross-play unfair.

Flint enforces a single server-authoritative combat ruleset for everyone, controlled under `[combat]` and `[looks]` in `flint.toml`:

```toml
[combat]
rules = "java"                 # "java" (default) or "bedrock"
# Optional per-rule overrides (default to `rules` if omitted):
# attack_cooldown = true
# sweep_attacks = true
# weapon_damage = "java"
# critical_hits = "java"
# knockback = "java"
entity_reach_buffer = 3.0      # latency reach buffer for entity hits (blocks)
block_reach_buffer = 1.0       # latency reach buffer for block interaction (blocks)
bedrock_cooldown_indicator = "actionbar"   # fallback without pack: "actionbar", "title", or "off"
bedrock_offhand = "bedrock"    # "java": Bedrock players hold anything in the off hand (see below)

[looks]
style = "rules"                # resource pack UI/visuals: "rules", "java", "bedrock", or "off"
require_pack = true
attack_indicator = "auto"      # Bedrock placement under Java rules: "auto", "crosshair", or "hotbar"
```

## The Two Rulesets

| Rule | `"java"` (Java 26.4.1) | `"bedrock"` (Bedrock 1.26.71) |
| --- | --- | --- |
| **Attack cooldown** | Sword 12.5 ticks, axe 20–25 ticks, fist 5 ticks; uncharged hits deal 20–100 % damage (quadratic curve) | None |
| **Hurt immunity** | 10 ticks (0.5 s); stronger hits deal the damage difference with no extra base knockback | 10 ticks; stronger hits deal the difference and re-apply knockback |
| **Weapon damage** | Sword 4/5/6/7/8 (wood/gold, stone/copper, iron, diamond, netherite); axe 7/9/9/9/10; trident 9; mace 6; fist 1 | Sword 5/6/7/8/9; axe −1; pickaxe/hoe −2; shovel/spear −3; trident 9; mace 6; other 1 |
| **Sharpness** | `+0.5 × level + 0.5` | `floor(1.25 × level)` |
| **Critical hit** | Falling, airborne, ≥90 % charged, not sprinting; ×1.5 base weapon damage | Falling, airborne (sprinting allowed); ×1.5 total damage including enchantments |
| **Sprint hit** | Charged sprint hit adds 0.5 blocks knockback along attacker look direction | Adds 0.6 horizontal / 0.32 vertical knockback |
| **Sweeping** | Charged grounded sword hit damages & pushes mobs within 1 block (scaled by Sweeping Edge) | None |
| **Knockback** | 0.4 horizontal, 0.36 upward from ground (0 extra lift airborne), half existing velocity preserved | 0.4 horizontal, 0.4 upward (even airborne), half existing velocity preserved; +0.46 per Knockback level |
| **Shield block** | No attacker recoil | Knocks attacker back (0.6 horizontal, 0.4 upward) |

Shared across both rulesets: armor/toughness formula, Fire Aspect, durability wear, 5-tick shield raise delay, 5-second axe shield disable, spear jab/charge (including spear-charging mobs), mace smash, difficulty scaling for mob-to-player damage, and reach checks.

## The Off Hand on Bedrock

Bedrock Edition only lets shields, totems, arrows, maps, fireworks and nautilus shells into the off hand. With `bedrock_offhand = "java"` Flint turns on the game's own "Off-hand Parity" (an experiment Mojang added in 1.26.70), and Bedrock players get what Java players have:

- Any item can be moved into the off hand's slot in the inventory, and blocks, food and tools are used from there.
- As on Java, the button that uses things tries the main hand first, and the off hand only if that did nothing: a crafting table opens and the torch in the other hand is not placed.
- A button swaps the two hands: F on a keyboard, the left face button on a controller (X on an Xbox).
- With Java's look on (`[looks]`), the empty slot shows a hand and not a shield.

It is off by default because Mojang still calls it an experiment. The setting is read at the start of the server.

## Server-Side Player Motion & Knockback

Like vanilla Java, Flint tracks a server-side velocity vector per player (`src/game/sim/player_motion.rs`) accounting for gravity (`-0.0784` while grounded), jumps, ladders, water/bubble columns, cobwebs, honey, soul sand, and slime blocks. Knockback combines with this velocity, which is why grounded players lift 0.36 blocks instead of 0.4 and jumping players carry momentum into knockback.

- Directional hits tilt Java camera hurt-view (unless blocked by a shield) and layer mob/enchantment extras (ravager, hoglin, iron golem, Punch).
- Snowballs always apply knockback; eggs and ender pearls only apply knockback under `"bedrock"` rules.
- Non-directional damage (fire, lava, poison, cactus, fall, explosions) zeroes/resets Java player momentum via velocity packets, while leaving Bedrock players alone (matching BDS).

## Reach Validation

Reach is measured from attacker eye position to target bounding box (3.0 blocks for entities, 4.5 for blocks; 5.0 in creative) plus `entity_reach_buffer` / `block_reach_buffer` for latency. Because Bedrock clients natively allow 5-block block reach (12 in creative), Flint honors Bedrock's native block reach so legitimate clicks aren't rejected. Tighter lag-compensated reach validation is handled by the [anti-cheat](anti-cheat.md).

## Client-Side Quirks Flint Normalizes

- **Bedrock swing order:** Bedrock sends an arm swing packet *before* an attack packet. Flint prevents the paired swing from resetting the attack cooldown.
- **Cooldown display:** Under Java rules, Bedrock players receive Java's crosshair/hotbar attack indicator via Flint's generated resource pack (falling back to 10 actionbar dots if declined). Players who have a plugin's picture beside the hotbar see it under the crosshair from then on. Under Bedrock rules, Java players receive a high `attack_speed` attribute so the cooldown bar stays hidden.
- **Sprinting:** Sprint state stays client-controlled; standing-still Bedrock sprint flags don't trigger sprint-knockback.
- **Shields:** Sneaking Bedrock players automatically re-raise shields when an axe's 5-second disable expires (matching BDS).
- **Sounds & precision:** Hit sounds map cleanly across editions, and Bedrock receives exact floating-point health and Mojang's `1.62001` eye offset.

## Cross-Edition Resource Packs (`src/looks/`)

When `[looks] style` is active (default `"rules"`), Flint generates a small resource pack at startup using Mojang's official assets (fetched once and cached; never shipped in Flint):
- **Java rules → Bedrock players:** Adds Java's attack indicator (driven via hidden tip payloads, similar to Geyser), sweep/crit/dark-heart particles, Java hit sounds, arbitrary armor-stand limb poses (`src/bedrock/stand.rs`), illusioners/killer rabbits/spectral arrows, and the Java world border.
- **Bedrock rules → Java players:** Rewrites weapon tooltips to Bedrock damage values, applies Bedrock UI textures (buttons, sliders, XP bar), and sets Bedrock biome water colors.

Set `require_pack = false` to make the pack optional, or `style = "off"` to disable it.

## How Bedrock Formulas Were Measured & Verified

Bedrock combat formulas were empirically captured against Mojang's Bedrock Dedicated Server 1.26.71 via `tools/bedrock_diff` (`pvp`, `pvp2`, `pvp3` covering 120+ hits across tool tiers, enchantments, armor, shields, and movement states):

- Base knockback: `flat = v.flat / 2 + 0.4 × (1 - res)`, `up = min(0.4, v.y / 2 + 0.48 × (1 - res))`
- Sprint / Knockback enchant bonus: `F = (0.4 [sprint] + 0.46 × level) × (1 - res)`, `flat = flat / 2 + F`, `up = min(0.4, up / 2 + 0.3 × F)`

Cross-edition parity is verified by unit tests (`src/game/sim/melee_tests.rs`) and live dual-client tests (`tools/combat_bot.py` on Java and `bedrock_diff -only pvpj` on Bedrock), asserting identical damage and knockback vectors across both editions.
