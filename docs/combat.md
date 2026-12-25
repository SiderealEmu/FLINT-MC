# Combat and reach: one set of rules for both editions

Java Edition and Bedrock Edition fight by different rules in Mojang's games: Java weapons
recharge after a swing and swords sweep, Bedrock has neither, the weapons do different
damage, critical hits and knockback work differently. A Java player and a Bedrock player on
the same server would each bring their own rules, and the fight would not be fair.

Flint runs one game for both editions, so the rules are the server's, not the client's.
Everyone fights by the same rule set, whichever edition they play on. The `[combat]`
section of `flint.toml` picks it:

```toml
[combat]
rules = "java"                 # "java" (default) or "bedrock"
# Single rules can be mixed; left out, each follows `rules`.
# attack_cooldown = true
# sweep_attacks = true
# weapon_damage = "java"
# critical_hits = "java"
# knockback = "java"
entity_reach_buffer = 3.0      # blocks past a player's own reach a hit still counts (lag)
block_reach_buffer = 1.0       # the same for breaking, placing and using blocks
bedrock_cooldown_indicator = "actionbar"   # "actionbar", "title" or "off"

[looks]
style = "rules"                            # whose look: "rules", "java", "bedrock" or "off"
require_pack = true
attack_indicator = "auto"                  # "auto", "crosshair" or "hotbar"
```

