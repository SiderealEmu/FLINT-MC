# Cross-Save: One Account Across Java & Bedrock

Players who own both Java Edition and Bedrock Edition can link their accounts on a Flint server to share a single save — same inventory, location, advancements, and permissions regardless of which edition they log in with.

## Linking Your Accounts

1. Join on either edition and run `/link`. Flint gives you a temporary code valid for 10 minutes.
2. Join on your other edition and run `/link <code>`.
3. Choose which existing save to keep: `/link <code> java` or `/link <code> bedrock` (clickable on Java).

If your active save changes, you'll be asked to reconnect once. After that, linking is permanent on this server.

> [!IMPORTANT]
> Never share your `/link` code or enter someone else's. Linked accounts share full inventory, world access, and operator permissions.

## What Is Shared

- Inventory, armor, ender chest, XP, health, hunger, and potion effects
- Position, dimension, and respawn point
- Advancements, statistics, and unlocked recipes
- Operator status, whitelist entry, plugin permissions, and plugin player data
- Scoreboard entries, teams, and tamed pets (pets tamed on Bedrock transfer to your linked Java UUID)

When logged in via Bedrock, you appear under your Java username with your Bedrock skin. You can only be online on one edition at a time (joining on the other kicks the first session, just like double-logging).

## Unlinking

Run `/unlink` followed by `/unlink confirm`. The shared save stays on your Java account, and your original Bedrock save (which Flint preserved rather than deleting) is restored.

## Server Owner Controls

Cross-save is **enabled by default** (`cross_save = true` in `flint.toml`) and does nothing for unlinked players. Level-3+ operators and the console can manage it live:

| Command | Action |
| --- | --- |
| `/crosssave` | Show status and linked account count |
| `/crosssave on` / `off` | Toggle cross-save (saved to `flint.toml`; existing links remain stored) |
| `/crosssave list` | List linked accounts |
| `/crosssave unlink <player>` | Unlink a player's accounts |

Bans, ops, and whitelist commands apply to both linked accounts. Mappings are stored in `linked-accounts.json` (include it in off-site backups). If a plugin overrides `/link`, players can use `/crosssave link` and `/crosssave unlink`.

*(Why manual linking is required: Mojang Java UUIDs and Xbox Live Bedrock XUIDs don't expose any link between each other, even under the same Microsoft account, and usernames aren't proof of ownership. With `online_mode = false`, account identity isn't verified, so linking has the same security as offline mode.)*
