# Vanilla parity

How close is Flint to vanilla Minecraft? This page lists what has been compared with Mojang's own servers, how it
was done, what came out, and what still differs.

*Updated January 2, 2027. Java side: vanilla 26.4.1. Bedrock side: Mojang's Bedrock Dedicated Server 1.26.71.*

**In short:** redstone, pistons, hoppers, loot, recipes and commands gave the same results as vanilla in the checks below,
tick by tick and block by block, apart from what either server decides by chance. New land from the same seed has the same terrain, biomes and structures. What
differs there is 0.066 % of the blocks, nearly all of them leaves and patches of rock, and vanilla differs from itself by more than that
when its chunks are made in another order. The differences we know of are [listed here](#known-differences), and so is what
[nobody has compared yet](#not-compared-yet).

There is no single "percent vanilla" on this page, because no such number would be honest: it depends on what one counts.
Each row says what was compared and how much of it was the same.

## At a glance

Rows marked **Jan 1** were all played again for this page, with new random seeds, on the development build of January 1, 2027
(commit `4a81481`) beside a fresh vanilla 26.4.1 server. The others keep the date of their last run.

| What | How much was compared | Result | Run |
|---|---|---|---|
| [New land from the same seed](#the-same-world-from-the-same-seed) | 57.8 million blocks | Biomes and places of structures all the same; 0.066 % of blocks in no vanilla world, where vanilla differs from itself by 0.036 to 0.44 % | **Jan 1** |
| [Contraptions](#redstone-and-contraptions), tick by tick | 30 scenes and 500 random boards, 8.7 million lines | All the same | **Jan 1** |
| Piles of random blocks that are changed and watched | 3,840 | 3,839 the same | **Jan 1** |
| Random hopper, dropper and crafter factories | 2,000 | 1,998 the same, 2 by chance | **Jan 1** |
| Dispensers: any item at any block | 12,096 shots | 12,095 the same | **Jan 1** |
| Large redstone machines | 64 ticks of 7 kinds of fields | All the same | Dec 30 |
| Light | 7.1 million levels | All the same | **Jan 1** |
| [Clicks](#blocks-items-and-clicks) with any item on any block | 15,120 | 15,113 the same, none of the 7 a fault we know of | **Jan 1** |
| Clicks in chests, furnaces and other screens | 5,626 | All the same | **Jan 1** |
| [Loot tables](#loot-trades-recipes-and-data) from the same random sequence | 1,630 | All the same | **Jan 1** |
| Recipes | all 1,815 | All the same | Dec 24 |
| Saved data of blocks, mobs and items | 27,825 looks | All the same | **Jan 1** |
| [Damage](#mobs) of every kind to every mob | 93 types of mobs | All the same | **Jan 1** |
| Ways that mobs find | 1,531 | 1,527 the same, 4 by chance (camels) | **Jan 1** |
| [Commands](#commands-and-data-packs), at random | 6,000 | 9 differ: timing, Flint's own commands, one way of printing names | **Jan 1** |
| Published data packs | 1,148 loaded, 320 older ones played | Load with the same result | December |
| [A vanilla world](#saved-worlds) opened and saved by Flint, then opened by vanilla again | 5,535 pieces of files | The same but for clocks, chance and order | **Jan 1** |
| [Bedrock](#bedrock): packets beside Mojang's Bedrock server | 119 scripted sessions | No difference without a known reason | With each change |

## The same world from the same seed

Flint and vanilla were given the same seed, and both made the same new land: three places of 196 chunks each, 588 chunks or **57.8 million blocks** (air included),
from the bottom of the world to the top. Because vanilla does not make quite the same world twice, four worlds of vanilla's served as the
measure. A block counts as different only if **none** of the four has it in that place.

| Seed 270101, January 1, 2027 | Blocks that no vanilla world has there | Share of all blocks | Blocks with another biome | Structures that start elsewhere |
|---|---:|---:|---:|---:|
| **Flint** | 37,992 | **0.066 %** | **0** | **0** |
| Vanilla, chunks asked for in the same order (against three others) | 20,699 | 0.036 % | 0 | 0 |
| Vanilla, chunks asked for in random order | 107,088 | 0.185 % | 0 | 0 |
| Vanilla, chunks asked for in reverse | 255,278 | 0.442 % | 0 | 0 |

Without the air, which is two thirds of it, the share for Flint is 0.20 %.

- **What differs:** leaves, snow on them, and patches of rock and ice. Which tree stands in full and which one gives way depends on which of two neighbouring chunks is decorated
  first, and on a server with several threads that is chance. So vanilla differs from itself in the same way, and by more as soon as players come from another side.
- **The day's first run** (seed 20261221) gave 26,955 blocks, 0.047 %, with vanilla at 0.15 to 0.25 % in another order.
- **Biomes:** that run also found a real fault: 945 blocks at the edges of cave biomes had the wrong biome. It is repaired. On three more seeds (20261221, -777001 and 424242)
  945, 320 and 642 wrong blocks became 0, 0 and 0.

More exact than two living worlds is the generator alone, with the order of the chunks held still
([`GenDump`](../tools/validator) writes down what vanilla's own generator makes):

- **Terrain:** the same to the last block, in all three dimensions.
- **Biome by biome:** 27 samples of the Overworld and 11 of the Nether and the End, with ores, trees, caves and plants, match
  block for block.
- **Structures:** every type, every piece. Who lives in them and what their chests, vaults and spawners hold is the same in all 52
  kinds of structures (`dwellers.py`).
- **Changed worlds:** data packs with random terrain, features and structures (126 dimensions with 378 features, 40 with other
  terrain, 40 with other structures) and 25 worlds of published data packs come out the same (`land_fuzz.py`, `world_packs.py`).
- **Old worlds:** the seam between old and new land is blended as in vanilla (`seam.py`).
- **Light:** the light saved with the land is vanilla's.

Flint's [far terrain](technical.md#far-terrain), which players see beyond the distance where the world runs, is not a vanilla feature. It is a
quick sketch of the land: its height is right in 99.35 to 99.87 % of the columns. It is replaced by the real land as you come near.

## Redstone and contraptions

Redstone has no dice in it, so here everything has to be the same: every block, in every tick, in the same order. That includes the order in
which redstone dust tells its neighbours, which in vanilla follows from how Java sorts a hash set. Flint does the same sums.

**Tick by tick.** A machine is built on both servers, the game is stopped, and after each single tick every block, every waiting block tick,
every moving piston and every item in a container is written down and compared. All **30 scenes** and **500 random boards** were the same to the last line on
January 1: 8.7 million lines. The scenes are in
[`tools/parity/scenarios`](../tools/parity/scenarios):

| Contraption | What it checks |
|---|---|
| Flying machine | Slime blocks, a pushing and a pulling piston, observers that are carried along: it flies 15 blocks and sets off itself |
| Item sorter | Hoppers, a comparator that counts, a torch that holds a hopper: cobblestone goes to the chest, dirt and sand stay out |
| Two by two piston door | Closes, opens, and leaves blocks behind when the pulse is too short |
| Hopper clock | Two hoppers, two comparators and a block of redstone that pistons push to and fro |
| Comparator clock, observer clock, repeater chain, redstone torch burning out | Clocks and delays, and torches that go out when they are switched too often |
| Dust lines, dust forks that end in repeaters or observers, diodes, blocks that carry power | Signal strength, priorities, and who is told first |
| Pistons: push, pull, slime and honey, limit of 12 blocks, quasi-connectivity, dropping a block on a short pulse | What moves, when, and what stays |
| Crafter, dropper chain, rails, tripwire | Items and carts driven by redstone |
| Water, lava, waterlogged blocks, bubble columns, falling sand, scaffolding, plants | What redstone builds stand in |
| 500 random boards | Dust, repeaters, comparators, torches, pistons, slime, observers and lamps on 8 by 8 blocks, thrown together by a random number and started by a repeater |

**Big machines.** [Stress scenes](stress.md#did-they-all-do-the-same-work) are checked the same way: 162 counters with 2,268 pistons and 1,944 lamps, 225 fields of
dust, 12,400 repeaters, 517 pistons with slime blocks, 961 copper bulbs, 15,376 hoppers and 11,844 furnaces were the same as in
vanilla in 64 of 64 ticks (December 30).

**Random piles.** `block_fuzz.py` throws together blocks of any kind in any state (dust, pistons, rails, doors, sand, water, plants), changes some of them, and looks
at them for 50 ticks. Played again on January 1:

| Piles of | Piles | Different |
|---|---:|---:|
| Blocks of every kind | 1,280 | 1 |
| Mostly redstone dust | 640 | 0 |
| Mostly repeaters, comparators and observers | 640 | 0 |
| Mostly pistons, slime and honey | 640 | 0 |
| Blocks with items, orbs, sand, TNT, carts, boats and armour stands thrown in | 320 | 0 |
| The same with an explosion and mobs | 320 | 0 |

The one that differs is a daylight detector that water closes in: it read 13 where vanilla's still read 14. Both servers show the same two numbers,
but vanilla works out its light between the ticks, so a detector that looks in that very tick sees the old light.

**Random factories.** `machine_fuzz.py` puts hoppers, droppers, dispensers, furnaces, brewing stands, crafters, composters, comparators and
campfires together at random and lets them work. Of **2,000 factories** (57,641 looks into their blocks) on January 1, two
differed, both because a dropper or dispenser picks one of its items by chance: played again, vanilla's own answer changes from run to run too.

**Dispensers.** Any item that does something of its own, shot at any block in any state: **12,096 shots**, 1 different on January 1 (bone meal on glow lichen, see [below](#known-differences)).

**Farms.** Eleven farms that players build (iron, wool, chickens, crops, spawners and others), a mob tower, a gold farm and the slimes of flat land were left running
for days of game time and yielded as much as in vanilla, within what chance allows (`farms.py`, December). On January 2 the eleven farms ran for one more day: every harvest was within chance, for example 924 bamboo on vanilla and 912 on Flint, 69 and
64 iron ingots, 17 and 16 iron golems killed. The string of the cave spider farm was far apart at first (143 and 255), so ten more of these farms ran: 846 and 792.

Flint can spread distant machines over several cores. The result is the same as on one: how that is done and checked is described in
[Multi-core ticking](multicore-ticking.md).

## Blocks, items and clicks

Scripted players do the same on both servers, at random. Compared are the blocks, what lies about, what the players hold, their health and hunger, and in most checks every
packet that the player and somebody watching get. All of these were played on January 1 and 2 with new seeds:

| What the players did | How much | Different | What differed |
|---|---:|---:|---|
| Right clicks: any item on any block in any state, from any side | 15,120 | 7 | Throws of dice (paintings, dragon eggs), unused fields of a spawner just placed, one click that got lost |
| Clicks in all screens that hold items: dragging, shift, number keys, double clicks | 5,626 | 0 | |
| Anvils, grindstones and smithing tables | 2,400 pairs | 0 | |
| Enchanting tables: offers, hints and results | 1,327 items | 1 | Gone when played again |
| Food, drinks, bows, tridents and horns, held and let go | 150 | 9 | No item or health, apart from 1 throw of dice: 8 differ in small packets |
| Lives of players with every kind of harm, food, effects and armour | 480 lives, 9,224 looks | 19 | How long somebody burns, a throw of dice, or how the test began; one [by a tick](#known-differences) |
| Fights with random weapons, armour, shields and effects | 150 | 10 | 8 of them: a shield that [wears out](#known-differences) |
| Beds among random blocks, at any hour | 60 | 7 | 2 that [stay](#known-differences), the others by a tick |
| Beacons and conduits | 90 | 3 | One packet about the block, more or less |
| Digging, with any tool, effect and attribute, started and given up | 120 | 16 | 15: the air somebody has left under water, by a tick; 1: one unused line in a packet. No block and no digging time |
| Explosions beside two players with armour, shields and cover | 150 | 8 | Small packets, and the force of a blast, which is partly chance |
| Things that fly: arrows, tridents, potions, fireballs, pearls, at blocks and mobs | 120 | 37 | Mostly where a broken block's item bounces to, which is chance; two small things that [stay](#known-differences) |
| Sculk sensors, shriekers and catalysts that hear players | 120 | 10 | Chance (how sculk spreads), and sensors that hear two things in one tick |
| Mob spawners and vaults | 90 | 10 | The order of two names in a packet, and one packet by a tick |
| Books, lecterns and recipe books | 531 steps | 0 | |
| Campfires, hives, composters, jukeboxes, pots, shelves, bells and cauldrons, used, blown up and fed by hoppers | 96 | 12 | Which of the items that popped out a player picked up, which is chance, and how long a fire beside them burned |
| Maps in the hand and in frames, with banners and markers, over random land | 6 rounds | 0 | |

Earlier runs were larger:

- Every vanilla block and item was placed, clicked, dug, powered, wetted, shot at, covered and stacked: about 40,000 cases (`sweep_bot.py`, December).
- All 19,117 states of blocks were hit by 36 things, put beside 43 neighbours and given random ticks (`struck.py`, December).
- 53,000 clicks at random and each pair of item and kind of block once, 27,540 in all (December 28), and 9,072 clicks into the air (December 31).
- A session of 240 actions by two players, compared packet by packet, and about 65 situations of signed chat.

## Mobs

A mob does much by chance, so there are two kinds of checks. What has no chance in it must be the same exactly. What has is repeated hundreds of times,
and how often things happen must agree.

**Without chance, the same exactly:**

- Every kind of damage (51) on every mob: 93 types, no difference (played again January 1).
- What mobs save about themselves, for all 161 kinds of entities, and what lightning does to each.
- **Paths:** mobs look for a way through small places full of random blocks, and every spot they look at, its kind and its cost are compared. About 4,000 ways in
  December, and 1,531 more with new seeds on January 1. Four of these differed, all of camels, which sit down by chance (vanilla's camels differ from each other too).
- **Goals:** 85 kinds have the same goals in the same order, and those with a brain the same activities, tasks and memories.
- Every item used on every mob, every mob on every mob's back (14,641 pairs for each scene), and who attacks whom (3,403 pairs).

**With chance, equally often:**

- What mobs drop, killed by hand and with Looting III: 100 of each kind at a time, no difference beyond chance (played again January 1). In December also by
  fire, by lightning, as babies and with gear on.
- A player hitting 92 kinds of mobs with 55 weapons, and mobs hitting players in armour, behind shields and on each difficulty.
- 38 kinds of shots at 120 targets from 4 kinds of shooters.
- Whole stories many times over: dragon and wither fights, raids on 8 villages, 14 kinds of trial spawners, mobs that turn into others (400 times), long fishing,
  days in villages and in the wild, 41 pens of animals.
- Natural spawning, village cats, patrols, phantoms and sieges.

## Loot, trades, recipes and data

| Compared on January 1 | How much | Different |
|---|---:|---:|
| Loot tables of the game, each rolled from the world's random sequence | 1,630 | 0 |
| Random predicates | 1,000 | 0 |
| Recipes of every kind from a data pack, tried in grids, furnaces, stonecutters and brewing stands | 268 looks | 0 |
| Data of blocks written and read with `/data` | 4,884 looks | 0 |
| The same for entities | 1,716 looks | 0 |
| The same for components of items | 21,225 looks | 0 |
| Wrong kinds of values (text for a number, lists for one thing) written into 160 kinds of blocks and entities | 4,800 | 0, but see [below](#known-differences) for 4 that a longer run found |
| Light in and around random blocks | 7,139,328 levels | 0 |

- **Loot:** the same seed gives the same items in the same slots of a chest, and the same drops in the same order, since Flint follows vanilla's random sequences. In December
  2,600 loot tables made up at random were the same as well.
- **Recipes:** all 1,815 of the game, on December 24.
- **Trades:** offers, prices and how they change were compared for all professions and the wandering trader (`trades.py`, `trades_fuzz.py`).
- **Plants and weather:** 118 scenes of growing, spreading, melting and weathering, each with 324 copies: everything goes as often as in vanilla (`growth_stats.py`, December). 88 of these scenes ran again on January 1, and none differed.

## Commands and data packs

Every command of vanilla's server is there. Random ones are sent to both servers, and the answers, the scores, the stored data and the whole saved form of players and mobs
have to be the same.

| Compared | How much | Different | Run |
|---|---:|---:|---|
| Random commands, a whole chat's worth at a time | 6,000 | 9 | Jan 1 |
| Questions for Tab completion | 2,400 | 47, all because Flint has commands of its own | Jan 2 |
| Chains of random functions that call each other | 947 | 0 (1 that only tells the age of the world) | Jan 1 |
| Random functions that do sums with scores | 395 functions, 9,026 lines | 0 | Jan 1 |
| Random selectors (`@e[...]`) among animals, items and players | 1,500 | 0 | Jan 1 |
| Random commands over all runs | about 50,000 | only timing, see [below](#known-differences) | December |
| Questions for Tab completion over all runs | 17,000 | only what the client fills in by itself | December |

**Data packs.** All packs that Modrinth had for 26.4.1 in December (1,148) load with the same result as on vanilla. Beyond loading, 320 older packs were played by a scripted
player on both servers, who used their items and blocks and called their functions; what differed was repaired.

## Saved worlds

- **From vanilla to Flint and back.** Vanilla makes a world with two of every mob and thing, every block that keeps data, every block state, rules, scores, teams, boss bars and a player. Flint and
  vanilla each open a copy, answer the same questions, change a block in every chunk and save. Then vanilla opens what Flint saved. Played again on January 1: 436 answers and 5,535
  pieces of files, and what differed were clocks a few ticks apart, the player's enchanting seed, which is rolled anew, the order of a list of scores, empty or stored-light entries, and two single
  blocks of grass and nylium that had turned to dirt and netherrack on one side, as they do by chance.
- **Old worlds.** Chunks, mobs and items saved by versions from 1.18 on are upgraded by Flint's own copy of vanilla's rules: over 20,000 records gave the same as vanilla's own code, and so did whole worlds
  made by nine old servers.
- **Chunks sent to players** hold the same blocks, biomes, heights, light and block data as vanilla's: no difference in 4.8 million blocks (December).

## Bedrock

Bedrock players on Flint play in the same world as Java players, with Java's redstone, mobs and loot. So for them two questions count: does the world behave like
vanilla Java (everything above), and does Flint tell their game about it the way Mojang's Bedrock server does?

For the second, [`tools/bedrock_diff`](../tools/bedrock_diff) plays 119 scripted sessions on Flint and on Mojang's Bedrock Dedicated Server 1.26.71 and compares every
field of every packet: joining, moving, digging, fighting, containers, mobs, riding, sounds, weather, explosions, maps, signs, recipes. It runs with each change to
Flint, and a difference that is not on the [list of understood ones](../tools/bedrock_diff/expected_diffs.txt) makes the run fail. Each entry there has its reason.

- A Bedrock player who clicks, breaks and aims at random leaves the same world behind as a Java player on vanilla.
- The creative inventory has the same 2,015 items in the same order.
- What is meant to differ between the two editions, or has to, is on [a page of its own](java-and-bedrock.md).

## Known differences

Things we know about and have left as they are:

**By chance, as between two vanilla servers:** which of two neighbouring trees wins when new land is made, which item a dropper picks, where a mob strolls.

**A matter of one tick or of order:**

- Light. Vanilla works it out between the ticks, Flint as soon as somebody asks. A daylight detector can read its new value one look (20 ticks) sooner.
- Items move before mobs, so a dispenser with armour catches a low mob a little less often when items lie about.
- `/waypoint list` knows of a changed range a tick sooner.
- A player who dies is told what happens to others nearby a moment sooner.
- A player whose `max_health` is cut below their health in the same moment as they are hurt while they have absorption: the new limit holds one tick sooner.
- A trident with Loyalty can come back to its owner a tick later.
- Lists that vanilla prints in the order of memory addresses, such as the players of a boss bar.

**Small faults found for this page, not repaired yet:**

- Somebody who lies down right beside or above a block that hurts, such as magma, is hurt by it in that same tick on vanilla (and wakes up). Flint starts a moment later.
- When a blow breaks a shield for good, Flint still shows the shield being lowered, and after an axe also plays the sound of a shield knocked aside. On vanilla the shield is simply gone.
- The sound of a trident being thrown stays where it was thrown. On vanilla it travels with the trident.
- Somebody killed by a cloud of magic that belongs to nobody (a dragon fireball from a command) is said to have died "whilst fighting" a mob. Vanilla names the cloud.
- `/bossbar list` prints the name `key.jump` as "Jump". Vanilla's server does not know the names of keys.

**Small things only data or commands can bring about:**

- Glow lichen with faces that hold on to nothing (such a block can only be made by a command or a structure) loses them when bone meal gives it a new face. Vanilla waits until a neighbour changes.
- `/data` with nonsense in it: an angle of five billion for an armour stand's head is kept as it is, where vanilla brings it into one turn; a mob's memory `is_panicking` with the value 0.5 counts as false instead of
  true; a copper golem's list of visited chests keeps a place that is named twice. Found on January 1, and not repaired yet.
- A mob without AI that never moved saves 0 instead of -1 as its time on fire.
- Horses, llamas and pandas that were just made have their full health before their first tick.

**On purpose:**

- Flint sends less. Blocks that nobody can see may be sent as plain rock, and some packets are shorter or left out where the game on the other side ends up with the same.
- Tab completion leaves items, blocks, particles and sounds to the client, which knows them itself.
- `/help` and Tab completion also know Flint's own commands, such as `/plugins`.
- Player heads, names and the like are looked up at Mojang without holding up the game.
- The anti-cheat is stricter than vanilla's checks. It can be turned off.
- [Far terrain](technical.md#far-terrain) and everything that plugins add does not exist in vanilla.

## Not compared yet

- **Glitches that depend on errors inside vanilla's code:** update suppression, item shadowing, chunk regeneration, and changing blocks
  by handling entity ids. Nobody has tried them on Flint. Count on them not working.
- **Duplication** of TNT, carpets, rails and sand: not tested one by one.
- **Groups of real players over many hours.** Nearly all of the above was played by scripted players.
- **Bedrock on Windows, Android, PlayStation and Nintendo Switch.** Real games were tried on iPhone and Xbox, and Java Edition on a computer.
- **Java worlds with parts older than 1.18** can't be opened. Let Mojang's server upgrade them first.

If something behaves differently from vanilla, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues) with the blocks or steps it takes.

## How it is checked

Both servers run side by side on the same machine with the same settings. A script gives both the same commands or plays the same moves with scripted players, and
compares what comes out: blocks, saved files, answers to commands, or the packets that players are sent. Random checks start from a number (the seed), so a
difference can be played again, and most of them take away blocks or steps until the smallest case that still differs is left. What they found was
repaired in Flint, and then the next seeds were played.

- [`tools/parity`](../tools/parity): about 150 scripts against vanilla Java, each with a description at its top.
- [`tools/sweep_bot.py`](../tools/sweep_bot.py), [`tools/data_bot.py`](../tools/data_bot.py) and the other `tools/*_bot.py`: scripted players who do the same on either server.
- [`tools/validator`](../tools/validator): vanilla's own code reads Flint's packets and writes down what vanilla's generator makes.
- [`tools/bedrock_diff`](../tools/bedrock_diff): the Bedrock comparison.

To try one yourself, start vanilla 26.4.1 and Flint with a flat world, `online-mode` off and RCON on (password `parity`), then for example:

```sh
# 20 rounds of random block piles, from seed 1 on
python3 tools/parity/block_fuzz.py VANILLA_RCON FLINT_RCON parity REPORTS VANILLA_WORLD FLINT_WORLD 20 1
```

`REPORTS` is the folder that vanilla's data generator writes (`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports`). Mojang's files are not part of this
repository, and you accept the [Minecraft EULA](https://www.minecraft.net/eula) when you run its server.
