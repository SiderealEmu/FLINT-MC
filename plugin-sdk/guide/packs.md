# Data packs and resource packs in `plugins/`

The packs that are made for Java's game can lie among the plugins, as the `.zip` files they were downloaded as. A
data pack works as it does in the world's `datapacks` folder. The resource pack that belongs to it comes to
**players of both editions**, with nothing for them to install or to accept twice.

Whatever a pack cannot do, [a plugin](../README.md#writing-a-plugin-in-rust) or [a script](../js/README.md#scripts) can.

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
| Blocks with a look of their own (`blockstates/`, `models/block/`): a note block that is a lamp, another shape for all fences | yes | [yes](#blocks-with-a-look-of-their-own), but for those that Bedrock's game has to know by name |
| Screens (`textures/gui/`), particles, shaders | yes | no |

- Folders for certain versions of the game (`overlays` in `pack.mcmeta`) count if they are for the newest one.
- It is a plugin like the others: `/plugins` lists it by its file's name, and what the log says at the start is how much of it Bedrock players have.
- Everyone downloads all of it when they join: at most 64 MB for each edition, and 8 MB for one file. Packs with 16 to 64 pixels to a
  block fit easily, and make for a quick join. A path of more than 80 letters is left out for Bedrock, since consoles take none.
- Two packs that change the same: the one that comes first counts.
- What is one picture on Bedrock and several in the pack may need parts of the game's own. Those are fetched from
  [the files that Mojang publishes for makers of packs](https://github.com/Mojang/bedrock-samples), once, and kept in `cache/`: for that the first
  start with such a pack needs the internet.
- [`plugin-sdk/packs/frostfall.zip`](../packs/frostfall.zip) is a small one to look at, unpacked: a folder whose name ends in `.zip` works as well.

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
- **With its web address** the console gets it for you, and newer versions later on, as it does
  [other plugins](../README.md#getting-plugins-and-newer-versions): `/plugins get https://example.org/caves.zip`, or `/plugins get github:someone/caves`.
  Flint reads the pack first. Is there something in it that would keep the server from starting, it is not installed, and you are told what it is.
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

`frostfall` has a journal of three dialogs in [`data/frostfall/dialog`](../packs/frostfall.zip/data/frostfall/dialog), and
[its tests](../packs/frostfall/tests/frostfall.test) press their buttons for players of both editions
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
([`help.mcfunction`](../packs/frostfall.zip/data/frostfall/function/help.mcfunction)).

### Advancements of data packs

What a pack has in `data/cool/advancement/` is on Java's screen of advancements (the key `L`). Bedrock's game has no such screen. Its
players type `/advancements`, or pick it in [the server's menu](screens.md#the-servers-menu):

- **The tabs come first**, each with its icon and how much of it is done, then all that a Java player would see in a tab, in the order from
  left to right. A tick stands before what they have, `(3/10)` behind what they have begun. What Java hides is not there.
- **Whoever gets one sees it pop up** on both editions, unless its `show_toast` is off, with the same words ("Challenge Complete!").
- An icon with a look of the pack's own is drawn with that look.
- `/statistics` has the three lists of Java's screen.

`frostfall` has three of them ([`advancement/`](../packs/frostfall.zip/data/frostfall/advancement)).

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

### Blocks with a look of their own

A pack can say how each state of a block looks. Map makers use that for new blocks: nobody needs all the notes that a note block can
play, so note 5 of the harp gets the picture of a lamp, and a data pack sets that note:

```text
/setblock ~ ~ ~ note_block[instrument=harp,note=5]
```

Bedrock's game draws a block in one way, whatever its state. So Flint tells Bedrock players of one more block for each look, and shows
them that one where the state stands. The world stays as it is: it is a note block to the server, to commands, data packs and plugins, it
plays its note, and it is as hard and as loud as one.

- **What counts** is what `blockstates/` and `models/block/` say together: boxes, their pictures and how they are turned, `variants`
  and `multipart`, `uvlock`, pictures that move, colours by the place (`tintindex` on grass and leaves). What says the same as the game's own files
  costs nothing. A model without anything in it hides the block.
- **Other shapes for the game's own blocks** come over as well, if they are there for its looks only: snow on fence posts, a rounder
  log, flowers with more leaves.
- **What a neighbour hides** (`cullface`) is hidden there too: a face goes when a full, solid block is on the side it names, and for
  glass, copper grates, ice, slime, honey and powder snow also beside the same block. That side need not be the one the face looks to,
  so an edge between two blocks can be left out.
- **Edges round several blocks** (a frame round a whole pane of glass) need two neighbours to be looked at, which Java's game cannot do. A model
  can have them in a list of its own beside `elements`:
  `"flint:edges": [{"beside": "east", "from": [15, 0, 0], "to": [16, 16, 0], "faces": {"north": {"texture": "#all", "cullface": "north"}}}]`.
  Each is an element that is not there when the same block is on the side `beside` names. Bedrock's players see them, and Java's with the
  [companion mod](blocks.md#the-optional-companion-mod); a plain Java game reads over them.
  (A pane that ends counts as the same block as one that goes on, on both editions.)
- **What one walks against** stays what it is on the server, as for Java's players, however large the model is.
- **Several looks to choose from** (a list in `variants`, for a meadow where no two flowers are the same): Bedrock players see the one with the
  most `weight` everywhere.
- **Some blocks keep the look the game gives them**, since Bedrock's game does what they do by their name, or draws them by itself: those that open
  a screen (crafting tables, anvils, looms), chests, signs, banners, beds, heads and all others that hold something, pistons, portals, fire, water and
  lava, ladders and vines, slime, honey, ice, soul sand, cobwebs, scaffolding, barriers, lights. The log names them at the start. Their pictures
  can be changed all the same.
- **As an item** the block keeps its own picture on Bedrock. (Give the item [a look of its own](#items-with-a-look-of-their-own).)
- **A model is 30 pixels long, wide and high** at most, and there are 4,096 looks at most. The log says what is left out.
- **Who turns the pack down** sees blocks without a picture in their place, so ask for it with `require_pack` under `[plugins]` in
  `flint.toml`.
- **Together with blocks of plugins**: Java's game knows no new blocks, so Flint draws [those of plugins](blocks.md) there as states of
  note blocks, leaves and others that nobody misses. If the pack has the same file in `blockstates/`, Java players do not see what
  it says, and the log tells you so.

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
