# Examples

*A chapter of the [guide to Flint's plugins](../README.md).*

The [`examples/`](../examples) folder shows all that the guide tells of.

- [`hello`](../examples/hello/src/lib.rs) is the smallest plugin.
- [`showcase`](../examples/showcase/src/lib.rs) has commands with tab completion, a chat
  filter, protected blocks, timers, kits and saved files. Falls do not hurt, cactuses
  half as much, fish bite twice as fast, and cod comes out of the water cooked. Glass drops
  itself, iron ore an ingot, and birches do not grow.
- [`warden`](../examples/warden/src/lib.rs) works with the world: homes kept in the store,
  pets that nothing can hurt (falls and fire included), tougher iron golems, named and enchanted items,
  containers, refused logins, mobs that may not spawn, TNT that breaks nothing and that
  dispensers will not fire, fire that does not spread, emerald blocks that pistons
  cannot move, items kept out of portals, a sign filter, secret books that stay
  unsigned, counts of projectile hits and chunks, and messages to other plugins.
- [`gems`](../examples/gems/src/lib.rs) adds items and blocks of its own: a ruby, a magic
  wand that spends a ruby for speed and high jumps, a ruby pickaxe, sword and helmet
  and a candied ruby that work by themselves, a ruby bow that needs no arrows, ruby ore that drops rubies, a glowing
  block of ruby, a ruby pillar that lies like a log, a gem cutter that faces the player
  who placed it (with a ruby cog on its front that spins while it cuts, and `/gems cog`
  for one over your head, `/gems ride` for one you ride and steer) and, powered, digs the block in front of it into the chest behind
  it, a gem crusher that holds items, works with hoppers, glows while it works and makes rubies of ruby ore, a wind rose with a letter on each side whose arrow turns to the side you click, a ruby grate one can see through, a drive shaft that is not
  drawn itself but has a rod turning in its place, an icon that `/gems count` puts into its answer, `/gems look`, which tells what
  you point at, `/gems water`, which tells what you stand in and where it flows, and `/gems
  pump`, which brings the water you look at to you, `/gems lift`, which takes the blocks you
  look at (all of that kind that hang together) five blocks up, and `/gems swing`, which tips
  them over, away from you. `/gems cart` makes a cart of planks with a lever that sends it off
  and stops it, and a barrel one can use on the way. It has a ruby rose that glows and that bone meal turns
  into a bush, ruby wheat that grows on
  farmland and gives rubies, and ruby trees with their logs, leaves and saplings. New land has its ruby ore in it, and `/gems ore` tells where
  the nearest is. Its wand rings with a chime of its own (`/gems chime`, `/gems hush`). Its
  ruby knights live in forests: `/gems knight` calls one to you, `/gems duel` sets it on the
  nearest other mob. `/gems beetle` calls a ruby beetle, a mob with a shape and movements made
  in Blockbench, which spreads its wings for a ruby. `/gems guard` calls a clockwork guard, who goes with
  you, fights monsters and wears the armour you use on it. `/gems note` leaves words on the pedestal, chest or mob you look at and
  reads them again. The grate, the rod and the pedestal can stand in water. Who may hand out
  gems is a permission of its own, and its recipes turn rubies into blocks and back,
  smelt ruby ore, make the wand, the tools, the helmet and the sweets, cut rubies
  from redstone, upgrade a diamond pickaxe at the smithing table and brew a ruby tonic.
  It puts rubies into chests and buried treasure, zombies drop rubies instead of
  rotten flesh, and silverfish are larger and tougher than in the game.
- [`menus`](../examples/menus/src/lib.rs) puts things on the screen: a menu of kits, a
  yes-or-no question, a profile form that remembers what was filled in, a shop made of
  items to click, a backpack, a gilding bench and a donation box to put things into, a market
  stall with an awning and two shelves (pictures of its own behind the items), a
  toast, a book of rules, and a boss bar, a sidebar and player list text that a timer
  keeps moving.
- [`bank`](../examples/bank/src/lib.rs) keeps coins in its database (accounts, payments
  in a transaction, the richest players, each player's history) and posts every payment
  to a web address, such as a Discord webhook, once the owner allows its host.
- [`bakery`](../examples/bakery/src/lib.rs) sells bread for those coins: a plugin that needs
  another one, and asks it for the coins. Those for an order are set aside until it is baked.
- [`atlas`](../examples/atlas/src/lib.rs) draws the land around a player from whole chunks:
  in a corner of the screen or over all of it, where the movement keys move the map (`/atlas full`),
  on a map in anyone's hand and on a web page.
- [`staff`](../examples/staff/src/lib.rs) looks after players: flying, vanishing (and staying
  so after coming back), other players' inventories, workstations and a trash chest
  anywhere, what players who are away carry and where they are (`/peek`, `/seen`, `/bring`),
  what the anti-cheat finds wrong with somebody (`/suspects`, `/trust`), a
  sky of one's own, fire and frost, names in the player list, ranks above heads,
  a call for help with words to click on, another text in the server list, its own lines for
  joining, leaving and dying, and switching plugins on and off.
- [`treasure`](../examples/treasure/src/lib.rs) has every player find loot of their own in the
  chests of the world, and keeps what they leave there.
- [`herald`](../examples/herald/src/lib.rs) tells whoever listens (`/herald listen`) what
  players and their animals get up to, from a bed to a storm, and `/herald forbid containers` (or `sleeping`, `riding`,
  `pressing`, `hunting`...) keeps it from happening: a short example of each of those events.
- [`arena`](../examples/arena/src/lib.rs) makes worlds while the server runs: an arena with a
  floor of glass that `/arena new` throws away and makes afresh, `/match`, which has
  everybody in it fight in two teams in a copy of it and counts who struck down whom, and
  `/wild <seed>`, a world like the overworld with another seed.
- [`quarry`](../examples/quarry/src/lib.rs) has a quarry that is never dug out: every hour the ground
  trembles, and the land is as it was when the world was made, with its ore.
- [`quests`](../examples/quests/src/lib.rs) gives players something to do, one thing at a time: fell trees,
  strike down zombies, bake, walk, bring iron. A bar says how far they are, and there is something for it.
- [`wishes`](../examples/wishes/src/lib.rs) is a wishing well: a question, a countdown, and a wish that takes its
  time to come true, for several players at once. It shows [tasks](events.md#later-and-waiting-for-an-answer).
- [`hunt`](../examples/hunt/src/lib.rs) hides gold that only the player who typed `/hunt` sees,
  under words that only they can read.
- [`cinema`](../examples/cinema/src/lib.rs) flies players' cameras along places that somebody chose in the
  game, with the screen dark before and after: scenes made without a line of code.
- [`masks`](../examples/masks/src/lib.rs) makes a fox or a stranger of whoever puts on one of its masks. Its paper
  wings carry whoever wears them, [until they are worn out](items.md#food-tools-armour-and-shields).
- [`wardrobe`](../examples/wardrobe/src/lib.rs) gives players another skin: one of its own from a menu, or
  anybody's with `/skin of <player>`.
- [`agenda`](../examples/agenda/src/lib.rs) does at set times what its owner wrote down, a line for each: a party on
  Friday evening, a reward at noon. It can stop the server every morning, and tells everybody ahead.
- [`tour`](../examples/tour/src/lib.rs) leads a player with a real phone, console or computer from one thing to
  the next: some 70 stops, many of them from these examples. It says what each should look like and writes down what
  they answer. Your own stops for it are [a text file](#a-tour-of-your-own-plugin).
- [`sheriff`](../examples/sheriff/src/lib.rs) keeps order: warnings, timeouts, a list of bans, a server closed
  to guests, and word to the staff of every ban and new operator.
- [`gallery`](../examples/gallery/src/lib.rs) has a music disc with a waltz of its own, a goat horn that
  musters, and two paintings.
- [`hub`](../examples/hub/src/lib.rs) takes players from one server of a network to another, from a menu
  or with `/server <name>`.
- [`afk`](../examples/afk/src/lib.rs) shows who is away from the keyboard and lets the others sleep without them,
  with an entry in [the server's menu](screens.md#the-servers-menu).
- [`lounge`](../examples/lounge/src/lib.rs) has players sit down on stairs, slabs and the ground, lie down and crawl:
  `/sit`, `/lay`, `/crawl`, or a right click.
- [`scout`](../examples/scout/src/lib.rs) is for explorers: the way to the nearest village, with a flag
  on the locator bar and a compass that points there, which structures a place belongs to, marks that go along with friends, a record of what one has done, a camp to come back to, and a border that closes in on one player only.
- [`duel`](../examples/duel/src/lib.rs) has a greatsword that lies larger in the hand than the game's
  swords do, three blows of its own that follow each other, and a bow to greet the other.
- [`market`](../examples/market/src/lib.rs) sells on the game's own trade screen for coins of its
  own, has villagers take them too (all of them, with the setting `coins`), puts somebody there who
  sells, and puts up stalls from a template.
- [`graves`](../examples/graves/src/lib.rs) puts up a gravestone where a player dies, with all in it
  that they had, for them alone for an hour; `/soulbound` has them keep the item in their hand.
- [`locks`](../examples/locks/src/lib.rs) has chests that only give to their owner (`/lock`), hoppers
  that take one thing only (`/filter`), tools that say who made them, and anvils at half price.
- [`smithy`](../examples/smithy/src/lib.rs) has blast furnaces that give two ingots of one, an enchanting
  table that takes sticks, tools that stop before they break, villagers who never turn,
  diamonds that do not vanish, and fuel and experience that go twice as far; `/beyond` tells where a portal leads.
- [`runes`](../examples/runes/src/lib.rs) has enchantments of its own: tools that smelt what they dig,
  boots that leap, blades that heal who swings them, a curse, and one for its own wand.
- [`vats`](../examples/vats/src/lib.rs) has two liquids: honey that holds on to who is in it, and acid that
  hurts, eats what is thrown in and makes two ingots of a piece of raw ore.
- [`rigging`](../examples/rigging/src/lib.rs) has ropes to climb that are let down block by block and come
  down when they are cut, an iron ladder, a dim lantern, gauges that show how full a chest is, a brass
  button that rings, a belaying pin that is a lever, a signal light that a click puts out, and a hammock
  to sleep in.
- [`tongues`](../examples/tongues/src/lib.rs) speaks to everybody in the language of their game, and
  `/what` tells what that calls the thing in front of you.
- [`almanac`](../examples/almanac/src/lib.rs) knows where things come from: `/from` tells what makes,
  drops and sells an item, `/loot-in` what is in a loot table, and `/mix` what the things in your
  hotbar would make.
- [`realms`](../examples/realms/src/lib.rs) makes worlds chunk by chunk: a maze of hedges without an end,
  islands in the sky that the game puts grass, trees and ores on, and hills with its caves and villages.
- [`claims`](../examples/claims/src/lib.rs) gives players land of their own, on which strangers can change
  nothing, from inside or from next door (see [protecting land](players.md#protecting-land)). `/claim show`
  [draws](screens.md#drawing-into-the-world) where one ends.
- [`kennel`](../examples/kennel/src/lib.rs) keeps pets and horses safe from everybody but their owner: `/pets`
  tells whose one is, `/pets come` and `stay` call them, `/pets give` gives one away
  (see [pets and leads](mobs.md#pets-young-ones-and-leads)).
- [`brawl`](../examples/brawl/src/lib.rs) has players knocked out instead of dead until a friend helps them up, and
  has rules of its own for the ring: `/brawl combos`, `sumo` and `final` (see [fights](players.md#fights)).
- [`garrison`](../examples/garrison/src/lib.rs) has guards for a town: `/guard sword` and `bow` hire one, who stands
  at a post, walks a round (`/guard mark`, `round`) or comes with you (`follow`)
  (see [guards and companions](mobs.md#guards-and-companions)).
- [`watchman`](../examples/watchman/src/lib.rs) keeps watch over a village: a person with news and a button for
  phones, `/siege` for a raid with waves told to all, a bell that calls everybody but not all the time, and
  note blocks that are silent at night.
- [`mason`](../examples/mason/src/lib.rs) is a world editor: mark a box with an axe (and see it drawn), then
  `/mason set 3 stone 1 andesite`, `walls`, `ball`, `tube`, `pyramid`, `replace`, `stack`, `move`, `copy`, `paste right`,
  `renew` (the land as it was) and `undo`; brushes that build, paint and smooth the ground where one looks;
  `load` and `save` for the files of WorldEdit, Litematica and structure blocks of both editions.
- [`board`](../examples/board/src/lib.rs) shows a sidebar, texts around the player list, names and lines
  of chat as the owner writes them in `plugins/board/board.txt`, with [words](texts.md#words-that-stand-for-something)
  such as `{bank.balance}` that any other plugin fills in.
- [`parlour`](../examples/parlour/src/lib.rs) is furniture larger than a block and seats: a table, a sofa,
  a wardrobe, a statue, a quilted bed, and `/invite` has the nearest creature sit down beside you.
- [`party`](../examples/party/src/lib.rs) has [particles of its own](sounds.md#particles-of-your-own): party poppers that
  shoot confetti, `/party lights` for lights that dance around you, and `/party fountain`, [an effect made with
  Snowstorm](sounds.md#whole-effects-from-a-file).
- [`sprinkler`](../examples/sprinkler/src/lib.rs) is a machine that keeps the field around it wet, and
  knows of every sprinkler however it got there (see [where your machines are](machines.md#where-your-machines-are)).
- [`survey`](../examples/survey/src/lib.rs) counts what the ground around you is made of, thousands of
  chunks if you like, on other cores while the game goes on.
- [`outlook`](../examples/outlook/src/lib.rs) shows land from far away, before anyone was there: to a mod in
  the player's game, or in the chat.
- [`votes`](../examples/votes/src/lib.rs) rewards players who vote for the server on a list of servers:
  it listens on a port and speaks version 2 of the Votifier protocol, checks what comes against a
  token it made up, and keeps the rewards of those who are away.
- [`wagon`](../examples/wagon/src/lib.rs) makes freight wagons, moving structures that hoppers load at
  one end and unload at the other, and that stop when an arrow hits their target.
- [`bridge`](../examples/bridge/src/lib.rs) links the chat with another service through a web
  socket, and opens the line again when it breaks off.
- [`flood`](../examples/flood/src/lib.rs) raises the sea of new land to y 100: the smallest
  plugin that changes world generation.
- [`fortune`](../js/examples/fortune/plugin.js) is written in JavaScript: fortune cookies with a recipe, a
  form to write fortunes on, and a database that keeps them.
- [`visits`](../js/examples/visits.js) is a [script](../js/README.md#scripts), a plugin that nobody has to build: it greets
  players, counts their visits, and has a golden ticket for whoever comes often.
- [`dragon`](../js/examples/dragon.js), another script, brings the dragon of the End back an hour after it was beaten.
- [`lamps`](../js/examples/lamps.js) is a script with blocks of its own, a lamp with a dimmer and a lava lamp, that needs no
  picture file: it names [the game's own](items.md#the-games-own-pictures).
- [`quests`](../js/examples/quests.ts) is a script in TypeScript: three quests a day, such as five creepers or eight fish, and a
  form that shows how far one is and gives the rewards. The quests stand in a file of their own, to be changed.
- [`museum`](../js/examples/museum.js) is a script too, one for your own server: put the file into the plugins folder, and `/museum`
  leads into halls with all blocks, items and mobs that the other plugins bring. Point at a piece to read its name and id.
- [`autumn`](../addons/autumn.mcpack) is a [texture pack for Bedrock](addons.md#texture-packs-and-what-an-add-on-changes-of-the-games-looks) that Java players see too: red leaves, straw,
  a loaf, a lantern that flickers, a pig that grunts, two signs for texts, and golden mist in the woods.
- [`frostfall`](../addons/frostfall.zip) is the other way round, a [resource pack for Java](addons.md#resource-packs-for-java) that Bedrock players
  see too: pale planks, snow on the grass, curly sheep that bleat, a chest of blue wood, names in two languages. A
  [data pack is in it as well](addons.md#data-packs-and-packs-that-are-both), with a wand to craft and a journal with buttons
  and fields.
- [`saltmarsh`](../addons/saltmarsh.mcaddon) is a [Bedrock add-on](addons.md) that Java players have too: amber with its ore, tools
  and armour, tea, a chair, a lamp, cattails, a heron, a mudling, and a salt marsh with villages on stilts, where a pedlar lives.
- [`quiz`](../python/examples/quiz/plugin.py) is written in Python: questions in the chat, a trophy for whoever
  knows the answer first, and how high the land is as a riddle.
- [`contest`](../java/examples/contest/src/main/java/contest/ContestPlugin.java) is written in Java: digging contests with
  a medal to win, settings and a bar across the screen.
- [`homes`](../java/examples/homes/src/main/kotlin/homes/HomesPlugin.kt) is written in Kotlin: `/home`, with a database and a
  menu to choose from.
- [`course`](../go/examples/course/main.go) is written in Go: races from one pressure plate to another, with a form to choose
  how, settings, a database of best times and a word other plugins can show.
- [`auction`](../csharp/examples/auction/AuctionPlugin.cs) is written in C#: players sell to each other in a menu with pages,
  and what is due to somebody who is away waits for them.
- [`misbehave`](../examples/misbehave/src/lib.rs) breaks the rules on purpose and is used by
  Flint's tests.

Build all those in Rust with:

```sh
cd plugin-sdk
cargo build --release --target wasm32-wasip2 --workspace
```

## A tour of your own plugin

Tests can tell what a game is told, not what it draws. For that somebody has to look, best on every kind
of device there is. The [`tour`](../examples/tour/src/lib.rs) plugin makes it easy for them: put it into the
`plugins` folder beside yours, with a file such as this one in `plugins/tour/stops/lamps.txt`, and start the server
(or `/plugins reload`):

```text
tour Lamps

stop A street at night
needs lamps
shows night
/fill ~-6 ~ ~8 ~6 ~ ~8 minecraft:cobblestone
/setblock ~3 ~ ~6 lamps:tall[lit=true]
/give @s lamps:wrench
see A lamp on the left lights the street up to the wall.
see Its glass is see-through, and nothing of it is black.

stop The lamps blink
needs lamps
repeats
/setblock ~ ~1 ~6 lamps:tall[lit=true]
waits 1 second
/setblock ~ ~1 ~6 lamps:tall[lit=false]
waits 1 second
see The lamp goes on and off, and nothing around it flickers.
```

Whoever types `/tour` is taken to a world that is empty but for a floor, and stands at `~ ~ ~` with the way ahead
at `~ ~ ~5` and their left hand at `~5 ~ ~`. (What stands farther to the side than ahead is off most screens.) They read what there is to see, look, and answer with the clock
in their hand. What they say comes into `plugins/tour/report.txt`, with the game and the device they have. After
it they are home again, with the items they had.

| Line | |
| --- | --- |
| `tour Lamps` | what the whole of it is called |
| `stop A street at night` | the next thing to look at |
| `needs lamps gems` | left out unless these plugins run |
| `only bedrock`, `only java` | left out for the others |
| `/setblock ~3 ~ ~6 lamps:tall` | a command of the server's; `@s` is the player |
| `types /lamps` | a command that the player types, with their permissions |
| `shows night` | something for their eyes only: `lines`, `fog`, `picture`, `full-picture`, `mark`, `compass`, `waves`, `lights`, `flight`, `shake`, `totem`, `guardian`, `list`, `bar`, `toast`, `book`, `title`, `night`, `rain`, `border` |
| `waits 2 seconds`, `waits 5 ticks` | before the next line |
| `repeats` | what follows is done again and again |
| `see ...` | what there should be to see, a line for each |
| `after /weather clear` | done when they go on; also `after types /lamps off` |
| `place land` | they fly over the land that they came from: nothing is put up there |

The blocks and creatures of a stop are taken away by themselves. `/tour check` (operators) runs past every stop,
and says which lines did not work.
