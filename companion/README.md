# Flint companion (optional Java mod)

A small, optional mod for Minecraft Java Edition 26.4.1, for Fabric and NeoForge alike. Nobody needs it to play on
a Flint server: a Java game with nothing installed already sees the blocks that Flint's
plugins add, through the resource pack the server sends. With the mod, those blocks also
**behave** like real blocks in the player's own game:

- they dig at their real speed, with the right tools, in the player's own game (without the
  mod the server has to do the digging for the player, because the game takes the block
  for a note block, for leaves when light goes through it, for a lightning rod or a sculk
  sensor when it has one of their shapes, for a sugar cane, a sapling or a tripwire when it
  is a plant, for waxed copper when it is stairs or a slab, or for a wall when it is a fence);
- they have their **own shape** where Java has nothing just like it to lend them: the edges one sees
  and aims at are those of the ladder, fence, lever or torch (without the mod they are those of the
  vine, wall or sugar cane it is shown as);
- they sound like themselves when walked on, hit, placed and broken (without the mod some
  of those sounds are the ones of the block the game takes it for);
- glowing blocks are lit by the game itself (without the mod the server keeps sending
  their light);
- see-through blocks let no leaves fall and drip no rain (without the mod the game takes
  them for leaves);
- blocks whose edges go **round several blocks**, such as a frame round a whole pane of glass, are
  drawn with them (`flint:edges` in a model; the game alone leaves these edges out);
- players move in the **animations** the server's plugins have for them, such as a blow with a
  great sword or a roll, on others and on the player's own body and hand (without the mod the game
  shows the nearest movement it knows);
- players who look down see **their own body**, with the armour on it, where a plugin has it so
  (without the mod they see only their hand, as ever);
- where a plugin has it so, players walk into the Nether and back out with **no
  loading screen** (with other mods but without this one they see it, as those need the real change).