Nothing is installed on any client. What the clients cannot be told is listed under
[What still differs](#what-still-differs).

## The two rule sets

| Rule | `"java"` (Java Edition 26.4.1) | `"bedrock"` (Bedrock Edition 1.26.71) |
|---|---|---|
| Attack cooldown | A weapon recharges after every swing (sword 12.5 ticks, axe 20-25, fist 5). A hit before that does 20% to 100% of the damage, by the square of the recharge. | None. |
| Hurt immunity | Half a second after a hit only a stronger hit counts, for the difference, and without the basic knockback. | The same half second; a stronger hit counts for the difference and pushes again. |
| Weapon damage | Sword 4/5/6/7/8 (wood or gold, stone or copper, iron, diamond, netherite), axe 7/9/9/9/10, trident 9, mace 6, fist 1. | Sword 5/6/7/8/9, axe one less than the sword, pickaxe and hoe two less, shovel and spear three less, trident 9, mace 6, anything else 1. |
| Sharpness | +0.5 per level, +0.5 more for the first. | +1.25 per level, rounded down. |
| Critical hit | Falling, off the ground, weapon at least 90% recharged, not sprinting. The weapon's damage x1.5 (enchantments are not multiplied). | Falling and off the ground, sprinting or not. Everything x1.5, enchantments too. |
| Sprint hit | A recharged hit while sprinting throws the target half a block more along the attacker's look. | The same idea with Bedrock's numbers (0.6 flat instead of 0.4). |
| Sweeping | A recharged sword swing from the ground hits everyone within a block of the target for 1 (more with Sweeping Edge) and pushes them. | None. |
| Knockback | 0.4 away from the attacker, 0.36 up from the ground and nothing in the air; half of the target's own motion carries over. Each Knockback level and a sprint hit add half a block along the attacker's look. | 0.4 away from the attacker and 0.4 up, also in the air (half the target's own motion carries over). A sprint hit adds 0.4, each Knockback level 0.46. Always away from the attacker's position. |
| Blocked by a shield | Nothing happens to the attacker. | The attacker is thrown back (0.6 flat, 0.4 up). |

Shared by both: armour and toughness (Bedrock uses Java's formula, measured), Fire Aspect,
weapon wear, the 5 ticks a shield needs to come up, an axe knocking a shield down for 5
seconds, and reach.

Mobs are hit by the same rules as players, and a mob's hit pushes a player by them too.

What mobs do to players also depends on the difficulty, by vanilla's rule: on easy half of
it and one more (never more than all of it), on hard half as much again, on peaceful
nothing. Explosions and sonic booms go by it whoever caused them. What players do to each
other is the same on every difficulty.

Zombies, husks, zombified piglins and piglins with a spear in hand charge with it, by the
same numbers as a player's charge at half the reach and a fifth of the speed: they lower it
ten blocks away, run past their target, turn off and come again
(`src/game/mob/goals/spear.rs`, `src/game/mob/brain/spear.rs`). The spear pushes 0.4 along
the way it points, on both editions.

## How harm moves a player

Java's server keeps a speed for each player: every tick it moves its own copy of the player on
from where the client last was, without any keys, and puts it back. What is left is gravity's
pull (−0.0784 for somebody standing), the rise and fall of a jump, a slide down a ladder, the
drag of water, and whatever pushed the player. Every push starts from it, which is why
somebody standing is thrown 0.36 up and not 0.4, and somebody in mid-jump goes on with the
jump. Cobwebs, honey, soul sand, slime, currents and bubble columns change it too, and a
teleport ends it. Flint keeps the same (`src/game/sim/player_motion.rs`). At the end of the
tick:

- **A hit** from somewhere (a blow, an arrow, a potion, thorns, a falling block, `/damage ...
  by` or `at`) throws the player 0.4 away from it: a projectile the way it flew, a rocket,
  potion or blow away from where it is. A `mob_attack` from nowhere throws any way. It also
  tilts a Java player's view, unless a shield stopped it. What a mob has on top (a ravager, a
  hoglin's toss, an iron golem's throw, the Punch enchantment) is added before it is sent.
- **A snowball** pushes without hurting. Eggs and ender pearls do nothing (by `"bedrock"`
  knockback they push too).
- **Harm that does not push** (fire, lava, poison, cactus, hunger, falls, blasts) still sends
  the player that speed: a runner stops short. Drowning does not even do that. Mojang's Bedrock
  server leaves Bedrock players alone here, and so does Flint.
- **A stronger hit within the half second** takes its difference in health and moves nobody.
- **A player's own hit** tells the target at once, and the server then forgets the push, so the
  next one starts from what was there before. A sweep, a mob and an arrow leave theirs.

`tools/push_bot.py` checks all of it, on Flint and on vanilla.

## Reach

Reach is checked the way Java's server does it, for both editions: from the player's eyes
to the target's box (or the block's cube), within the player's own reach plus a buffer for
lag. Own reach is 3 blocks for entities (5 in creative) and 4.5 for blocks (5 in creative);
the buffers are `entity_reach_buffer` (3) and `block_reach_buffer` (1). A Bedrock client
reaches blocks 5 blocks away by itself (12 in creative): Flint accepts what the player's
own client lets them do, so a Bedrock player is never refused a block their game showed as
in reach.

Mojang's Bedrock server accepts hits up to 6.6 blocks away (feet to feet) and refuses 6.8;
Flint's 3 + 3 from the eyes comes to about 6.3. This is a limit against cheating, not
something a player feels: no client offers a hit beyond its own 3 blocks. The
[anti-cheat](anti-cheat.md) is stricter: it knows how late a player sees the others, and looks
whether the target was within their own reach at that time.

## What each edition's client needed

The rules are the server's, but each client has habits of its own. What Flint does so that
both feel the same:

- **Bedrock swings before it attacks**, Java attacks and then swings. A swing at nothing
  restarts the cooldown, so every Bedrock hit used to count as a hit right after a miss and
  did 20% damage. The swing that belongs to an attack no longer restarts it.
- **Bedrock has no cooldown meter.** Under Java's rules Flint sends Bedrock players a small
  resource pack with Java's own (see "The look that goes with the rules"). Players without the
  pack get ten dots above the hotbar that fill up while the weapon recharges, like Geyser's.
  `bedrock_cooldown_indicator` moves the dots under the crosshair, or switches both off.
- **Java draws its meter from the attack speed attribute.** With the cooldown off, Java
  players get an attack speed so high that the meter never shows.
- **Sprinting is left to the client.** Vanilla's server stops the attacker's sprint after a
  sprint hit and the client does the same on its own; Flint's server stopping it as well
  left players walking with the sprint key held.
- **A Bedrock client can hold its sprint flag while standing still**; that is no sprint hit
  (a Java client cannot do it, and Mojang's Bedrock server ignores it too).
- **Shields**: a Bedrock player blocks by sneaking with a shield in hand. While they keep
  sneaking, the shield comes back up by itself when an axe's 5 seconds are over, as on
  Mojang's Bedrock server; a Java player presses use again.
- **Sounds**: Bedrock has one hit sound and a critical one. Java's strong, sweep and
  knockback sounds all map to it (once per hit), Java's weak and no-damage sounds to
  Bedrock's miss sound, so that Bedrock players hear a hit that was not recharged. Players with
  the pack below hear Java's own instead.
- **Exact numbers**: Bedrock clients get their exact health (it used to be rounded up) and
  positions with Mojang's 1.62001 eye offset.

## The look that goes with the rules

Everyone fights by one edition's rules, so everyone should see what that edition shows. Players of
the other edition download a small resource pack when they join (`src/looks`).

### Java's rules: Java's look for Bedrock players

- **The attack indicator.** Java's sword fills up under the crosshair, and shows Java's "ready"
  picture once the weapon is ready and something alive is in reach. On touch controls without a crosshair
  it fills beside the hotbar, Java's other place for it (`attack_indicator`). It fills by Java's
  own arithmetic, after changing items and for the bare hand too.
- **The sweep** of a sword, and the dark hearts and blue sparkles of strong and enchanted hits.
- **The sounds of a blow**: Java's sweep, knockback, strong, weak and critical sounds, each when a
  Java player hears it. The game's own hit sound is silent.
- **Armor stands** in any pose, without arms or base plate where Java shows none. (Bedrock itself
  has thirteen poses, and always arms.) The server works out each limb's turn, since Bedrock's hang
  on the body and Java's do not (`src/bedrock/stand.rs`).
- **Illusioners, killer rabbits and spectral arrows** in their own colours; Bedrock has none of them.
  An illusioner's four copies of itself are there under every look.
- **The world border** as Java's wall of light, blue, green or red.

The pictures and the sounds are Mojang's: the first start downloads those few from Mojang's own
servers, together with five of the definitions Mojang publishes for people who make Bedrock packs
([bedrock-samples](https://github.com/Mojang/bedrock-samples)), adds to them, puts the pack together
and keeps it in the cache folder. None of them is part of Flint. If that fails, the server says
so and players see what they saw before. It asks again after 1, 5 and 15 minutes and then every hour:
who joins once everything has arrived gets the whole pack.

The game has no way to draw a new thing by a server's word, so the pack uses a detour that GeyserMC
found: the server sends a "tip" text that the pack does not show, but reads. It says which picture
to draw and how far it is filled. Whatever else would show as a tip comes over the hotbar instead,
where Java shows it too.

### Bedrock's rules: Bedrock's look for Java players

- **Tooltips** say what an item does the way Bedrock writes it: "+7 Attack Damage" on a diamond
  sword, "+13" with Sharpness V, "+3 Armor" on a helmet, and nothing of an attack speed. The
  numbers are those of the server's rules (`weapon_damage`). They travel with the items, not in the
  pack, and are taken off again when a creative player's game sends an item back. In creative the
  menu itself, and what was just taken from it, still says Java's.
- **Buttons, sliders, text fields, the tooltip's box and the experience bar** have Bedrock's
  pictures. (Hearts, hotbar, slots and nearly all blocks and items look the same in both games.)
- **Water** has Bedrock's colour in every biome, from above and below. This needs no pack either.
- No attack indicator, sweeps or dark hearts, since Bedrock has none.

The pack comes from the port the game itself uses, like the one with what plugins add, and lies
under the server's own resource pack if there is one.

### For both

`require_pack = false` lets players join without the pack. `style = "off"` sends none.

## How the Bedrock rules were measured

`tools/bedrock_diff` plays the same script against Mojang's Bedrock Dedicated Server
1.26.71 and against Flint, with two scripted Bedrock clients that hit each other, and
compares what the victim was sent: the health lost, the velocity it was thrown with, the
sounds and the critical-hit sparkles. The `pvp`, `pvp2` and `pvp3` scenarios cover every
tool tier, Sharpness, Knockback, sprint hits, hits on jumping, falling and walking victims,
critical hits at every point of a jump, armour of every tier including netherite's
knockback resistance, hits every 2 ticks, reach from 2.5 to 8 blocks, shields raised 0 to
10 ticks before the hit, axes on shields, and hits on a cow and a zombie.

What Mojang's server does, as formulas (velocities in blocks per tick, `res` is knockback
resistance, `v` the victim's own velocity):

- flat push = `v.flat / 2 + 0.4 x (1 - res)`, upward push = `min(0.4, v.y / 2 + 0.48 x (1 - res))`
  (a standing player has `v.y = -0.0784`, which gives exactly 0.4)
- a sprint hit or Knockback adds `F = (0.4 if sprinting + 0.46 x level) x (1 - res)`:
  flat = `flat / 2 + F`, up = `min(0.4, up / 2 + 0.3 x F)`
- measured: plain 0.4 / 0.4, sprint 0.6 / 0.32, Knockback I 0.66 / 0.338, Knockback II
  1.12 / 0.4, sprint + Knockback II 1.52 / 0.4, full netherite 0.24 / 0.2488

With `rules = "bedrock"` Flint gives the same damage and the same push as Mojang's server
on every measured hit. What is left:

- A victim that is still sliding from an earlier hit is pushed up to 0.03 differently,
  because the two servers see its last movement a tick apart.
- Mojang's server lets a shield block about one tick later than Flint (6 to 7 ticks after
  the sneak instead of 5 to 6), and now and then blocks a hit one tick after the sneak.
  Flint keeps Java's 5 ticks for both rule sets.
- Reach, as described above.
- Mobs fly their own way after the push (Flint's mobs move by Java's physics).

## How "the same for both editions" was checked

- `src/game/sim/melee_tests.rs` plays every fight twice, once with the packets in a Java
  client's order and once in a Bedrock client's, under both rule sets, and requires the
  same damage and the same push.
- `tools/combat_bot.py` plays six fights with two real Java connections; the `pvpj`
  scenario of `tools/bedrock_diff` plays the same six with two real Bedrock connections.
  With the default rules both print:

  | Fight | Damage | Push (x, up, z) |
  |---|---|---|
  | Fist | 1 | 0, 0.36, 0.4 |
  | Iron sword, recharged | 6 | 0, 0.36, 0.4 |
  | Iron sword again 10 ticks later (not recharged) | 4.59 (5.26 after 11 ticks) | 0, 0.36, 0.4 |
  | Iron sword while sprinting | 6 | 0, 0.4, 0.7 |
  | Iron sword while falling (critical) | 9 | 0, 0.36, 0.4 |
  | Iron sword with Knockback II | 6 | 0, 0.4, 1.2 |

  These are vanilla Java's numbers. The Bedrock clients also get the cooldown meter (about
  90 updates in the run), the Java clients none.

To run them:

```sh
# Java clients (needs an offline-mode flat survival server with the bot's ops.json)
python3 tools/combat_bot.py ops > ops.json
python3 tools/combat_bot.py 127.0.0.1 25565 /tmp/combat_out

# Bedrock clients under Java rules, Flint alone
bedrock_diff run -flint target/release/flint -only pvpj

# Bedrock rules against Mojang's server
BEDROCK_DIFF_FLINT_CONFIG=$'[combat]\nrules = "bedrock"' \
  bedrock_diff run -flint target/release/flint -bds <bds dir> -only pvp,pvp2,pvp3
```

## What still differs

(This is about fighting. [Java and Bedrock](java-and-bedrock.md) lists every difference players notice.)

Things only the client decides, which a server cannot change without a mod:

- **Tooltips.** A Bedrock player's iron sword says 7 also under Java rules, where it does 6.
  (Java players are told the right number under both, see above; with `style = "off"` theirs
  says 6 under Bedrock rules, where it does 7.)
- **Block reach.** A Bedrock client reaches half a block further than a Java client (5
  instead of 4.5), and 12 blocks in creative.
- **The sweep and critical animations** are each client's own.
- **Movement** (sprint speed, jump height, swimming) is simulated by each client. The two
  games agree on the basics, and Flint leaves honest movement alone. The
  [anti-cheat](anti-cheat.md) undoes what no Java game could do, and watches Bedrock players.

## Code

- `src/game/combat.rs`: the rules and all the arithmetic (cooldown, damage, critical hits,
  sweeps, both knockbacks, the meter), with no access to the game. Unit tests hold
  Mojang's measured numbers.
- `src/game/sim/spear.rs`, `mace.rs`: the spear's jab and charge, the mace's smash.
- `src/game/sim/melee.rs`: `Player.attack` for player and mob targets, reach, the sweep,
  sounds, the Bedrock meter.
- `src/game/sim/player_motion.rs`: the speed the server keeps for each player, what harm and
  hits do to it, and when the client hears of it.
- `src/looks`: the looks: `bedrock.rs` is Java's for Bedrock players (the pack, and the texts that
  drive it), `java.rs` Bedrock's for Java players (the pack, tooltips, water). Their files are in
  `assets/looks`.
- `src/config.rs`: the `[combat]` and `[looks]` sections.
- Front ends: `src/java/conn.rs` (punch packet), `src/bedrock/conn.rs` (swing and missed
  swing), which only translate packets.
