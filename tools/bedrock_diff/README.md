# bedrock_diff

Finds Bedrock bugs without a phone. It plays the same scripted sessions against Mojang's
Bedrock Dedicated Server (the reference) and against Flint, with a client that behaves like
the real game, and reports every difference in what the two servers send.

The earlier Bedrock bots only asked "did the packet decode and did the bot get an item".
They used lenient decoders (an unknown packet id passed silently), never simulated gravity
or collisions, and had nothing to compare Flint with. The first join from a real iPhone
then found wrong packet ids, a player with no gravity and missing block shapes in an
afternoon. Run against that build, bedrock_diff reports all of them.

## What it checks

- **Strict decoding.** Every packet a server sends must be a packet of protocol 2259, decode
  with [gophertunnel](https://github.com/sandertv/gophertunnel)'s codec, and leave no bytes
  over. Chunk payloads are decoded down to the palettes, biomes and block entities.
- **Field by field comparison.** Each packet is turned into a tree of named fields (entity
  data keys and flags by name, entity ids as roles such as `self` or `player:Bob`) and
  compared with what Mojang's server sent in the same step of the same script: values,
  packets only one side sends, and how often. Where the two servers' lists differ too much
  for that (the creative inventory, the recipes), the one thing in them that must match is
  compared on its own: the block id every item carries (`ItemBlocks`). A chest with another
  state's id made the game drop the chest recipe.
- **Behaviour checks.** The client moves the way the game does (it predicts gravity, jumping,
  walking and sprinting from the flags and attributes the server gave it, collides with the
  blocks the server sent, and reports the result in PlayerAuthInput every tick), so a server
  that leaves out the gravity flag or the walking speed fails "a player put in the air falls
  and lands". Scripts also check digging times, pickups, placing, inventory moves, deaths
  and so on, and the same checks must pass on Mojang's server.
- **Measures.** Numbers such as "blocks walked in two seconds" are compared with the
  reference within a tolerance.

## Running it

```sh
cd tools/bedrock_diff
go build -o bedrock_diff .
BDS_EULA=accept ./fetch_bds.sh bds        # Mojang's server 1.26.71, about 330 MB, not committed
./bedrock_diff run -flint ../../target/release/flint -bds bds
```

`fetch_bds.sh` downloads the server from minecraft.net; doing so accepts the
[Minecraft EULA](https://www.minecraft.net/eula). A copy unpacked by hand works too
(`-bds <folder with bedrock_server>`). Mojang's files are never committed: `bds/` is in
`.gitignore`, and CI keeps its download in the Actions cache.

```
bedrock_diff run -flint <binary> [-bds <dir>] [-only join,move] [-out dir] [-expected file]
bedrock_diff report [-out dir] [-expected file]     # report an earlier run again
bedrock_diff list                                   # the scripts
bedrock_diff load -flint <binary> -players 30 -mobs 200   # Flint alone: the processor time that many Bedrock players among mobs cost
bedrock_diff load -flint <binary> -players 10 -mobs 0 -do machine.txt   # the same around whatever these console commands build
bedrock_diff load -flint <binary> -players 10 -land world -top 14   # the same on natural land with its own mobs (a copy of a saved world), and the 14 kinds of packets that weigh most
bedrock_diff load -flint <binary> -players 4 -land world -about   # also what one player's packets were about: which mobs moved, sounded or changed, how far away, and what came together
bedrock_diff visits -flint <binary> -land world -keep   # what joining costs, the first time and again; -keep: with devices that keep the land they were sent
bedrock_diff visits -flint <binary> -land world -keep -roam 25   # a player who keeps land and one who does not go to 25 places while blocks change there: they must have the same land (-update: with live updates)
bedrock_diff seen -flint <binary> -land world   # a spectator on a server that leaves out hidden rock (plain_buried_rock) and on one that does not, at the same places in the air and in the rock: every block in sight must be the same
```

- `EXPERIMENTS=offhand_parity` (environment) turns experiments of the game on in the world of Mojang's
  server, by name; Flint is told by its own settings (`BEDROCK_DIFF_FLINT_CONFIG`).
- `LAG=75` (environment) puts the players on a line that takes 75 ms each way.
- `-shard 2/6` plays the second of six parts of about the same length (CI plays the six
  side by side).
- Two servers never tick in step, so a script with an unexpected difference is played once
  more, and only what differs both times counts; the rest is printed as a note.
- Without `-bds`, Flint is tested alone: strict decoding and the checks, no comparison.
- Without `-flint`, the scripts run against Mojang's server alone, which is how a new script
  is proved right before Flint is held to it.
- The run prints each check, then the differences, and exits 1 if a check failed, a packet
  failed strict decoding, or a difference is not in `expected_diffs.txt`.
- `-out` (default `bedrock_diff_out`) gets each server's folder and log, `report.txt` (every
  difference, also the accepted ones), `diffs.json`, and one `.jsonl` file per client and
  server with every packet as named fields, for looking into a difference by hand. Packets
  that decode but are not the bytes a standard encoder writes also carry both in hex.

Both servers run on this machine on free ports (TCP and UDP, from 19250) with fresh flat
worlds, sign-in off, mob spawning, time and weather stopped. The machine needs a network
address that is not loopback, because WebRTC does not pair loopback candidates.

### Watching: does a newcomer see the same?

`bedrock_diff watch` needs no reference server. A Bedrock player watches a running Flint server while a
command does things to its world; then a second one joins at the same place, and what the two know is
compared: every block and the water in it, the data of signs, chests and pots, every creature and thing
with its data, attributes, gear and seat. A difference is something Flint forgot to tell those who were
there (or tells newcomers wrongly).

```sh
bedrock_diff watch -url http://<ip>:19132 -rcon 127.0.0.1:25575 -password <password> -at "50 75 30" \
    python3 ../parity/crowd.py 25575 <password> <vanilla reports> 1 20     # every mob, and things happening to them
```

Any of the random tests in `tools/parity` can be the command (`use_fuzz.py` with `-at "60 131 40"`,
`block_fuzz.py` with `-at "8 131 40"`). The server needs `view_distance = 8` or more. A pot that shakes is
left out (the shake passes), and so are riders' places (their seat holds them).

### Rejoining: does a player know all about themselves?

`bedrock_diff rejoin` asks the same of what only the player themselves is told: a player joins, a command
runs that does things to them, then they leave and join again, and what they are told on joining is held
against what they knew: sidebar and scores, boss bars, bag, attributes, effects, abilities, game rules,
weather, difficulty, the names commands offer, their own flags, what they ride.

```sh
bedrock_diff rejoin -url http://<ip>:19132 -rcon 127.0.0.1:25575 -password <password> -name Player \
    sh -c 'my_rcon "effect give Player speed 100"; my_rcon "team join red Player"'
```

### Listening: is everything a client could read?

`bedrock_diff listen -url http://<ip>:19132 -for 60s` joins a running Flint server, reads all it
sends as strictly as the scripts do, and prints each way in which something was wrong once, with
the bytes: packets that do not decode or have bytes left over, numbers that are none (NaN) and
texts that are no text. It joins again when it is sent away. `tools/plugin_fuzz` gives it
something to read.

## Reading a difference

```
DIFF move@Watcher/sprint/SetActorData[player:Mover] (never-sent)
     mojang sent 3 | flint never sent
```

is: in the `move` script, as seen by the client named Watcher, during the `sprint` step,
Mojang's server sent three SetActorData packets about the other player and Flint none.
`(value)` is a field with another value, `(missing)`/`(extra)` a field or list entry only one
side has, `(count)` a packet both send but not equally often, `(strict)` a packet that fails
strict decoding, `(encoding)` one that decodes but is encoded unusually, `(check)` a failed
check.

Then decide which it is:

1. **A bug in Flint.** Fix it; the difference goes away.
2. **Fine as it is.** Add a line to [`expected_diffs.txt`](expected_diffs.txt) with the
   reason. Lines are `pattern  # reason`, with `*` for any text; a reason is required.
3. **A gap for later.** Add the line with a reason that starts with `TODO:`. Those lines are
   the list of known Bedrock gaps: `grep TODO expected_diffs.txt`.

A line that no longer matches anything is reported as a note, so the list shrinks as Flint
gets closer to the reference.

To see what Mojang's server sends where you cannot open the report (the CI artifact), put a
pattern in [`show.txt`](show.txt): a run prints every packet of the matching slots from both
servers as `WARNING SHOW` lines in its log. Take the lines out once you have learned it.

## The scripts

`bedrock_diff list` prints them; they live in `scenarios.go`, `scenarios2.go`, `scenarios_sound.go`, `scenarios_bundle.go`, `scenarios_brush.go`, `scenarios_water.go`, `scenarios_cushion.go`, `scenarios_conduit.go`, `scenarios_meddle.go`, `scenarios_tinker.go`, `scenarios_record.go`, `scenarios_trade.go`, `scenarios_itemuse.go`, `scenarios_equip.go`, `scenarios_mace.go`, `scenarios_spear.go`, `scenarios_enchant.go`, `scenarios_blockids.go`, `scenarios_horn.go`, `scenarios_effectends.go`, `scenarios_piston.go`, `scenarios_springs.go`, `scenarios_touch.go`, `scenarios_mount.go`, `scenarios_vehicle.go`, `scenarios_decor.go`, `scenarios_landing.go`, `scenarios_bulkcraft.go` and `scenarios_border.go`.

| Script | What it plays |
| --- | --- |
| `join` | join, receive the world, come to rest on the ground |
| `move` | fall, walk, jump and sprint while a second player watches |
| `break` | dig a grass block with bare hands, pick up the drop, place it back |
| `falldamage` | fall fifteen blocks and take the damage |
| `players` | a second player arrives, sneaks, raises a shield, swings, chats and leaves |
| `inventory` | open the inventory, move a stack, drop an item, close |
| `gamemode` | survival to creative and back |
| `death` | die, see the death screen, respawn |
| `sky` | time and weather changes |
| `give` | 36 kinds of item arrive in the inventory |
| `summon` | 12 kinds of mob appear |
| `sounds` | doors, a trapdoor, a gate, a button, a lever, a chest, placing, tilling, lighting, throwing, a hit, eating, a bucket: what the player and a bystander hear |
| `bundle` | a bundle is filled in the inventory screen (two stacks, too much, exactly what fits), stacks and part of a stack come back out, the rest is thrown out by using it |
| `bundlechest` | a bundle goes into a chest, is filled there, is found with its contents when the chest is opened again, and comes back out |
| `brush` | a brush on suspicious sand, one tap per stroke: the stages the block shows, the block crumbling, plain stone, gravel covering itself up again, what a bystander hears |
| `brushfast` | a brush held down on suspicious sand (a tap every tick): the block takes a stroke every ten ticks (checks only) |
| `conduit` | a conduit placed by hand into water with a ring of prismarine wakes up, gives the player in the rain its power, and with the whole frame hunts a zombie in the rain until the frame breaks |
| `water` | kelp, seagrass, bubble columns and waterlogged blocks keep their water, as chunks and as block changes |
| `cushion` | a cushion is placed, sat on, got off, summoned and broken: its look (colour, box, flags), the seat, the links, its sounds and the break burst, for the player and a bystander |
| `boat` | a boat placed on water, two players in it, rowing, turning, getting off, hits until it breaks: seats, links, paddles, shaking and sounds, for both players |
| `chestboat` | a raft and a chest boat: getting in, the chest from the seat and (sneaking) from beside |
| `minecart` | a minecart on rails, ridden, hit and broken; the chest, hopper and TNT carts |
| `riders` | mobs put in a boat and a minecart by command: where each sits (a measurement; the environment variable `RIDERS` names other mobs) |
| `frame` | an item frame and a glow frame: hung, filled, turned, emptied, broken, one on the floor, one that loses its wall |
| `painting` | a painting hung and taken down |
| `stand` | an armour stand: placed, dressed piece by piece, undressed, hit, broken, turned by command, dropped from eight blocks |
| `lead` | a pig on a lead: tied to the player and to a fence, let go, the fence broken |
| `display` | an item display is shown, turned and given another item: the fox that stands in for it on Bedrock, against a real fox and the `/playanimation` commands on Mojang's server |
| `landing` | a player jumps off things of different heights onto stone, slime, hay, honey and powder snow, in survival and creative, while another watches; then a pig, a chicken and an armour stand are dropped |
| `touch` | the player points at boats, minecarts, a cushion, animals, a trader and armour stands holding different things: the text of the touch screens' interact button (checks only) |
| `meddle` | a measurement: items used on mobs of 40 kinds (feeding, taming, dyeing, milking, shearing, saddling, dressing, spawn eggs, golden dandelions): what is heard and seen of each click, what the mob looks like afterwards and what is left in the hand; `MEDDLE="cow wolf"` picks kinds |
| `tinker` | a measurement: items used on 70 kinds of blocks (campfires, candles, composters, jukeboxes, hives, pots, shelves, buckets, plants, what is placed): what the player and a bystander hear and see, what becomes of the blocks and what is left in the hand; `TINKER="cake bell"` picks blocks |
| `records` | a measurement: a jukebox plays: who is told of the music and from where on (standing there, coming later, joining, far away and back), and when it stops |
| `devices` | a measurement: dispensers and droppers with 60 kinds of items, crafters, and blocks that redstone opens, rings, lights or pushes: what is heard and seen, and what becomes of the blocks; `DEVICE="arrow bell"` picks some |
| `wield` | a measurement: items used in the air (thrown, shot, eaten, drunk, worn, blown): what the player and a bystander hear and see, and what is left in the hand; `WIELD="bow egg"` picks some |
| `events` | a measurement: things that happen by themselves: blocks that fall, lightning, explosions, water and lava, plants that lose their ground, mobs that die or change, shots at blocks; `EVENT='anvil|sand'` picks some. `EVENT=machine` runs what redstone, mobs and items set going: lamps, doors, plates, tripwires, crafters, every instrument of a note block; `EVENT=grow` runs what grows, melts, decays and drips with time; `EVENT=burn` who burns, `EVENT=change` what is washed away, struck, trampled or turns into something else; `EVENT=late` mobs under water and forty odd things |
| `settings` | the settings screen and the list of players in the pause menu: an operator, and a guest who may not, change a game rule, the difficulty, game modes and who is an operator |
| `answers` | a measurement: what a client sends by itself (a name typed on an anvil, its emotes, flying, hidden armour, inventory and multiplayer settings): what is answered and who hears of it |
| `own` | a measurement: the commands only Bedrock has (`/camerashake`, `/fog`, `/hud`, `/music`, `/testfor`, `/replaceitem`, `/camera`, raw texts...), typed by an operator with somebody standing by |
| `nether` | wet sponges, water, ice, beds and anchors in the Nether |
| `homes` | a measurement: respawn points at beds and anchors, used up, blocked and taken away |
| `rise` | a measurement: `/structure load` block by block and layer by layer |
| `modes` | a measurement: a player becomes a spectator, an adventurer, a creative player, and what others see of it |
| `lids` | a measurement: how long after a glance into a chest, a barrel or a shulker box it is heard closing |
| `portals` | a measurement: a nether portal is lit, broken and gone through, the last eye opens an End portal |
| `dragonfight` | a measurement: the End's dragon flies, is hurt, dies; somebody leaves by the portal and reads the poem; four crystals bring it back (4 minutes a server) |
| `farblast` | a measurement: from how far away an explosion, a thunderbolt and a breaking block are told |
| `build`, `buildeast`, `buildwall`, `buildceiling`, `buildwater`, `unbuild` | a measurement: every item of the creative inventory that places something is placed on the ground, looking another way, against a wall, against a ceiling, in water, and (`unbuild`) broken again: the block that comes of it, its block actor, and what is heard; `BUILD="stairs\|door"` picks some, `PART=0/4` does a quarter |
| `digpace` | a measurement: every kind of block is dug at for a moment with a hand and six tools: the pace of the cracks (level event 3600, 65535 divided by the ticks it takes); `BUILD` and `PART` as above. `-` and 0 are blocks that break at once |
| `digways` | a measurement: the same pace with enchantments, effects, under water and in the air |
| `digmove` | a measurement: digging that moves from one log to the next in 14 ways (given up before, after, or without a word): which cracks begin and end for the digger and a bystander. Mojang's server ends the new dig as well when the old block is given up late; Flint goes on with it, as Java does |
| `deeds` | a measurement: 80 scenes of mobs that do something (shoot, warn, pounce, roll, dig): what is seen and heard of it; `DEED=ghast` picks one, `PART=0/4` does a quarter |
| `boosts` | a measurement (half a minute for each server): a player over a geyser and one who swims beside dolphins: what the client is told that moves it |
| `trials` | a measurement (a minute and a half for each server, or `ONLY=vault` / `ONLY=spawner`): a vault that is refused the wrong thing and opened, a trial spawner woken, beaten and woken again by an omen: every effect, sound and block its client is told of |
| `harm` | a measurement (4 minutes for each server): a player burns, freezes, drowns, falls, is poisoned, starves and dies, 23 ways: what it and a bystander are told; `EVENT='fall|lava'` picks some |
| `spins` | a measurement (a minute for each server, or `ONLY=riptide`, `ONLY=totem`, `ONLY=parrot`): a player spins with a Riptide trident, is saved by a totem, carries a parrot on its shoulder: what it, a bystander and a newcomer are told |
| `learn` | a measurement (15 seconds for each server): a newcomer is given one thing after another: which recipes come into the recipe book |
| `bosses` | a measurement (2 minutes for each server): a wither comes, fights and is killed, a dragon comes and is killed, a crystal: bars, sounds, events, flags and data. `DEED=wither` picks some |
| `flights` | a measurement (1 minute for each server): everything that is thrown or shot, at a wall and over a field: where it comes from, how it turns, each move, where it ends (`WIELD="bow egg"` picks some) |
| `fireworks` | a measurement (1 minute for each server): rockets with and without stars set off on the ground, shot by a crossbow and by dispensers, and behind a player who glides: what they carry, which way they face, how they are moved, sound and burst |
| `peace` | a measurement: 19 scenes of mobs that nobody fights: eating, resting, dancing, digging, taking work, a day and a night among animals; `DEED` and `PART` as above |
| `bedtime` | a measurement: four villagers and two babies go to bed at night, somebody comes while they sleep, everybody goes away and comes back, and they get up: where a client has them, which way they are turned, their size and flags (three and a half minutes on Mojang's server, whose villagers sleep from 14000 to 2000) |
| `postures` | a measurement: a player sneaks, sprints, crawls, swims and glides: the flags and the size a bystander is told, on the way and at the end, and how high above the feet the place is |
| `shatter` | a measurement: beds, doors, tall plants, pots and turtle eggs broken in survival and creative mode, whichever half is hit: what the one who breaks them and a bystander see and hear |
| `siesta` | a measurement: a player lies down, somebody comes meanwhile, and the player gets up: what the sleeper, a bystander and the newcomer are told of it |
| `sleepers` | a measurement (half a minute): three players go to bed, get up, die, travel and leave: what each is told of how many sleep (level event 9801) |
| `arrive` | a measurement: somebody comes to 60 kinds of blocks with data of their own that stood there before: the block actor the chunk brings along for each; `ARRIVE="bell\|chest"` picks some |
| `offhand` | with `EXPERIMENTS=offhand_parity`: any item goes into the off hand, the hands swap, and it is placed, eaten, used on a log and fed to a cow from there |
| `bothhands` | with `EXPERIMENTS=offhand_parity`: one press that clicks with both hands: a block that answers the main hand leaves the torch in the other |
| `itemuse` | axes, honeycomb, shears, hoes, bottles and buckets used on blocks and cauldrons, and a sponge: the block, the item left in hand, sounds and level events |
| `equip` | armour, an elytra and a turtle helmet put on by using them from the hand: what is worn, what comes back, what both players hear |
| `mace` | a measurement (only with `-only mace`): the mace swung from different heights, the shockwave, Density, Breach and Wind Burst |
| `spear` | a measurement: the spear's jab, its charge and Lunge |
| `enchants` | a measurement: Frost Walker, Soul Speed, brittle ice, Thorns |
| `golemstatue` | a copper golem statue posed, waxed, scraped and woken, and a copper golem built from a pumpkin on copper |
| `cubebucket` | sulfur cubes caught with an empty bucket and let out again, empty and with a block inside |
| `hornlodestone` | the eight goat horns and their cooldown, a compass bound to a lodestone that then breaks |
| `rest` | an axe on a raised shield, a pearl, a wind charge, a horn: how long they rest |
| `pistons` | a measurement: a piston and a sticky piston move two blocks, packet by packet |
| `springs` | a measurement of four minutes: sulfur springs of all kinds, coral on dry land, sniffer eggs |
| `effectends` | a measurement: cows that die infested, oozing, weaving and wind charged |
| `effects` | a measurement (4 minutes for each server): 36 effects begin, grow stronger, are taken away and run out, then several at once, fire that does no harm and a cow: what the player, a bystander and a newcomer are told; `EFFECT=poison` picks some, `EFFECT=several` the second part (a minute) |
| `fishing` | a measurement (2 minutes for each server): a rod is cast into a pool until something bites and is reeled in, three times, then on land, put away with the line out, and at a cow |
| `drift` | a measurement (1 minute): items, orbs, sand and TNT fall, drift in a stream and come to a player: where each is told to be, how often, and the longest silence while it moves |
| `keep` | a device that keeps the land it was sent (the client blob cache) has the same land as one that does not, also where blocks change while it loads, and is sent little when it comes back |
| `spill` | a measurement (1 minute): 200 blocks of sand, 100 orbs, 216 stacks and 40 lit TNT fall: packets and bytes that telling one player of it takes |
| `xp` | a measurement (1 minute): levels given and taken, orbs of every source on their way to a player: bar, sounds and orbs, for the player and a bystander |
| `signs` | a measurement (3 minutes): signs of all four kinds put up, written on, dyed, made to glow, waxed, by one and by two players: the editor, the sign's data, sounds (`SIGN=hanging` picks one) |
| `books` | a measurement (1 minute): a book and quill written page by page, signed, read, put on a lectern and turned by two players |
| `maps` | a measurement (1 minute): an empty map is opened, turned with, sneaked with, asked for, carried off its edge, far away and back: every map packet its holder and a bystander get |
| `mapcolours` | a measurement (1 minute): the colour of 140 blocks and of water 1 to 12 deep on a map. `ONLY="poppy lily_pad=waterlily"` asks for others (Java's name, and Bedrock's where it differs), `FLAT_BIOME=6` has Mojang's server make another biome (Bedrock's number); the biomes' colours in `src/game/map/tints.rs` were read this way |
| `borders` | a measurement (1 minute, `NATURAL=1` for natural land): how the biomes lie in the chunks of twelve places, sub-chunk by sub-chunk: which have some of their own, and how far above the blocks those end |
| `blockids` | not a comparison: prints the runtime ids Mojang's server sends for the blocks listed in the file `BEDROCK_DIFF_BLOCKS` (for `tools/bedrock_states.py`) |
| `trade` | a farmer's trading screen opens (its name, the tier experience, the shape of an offer, who the villager trades with), the first offer is paid for and bought, the screen closes |
| `special` | crafts without a recipe of their own: two worn swords mended, a firework star of two dyes, a rocket, a decorated pot, a banner on a shield, each shown to the other player |
| `bulkcraft` | one recipe made many times over in one request, from the grid and from the recipe book: ingots to nuggets, planks of mixed woods, more than was put in; Mojang's server makes at most one stack out of the grid (Flint more), from the book any number |
| `dive` | a player falls into a pool from five heights and comes out again: the splash and the sounds of going under and coming up, for itself and another player |
| `typed` | 50 commands typed into the chat, without and with operator rights: refusals, items, levels, effects, blocks, time, weather, titles, sounds, a spawn point, scores in the sidebar, the player list and under names, game modes, a teleport, damage and `/kill` |

A script is a function that gets an `Env`: `Join` a client, `Console` a command on the
server (give both servers' spelling when they differ), `Phase` to name the step that
follows, `Check` and `Measure` for results. Each script works at its own spot in the world
so scripts do not disturb each other, and declares the mobs it summons so that stray ones
are left out of the comparison. A script about one subject can name the packet types that
matter (`Packets`), and only those are compared field by field. Prove a new script on Mojang's server first
(`run -bds bds -only name`).

### Combat measurements

Four more scripts measure fights between two players. They run only when named with
`-only`, print one line per hit (damage, the push the victim got, sounds) with Mojang's
line beside it (`!=` marks lines that differ), and their packets are only decoded strictly,
not compared field by field. [docs/combat.md](../../docs/combat.md) has what they found.

| Script | What it plays |
|---|---|
| `pvp` | Every sword and tool tier, Sharpness, Knockback, sprint and falling hits, victims jumping and walking, reach from 2.5 to 8 blocks, armour, shields, axes on shields |
| `pvp2` | Sprint and Knockback pushes in every combination, victims in the air, critical hits at each point of a jump, reach in 0.2 block steps, shields raised 0 to 10 ticks before the hit |
| `pvp3` | The damage of 49 items, knockback resistance, a stronger hit inside the hurt time, hits on a cow and a zombie |
| `pvpj` | Flint alone, with its default Java combat rules: six fights that must give vanilla Java's numbers for Bedrock clients too (`tools/combat_bot.py` plays the same six with Java clients) |
| `look` | Flint alone, with `BEDROCK_DIFF_FLINT_CONFIG=$'[looks]\nstyle = "java"'`: the resource pack with Java's look, the attack indicator on touch and with a crosshair, the sweep and damage hearts. Other runs switch the look off, since Mojang's server has nothing to compare it with |
| `border` | Flint alone: Bedrock has no world border, so this checks what stands in for it (the unseen wall, its particles, the red fog, being put back), with a client that moves by its own physics |

`pvp`, `pvp2` and `pvp3` compare Flint with Mojang's server, so Flint has to fight by
Bedrock's rules for them. `BEDROCK_DIFF_FLINT_CONFIG` holds extra `flint.toml` text for a run:

```sh
BEDROCK_DIFF_FLINT_CONFIG=$'[combat]\nrules = "bedrock"' \
  ./bedrock_diff run -flint ../../target/release/flint -bds bds -only pvp,pvp2,pvp3
./bedrock_diff run -flint ../../target/release/flint -only pvpj,border
```

### Other probes

`mobwatch` also runs only with `-only`: it plays the steps in the `MOBWATCH` environment
variable (console commands and a few words, listed in `scenarios_mobwatch.go`) and prints
everything a client is told about the mobs meanwhile, on both servers. It is for finding out
what Mojang's server sends for a mob before writing it, and for comparing afterwards:
`MOBWATCH="summon frostbite X Y Z+8;wait 200" ./bedrock_diff run -bds bds -only mobwatch`.
The word `motions` sums up how each kind of mob was moved (which fields its moves named) and which
speeds were told, `paces` how far away it was, how many ticks lay between two moves and how many
the client was to take for one.

`trader` also runs only with `-only`: a wandering trader at night next to a zombie that
cannot move (Mojang's trader drinks only while it flees something; Flint's follows Java and
drinks at dusk anyway), its trading screen, then milk at dawn. Mojang's server sends no
drinking sounds (its client plays them; Flint's mobs are silent on Bedrock, so Flint sends
them), an actor event when the drink ends (drink potion 29, drink milk 78), and only the
first tier in `TierExpRequirements`.

`golem` (also `-only`): an iron golem hurt past its first crack ("irongolem.crack"), mended
with an iron ingot ("irongolem.repair"), then fighting a zombie (actor event 4 and "throw"
for each swing; Mojang's server also plays the generic "attack" on every mob's hit, which
Flint sends for no mob yet). Flint's console takes Java's command syntax, so the probes
send Java's `effect give` and `damage ... limit=1` there.

`snowgolem` (also `-only`): a snow golem built by a player placing a carved pumpkin on two
snow blocks, then throwing snowballs at a zombie and sheared. Mojang's server shows the
cleared blocks with level event 2021 (break particles without sound; Flint sends 2001, as
Java's 2001 does), stands the golem at the bottom block's y (Java adds 0.05), plays "shoot"
and "shear" by the golem, no idle sound, and the snowball's "disappeared"/"reappeared"
sounds and level event 2009 where a snowball lands. A sheared golem has the Sheared flag.

`illager` (also `-only`): a pillager, a vindicator and a ravager in turn attacking a survival
player with Resistance V. Mojang's server shows a pillager drawing its crossbow as UsingItem
with ChargeAmount rising 127/25 a tick, then loaded as Charged and FacingTargetToRangeAttack
at 127; its shot is the pillager's own "shoot" and the crossbow loading sounds have no
entity type. Each mob's Target is its target; a vindicator with one is Angry and its blows
are actor event 4 (twice), a ravager's bite is DelayedAttack, "attack.strong", then event 4.
Flint does all of that. Still Mojang's alone: "mob.warning" when a mob picks a target,
"spawn" on /summon, and the generic "attack" after every hit.

`evoker` (also `-only`): an evoker, then a lone vex, near a survival player with Resistance
V. Mojang's evoker shows Casting while a spell runs and the spell's colour as
DataSpellCastingColor (ARGB with full alpha: fangs -10072743, vexes -5000244). Fangs come
with DataLifetimeTicks 22, which falls by two a tick from the bite (actor event 4) to -1;
each bite plays "throw" from 0.4 above the fang and "fang", with the fangs' entity type.
Vexes and fangs have no HasGravity or HasCollision flags; a charging vex is Charging, its
Target is its target and its hit is actor event 4. Mojang's evoker opens with fangs and
places them one at a time (its Bedrock AI); Flint follows Java (vexes first, all fangs at
once with their warm-ups), so the lists differ in order.

`zombiedoor` (also `-only`): zombies that have seen the player find an oak door shut in a
corridor on hard. Mojang's zombies crack it like a player does (level event 3600 with data
65535/240, then 3601 when they stop) with event 1010 for each bang, all at the lower half;
Flint cracks the upper half, as Java does. Only some of Mojang's zombies break doors, so its
two dozen may fail to get through in a minute; Flint's three always do.

`raid` (also `-only`): Bad Omen near three villagers with beds and a bell, then each wave
killed until the raid is won (about four minutes). Mojang's server titles the red bar
"raid.name", "%raid.name - %raid.progress N" with two raiders or fewer left and
"%raid.name - %raid.victory", which clients translate, and it has no notches; the horn is the
level sound "raid.horn" where the wave comes from; Bad Omen and Raid Omen announce
themselves with "apply_effect.*" by the player; villagers celebrate with rockets only, whose
blasts the client plays (actor event 25, no sound). Flint does all of that; its villagers
ring the bell more often (Java's odds).

`hurtcause` (also `-only`, both servers): `/damage` with every cause Bedrock and Java share;
the number in the hurt event must be the same.

### Hands: another program moves the player

`bedrock_diff hands -url http://IP:PORT [-name Clicker]` joins and then does what each line of its input says
(JSON, see `order` in hands.go): look somewhere, click a block, use an item in the air, break a block, tell what
is in the bag. It answers a line with `done` once the server has heard it, a few milliseconds later.
`tools/parity/use_fuzz.py` uses it with `BEDROCK=path/to/bedrock_diff,http://IP:PORT`.

## What the client does like the real game

Learned from Mojang's server, which is strict about them:

- It answers the resource pack steps, asks for chunks by radius and requests sub chunks in
  batches when the server sends empty columns.
- Mojang's server gives the real spawn position in `Respawn`, not in StartGame, and ignores
  a player's movement until the client has sent `ServerBoundLoadingScreen` start and end.
- It sends PlayerAuthInput every 50 ms with the input flags the game sets (vertical
  collision on the ground, start/stop sprinting and sneaking, handled teleport), block
  actions for digging (start, a crack every tick for the time the block takes, predict
  destroy, then the item interaction), and item stack requests for inventory moves.
- Positions travel as 32-bit floats, so collisions use a small tolerance.

It is still not the real game: it draws nothing, so textures, models, sounds actually
heard and anything the game decides from its own data files are not covered. A difference
it reports says "Flint is not doing what Mojang's server does here", which is where to look.

## Regenerating names

`names.go` (entity data keys and flags by name) is generated from gophertunnel's constants
with `python3 gen_names.py <gophertunnel>/minecraft/protocol` after a protocol update.
