# Bedrock add-ons as plugins

Thousands of add-ons have been made for Bedrock. Put one into the server's `plugins/` folder as it was
downloaded, a `.mcaddon` or `.mcpack` file, and what it adds to the game is there for everyone: its
items, blocks and mobs work for **Java players too**, with nothing to install and no resource pack to
convert.

```text
plugins/
  saltmarsh.mcaddon
```

Restart the server, or type `/plugins reload changed`. From then on it is a plugin like any other: it is in
`/plugins`, its things are in both editions' lists of items, `/give Alex marsh:amber` and
`/summon marsh:heron` know them, and `/plugins check` says beforehand whether it runs. Flint reads the
add-on's files itself and makes of them what [a plugin's content](items.md#items-of-your-own) is made of, once
at each start.

With its web address the console gets it for you, and newer versions later on, as it does [other
plugins](../README.md#getting-plugins-and-newer-versions): `/plugins get https://example.org/saltmarsh.mcaddon`, or
`/plugins get github:someone/saltmarsh`.

An add-on belongs to who made it, and many may not be passed on or used on a server without asking:
look at its licence first.

## What Flint takes from an add-on

| Of the add-on | What players of both editions have |
| --- | --- |
| Items | pictures, names, how many go into a stack, glint, rarity, fuel, compost, what mends them |
| Food and drinks | how filling they are, how long it takes, what is left of them, effects |
| Swords and tools | damage, speed by the best block they dig, how long they last, enchantments |
| Armour | how much it guards and how long it lasts; its look when worn, if it is drawn on the game's own shape of armour |
| Things one throws or shoots | they fly like a snowball or an arrow, look like the item, and do the add-on's damage |
| Items that place a block or a mob | as the add-on says |
| Blocks | pictures for each side, light, how hard they are and which tool they need, sounds, drops |
| Blocks with a shape of their own | the shape, turned as the block stands; on Java its boxes can lean round one line at a time |
| States and `permutations` | each way the block can look is there (`marsh:lamp[lit=false]`), and blocks turn to who places them, or lie as logs do |
| Plants (`minecraft:geometry.cross`) | they stand on what the add-on lets them stand on, and drop when that goes |
| Mobs | shape, picture, size, health, speed, damage, sounds, drops, experience, a spawn egg, and the biomes where they turn up |
| The game's own mobs and loot | other strengths, other places to turn up, other drops, other things in chests: [more on that](#changes-to-the-games-own-mobs-and-loot) |
| Traders, and what villagers sell (`trading/`) | mobs of its own that trade, and other goods at the game's villagers: [more on that](#traders-and-what-villagers-sell) |
| The game's own pictures, sounds and texts | those of the pack in their place, also from a pack that has nothing else in it: [more on that](#texture-packs-and-what-an-add-on-changes-of-the-games-looks) |
| Animations of mobs | standing, walking, attacking, being hurt and dying, chosen by their names, with their formulas, and the particles and sounds they give off |
| Recipes | crafting, furnaces, campfires, stonecutters, smithing tables, brewing |
| What grows and stands in new land | ores, plants, trees, structures (`features`, `feature_rules`): [more on that](#what-grows-and-stands-in-new-land) |
| Biomes | land of their own among the game's, with their ground, colours, fog, sounds, music and mobs: [more on that](#biomes-of-an-add-on) |
| Structures (`.mcstructure`) | with the add-on's own blocks, and what its loot tables put into their chests |
| Villages, dungeons and the like (`worldgen/`) | structures put together out of many pieces by jigsaw blocks: [more on that](#structures-out-of-many-pieces) |
| Sounds | those that its mobs and their movements make, from `.ogg` files |
| Particles | the effects in `particles/`, which its scripts, functions, events and movements show |
| Texts | names in every language the add-on has, for Java players too |
| The game's own pictures, shapes and movements | an add-on may name them without bringing them (`apple_golden`, `textures/blocks/stone`, `geometry.cow.v2`), as on Bedrock |
| Scripts | they run, for players of both editions: [Scripts and functions](#scripts-and-functions) |
| Functions (`.mcfunction`) | `/function marsh:tricks/jump`, and those in `functions/tick.json` every tick |

What is wrong with one thing leaves out that thing alone. The log says which and why, and so does the start
of the plugin:

```text
[marsh] an add-on for Bedrock, for players of both editions: 11 items, 6 blocks, 2 mobs, 15 recipes
[marsh] marsh:heron looks like the mob it is made like: geometry.heron is not in the add-on
```

### What grows and stands in new land

An add-on's rules put its trees, flowers and huts into land that players of both editions walk through:

- **Rules** (`feature_rules/`) go by Bedrock's names and tags of biomes (`has_biome_tag`, `swampland`), and by the formulas in
  their `distribution`: chances, grids, `query.heightmap`, `query.noise`, variables that count on.
- **Features** (`features/`) are all kinds that place something or choose between others: single blocks, trees with every
  trunk and crown there is, fallen ones, columns, patches, ores, geodes, vines, structures, and those that scatter, search,
  weigh and chain them. Where one names a feature of Bedrock's own (`minecraft:oak_tree_feature`), Java's tree of that kind grows.
- **To try one** you need not look for new land: `/place feature marsh:willow` puts it where you stand, and
  `/place template marsh:addon/marsh/hide` a structure. Scripts have `dimension.placeFeature`.
- **Land that is there already** stays as it is, so put such an add-on in before you explore.
- **Left out** are caves (`cave_carver_feature` and its like) and fossils. The log names each.

### Structures out of many pieces

A village, a dungeon, a camp: pieces that jigsaw blocks join, each time in another way. Bedrock has the files for them from Java's
game, and Flint's generator puts them together as both games do.

- **All four kinds of files** in `worldgen/` are taken: jigsaw structures, the sets that say how far they are from one another, the
  pools of pieces, and the processors that change blocks as a piece is placed (moss, gaps, what a brush finds in the sand). Pieces may
  be the add-on's own or the game's, trees and flowers among them, and a pool of the game's may be named as well.
- **To try one**: `/place structure marsh:stilts` builds it where you stand (from the corner of the chunk), `/place jigsaw` begins with
  a pool, and `/locate structure marsh:stilts` finds one in new land. Those are Java's commands, and work for operators on both
  editions. Scripts have `world.structureManager.placeJigsaw` and `placeJigsawStructure`. The box they return is only the place where
  it begins, and `placeJigsawStructure` also starts at the corner of the chunk.
- **What a jigsaw block becomes** is written as Bedrock reads it: `minecraft:oak_stairs[facing=east]`, with Java's names of the states.
- **How far from its middle** a structure with `terrain_adaptation` may reach is 116 blocks, without it 128.
- **Left out** alone is what is wrong: a piece whose file is missing, a processor of an unknown kind. The log names it, and the rest of
  the structure is there.

The example has a village on stilts, [its files](../addons/saltmarsh.mcaddon/behaviour/worldgen): a square with a fire, walks over the
water, crossings and huts, which stands here and there in the salt marsh.

### Biomes of an add-on

A biome of an add-on is a biome for players of both editions: `/locate biome marsh:salt_marsh` finds it, F3 on Java names it,
and rules, mobs and scripts of the add-on go by its tags.

- **Where it is** `minecraft:replace_biomes` says: it takes a part of the land of other biomes, in patches. Flint gives it as much of
  their land as Mojang's server does for the same `amount`. A biome without it is nowhere, on Bedrock too, and is left out.
- **Its ground** is what the `minecraft:surface_builder` and the adjustments and steep slopes beside it say: a top, what is
  below it, the bottom of its waters, puddles, a mesa's bands of clay, the layers of the Nether, blocks by a noise. The add-on's own
  blocks can be in all of it. The hills and valleys stay those that were there, as on Bedrock.
- **What lives and grows there**: whatever the rules of the add-on put into it, and besides that what is in the biome of the game
  whose tags are most like its own. One tagged `swamp` has a swamp's trees and frogs. One with tags the game knows nothing of
  has bare ground, with ores and caves like all land.
- **How it looks and sounds** comes from the resource pack: colours of sky, water, grass and leaves, fog, ash and spores, ambient
  sounds and music. What Java has no word for (how clear the water is, the lighting) is there for Bedrock players.
- **Biomes of the game's own** (`minecraft:forest`) keep their ground and their shape. What an add-on changes of their climate and
  [of their looks](#texture-packs-and-what-an-add-on-changes-of-the-games-looks) is taken.
- **Other plugins** may bring biomes too, and nobody has to know of the others: [how plugins do the same](land.md#a-biome-among-the-games-own).

### Changes to the game's own mobs and loot

Many add-ons change what is in the game already: zombies that hit harder, better treasure in dungeons. Players of both editions
have these changes:

- **Mobs of the game's** (`entities/zombie.json` with the identifier `minecraft:zombie`): health, speed, damage, how far they see,
  how hard they are to push, size, experience, whether fire hurts them and daylight burns them, and which loot table they drop from.
  Such a file is a copy of Mojang's with something different in it, so Flint compares the two and takes what differs. One that walks
  twice as fast on Bedrock does so on Java too. What else is different in it (how it behaves, its `events`) stays as the game has it, and the
  log says what.
- **Where they turn up** (`spawn_rules/zombie.json`) is compared in the same way, biome by biome. A mob that turns up twice as often on
  Bedrock does so among Java's mobs too, one that no longer turns up somewhere is gone from there, and one that is new there comes as often as
  the rules say. How many come at once (`herd`) is taken as well, and a mob of the add-on that comes in place of some of them (`permute_type`).
  Its other conditions, such as the light and the height, stay as the game has them.
- **Loot tables of the game's** (`loot_tables/entities/zombie.json`, `loot_tables/chests/simple_dungeon.json`) stand in for the
  game's for whatever uses them: mobs, chests, brushes, fishing, bartering. A husk drops what a zombie does, as on Bedrock. Tables that are
  just as Mojang has them change nothing.
- When the add-on goes, all of that goes with it: nothing is kept in the world.

[Other plugins do the same](mobs.md#changing-the-games-own-mobs).

### Traders, and what villagers sell

- **A mob that trades** (`minecraft:economy_trade_table` or `minecraft:trade_table`) opens the game's trade screen for players of both
  editions. It walks about and opens doors as a villager does, and takes up no job.
- **Its trade table** (`trading/pedlar.json`) counts with all that is in it: tiers, groups of which some are drawn (`num_to_select`), a `choice` of
  goods or prices, amounts and prices that differ, enchanted tools and books, potions, arrows, dyed leather, maps. The next
  tier comes after as many trades as on Bedrock; more than five tiers are not told apart.
- **New goods** come if the mob has `minecraft:trade_resupply` in its file. If it has not, what is sold out stays sold out.
- **What the game's own villagers and wandering traders sell** (`trading/economy_trades/farmer_trades.json` and its like) is taken where it is
  not as Mojang has it, tier by tier. Goods for villagers of one kind of land only (`is_mark_variant`) are for those here too.
- Someone who has met a player before keeps the offers they had: the new ones are for those who trade for the first time.

### Texture packs, and what an add-on changes of the game's looks

A resource pack may show the game's own things otherwise, and it may come alone: put a texture pack (`.mcpack`) into `plugins/`,
and everybody who joins sees it, on Java too. Players of Bedrock get its files as they are, as far as they are about the game's own things.
For Java's game Flint knows what the same is called there and how it lies in the picture:

| In the pack | On Bedrock | On Java |
| --- | --- | --- |
| Pictures by the names of the game's own (`textures/blocks/stone.png`, `textures/entity/pig/pig_v3.tga`) | as they are | nearly all of them: more than 2,000 have a counterpart. Chests, leather, sheep, paintings and the like lie otherwise in Java's, and are put right |
| Other pictures by its lists (`terrain_texture.json`, `item_texture.json`, `blocks.json`), and how they move (`flipbook_textures.json`) | yes | yes; a block that shares its picture with others stays as it was |
| Mobs and what is worn or held (`entity/`, `attachables/` with an identifier of the game's), with the shapes and movements they name | yes | another picture, yes. Another shape: no, the mob stays as it was |
| Sounds, by the names of the game's files, by `sound_definitions.json` or by `sounds.json` | yes | those in `.ogg` files, for what makes a sound in both games |
| Texts (`texts/*.lang`) | yes | what items, blocks and mobs are called |
| Pages of signs for texts (`font/glyph_E1.png`, shown by `\uE100`) | yes | yes, as large as on Bedrock, where a place of 16 pixels is as high as two letters. Flint's own signs begin at `E300` |
| Colours, fog, sounds and music of the game's biomes (`biomes/*.client_biome.json`, `biomes_client.json`, `fogs/`) | yes | yes, whatever is not as in Mojang's own files. Of a fog the colour, and how far one sees if that is said in blocks |
| Screens (`ui/`), light (`lighting/`, `color_grading/`, `atmospherics/`...), texture sets | yes | no: its game has nothing that takes them |

- The settings of a pack (`subpacks`) are not taken: it looks as it does without them.
- Everyone downloads all of it when they join: at most 64 MB, and no file over 8 MB. A path of more than 80 letters is left out, since
  consoles take none.
- Two packs that change the same: the one that comes first counts.
- [`plugin-sdk/addons/autumn.mcpack`](../addons/autumn.mcpack) is a small one to look at.

[Other plugins do the same](sounds.md#other-pictures-for-the-games-own-things), and it goes [the other way round](#resource-packs-for-java)
as well.

## Resource packs for Java

Put a resource pack for Java's game into `plugins/` as it was downloaded, a `.zip` file, and everybody who joins sees it, on
Bedrock too:

```text
plugins/
  Frostfall.zip
```

Java players get its files as they are. For Bedrock's game Flint knows what the same is called there:

| In the pack | On Java | On Bedrock |
| --- | --- | --- |
| Pictures of blocks, items, mobs, armour, the sky and colours of leaves and grass (`assets/minecraft/textures/`) | yes | more than 2,300 of about 2,900. What is one picture there and several here (grass at the side of a block, dyed leather, a sheep and its wool, both halves of a chest, 31 of the 52 paintings) is put together, with the game's own for what the pack leaves out |
| How pictures move (`.png.mcmeta`) | yes | those of blocks. Items stand still |
| Sounds (`sounds.json`, files by the names of the game's own), also new ones for `/playsound cool:chime` | yes | yes |
| Texts of the game (`assets/minecraft/lang/`) | yes | what says the same in both games: items, blocks, mobs and much of the menus, in 29 languages |
| Words of the pack's own (`assets/cool/lang/`), which commands, books and item names ask for with `{translate:"cool.hello"}` | yes | yes, each player in their own language: the server puts them into the text |
| Signs and pictures in texts (`font/*.json` of any name, for `{text:"a",font:"cool:icons"}`; `{sprite:"item/apple"}`) | yes | [yes](#signs-in-texts), up to 32 pixels high |
| Items with a look of their own (`items/`, `models/`), given out as `minecraft:stick[item_model="cool:wand"]` or with `custom_model_data`, and other shapes for the game's own items | yes | [yes](#items-with-a-look-of-their-own) |
| What armour looks like when it is worn (`equipment/`), for items whose `equippable` names it | yes | yes, on players |
| Other shapes for blocks (`blockstates/`, `models/block/`), screens (`textures/gui/`), particles, shaders | yes | no |

- Folders for certain versions of the game (`overlays` in `pack.mcmeta`) count if they are for the newest one.
- It is a plugin like the others: `/plugins` lists it by its file's name, and what the log says at the start is how much of it Bedrock players have.
- The limits are those of [other texture packs](#texture-packs-and-what-an-add-on-changes-of-the-games-looks): 64 MB for each edition, 8 MB for one file. Packs
  with 16 to 64 pixels to a block fit easily, and make for a quick join.
- [`plugin-sdk/addons/frostfall.zip`](../addons/frostfall.zip) is a small one to look at, unpacked: a folder whose name ends in `.zip` works as well.

### Data packs, and packs that are both

Many packs are a data pack and a resource pack in one file, with `data/` beside `assets/`: new structures and the pictures of what
lies in them, or a wand, its recipe and its look. In the world's `datapacks` folder only the first half counts, as in Minecraft, and
players have to get the pictures some other way. In `plugins/` the whole of it works, for players of both editions:

```text
plugins/
  dungeons-and-taverns.zip
```

- **What is in `data/`** is read as if it lay in `datapacks`: recipes, loot, functions, advancements, biomes, structures, dimensions. It goes
  [below the world's own packs](land.md#world-generation-and-other-data-pack-files), like the files that other plugins bring, and `/datapack list` names it `plugin/<id>`.
- **Paintings and songs** that it brings (`painting_variant`, `jukebox_song`) hang and play for Bedrock players too, with the pictures and
  recordings from its `assets/`.
- **Kinds of cats, wolves, frogs, pigs, cows and chickens** (`cat_variant`, `wolf_variant`, ...) look as the pack has them, the tame ones
  with their collars and the young ones as well.
- **Armour trims** of a pack's own are not seen on the armour on Bedrock: what it is trimmed with stands below its name.
- **Two files**, one with `data/` and one with `assets/`, as many packs come, work the same: put both in `plugins/`.
- **From Modrinth** Flint gets packs itself, with what they need, and later on their newer versions: `/plugins get modrinth:dungeons-and-taverns`
  ([more](../README.md#getting-plugins-and-newer-versions)).
- **Its id** is the name of its file without the version, so that a newer one is the same plugin: `terralith` for `Terralith_v3.0.0.zip`.
- **A data pack alone** works there as well. It is only a matter of where you like it better.
- **After a change of its files** type `/reload`, as with a pack in `datapacks`: functions, recipes, loot tables, predicates, advancements,
  tags and structure files are read again. If one of them is broken, all stays as it was, and the log says what is wrong. What the game itself
  only reads at the start (land, dimensions, enchantments, dialogs, paintings) and what players see and hear of a pack counts from the next
  start of the server on. The log tells you when that is so.
- **Packs that are new, newer or gone** `/plugins reload changed` puts to use or takes away while the server runs. If the game only reads some of a pack
  at the start, all of the pack waits for that, and you are told which ones do.
- **One pack that is too old or broken does not take the others with it.** If its recipes, loot tables, predicates or advancements cannot be read,
  that pack is left out, and the log and `/plugins` say so. (In `datapacks` one such pack switches all of them off, as in Minecraft.)
  Is it land that cannot be read, the server does not start, so that no wrong land is made. `flint --check-plugins` tells all of this
  without a start, so ask a new version of Flint before you update to it.
- Put a pack that shapes the land there before the world is made, or new land will not fit the old.
- The log says at the start if a pack in `datapacks` has something for players that they do not get there.

### Dialogs of data packs

A data pack can open a window with texts, buttons and fields (`/dialog show @s cool:settings`, or a button that leads to one). Java's
game draws it. Bedrock's game knows none, so there Flint makes a form of it, and does what Java's game would do with the answer. This
works for the dialogs of packs in the world's `datapacks` as well.

- **Buttons** run commands as the player who presses them, with that player's own rights, and lead to other dialogs. What a button says
  when it is pointed at stands below its words, its first 60 characters. Before a command that takes an operator the player is asked
  if they want it, as Java's game does.
- **Fields**: a line of text, a switch, a list to choose from and a slider hold what they hold on Java, and reach commands the same
  way (`$(count)` in a `dynamic/run_command`).
- **Fields and several buttons** are two forms, since Bedrock's have either: first the fields, then the buttons. With one button only, that
  is the one at the bottom of the fields. Closing the form is then the way out (`exit_action`, or `no`), and sends nothing.
- **Texts** have the words of the player's language and the [signs of the pack's fonts](#signs-in-texts). An item is what is written beside it, or its
  name. What can be clicked in a text is a button of its own: a picture has its name below it, and an empty place over a picture is
  called what Java says when it is pointed at.
- **Addresses and texts to copy** come in a field, from where the player can copy them. No server can open or copy them for a Bedrock player.
- **A dialog that stays** (`"after_action": "none"`) is there again after three ticks, with what was typed, unless something else has come in
  its place. One that may not be closed comes back too. Who closes it three times is asked whether they want to leave the server.
- **On Java's pause screen** a pack has its dialogs by the tag `pause_screen_additions`, and under the key `G` by `quick_actions`. Bedrock players
  find them in [the server's menu](screens.md#the-servers-menu): `/menu`, or the page in the game's settings.

`frostfall` has a journal of three dialogs in [`data/frostfall/dialog`](../addons/frostfall.zip/data/frostfall/dialog), and
[its tests](../addons/frostfall/tests/frostfall.test) press their buttons for players of both editions
([Testing a plugin](../README.md#testing-a-plugin)).

### Menus in the chat

Many data packs have their settings in the chat: `/function cool:settings` writes ten lines with `[ON]` and `[OFF]` to click on.
Bedrock's chat cannot be clicked on. So there the lines come as a form with a button for each of those words, as soon as the pack answers
a player's `/trigger` or `/function`, a command of a plugin, or a button of such a form:

- **A button says what stands before it in the line** ("Recoil \[ON]"), or behind it if the line begins with it, and below that what
  Java shows when it is pointed at. Lines with nothing to click on stand above the buttons.
- **It does what a click does**: it runs a command as the player, opens a dialog, or has a text ready to finish and send
  (`suggest_command`). Addresses and texts to copy come in a field.
- **Lines that nobody asked for** open nothing, so that no form comes up in the middle of a fight. The buttons of the last three menus
  are in [the server's menu](screens.md#the-servers-menu): `/menu`. A line in the chat says so once.
- **Words to click on in a written book** are in `/menu` after a player has opened it.
- The lines are in the chat as well, as on Java. Lines that come within three ticks of one another are one menu.

`frostfall` has such lines behind `/trigger frostfall.help`
([`help.mcfunction`](../addons/frostfall.zip/data/frostfall/function/help.mcfunction)).

### Advancements of data packs

What a pack has in `data/cool/advancement/` is on Java's screen of advancements (the key `L`). Bedrock's game has no such screen. Its
players type `/advancements`, or pick it in [the server's menu](screens.md#the-servers-menu):

- **The tabs come first**, each with its icon and how much of it is done, then all that a Java player would see in a tab, in the order from
  left to right. A tick stands before what they have, `(3/10)` behind what they have begun. What Java hides is not there.
- **Whoever gets one sees it pop up** on both editions, unless its `show_toast` is off, with the same words ("Challenge Complete!").
- An icon with a look of the pack's own is drawn with that look.
- `/statistics` has the three lists of Java's screen.

`frostfall` has three of them ([`advancement/`](../addons/frostfall.zip/data/frostfall/advancement)).

### Items with a look of their own

A data pack makes a wand of a stick, and a resource pack draws it: `assets/cool/items/wand.json` says which model it is, or
`assets/minecraft/items/stick.json` picks one by the stick's `custom_model_data`. Bedrock's game knows no such thing. There a look
belongs to an item, so Flint tells Bedrock players of one more item for each look, and sends them that one:

```text
/give @s minecraft:stick[item_model="cool:wand",item_name="Wand"]
```

- **In a slot** it is a picture. A model of boxes is drawn as Java shows it there, once, when the server starts. **In a hand and on a
  head** it is the model itself, held as its `display` says. Lying on the ground or in an item frame it is its picture. A model may be made
  from any of the game's own (`"parent": "minecraft:block/anvil"`), and one without anything in it hides the item, as in Java's game.
- **On an item display** it is the model itself too, turned, stretched and moved step by step as Java's game does it: the chairs and the
  moving creatures that data packs build of item displays are there for Bedrock players as well.
- **What a definition asks of the item** (numbers, words and flags in `custom_model_data`, how worn it is, the trim of a piece of armour,
  its components, such as which enchantment a book holds) is looked up each time it is sent. How many there are does not count, or Bedrock's
  game would not stack them. What only a player's game knows (the time, whether it is being used, a compass's needle) stays as it is when
  nothing happens.
- **What it does stays the same.** It is still a stick to the server, to commands and to data packs. So that a Bedrock player can also
  draw a bow, eat a cake or wear a hat with such a look, Flint looks through the data packs for what they give out: functions, recipes, loot tables
  and trades. A look that is found in none of them is taken for that of a plain thing.
- **What a data pack makes of the game's own items alone** works too, also without a resource pack and for packs in the world's
  `datapacks`: a potato that looks like a block of diamond (`item_model="minecraft:diamond_block"`) or like nothing at all (`"minecraft:air"`), a
  blaze rod that is used like a wand (`consumable`, held as its `animation` says for as long as it takes), a key that can be eaten, a stone
  that is worn as a hat (`equippable`), a clock that wears out (`max_damage`). Bedrock players get a small pack for it, with those
  that the packs were found to give out.
- **What lets its wearer glide** (`glider`: a chestplate with wings, a cape) does so for Bedrock players too. Bedrock's game glides with its
  own elytra only, so while a player there wears such a thing on the chest, their own game shows them elytra in that slot, by the name of what it is,
  and on their own back. Everybody else sees the chestplate, and the wings that a pack draws for it. What glides from the head,
  the legs or the feet glides for Java players only.
- **What one looks through** (`camera_overlay` of an `equippable`: a diving helmet, a pail over the head, a scope in the hand) covers a
  Bedrock player's screen too. What is half see-through on Java is a pattern of small dots there. Of several at once the first counts, from the
  head down.
- **Tools with a pace of their own** (`tool`: a pickaxe that also digs dirt, a hammer made of a stick; the attribute `block_break_speed`) dig
  as fast for Bedrock players. Their game goes on believing the old pace, so the server breaks the block when it is through.
- **Bottles in a colour of their own** (`custom_color`, or `custom_effects` the game has no potion of) have a look of their own as well.
  Bedrock's game would draw a bottle of water. A plugin can fill any colour while it runs: then the nearest there is stands for it. A pack for
  Bedrock players is not made for bottles alone. (What the effects are is written below the name, with or without a pack.)
- **Heads with a skin of their own** (`player_head` with a `profile`) look like themselves in slots, in hands, on heads and on displays, up to
  1,024 of them. The server has to have the skin as it starts. Skins that plugins bring it has, and those of the heads that data packs give
  out it fetches then, for four seconds at most. Any other one that a Bedrock player was sent it writes down for the next start, and until
  then it is a plain head to them. Set down in the world a head has its skin right away.
- **A Bedrock player's crafting grid** does not take it for what it was made of.
- **Some keep the look the game gives them:** shields, crossbows, tridents, spears, spyglasses, brushes, bundles, maps and books, since
  Bedrock's game does what they do by their name.

### Signs in texts

A font of Java's (`assets/cool/font/icons.json`) makes a picture of any character: `{"text":"a","font":"cool:icons"}` is a coin. Packs
draw their menus, bars and little icons this way. Bedrock's game has one font, in which a pack may fill pages with signs of its own.
So Flint puts the pictures of all fonts on such pages, and wherever it sends a text to a Bedrock player it puts in the sign that stands
for the same picture: in the chat, in titles, on signs and in the names of items, mobs and menus.

- **They are as large as on Java**, by the font's `height`. Bedrock's game draws a sign in the pixels that its letters have, 8 to a line,
  so a picture of 16 pixels that is 8 high on Java loses detail.
- **What is higher than 32 pixels or wider than 64 is left out**: that is the background of a menu, and Bedrock's menus have their own.
- **Steps to the left** (`"type": "space"` with a number below zero) do nothing there, and steps to the right become spaces. So what a
  pack draws over one another stands side by side.
- **Letters in another hand** (a picture with a whole alphabet or all digits) are the game's own letters.
- **Pictures that a text names** (`{"sprite":"item/apple","atlas":"items"}`) are seen if a function, a dialog, an advancement or another
  file of a data pack in `plugins/` has them when the server starts. Any other one is its name in brackets.
- **Keys** (`{"keybind":"key.sneak"}`) are what the key does, in the player's language ("Sneak"). Which key or button that is only their own game knows.
- There is room for about 3,800 signs, and a font with more than 1,024 pictures is left out. Fonts from files (`"type": "ttf"`) are the game's own letters.

## What is different, and what is left out

- **A mob is made like one of the game's.** An add-on's mob is a list of parts (`minecraft:behavior.melee_attack`,
  `minecraft:navigation.fly`). Flint looks for the mob of the game that does most of the same: one that hunts
  players behaves like a zombie, one that shoots like a skeleton (or a llama, if it leaves players alone), one that blows up like a creeper, one that one
  rides like a horse, a peaceful one like a pig, a cow or a rabbit, by its size. The numbers, the look and the drops are the
  add-on's. One can only be hit where the game's mob is, at the add-on's `minecraft:scale`.
- **A mob keeps the look it comes with.** Which shape and picture that is, and which parts of it are seen, the add-on's
  render controllers say, asked for a grown mob that stands still: a saddle bag that shows once a mob has a chest stays
  hidden. Of several variants every one of these mobs has the first.
- **Formulas know what every player sees.** An animation may ask how fast a mob walks, where it looks and how long it
  has lived, and the variables of the add-on's `pre_animation` are worked in. Whatever else it asks counts as 0.
- **What a movement gives off stays where it came out**, also an effect that would go along with the mob on Bedrock. What
  an animation controller gives off comes as the attack, the pain or the death begins that its state plays.
- **What is the game's own comes from Mojang.** Flint has none of the game's pictures in it. When an add-on names one, the server
  fetches it from [the files that Mojang publishes for makers of packs](https://github.com/Mojang/bedrock-samples), once, and
  keeps it in `cache/`: for that the first start needs the internet. An item whose picture is nowhere is pink and black.
- **Of the game's own things some can be changed**: what [mobs are like and drop, and what chests hold](#changes-to-the-games-own-mobs-and-loot),
  [what villagers sell](#traders-and-what-villagers-sell),
  and how all of it [looks and sounds](#texture-packs-and-what-an-add-on-changes-of-the-games-looks). What its items, blocks, biomes and recipes
  do stays as it is.
- **What one walks against** is one of [the shapes blocks can have](blocks.md#models-and-shapes): a full block, a slab, a
  thin rod, a sheet on the ground, or nothing at all.
- **Pictures in a block's model** are at most 256 pixels wide. Pictures of blocks move as `flipbook_textures.json` says, but all of
  one block at the same pace. Those of items stand still.

## Scripts and functions

What an add-on's scripts do, they do here as well: a Java player who uses its wand, types its command or fills in its form is a
player like any other to them. Nothing has to be changed for it, and there is no setting to turn on. This is the whole script
of the example [`saltmarsh.mcaddon`](../addons/saltmarsh.mcaddon):

```js
import { EquipmentSlot, ItemStack, MolangVariableMap, system, world } from '@minecraft/server'

// The colour of what glitters where amber lies: `marsh:glitter` in the resource pack asks for it.
const amber = new MolangVariableMap()
amber.setColorRGB('variable.color', { red: 1, green: 0.72, blue: 0.2 })

// A heron takes a salted cod and gives a piece of amber for it, but only one a day.
world.beforeEvents.playerInteractWithEntity.subscribe(event => {
  const { player, target: heron, itemStack } = event
  if (heron.typeId !== 'marsh:heron' || itemStack?.typeId !== 'marsh:salted_cod') return
  event.cancel = true
  system.run(() => {
    if (heron.getDynamicProperty('marsh:gave') === world.getDay()) {
      player.onScreenDisplay.setActionBar('The heron has had enough for today')
      return
    }
    heron.setDynamicProperty('marsh:gave', world.getDay())
    const hand = player.getComponent('minecraft:equippable').getEquipmentSlot(EquipmentSlot.Mainhand)
    if (hand.amount > 1) hand.amount--
    else hand.setItem(undefined)
    heron.dimension.spawnItem(new ItemStack('marsh:amber'), heron.location)
    heron.dimension.spawnParticle('marsh:glitter', heron.location, amber)
    heron.dimension.playSound('mob.marsh.heron.call', heron.location)
  })
})
```

- **Both versions of the API** are there, 1 and 2: `@minecraft/server` as the add-on's `manifest.json` asks for it, beta
  ones too. So are `@minecraft/server-ui` (forms are menus on Java) and `@minecraft/vanilla-data`.
- **Custom components** of blocks and items work, version 1's `worldInitialize` and version 2's `startup`, and so do custom
  commands, `/scriptevent`, dynamic properties, scoreboards, structures and `system.run`, `runInterval` and `runJob`.
- **Commands** are Bedrock's: `runCommand('execute as @a[r=5] run give @s porkchop 2')` does what it does there, with Bedrock's
  names of blocks, items, effects and sounds. The same goes for the lines of functions and for `queue_command` in a mob's events.
- **Particles** of the add-on's own (`particles/` in the resource pack) play for players of both editions, with the variables a
  script gives them. [What differs on Java](sounds.md#whole-effects-from-a-file) is little: there they do not bounce off blocks.
- **What is kept** is there after a restart: the dynamic properties of the world and of players lie in the plugin's folder in
  `plugins/`, those of a mob go with the mob, and those of an item with the item.
- **What scripts may do** is told as of every plugin: `/plugins info marsh` says that they type commands or change game rules,
  if they do, and [`/plugins forbid`](../README.md#what-a-plugin-may-do) keeps them from it.

A few things do nothing here. The log names each once, when a script first asks for it:

```text
[marsh] it uses waypoints: that does nothing here
```

Among them are aim assist, fog, waypoints, hiding parts of the screen, playing an animation by its name, dimensions and world clocks
of a script's own, `tickingarea` and requests to the internet (`@minecraft/server-net`). A script that goes wrong is
told in the log with its file and line, and the rest of the add-on goes on.

## Names, and two add-ons at once

The plugin is called what the add-on puts before its names: one with `marsh:amber` is the plugin
`marsh`. Two add-ons that both say `custom:` cannot run side by side like that, and `/plugins` tells you so. Give one of
them another name in front of its file's, and all its things have it:

```text
plugins/
  swords=Epic Swords v2.mcaddon        its items are swords:...
  lamps=Lamp Pack.mcaddon              its blocks are lamps:...
```

When a behaviour pack and a resource pack came as two `.mcpack` files, put both into the folder: Flint sees that
one needs the other and makes one plugin of them.

Keep the name once players have things of an add-on: it is what a chest and the world know them by.

## Making an add-on for Flint

An unpacked add-on works as well: a **folder** whose name ends in `.mcaddon`. With `watch = true` under
`[plugins]` in `flint.toml` the server takes in every file you save. [Tests](../README.md#testing-a-plugin) play
it with players of both editions:

```sh
flint --test-plugin saltmarsh.mcaddon tests
```

They may also be in a folder `saltmarsh/tests` beside it. Programs such as Blockbench save exactly the files that
belong in there.

The example [`saltmarsh.mcaddon`](../addons/saltmarsh.mcaddon) has one of everything: amber with its ore, tools and
armour, tea and salted fish, a chair, a lamp and a bundle of reeds, pebbles to throw, a heron, a mudling, a pedlar who buys salt, a script and a function. In its swamps grow
cattails and willows, and here and there stands a hide for whoever watches herons, or a whole village on stilts. Its
[tests](../addons/saltmarsh/tests/saltmarsh.test) show what may be asked. Whoever wants more than an add-on can do
writes [a plugin](../README.md#writing-a-plugin-in-rust) or [a script of Flint's](../js/README.md#scripts), and
both can use the add-on's things by their names.
