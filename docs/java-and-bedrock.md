# Java and Bedrock: what is different when you play

On a Flint server, Java and Bedrock players share one world. This page lists what still differs between them,
from the player's side: what you notice, why, and whether it can be fixed.

It was put together on December 25, 2026, for Java Edition 26.4.1 and Bedrock Edition 1.26.71.

1. [The short version](#the-short-version)
2. [With Java's rules](#with-javas-rules-the-default)
3. [With Bedrock's rules](#with-bedrocks-rules)
4. [Different under both rule sets](#different-under-both-rule-sets)
5. [On servers with plugins](#on-servers-with-plugins)
6. [If you know Bedrock: where Flint plays like Java](#if-you-know-bedrock-where-flint-plays-like-java)
7. [What is still to be fixed](#what-is-still-to-be-fixed)
8. [Not yet seen on a real Bedrock device](#not-yet-seen-on-a-real-bedrock-device)

**How to read the last column of the tables:**

| Word | Meaning |
|---|---|
| **Can't fix** | The game on your device decides this, or has no way to show it. A server can't change that. |
| **On purpose** | Flint could do it another way, but then the two editions would play by different rules, or one would lose something. |
| **To do** | It is on the [to-do list](../TODO.md). |
| **Limit** | It works, but only roughly. No better way is planned at the moment. |

## The short version

**The same for everybody:** the world, mobs, redstone, loot, villagers' trades, damage, knockback, how far away
you can hit someone, hunger, and what commands do. Java and Bedrock players see each other, chat and fight together.
With [`/link`](cross-save.md) you can even have one save on both editions.

**The server's owner picks one set of fighting rules for everybody**, Java's (the default) or Bedrock's. Your edition
never gives you other damage or knockback than the player next to you.

**What stays different** is mostly what your own game does by itself: its menus, its controls, how far it lets you
reach for a block, and what it is able to draw.

## With Java's rules (the default)

`rules = "java"` under `[combat]` in `flint.toml`.

Everybody's weapon recharges after a swing, swords hit several enemies at once, and axes hit hard. If you come from
Bedrock, this is the biggest change: clicking fast makes you weaker. Wait until the sword on your screen is full.

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Seeing when your weapon is ready | The game's own sword under the crosshair | The same sword, from a small resource pack you get when you join. On touch controls without a crosshair it is beside the hotbar | Bedrock has nothing like it, so Flint adds it |
| The same without that pack (if the server lets you say no to it) | No change | Ten dots above the hotbar that fill up | **Can't fix**: without the pack, Bedrock can't draw the sword |
| The damage written on a weapon | Right | Wrong: an iron sword says 7 but does 6, an iron axe says 6 but does 9 | **To do** |
| Sweeping hits, dark hearts, blue sparkles, sounds of a hit | The game's own | The same, from the pack. Without it you hear one hit sound, and a miss sound for a weak hit | Flint adds them |
| Armor stands in special poses | Any pose | Any pose with the pack. Without it, the nearest of Bedrock's 13 poses, always with arms | **Can't fix** without the pack |
| Illusioners, killer rabbits, spectral arrows | Their own look | Their own colors with the pack. Without it they look like another mob or a normal arrow | **Can't fix** without the pack: Bedrock doesn't have them |

## With Bedrock's rules

`rules = "bedrock"` under `[combat]` in `flint.toml`.

Nobody's weapon has to recharge, so fast clicking works. Swords are the strongest common weapon and don't sweep.
If you come from Java, this is what changes for you:

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Attack meter, sweeps, dark hearts | Gone | Never there | **On purpose**: these rules don't have them |
| The damage written on a weapon | Bedrock's way: "+7 Attack Damage", and no attack speed | The game's own | Right for both |
| The same in the creative menu | Still Java's numbers, also on what you just took out | Right | **Can't fix**: Java fills that menu by itself |
| Buttons, sliders, text fields, tooltips, experience bar | Bedrock's look, from a small resource pack | The game's own | **On purpose**. The owner can turn it off with `style` under `[looks]` |
| Color of water | Bedrock's | The game's own | **On purpose**, as above |
| Raising a shield | Ready after a quarter of a second | The same. That is a tiny bit faster than on Mojang's Bedrock server | **On purpose**: Java's timing holds under both rule sets |

### The two rule sets side by side

Both editions get the same column, whichever the owner picks.

| | Java's rules | Bedrock's rules |
|---|---|---|
| Recharging | Sword about 0.6 seconds, axe 1 to 1.25. Hitting earlier does only 20% to 100% of the damage | None |
| Sword (wood or gold, stone or copper, iron, diamond, netherite) | 4, 5, 6, 7, 8 | 5, 6, 7, 8, 9 |
| Axe (the same order) | 7, 9, 9, 9, 10 | 4, 5, 6, 7, 8 |
| Trident, mace, bare hand | 9, 6, 1 | 9, 6, 1 |
| Sharpness | +1 for level I, +0.5 for each level after it | +1.25 for each level, rounded down |
| Critical hit (while falling) | 1.5 times the weapon's damage, not while sprinting | 1.5 times everything, enchantments too, also while sprinting |
| Sweeping | A recharged sword also hits who stands beside the target | None |
| Knockback | Hardly lifts someone who is already in the air | Also lifts someone in the air |
| Hitting a raised shield | Nothing happens to you | You are thrown back |
| Eggs and ender pearls that hit a player | Don't push | Push, as snowballs do under both |

An owner can also mix single rules, for example Java's damage without recharging. [Combat](combat.md) has all the
numbers and settings.

## Different under both rule sets

### Controls, reach and movement

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| How far you reach for blocks | 4.5 blocks, 5 in creative | 5 blocks, 12 in creative | **Can't fix**: your game decides which block you point at. Flint accepts Bedrock's reach, or blocks would jump back |
| How far you reach to hit someone in survival | 3 blocks | The same | |
| Walking, jumping, swimming, flying | Java's feel | Bedrock's feel | **Can't fix**: each game moves its own player |
| Raising a shield | Hold the use button | Sneak. While you sit or ride, it is up by itself | **Can't fix**: Bedrock has no button for it |
| Your shield after an axe knocked it down | Press use again after 5 seconds | Comes back by itself if you keep sneaking | As in each edition's own game |
| Attacking with a shield up | You have to lower it first | A swing opens your shield for about half a second | As in each edition's own game |
| What the off hand can hold | Everything | Only a few things, such as shields, totems, arrows, maps, fireworks and nautilus shells. You can't place blocks from it | **Can't fix** from a server. Mojang is [testing a full off hand](https://www.minecraft.net/en-us/article/minecraft-preview-26-70-26) for Bedrock |
| Touch screen | Not there | A tap hits. Riding, trading, shearing and so on have a button that appears | Bedrock's own way |
| Digging obsidian, crying obsidian and snow bricks | Java's time | Somewhat faster | **Can't fix**: Bedrock counts with its own numbers. With Java's, the block would break too late on your screen |
| Drinking honey | 2 seconds | 1.6 seconds | **Can't fix**, for the same reason |
| Brushing suspicious sand and gravel | Hold the button | Tap for each stroke | **Can't fix**: Bedrock sends it that way |
| Emptying a bundle into the world | Hold use, and the stacks come out one after another | One stack for each press. You can also take out part of a stack | **Can't fix**: bundles work differently in the two games |
| Filling a bottle with water | Looks for water where you aim | Goes by the block you clicked | **Can't fix**: Bedrock tells the server only the block |
| Being burned, poisoned or hurt by cactus while running | You stop short for a moment | You run on | As in each edition's own game |
| Attribute changes (by commands, data packs or special items) | All of them work | Speed, jump strength, digging speed and health work. Some others that your own game has to carry out, such as gravity and step height, do nothing | **Can't fix**: Bedrock's player doesn't have them |

### Crafting, items and the inventory

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Recipes | Java's | Java's too. Recipes only Bedrock has are missing: its other ways to make buckets, bottles and tripwire hooks, dyeing 8 carpets at once, weakness potions from any base, making maps in the cartography table | **On purpose**: one list for everybody |
| Recipe book | Java's | Bedrock's, which can make many at once with one tap | Each game's own |
| Creative inventory | Java's | Bedrock's, in its own order. It has a potion of decay, which Java lacks | Each game's own |
| Spectral arrows in your inventory | Their own picture | Look like normal arrows | **Can't fix**: Bedrock doesn't have the item |
| Book and quill | Up to 100 pages | Up to 50 pages | **Can't fix**: the limit is in the game |
| Reading a lectern | Opens its own screen, with a button to take the book | You read the book on the lectern. Punch it to take the book | **Can't fix**: Bedrock has no such screen |
| Writing on signs | No colors while typing | Color codes with `§` work | **On purpose**: Bedrock players know it that way |
| Enchantments from data packs | Shown like any other | A line of text on the item | **Can't fix**: Bedrock can't learn new ones |
| Potions with effects of their own (from commands, data packs or plugins) | Named and described like any other, in their color | The same words on the item. The bottle has its color if the server sends you a pack for plugins or data packs, or else looks like water | **Can't fix** without a pack: Bedrock can't learn new potions |
| Attributes that a single item changes | Listed below its name | The same lines, in your language | Same for both |

### Menus, chat and commands

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Statistics | A screen in the pause menu | The same three lists as forms: type `/statistics` | **Limit**: Bedrock has no such screen, so the server sends forms |
| Advancements | A screen, and pop-ups | Pop-ups too. The tabs and all that is in them come as forms: type `/advancements` | **Limit**, as above. The lines between them are missing |
| Clicking on words in chat | Works | As buttons: what a data pack or plugin answers to a command opens as a form, the rest is in `/menu`. For some server messages, what a click would do is written behind the words | **Limit**: Bedrock's chat can't be clicked |
| Windows of data packs with texts, buttons and fields (`/dialog`) | Java's own dialogs | Forms with the same buttons and fields. Where one has both, the buttons come after the fields. The ones on Java's pause screen are in `/menu` | **Limit**: Bedrock's forms have either buttons or fields |
| Boss bars | Several at once, with notches | One at a time, the newest, without notches | **Can't fix** |
| Text above and below the player list | Shown | Not shown | **Can't fix**: Bedrock has no place for it |
| Coordinates | On the F3 screen | In the corner of the screen | Each game's own |
| Changing the world's settings as an operator | Java's menus for difficulty and game rules, the rest by commands | Bedrock's settings screen, also for game modes and who is an operator | Each game's own |
| Commands | Java's | Java's, and for operators also those only Bedrock has, such as `/camera`, `/fog`, `/hud`, `/structure` and `/tickingarea`. `/dialogue` and the `play_spline` part of `/camera` are missing | The missing ones: **To do** |
| Suggestions while typing a command | Exact | Simpler. Java's special forms aren't suggested, but you can type them | **Can't fix**: Bedrock completes from a list it gets when you join |
| Emotes | Not there, and you don't see Bedrock players' | Seen by other Bedrock players | **Can't fix**: Java has no emotes |
| How many players sleep | In a message | Bedrock's own counter in bed | Each game's own |
| Spectating | Click a mob or player to see through its eyes | You can fly along, but not click into somebody. `/watch` and `/replay` move you along instead | **Can't fix**: Bedrock has no such view |
| Test blocks and the F3 debug tools | For operators | No screens for them | **Can't fix** |

### What you see

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Mobs, light, sky, animations | Java's | Bedrock's | **Can't fix**: each game draws the world itself |
| Glowing | An outline through walls | No outline | **Can't fix**: Bedrock doesn't have the effect |
| Luck, Bad Luck and Dolphin's Grace | An icon while they last | They work, but there is no icon | **Can't fix**, as above |
| World border | A wall of light | A wall you can't walk through, with particles and red fog, or Java's wall of light if you have the pack from [Java's rules](#with-javas-rules-the-default) | Bedrock has no border, so Flint makes one. **Not seen on a real device yet** |
| Floating items, blocks and texts of map makers (display entities) | Exact | Mostly right. Doors, flowers and rails that are turned, mirrored blocks, brightness and glow are wrong. Bows, crossbows, tridents, shields and spears stand askew. Quick movements are in steps | **To do**: another way of showing them is built and waits for a test on a real device |
| Mannequins (figures that look like players) | Shown | Shown as players | Flint's stand-in. **Not seen on a real device yet** |
| Heads with a skin of their own, set down or on a wall | Shown | Shown, but only the nearest 128 within 32 blocks | Flint's stand-in: Bedrock's own block has one face only. **Not seen on a real device yet** |
| The same heads as items | Shown | Shown on servers whose [plugins or packs](#on-servers-with-plugins) bring Bedrock players a pack, if the server knew the head when it started. A new one is a plain head until the next start | **Limit**: a player's game takes the pictures of items from a pack that it loads as it joins |
| Some particles | All of them | About 25 kinds that Bedrock lacks are not shown, for example falling ash and the spores of the Nether forests when a command asks for them | **To do** |
| Item frames | Things hanging on the wall | Blocks | **Can't fix**: that's how Bedrock makes them. They work the same |
| Carts in worlds with the "minecart improvements" experiment | Smooth | Less smooth | **Limit**: Bedrock can't be told the way a cart took, only where it is |
| Dimensions from data packs | Any height, and their own sky | Only from −512 to 512, with the sky of the Overworld, the Nether or the End | **Can't fix** |
| Songs, paintings and kinds of animals from data packs | Their own | Their own, if the pack with the recordings and pictures [lies in `plugins/`](../plugin-sdk/guide/addons.md#data-packs-and-packs-that-are-both). Otherwise silence, and one of the game's own paintings and animals | **Can't fix** without the pack: a player's game has to have the files |
| Things that let their wearer glide, from data packs or plugins (a chestplate with wings) | The wearer sees what they wear | The wearer sees the game's own elytra, in the slot and on their back. Everybody else sees what it is. One worn on the head, the legs or the feet does not glide | **Limit**: Bedrock's game glides with its own elytra on the chest only |
| Armour trims from data packs | Seen on the armour, as the pack has them | Not on the armour. Below its name stands what it is trimmed with | **Limit**: Bedrock's game lays only its own patterns over armour |
| Burning mobs with Vibrant Visuals | Not there | The fire can be black | **Can't fix**: a mistake in Bedrock itself, also reported by players of [Mojang's game](https://feedback.minecraft.net/hc/en-us/community/posts/45809982812429) |

### What you hear

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Chests, barrels and shulker boxes | You hear them at once | You hear them as the lid moves | As in each edition's own game |
| How far a sound carries | By Java's distances | By Bedrock's distances, which are not always the same | **Can't fix**: Bedrock looks this up in its own files |
| The sounds themselves | Java's | Bedrock's. A few differ, or don't exist | **Can't fix**, except for hits under Java's rules, where the pack brings Java's |

### Skins

| Who looks at whom | What they see | Why, and can it be fixed? |
|---|---|---|
| Bedrock player at a Java player | Their skin and cape | |
| Java player at a Bedrock player | Their skin, once the server's owner has [set up a free key](skins.md#setting-it-up). Without it, often a default skin | **Can't fix** without the key: Java only shows skins that Mojang has signed |
| Java player at a Bedrock character with 3D parts | The skin painted flat onto the normal body | **Can't fix**: Java has only that body |
| Java player at a Bedrock player's cape | No cape | **Can't fix**: Java only draws capes Mojang gave to that account |

### Joining the server

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| Which versions can join | 1.20 to 26.4.1 | Only 1.26.71 | **On purpose** for Java's [older versions](older-java.md), which see newer blocks and mobs as the closest thing they have. For Bedrock, only the newest is built |
| Port | 25565 | 19132 | Each game's own |
| Consoles | Not there | A server on your home network shows up by itself. From elsewhere you need [a small helper](consoles.md) | **Can't fix**: consoles have no button to add a server |
| Several players on one device | No | Up to 4 on a console, in split screen | **Can't fix**: Java has no split screen |
| How far you can see at most | 32 chunks | 96 on a PC, 16 to 36 on consoles. Phones vary | **Can't fix**: the slider in your game ends there. The server's owner may allow less |
| Becoming an operator, or getting on the whitelist | By name, at any time | You have to try to join once first | **Can't fix**: there is no public list of Bedrock names for a server to ask |
| Opening your own world | Java worlds from 1.18 on | Bedrock worlds can't be opened | **Limit**: they are saved in another way |
| Mods | Work if you have them, and there is an optional [Flint mod](../companion/README.md) | None | **Can't fix** |
| The [anti-cheat](anti-cheat.md) | Watches you and undoes cheating: you are put back, or your hit doesn't count | Watches you too, but only writes it to the server's log. The owner can have it act on Bedrock players as well, with `bedrock = "correct"` under `[anticheat]` | **To do**: act by default, once it has been tried with real phones and consoles, so that no honest player is put back |

## On servers with plugins

Plugins work for both editions, and nobody installs anything. New items, blocks, mobs, menus, weather that is only in
some places, and biomes that change their look with the seasons are there for everybody. If the server you play on has
such plugins, these things can still differ:

| What you notice | On Java | On Bedrock | Why, and can it be fixed? |
|---|---|---|---|
| New blocks | Look right, but the F3 screen names the block each is disguised as | Real blocks of their own | **Can't fix** without a mod: Java can't learn new blocks from a server, so Flint disguises others |
| Menus that look like a chest | As many rows as the menu needs | 3 or 6 rows, so some may be empty | **Can't fix**: Bedrock's chests have only these sizes |
| A spyglass whose strength you can set | Works, from Java 1.21.5 on | Always the game's own strength | **To do**: find out on a real device whether it is possible |
| Binoculars and other ways to look closer | Up to 10 times. The mouse is not slowed down, so aiming is harder | Up to about 2 times | **Can't fix**: Bedrock doesn't go closer |
| The view from inside a helmet, such as a diving helmet | Around your screen, as with a carved pumpkin | The same, made in another way | **Not seen on a real device yet** |
| Earthquakes that shake your view | Jerks, as when something hits you | The view really shakes | **Can't fix**: Java has nothing better |
| Standing on moving ships and lifts | Flint carries you along with invisible blocks that push and lift you | You stand on the moving blocks themselves | Each game needs its own way. Falling onto one was repaired for Java on December 25 |
| Crawling because a plugin wants you to | Steps of half a block are no obstacle | On slabs and the like you crouch until you are off them. **Not seen on a real device yet** | **Can't fix**: Bedrock crawls only under a whole block |
| Lying down without a bed | From outside you see yourself on your belly, others see you on your back | The same | **Can't fix** without the screen of somebody who sleeps |
| Beds that a plugin brings, while somebody sleeps in them | Look as always | Look like the game's own bed of the nearest colour until they get up | **Can't fix**: Bedrock lays nobody down in a block it doesn't know as a bed |
| Armour on a mob whose shape a plugin made | The armour itself, from Java 1.21.4 on. No trims and no shimmer of enchantments | Your own game draws it, as on any mob. **Not seen on a real device yet** | **Limit**: on Java Flint builds such a mob out of items, armour included |
| Mobs of a [Bedrock add-on](../plugin-sdk/guide/addons.md) that the server's owner put into the plugins folder | Look as the add-on has them, and behave like the mob of the game that is most like them | The same | Its mobs' own mixtures of behaviour come from the closest mob of the game. An add-on's scripts run for players of both editions, but [a few of their calls do nothing](../plugin-sdk/guide/addons.md#scripts-and-functions) |
| The game's own things, where a [texture pack or add-on](../plugin-sdk/guide/addons.md#texture-packs-and-what-an-add-on-changes-of-the-games-looks) shows them otherwise | Other pictures, sounds and names, colours and fog of biomes, yes. Another shape for one of the game's mobs, other screens and light, no | All of it | **Limit**: Java's game has nothing that takes such files |
| The same where a [resource pack for Java](../plugin-sdk/guide/addons.md#resource-packs-for-java) does | All of it | Most pictures, sounds, names, signs in texts and [items with a look of their own](../plugin-sdk/guide/addons.md#items-with-a-look-of-their-own), yes. Other shapes of blocks, screens, particles and shaders, no | **Limit**: Bedrock's game takes them in another way or not at all |
| Particle effects that plugins and add-ons have from a file | The server moves each particle. They fly through blocks, and one effect shows at most 96 at a time | Your own game plays the file: particles bounce off blocks if it says so | **Limit**: Java's game knows no such files, and nobody has to install anything |
| Plugins' enchantments | Shown like any other | A line of text on the item. Those that change gravity or step height do nothing | **Can't fix**: Bedrock can't learn new ones |

Most of what plugins add has been seen in the real Java game, but not yet in a real Bedrock game.

## If you know Bedrock: where Flint plays like Java

The world has one set of rules, and apart from the [fighting rules](#the-two-rule-sets-side-by-side) they are Java's,
for both editions and whatever the owner picks. All of this is **on purpose**, so that the same thing happens for
everybody who is watching. Compared with a Bedrock world, you may notice:

- **Redstone** works like Java's. Some machines built for Bedrock won't work, and the other way round.
- **Mobs** behave, spawn, walk and drop things like Java's.
- **Villagers** have Java's trades.
- **Hay** takes away 80% of the harm of a fall, not all of it.
- **Boats** are slightly slower, and set you down in another place when you get out.
- **Minecarts** hardly move when you push them from inside.
- **After joining**, nothing can hurt you for 3 seconds.
- **Goat horns** can be blown again 7 seconds after you started, not after you finished.
- **Campfires** don't go out when flowing water reaches them.
- **Cushions** face the way you look when you put them down.
- **Rain** fades in and out slowly.
- **Dispensers** shoot, place and dress things by Java's rules.
- **Advancements** are announced in chat, pop up for you, and are listed under `/advancements`. Your numbers are under `/statistics`.
- **Spectators** can look into chests.
- **Things left in a crafting table or an anvil** come back to you as soon as you close it.
- **Visitor and custom permission ranks** don't exist. You are a member or an operator.

## What is still to be fixed

These are on the [to-do list](../TODO.md):

| What | State |
|---|---|
| Weapon tooltips on Bedrock that show the real damage under Java's rules | Not started |
| Particles that Bedrock lacks | Partly there: those of hits come with the pack |
| Better floating items and blocks on Bedrock | Built, but switched off until someone has seen it on a real device |
| Bedrock keeping land on the device, so that places you know load faster | Built, but switched off until someone has seen it on a real device |
| The commands `/dialogue` and `/camera ... play_spline` | Not started |
| Weaker spyglasses on Bedrock, for plugins | It has to be found out on a real device whether that is possible |
| Anti-cheat that by default also acts on Bedrock players, as it does on Java players | Built, and waits for more play on real devices |
| A sound setting that Mojang's Bedrock server turns on and Flint doesn't | Has to be tried on a real device to see what it changes |

Besides that, Flint is regularly compared with Mojang's own Bedrock server, and differences that turn up are fixed.

## Not yet seen on a real Bedrock device

Real players have joined from an iPhone and an Xbox. Most other tests use scripted Bedrock players, which can check what
the server sends, but not how it looks. Nobody has yet reported how these look or work on a real device:

- Java's look on Bedrock: the sword that fills up, sweeps, hearts, armor stand poses and hit sounds
- the world border, mannequins and heads with a skin of their own
- most of what [plugins](#on-servers-with-plugins) add
- command suggestions while you type
- PlayStation and Nintendo Switch
- a console that joins from outside the home network

If something looks wrong, or a difference is missing here, please
[open an issue](https://github.com/SiderealEmu/FLINT-MC/issues).