A server can also give the world a **look** of its own: sunlight with shadows, a sky and mist in
its colours, water, metal that shines. That part needs [Iris](https://modrinth.com/mod/iris) (see
[The server's look](#the-servers-look)); everything above works without it.

The mod changes nothing on other servers, and nothing for players without it on a Flint
server. It adds nothing to the game's registries: Flint still shows each plugin block as a
spare state of a vanilla block with the plugin's model from the pack, and the mod tells the
game what that state really is.

## Installing

1. Install one of the two for Minecraft 26.4.1:
   - [Fabric Loader](https://fabricmc.net/use/) 0.18.4 or newer (Fabric API is not needed), or
   - [NeoForge](https://neoforged.net/) 26.4.
2. Put `flint-companion-<version>.jar` into the game's `mods` folder. It is the same file for both.
3. For the server's look, put [Iris](https://modrinth.com/mod/iris) and
   [Sodium](https://modrinth.com/mod/sodium) for 26.4 there too, in their versions for the loader
   you chose. On Fabric, Iris 1.12.5 needs Fabric Loader 0.19 or newer.

To check that it works, join a Flint server whose plugins add blocks: the game's log
says `The server has N plugin blocks`, and the server's log (at debug level) says the
player has the Flint companion mod.

## Building

Needs a JDK 25 and nothing else (no Gradle):

```
cd companion
java Build.java
```

The jar lands in `companion/build/`. The build downloads the 26.4.1 client and server jars
from Mojang and Mixin and MixinExtras from Maven Central (all checked against their
SHA-1), compiles the mod straight against the client (Minecraft 26.x has Mojang's own
names, and both Fabric and NeoForge run it that way, so there is nothing to remap), checks that every
method the mod hooks into exists in that client with the same signature and makes the call the hook
goes in at, and writes the
same jar from the same sources every time. CI builds it on every change to this folder
(the `companion` workflow keeps the jar as an artifact).

One more word, `java Build.java shaders`, compiles every shader of the server's look as well, with and without
Distant Horizons. It needs `glslangValidator` (the package `glslang-tools`). Run it after every change to
`flint_look`: Iris turns off the whole look when one of its programs does not compile, and some of them are
only compiled in games with Distant Horizons. CI does it too.

NeoForge changes the game's own classes before a mod sees them. To check the hooks against its
version of the game as well (CI does), add a word:

```
java Build.java neoforge
```

This also downloads NeoForge's installer and lets it make its game in `companion/build/neoforge`,
which stays on your computer: like Mojang's jar, it is nobody's to pass on.

## How it works

### Plugin blocks

While a Java player joins, a Flint server whose plugins add blocks sends a configuration
custom payload on the channel `flint:blocks` (a game without the mod has no codec for it
and drops it unread). The table holds the version, the number of blocks, and
for each block:

| field | type | meaning |
| --- | --- | --- |
| id | string | the plugin block's id, such as `gems:ruby_ore` |
| carrier | VarInt | the state the player is shown: a note block's, from version 2 on also a leaf block's, from version 3 on also a lightning rod's or a sculk sensor's, from version 4 on also a sugar cane's, a sapling's or a tripwire's, from version 5 on also waxed cut copper stairs' or a waxed cut copper slab's, from version 6 on also a door's, a trapdoor's or a fence gate's, from version 7 on also a wall's or waxed copper bars', from version 8 on also a weighted pressure plate's or a kelp's, from version 9 on also a vine's tip's, a waxed copper chain's or lantern's, or a shelf's, from version 10 on also a button's or a tripwire hook's, from version 11 on also a bed's |
| template | VarInt | the vanilla state the block is made from (its sounds) |
| hardness | float | how long it takes to dig (below 0: unbreakable) |
| light | byte | the light it gives off, 0 to 15 |
| tool | string | the tool whose `mineable/` tag it is in (`pickaxe`, `axe`, `shovel`, `hoe`, or empty) |
| witness | VarInt | a vanilla state in the same tool-material tags (`needs_iron_tool` and the like), -1 for any tool |
| requires tool | boolean | only the right tool gets its drops |

These are the facts the server's own digging goes by, so the game and the server agree on
how long a dig takes. The mod answers on `flint:hello` with the table version it read; the
server then stops doing the digging for that player and checks the time each dig took, as
it does for every block. The server writes version 2 only when some of its plugin blocks
are see-through, version 3 only when some are not full cubes, version 4 only when some are
plants, version 5 only when some are stairs or slabs, version 6 only when some are doors,
trapdoors or gates, version 7 only when some are fences, walls or panes, version 8 only when
some are sheets on the ground, pressure plates or rails, version 9 only when some are ladders,
chains, lanterns, boards on a wall or plants one climbs in, version 10 only when some are buttons,
levers or torches, and version 11 only when some are beds; all eleven are laid out the same.
Those of them past what Java has room for look like vanilla's and are not
in the table: the server does the digging of those for every player. A table of a newer version than the mod
knows is skipped and not answered, so an old mod on a newer server just leaves the player
with the no-mod behaviour.

After a [live update](../docs/live-updates.md) that brought other plugins the server sends the
table again in play, on the same channel and with the shapes after it, and then every chunk; a
table without blocks takes back what was there. The mod goes by the newest and answers as before.
The same goes for the animations below.

### Shapes

Right after the table comes `flint:shapes`, if any of the blocks has a shape that its carrier does
not: the version (1), the number of shapes, and of each the number of its boxes and the boxes (six
floats, in blocks: the low corner, then the high one); then the number of states, and for each the
state (VarInt, the table's carrier) and which of the shapes are its outline and what one runs into
(two VarInts). The mod gives them to the blocks it took from the table and answers nothing. What
one runs into is what the server goes by for every player, so it is the wall's for a fence, a
sixteenth of a block thicker than it looks, and nothing for a ladder.

### Animations

The animations come while joining too, on `flint:animations` (`plugin::player_moves` on the server
writes it, `MovesPayload` reads it): the version (1), how many there are, and of each its length in
seconds (float), its end (byte: 0 over, 1 stays, 2 begins again) and its bones. A bone is its number
(byte: `root`, `waist`, `head`, `rightArm`, `leftArm`, `rightLeg`, `leftLeg`, `view`) and the moments of
its turn (degrees) and of its place (sixteenths of a block): when (float), three floats as it is come
to, three as it is left, and whether it goes there in a curve (boolean). The mod answers on
`flint:animated` with the version. From then on the server sends `flint:animate` with an entity and
the place of an animation in that list, or -1 when it is done, instead of a movement of the game's.

### The player's own body

`flint:own_body` says whether players see their own body when they look down: the version (1) and
yes or no (boolean). It comes while joining if a plugin has it at all, and in play whenever a plugin
turns it on or off for this player. The mod then has the game draw the player it otherwise leaves out,
without head and arms and 0.3 blocks behind the eyes, so that one looks down one's front. It is not
drawn while the player swims, crawls, glides, sleeps or watches, nor when the mod
[First-person Model](https://modrinth.com/mod/first-person-model) is there, which does it its own way.
What Bedrock players see is made to look the same (`plugin::own_body` on the server).

### No loading screen on the way to the Nether

`flint:walk_on`, with nothing in it, comes in play just before a respawn packet: the mod leaves out the
loading screen that this packet would bring. The game changes its dimension as always, so shaders, maps
and far land know where it is, and tells the server when the land is there (`java::stay` on the server).

## The server's look

When a plugin sets a look (`Content::look`, see the
[SDK's README](../plugin-sdk/guide/sounds.md#files-of-your-own-in-the-resource-packs)), the server sends
the settings on the channel `flint:look` while the player joins: a version (1), how many settings
there are, and each one's name and value as two strings. The mod has shaders of its own
(`src/main/resources/flint_look`, written for Flint); it puts the settings into them, writes them to
`shaderpacks/Flint`, and has Iris use them.

- When the player leaves, the shaders they had before (or none) come back.
- A player who uses other shaders keeps those.
- Turned off with Iris' key (K) or in its screen, the look is off on the next join as well. The
  screen also has four levels of quality and switches for single effects.
- The server sends numbers, never programs. A setting the mod does not know, or that is not as
  many numbers as it should be, keeps its default. All of them, with the defaults, are in
  [`look.defaults`](src/main/resources/flint_look/look.defaults).
- Blocks keep the pictures they have. Which of the game's blocks are metal, polished stone, gems or
  ice, and so mirror what is around them, is in `flint_look/block.properties`.
- Block pictures in the server's pack can come with a `_n` and an `_s` picture in the
  [labPBR](https://shaderlabs.org/wiki/LabPBR_Material_Standard) 1.3 format, for relief and shine.
- Water has the colour of its biome, and under water it is as murky as the biome's `water_fog_start_distance` says: the
  game's -8 is the usual, -4 twice as murky. (The game itself moves the fog's end for eyes new to the water.)
- Leaves, small plants and their shadows sway (`lib/wind.glsl`): gently all the time, more in rain and thunder.
  Plants stay where their roots are, and those two blocks high bend in one piece.
- Lava has plates of dark crust that drift, with glowing cracks between them (`lib/lava.glsl`). They go by the place in the
  world, not by the block; the game's picture shows in them. `lava.crust` and `lava.glow` set how much.
- With [Distant Horizons](https://modrinth.com/mod/distanthorizons) the land it shows far away gets the
  same light, water and mist (`program/far.glsl`, `lib/depth.glsl`). It has a depth of its own, so whatever
  asks how far away something is has to ask `inFront` or `behindClear`.
  No shadow map reaches that far, so its shadows come from what is on the screen (`farShadow` in
  `program/deferred.glsl`): what stands outside the picture throws none. `far.reach` says how many blocks away the
  server's far land ends, so that it melts into the sky there; without it, that is as far as the mod shows land.
- The shaders need OpenGL 3.3, so they are made to work on a Mac too.

## The hooks

The hooks (all in `src/main/java/.../mixin`): the codec every custom payload goes through
(to read and write the payloads), the packet listener that joining and playing share (to take
them as they come in, before NeoForge does: it throws a player out for a payload that two
NeoForges did not agree on; the answers go straight to the connection for the same reason), the
configuration packet listener (to forget the last server's blocks when a new connection
starts), a block state's hardness, tool need, light, sounds and shape, an item's digging
speed and right-tool check for a plugin block, and the small things a block does by itself
near the player (falling leaves, rain dripping through, sparks on a rod). Others have the game draw the
player's own body, and leave out its head and arms, and one leaves out the loading screen. One more tells when the
player leaves a server, to put the shaders back.

## Status

It compiles against the 26.4.1 client, every hook is checked to exist there, and the
server side is tested by a scripted client that plays the mod's part
(`tools/plugin_bot.py`). It has been played in the official 26.4.1 game on Linux, with NeoForge
26.4.1.7-beta and with Fabric Loader 0.20.1, alone and with Iris 1.12.5 and Sodium 0.9.4 (on Fabric also with Distant Horizons 3.5.0): on both the
game joins, digs plugin blocks in the time they should take, draws their own edges, plays the
animations, shows the look and walks into the Nether and back without a loading screen. A NeoForge without the mod joins and plays as a plain game does
(its log says that it does not know the payloads). All that was drawn by the processor, so nothing
is known yet about speed. No player has tried it so far.

Unlike the server, the mod is under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.
