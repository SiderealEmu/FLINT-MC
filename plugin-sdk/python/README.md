# Flint plugins in Python

A plugin written in Python is a `.wasm` file like any other: it runs on every system Flint runs
on, for Java and Bedrock players, and nobody installs anything but that file. Python itself (3.15,
with nearly all of its standard library) is inside it, which makes it about 25 MB.

Everything in the [plugin guide](../README.md) goes for these plugins too: what there is to
know about items, blocks, events, menus and so on is written there once, with examples in Rust.
This page says how the same things look in Python.

## A first plugin

You need [Python](https://www.python.org) 3.11 or newer and the server's program, which makes a folder to
write a plugin in:

```sh
flint --new-plugin my-plugin python
cd my-plugin
python3 -m venv .venv
. .venv/bin/activate            # Windows: .venv\Scripts\activate
pip install ./flint-plugin
flint-plugin build
```

The folder has a copy of this SDK in `flint-plugin`. `flint --new-plugin my-plugin` with a newer Flint renews it, for what
the new version can do, and touches nothing else (then `pip install ./flint-plugin` again). A plugin that is built goes on
running on newer servers without that.

That makes `my-plugin.wasm`. Put it into the server's `plugins/` folder and type
`/plugins reload changed`. While you work on it, let every change go straight there:

```sh
flint-plugin build --watch --out /path/to/server/plugins/my-plugin.wasm
```

(`/plugins reload changed` puts the new file to use, and leaves the server's other plugins alone.)

`flint --test-plugin` in the plugin's folder plays its tests, without a game: files in `tests` that
say in plain words what players do and see
([Testing a plugin](../README.md#testing-a-plugin)).

This is what `plugin.py` can look like:

```python
from flint_plugin import ConfirmForm, CustomItem, ItemTraits, Player, command, content, file, on, server, sleep, storage

content(items=[CustomItem("ruby", "Ruby", file("ruby.png"), traits=ItemTraits(rarity="rare"))])
visits = storage.table("visits", 0)  # What is in a table is still there after a restart.


@command
async def ruby(player: Player):
    """A ruby for whoever dares"""
    if not await player.ask(ConfirmForm("Do you dare?")):
        return "No ruby, then."
    await sleep(40)
    player.give_item("my-plugin:ruby")


@on.join
def welcome(player):
    visits[player] += 1
    player.send_message(f"§eWelcome, {player.name}! Visit number {visits[player]}.")


@on.block_break
def keep_gold(player, pos, block):
    return block != "minecraft:gold_block"
```

The plugin's id, version, description and authors come from `[project]` in `pyproject.toml`. What players see it called,
and `needs`, `clashes`, `offers` and `asked` (see [Plugins that go together](../README.md#plugins-that-go-together)) are said
with `about(name="Rubies", needs=["bank"])`, and so is `updates`, where [newer versions](../README.md#newer-versions-of-your-plugin)
are. It starts with `plugin.py` or `main.py`, or with the module that
`[tool.flint] main = "..."` names, and may have as many other files and packages as you like. `impact = 4` there says
[how heavy it is](../README.md#how-heavy-your-plugin-is). A single file can be built too: `flint-plugin build ruby.py`.

[`examples/quiz`](examples/quiz/plugin.py) is a whole plugin: questions in the chat, a trophy, a form to write
questions on and a database with the scores.

## How things are named and written

Names are those of [`flint.wit`](../wit/flint.wit) and of the guide, the way Python writes them.

| In the guide | In Python |
| --- | --- |
| `server::send_message(..)` | `server.send_message(...)` |
| `Item { name, max_stack, .. }`, `CustomItem::new(..).max_stack(16)` | `CustomItem("ruby", "Ruby", picture, max_stack=16)`. What you leave out is what the Rust SDK starts from. |
| `Direction::North`, `Rarity::Epic` | `Direction.NORTH`, or just `"north"`; `"main-hand"` and `"main_hand"` are the same |
| `ItemBehaviour::Food(FoodSpec::new(2, 0.4))` | `ItemBehaviour.Food(FoodSpec(2, 0.4))`, or just `FoodSpec(2, 0.4)` where nothing else can be meant |
| `match event { TcpEvent::Data(bytes) => .. }` | `match event: case TcpEvent.Data(data): ...`, or `isinstance(event, TcpEvent.Data)` and `event.value` |
| `Option<String>`: `None` | `None`, or left out |
| `Vec<u8>`, `include_bytes!("ruby.png")` | `bytes`, `file("ruby.png")`, a text, or a dict or list, which becomes JSON |
| a list of pairs, `&[("a", 1)]` | a dict, `{"a": 1}`, or a list of pairs |
| `Result<T, Error>` | the `T`; what cannot be done raises a `ServerError` that says why, with a [`kind`](../guide/events.md#when-a-call-fails): `error.kind == "not-loaded"`. For somebody who has left, calls that answer nothing else answer `False` and raise nothing |

- Where a player or an entity is asked for, give the object or its `id`.
- What is spawned is given back as an `EntityId`, a number, and so is the `killer` or the `attacker` of an event. Those can be asked what a
  mob or a player is asked: `boss = server.spawn_entity("zombie", at)`, `boss.add_effect("strength", "5m")`, `killer.give_item("diamond")`.
  What they are like is asked for each time, `boss.health`, `killer.name`, `boss.location`, and is `None` once they are gone.
- A player is one object as long as your plugin runs, and a mob as long as you keep it: `player == last`, `player in playing` and
  `wins[player]` say what you expect, also of a player who left and came back, and `killer == player` compares the id with them. What
  you write on them, `player.streak = 3`, is there the next time, until the server stops (`storage` keeps things for longer).
- What they are like is so now: whom you keep for later, or have when an `await` is over, is asked for again as soon as you look at
  `player.health`. `copy(player)` does so as well: note what you want to compare with, `before = player.location`. Who is gone stays as they were last.
- What the server does with a player or an entity, they can be asked themselves: `player.send_message("Hi")` is
  `server.send_message(player, "Hi")`, and `mob.set_health(5)` is `server.set_health(mob, 5)`. Whom it is about need not be
  said again: `mob.remove()` is `server.remove_entity(mob)`, `player.run_command("spawn")` is
  `server.run_command_as(player, "spawn")`. `player.play_sound("block.bell.use")` and
  `player.spawn_particle("heart", count=5)` are for them alone, where they stand or at a place that comes second; those of a mob for everybody near. What stands
  without brackets, such as `player.health`, is what they are like.
- Where an item stack is asked for, `"minecraft:diamond"` is one diamond.
- Where a place is asked for, any place will do: `server.block(player.location)`, `server.block((1, 64, 3))` or
  `(1, 64, 3, "nether")`, and whoever is there: `server.spawn_entity("minecraft:pig", player)`. Without a dimension it is the overworld, and in the classes the dimension comes last:
  `BlockPos(1, 64, 3, "nether")`. The id of a dimension will do too, `(1, 64, 3, "mypack:moon")`, and
  `dimension_id(player.location.dimension)` is the one to write down or to compare.
- Places can be asked themselves: `player.location.distance(spawn)` is how many blocks it is to there (`math.inf` in another dimension),
  `pos.offset(0, 1, 0)` and `pos.next("up")` the block above, `location.block()` the block it is in, `pos.center()` its middle,
  `location.direction()` the way somebody looks, and `location.facing(place)` the same place, turned to look there.
- Write the names of calls out, as in `server.add_ban(...)`: the plugin's file then asks for these calls only, and
  [the owner sees](../README.md#what-a-plugin-may-do) that it cannot do more. With `getattr(server, name)` it asks
  for all.
- Where ticks are asked for, a time will do: `Effect("speed", duration="10s")`, or `"infinite"` for an effect.
- One thing alone will do for a list of one, and just its name for what needs no more than that: `lore="Very old"`,
  `needs="bank"`, `enchantments=["power", "flame"]`.
- What a plugin adds can stand under its name: `content(items={"ruby": {"texture": file("ruby.png")}})`. A `name` in it is
  what players see then, as it is beside an `id`: `{"id": "ruby", "name": "Big Ruby", "texture": file("ruby.png")}`. The
  plugin calls it by that name wherever it asks for something, `player.give_item("ruby", 3)`, and is told its whole id:
  `item.id == "gems:ruby"`.
- In a dict, what an item does, what a recipe takes and what lies in the land can stand beside the name:
  `{"name": "bun", "shapeless": ["wheat", "egg"], "output": "bun"}`. So can the traits of an item (`"lore": "Still warm"`,
  `"rarity": "rare"`), and a recipe can look as in the game's files (`"pattern"`, `"key"`, `"ingredients"`, `"type": "smelting"`, `"result"`).
- How likely an effect of a food is, or how often a sapling's tree is taken, can stand in it:
  `effects=[{"id": "speed", "duration": "10s", "chance": 0.5}]`. Left out, it is 1.
- What has a name or a number and one thing more can be a dict: `enchantments={"sharpness": 5}`,
  `open_menu(player, title="Shop", rows=1, items={0: "diamond", 8: "bread"})`,
  `server.set_inventory(player, {0: "iron_sword", 39: "iron_helmet"})`.
- A button of a form can have its picture beside it: `buttons=["Bread", {"text": "Sword", "picture": "iron_sword"}]`,
  and with `player.ask` what it does: `{"text": "Home", "on_click": go_home}` calls `go_home(player)`.
- With no more than a title a question and a menu are shorter still: `await player.ask("Sure?")`,
  `await player.ask("Where to?", ["Home", "Spawn"])`, `player.open_menu("Shop", ["bread", "apple"], sell)`.
- Words can be as the game's `/tellraw` has them, wherever players read them: `player.send_message({"text": "Hi ", "color": "gold", "extra": ["there"]})`,
  the name of an item, a title, what a command answers. In a message a click can do something, too:
  `{"text": "[yes]", "color": "green", "click": "/yes", "hover": "Off we go"}`, or with the game's own `click_event`. A list of plain texts is so many lines.
- A colour is a name of the chat's or a dye's, `"#ff8800"` or `0xFF8800`: `player.fade_screen("black", 10, 20, 10)`,
  `{"id": "leather_boots", "color": "red"}`.
  In a text `§#ff8800` stands before what has it, and `gradient("Welcome", "#ff0000", "#ffff00")` goes from one to the other.
- `player.target_block(20)` and `player.target_entity(20)` are what they look at, or `None`.
- What a block drops, or a chest holds, can be just named: `drops="ruby"`,
  `drops=["ruby", BlockDrop("stick", chance=0.5)]`.
- What is as usual can be left out at the end of a call: `server.send_title(player, "Go!")`,
  `server.play_sound("minecraft:block.bell.use", player)`. `server.pyi` says what it is then.
- A record can also be written as a dict: `{"id": "minecraft:bread", "count": 3}`, and where it comes last, by its parts:
  `player.show_toast(title="Hi", icon="bread")`, `player.add_effect("speed", "10s", 1)`, `player.give_item("bread", 3)`,
  `player.give_item(stack, name="Mine")`.
- A name the API does not have, or a value it cannot take, is an error in the log that says what is wrong, what the
  call takes and in which line of your file. Nothing else stops because of it. `flint-plugin build` names calls of
  `server` that there are not beforehand, names that nobody made, and calls without their brackets
  (`for player in server.online_players`).

## Events

`@on.join` before a function has it called whenever a player joins; `on.` with the names of the guide, without their
`on_`. Several functions can hear of the same event. What one returns decides:

- nothing (or `True`): it happens, as if the plugin were not there;
- `False`: it does not, where the event can be cancelled;
- for those that take more, what they take: `return ChatOutcome.Rewrite(message.upper())`, `return LoginOutcome.Deny("Closed today")`.
  The value alone will do where it can mean only that: `return amount / 2` for `on.damage`, `return message.strip()` for `on.chat`.
  A text for `on.chat` that names the player is the whole line: `return f"[VIP] {player}: {message}"`.

`@on.enable` is for what is to happen when the server starts (or the plugin is loaded again), `@on.disable` for when it
stops. If `on.enable` raises something, the plugin does not run. If another function does, the error is logged and the
event goes on.

A function takes what it needs of what the event tells, by the names in the guide: `def x(player, attacker)` is enough for
`on.damage`. With names of its own it gets the first ones.

It can hear of one item, block or mob only (or of several, in a list), the game's or your own:

```python
@on.interact(item="wand")
def cast(player):
    server.play_sound("minecraft:entity.blaze.shoot", player)

@on.block_break(block="wheat[age=7]")
def ripe(player, pos): ...

@on.entity_death(mob="king")
def fallen(entity, killer): ...
```

What a player does is about the item in their hand: `@on.block_break(item="drill")`, `@on.blow(item="wand")`.

An event cannot wait. An `async` function may do whatever it likes for as long as it likes, but what it returns after an
`await` that had to wait comes too late (the log says so): decide before the first one.

What stands for one of several words can be compared as a text: `player.game_mode == "survival"`,
`player.location.dimension == "minecraft:the_nether"`. A block is its whole id with its state (`minecraft:stone`,
`minecraft:oak_log[axis=y]`), and so are the ids of items and mobs without one. `flint-plugin build` says so where a plugin
compares with what never is (`block == "stone"`) or reads what is nowhere (`player.hp`).

## Commands

A command is a function. Its name is the command's, the first line of its text is the description, and its parameters are
what comes after the command:

```python
@command(op_level=2, aliases=["prize"])
def reward(call, who: Player, count: Annotated[int, range(1, 65)] = 1, *, reason: str = "for being there"):
    """Gives somebody diamonds"""
    server.give_item(who, ItemStack("minecraft:diamond", count))
    server.broadcast(f"§b{who.name} gets {count} diamonds {reason}")
```

`/reward Steve 3 for the bridge` calls it. The game reads every parameter as what it is said to be, both editions show
and complete it, and a line that does not fit never gets to the function:

| Parameter | Typed |
| --- | --- |
| `int`, `Annotated[int, range(1, 65)]`, `float`, `bool` | a number, `true` or `false` |
| `Duration` | a length of time: `30s`, `10m`, `1h30m`, `7d`. The function gets it in ticks: `time.time() + long / 20` is when it is over |
| `Player`, `list[Player]` | somebody who is here; `@a`, `@a[distance=..5]` |
| `Entity`, `list[Entity]` | `@n[type=cow]`, `@e[type=cow]` |
| `Location`, `BlockPos` | `10 64 -3.5`, `~ ~1 ~` |
| `ItemStack`, `Dimension` | `diamond`, `gems:ruby`; `the_nether` |
| `Literal["on", "off"]` | one of these words |
| `Annotated[str, "homes"]` | a word, completed from the list that `server.set_command_names("homes", [...])` keeps |
| `str` | a word, or `"several words"`; at the end the rest of the line |
| `*words: str` | any number of words |
| `*, reason: str` | the rest of the line, given by its name |

A parameter with a default may be left out. `raise Refuse("Not now")` tells them why not, in red, and the command has failed;
a function that returns `False` shows how it is used, and a text it returns is the answer (a list of texts: its lines). A command with several ways to write it says them itself, and what was
not typed is `None` or the default:

```python
@command(forms=[["give", {"to": "players"}, {"count": {"whole": (1, 64)}}], "list"])
def gems(call, give=None, to=(), count=1, list=None): ...
```

A command whose words do different things is a function for each. They are commands of their own, with all that one can
have, and `/arena` alone shows how it is used unless there is a function for that, too:

```python
arenas: dict[str, Location] = {}

@command("arena go")
def go(player: Player, name: str = "main"):
    player.teleport(arenas[name])

@command("arena set", op_level=2)
def set_arena(player: Player, name: str):
    arenas[name] = player.location
```

What comes first is the call, unless it is said to be something typed (`def restart(seconds: int = 10)`). `call.reply(...)` answers whoever ran it, also after an `await`; `call.player` is the player,
or `None` for the console and command blocks; `call.args` has the words as they were typed. A function that takes a
`player` first (`def go(player)`, or anything that is said to be a `Player`) is given the player who runs it, and the console is told that only players can. Other completions for a `str` (Java only):

```python
@command
def home(call, name: str = "home"): ...

@home.complete
def homes(call):
    return [row["name"] for row in db.all("SELECT name FROM homes WHERE owner = ?", call.player.uuid)]
```

Such a function may take the `call`, the `player` or what is `typed` so far, and `@home.complete("name")` is for one of several parameters.

`@command(cooldown="1d")` is how long each player waits until they can use it again: they are told how long that still is. It outlasts a
restart, and does not begin when the function returns `False`, does `raise Refuse("No room")` or fails.
The other options are `description`, `usage` and `permission` (with `default="op"` for who has it from the start); `@command("name")` where the function is called something else.

## People and floating texts

A shopkeeper and a sign in the air need no more than to be said. They are there as long as the plugin runs:

```python
from flint_plugin import hologram, npc

best = ["Steve 12", "Alex 9"]

@npc(at=(10, 64, 3), name="§6Otto", skin="Notch", watches=8, holds="diamond_sword")
def keeper(player, npc):  # somebody clicked them
    npc.swing_arm()
    player.send_message("Welcome!")

hologram(at=(0, 66, 0), text=["§6Welcome", "to my server"])

@hologram(at=(5, 66, 0), every="10s")  # asked again and again
def best_players():
    return ["§eBest players", *best]
```

- Whole numbers for `x` and `z` are the middle of that block. `Location(10.5, 64, 3.5, 90)` says as well where a person looks, and
  `(10, 64, 3, "nether")` is in the Nether.
- A person can have all that [`Npc`](../guide/mobs.md#people-who-are-no-players) has, `equipment={"head": "golden_helmet"}`, and functions
  for `on_hit=` and `on_spawn=`. A text can have all that is said of a `text_display`: `scale=2`, `see_through=True`, `background=0`.
- The world does not keep them. If somebody does away with one, or its chunk goes and comes back, the plugin puts it there
  again within a few seconds. So none stands there twice, and none is left behind when the plugin is gone.
- For those whose places are found out only while the plugin runs, there are `server.spawn_npc` and
  `server.spawn_entity("text_display", at, text="Hi", billboard="center")`.

## Waiting

`async` and `await` work, and the game goes on meanwhile:

| | |
| --- | --- |
| `await sleep(20)`, `await sleep("10m")` | goes on a second later (20 ticks), or ten minutes |
| `await ask(player, form)`, `await player.ask(title="Where to?", buttons=["Home", "Spawn"])` | asks with a [form](../guide/screens.md#menus-and-the-screen): the number of the button, `True` or `False`, or a list with what each field holds (`{"title": "Report", "fields": [{"type": "text", "label": "Who?"}, {"type": "dropdown", "label": "Why?", "options": ["Cheating", "Spam"]}]}`; `toggle`, `slider` and `label` are the others); `None` when they closed it or left |
| `await shop.click()`, `async for click in shop:` | the next click in an [item menu](../guide/screens.md#menus-and-the-screen), which `shop = open_menu(player, menu)` shows: its `slot` and `click`; `None` when it is closed. `shop.set_item(4, "bread")` puts something else there, `shop.set_item(4, stack, lore="Sold", on_click=buy)` with more that is said of it, `shop.set_title("Page 2")` and `shop.close()` do what they say. One item's: `items={4: {"id": "bread", "on_click": sell}}`. `on_click=sell` beside the menu's `title` hears all others, with `def sell(player, slot, item)`, and `on_close` the end |
| `await fetch(url, method="POST", headers={...}, body={...})` | a [web request](../guide/data.md#web-requests) to the hosts the owner allows: `.ok`, `.status`, `.headers`, `.text`, `.json()`, `.body` |
| `await websocket(url)`, `await tcp.connect(host, port)` | [lines that stay open](#lines-that-stay-open) |
| `await when_loaded(start, end)` | brings the land from one corner to the other where nobody is near, so that something can be built there, also as the plugin starts. It [stays loaded](../guide/land.md#chunks-that-stay-loaded) until the plugin stops |
| `await find_place(near, "biome", "minecraft:desert")` | the nearest [biome, structure or point of interest](../guide/players.md#records-borders-and-finding-places) |
| `await count(x, z)` | has a `@job` [done on another core](#work-on-other-cores) |

After a wait the world has moved on: a player may have left. `server.get_player(player.id)` says how they are now, or `None`.
It finds them by their `uuid` and by their name as well.

`after(20, f)` runs something later, `every("10m", f)` again and again, and `.cancel()` on what they return ends it.
A time can be named as well: `@every(minutes=10)`, `await sleep(seconds=2)`.
`@after(20)` or `@every(20)` before a function does the same, from the start of the plugin on where it stands by itself.

This is Python's own `asyncio`, turned by the server's ticks: `asyncio.create_task`, `gather`, `timeout`, `Queue`, `Event` and
the like all work (`asyncio.sleep` counts seconds). What does not is whatever wants the network or a thread of its own;
use `fetch` and `tcp` for the one and jobs for the other.

## Lines that stay open

[Web sockets](../guide/data.md#web-sockets) and [TCP lines](../guide/data.md#tcp-lines) are read with `await`, or with `async for` until they end:

```python
async def listen():
    chat = await websocket("wss://chat.example.org/room", headers={"Authorization": "Bearer ..."})
    chat.send("hello")
    async for message in chat:                     # a str, or bytes
        server.broadcast(message)
    print("the line is closed:", chat.closed)


async def guest(line):
    line.send("who is there?\n")
    async for words in line:                       # line by line
        line.send(f"you said {words}\n")


@on.enable
def open_up():
    tcp.listen(9000, guest)
    asyncio.create_task(listen())
```

`await line.read(4)` is the next four bytes, `await line.read()` whatever has come and `await line.read_line()` the next line
of text; they are `None` when the line is over, and `line.closed` says why. The server's owner has to allow each host and each port. A line is hung up on
when more than 4 MiB came that the plugin did not read.

## Work on other cores

A plugin runs between two ticks, and the game waits for it. What takes longer than a moment (drawing a map, searching the
land, counting) is a `@job`, which is done [on another core](../guide/events.md#work-on-other-cores):

```python
@job
def count(block, x, z):
    chunk = server.read_chunk((x, z))              # what a job can ask is in the guide
    progress("read it")                            # if you like
    return chunk.blocks.count(chunk.palette.index(block)) if chunk and block in chunk.palette else 0


@command
async def wheat(call):
    ripe = await count("minecraft:wheat[age=7]", 3, -2).heard(call.reply)
    call.reply(f"{ripe} are ripe")
```

- A job gets and gives back whatever `pickle` can keep: numbers, texts, lists, dicts, the server's own shapes, and
  classes of your own.
- It runs in a fresh copy of the plugin, as it was built: `on.enable` was not called there, and nothing the plugin has put
  into its variables since is there. Give it what it has to know.
- Nothing comes later in a job: no ticks, forms or web requests. It is over when the function returns.
- If it fails or takes too long, `await` raises a `JobError`. `work = count(...)`, then `work.stop()`, ends one; whoever
  waits for it gets `None`. `count.run(...)` does the work here and now.

## Land of your own

`server.create_world(NewWorld("hills", WorldGround.Own(OwnLand("gentle", ["meadow", "cherry_grove"], features=True))))` makes
a world whose [chunks the plugin makes itself](../guide/land.md#land-you-make-yourself), with the `@land` function of that name.
(`caves=True` in `OwnLand` has the game dig its caves through it, and `structures=True` in `NewWorld` build its villages.)

```python
@land
def gentle(chunk):
    hills = Noise(chunk.seed, 4)
    for x, z in chunk.columns():
        top = math.floor(70 + hills.at(x / 200, z / 200) * 40)
        chunk.fill(x, z, -math.inf, top, "stone")
        chunk.biome(x, z, 1 if top > 80 else 0)
    chunk.dress()                                  # grass, earth, deepslate and bedrock
```

- Copies of the plugin do this on other cores, as they do jobs: nothing the running plugin has put into its variables is
  there, and a chunk has to be the same whenever it is made.
- `chunk.set`, `fill`, `fill_box`, `contents`, `biome`, `biome_at` and `dress` make it; `chunk.dice()`, `Noise` and `Dice`
  give the same numbers for the same seed as those of the Rust SDK.
- Python takes many times as long as Rust for this (about 15 ms for a chunk of hills like these). Fill columns and boxes rather than single blocks.

## Many blocks at once

An `Area` is a box of blocks with what is in its chests: read one, change it, and put it down there or elsewhere. It is
many times as fast as block after block ([what to know](../guide/events.md#many-blocks-at-once)).

<!-- code: let elsewhere: BlockPos -->
```python
before = Area.read(corner, other_corner)           # up to 1,048,576 blocks
now = before.copy()
now.replace("oak_planks", "birch_planks")
now[0, 0, 0] = "lantern"                           # counted from its lowest corner
now.place(corner)                                  # how many blocks changed
before.place(corner)                               # as if nothing had been
before.place(elsewhere, turn="right")
```

`fill`, `replace`, `count` and `place` are nearly as fast as Rust's; going through every block one after the other is not.

`server.read_building(file)` reads a `.schem`, `.litematic`, `.nbt` or `.mcstructure` file
([buildings from other programs](../guide/land.md#buildings-from-other-programs)), and `Area.of(building.area)` is what it is built of.
A large one goes down in parts, so that nobody notices:

<!-- code: let castle: Any -->
```python
for at, part in building_parts(corner, castle, turn="right"):
    server.place_building(at, part, AreaPlacing("right"))
    await sleep(1)
```

## Settings for the server's owner

Say at the top of the plugin what an owner can set. Flint writes `plugins/<id>/config.toml` with it, checks what is put there,
and shows operators forms for it in the game ([the guide](../guide/server.md#settings-for-the-servers-owner) has the rest):

```python
from flint_plugin import on, server, settings

settings.toggle("welcome", True, "Greet players who join.")
settings.whole("homes.most", 3, "How many homes a player may have.", least=1, most=20)
settings.time("homes.wait", "3s", "How long to stand still before going home.")

@on.join
def greet(player):
    if settings["welcome"]:
        server.send_message(player, f"Welcome! You may have {settings['homes.most']} homes.")

@on.settings_change          # only if something has to be done about it
def changed(names): ...
```

There are `toggle`, `whole`, `number`, `text`, `secret` (a password or a token, which nobody is shown), `choice(name, ["easy", "hard"])`,
`time` (read as ticks), `texts` (a list), and `numbers` and `words` (dicts, such as `settings["prices"]["minecraft:dirt"]`).
`settings["welcome"] = False` changes one, in the owner's file, too. The short way to name several is
`settings = Settings(welcome="Hi", max_homes=3, sounds=True)`: what each begins with says what it is, and
`settings.max_homes` is `settings["max_homes"]`.

## Words in texts

An owner writes `Hello {player}, you have {bank.balance|no} coins` in your plugin's settings, and
whoever knows it, the game or another plugin, fills it in ([the guide](../guide/texts.md#words-that-stand-for-something)
has the rules). `@word` before a function makes a word of your own, by what comes behind the plugin's
id and a dot:

<!-- code: let coins: Any -->
```python
from flint_plugin import fill_in, on, server, word

@word("balance", "how many coins they have")  # {bank.balance}, in any plugin's texts
def balance(player, detail):
    return coins(player) if player else None

@on.join
def welcome(player):
    server.send_message(player, fill_in("Hello {player}, you have {bank.balance} coins", player))
```

## Keeping things

A table keeps itself: what you change in it is still there after a restart, and nothing has to be loaded or saved.

```python
coins = storage.table("coins", 0)
homes = storage.table("homes", {})

@command
def sethome(player, name: str = "home"):
    homes[player][name] = player.location
    coins[player] -= 5

@command
def home(player, name: str = "home"):
    if name not in homes[player]:
        return f"You have {', '.join(homes[player]) or 'no homes'}"
    player.teleport(homes[player][name])
```

It is a dict (`del homes[player]`, `player in homes`, `for uuid, all in homes.items()`), whose rows go by a player's uuid or by any name.
What stands behind the table's own name is what a row is that is not there yet: `0`, `{"coins": 0, "friends": []}`, or what makes one, such as
`list`; without it that is a `KeyError`. A row can be read as `homes[player].cave`, too. What you can put in: numbers,
texts, lists, dicts, dataclasses, places and items. A list or a dict that you still have is the one in the table, as with any dict:
after `homes[player] = mine`, `mine["cave"] = player.location` is kept as well.

For single things `storage` is a dict itself: `storage["round"] = 3`, `storage.get("round", 0)`, `storage["spawn"] = player.location`, and `storage.round` is `storage["round"]`. A list or a dict
from there keeps itself like the row of a table: `storage.setdefault("wins", {})`, and then `storage["wins"][player] = 1`. That can
stand at the top of the file as well, `wins = storage.setdefault("wins", {})`: a plugin's file is read as it is built, where nobody knows yet
what was kept, and `wins` is that once the plugin is enabled. All of it together can be 8 MiB. For more, and to look for things, there is the [database](../guide/data.md#a-database):

```python
db.batch("CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, x REAL, y REAL, z REAL, PRIMARY KEY (owner, name))")
db.run("INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?, ?)", player.uuid, "home", at.x, at.y, at.z)
for row in db.all("SELECT name, x FROM homes WHERE owner = ?", player.uuid): ...
found = db.get("SELECT * FROM homes WHERE owner = ? AND name = ?", player.uuid, "home")  # found["x"] or found.x; or None
```

What makes the tables can stand at the top of the file: `db.batch` and `db.run` there are done each time the plugin starts, before all else.

The values can be one tuple or list as well (`(player.uuid, "home")`), or have names: `WHERE owner = :owner`, `{"owner": player.uuid}`.

What the game counts itself needs no keeping: `player.statistic("deaths")`, `player.statistic("mined")` for all blocks, and
`server.top_statistic(10, "play_time")` for a list of who has the most, online or not (`name`, `uuid`, `value`; a time is in ticks).

What you keep on an item is its `custom_data`: `ItemStack("tripwire_hook", name="Key", custom_data={"door": 3})`, and
`item_data(item).get("door")` reads it. So stand `color`, `unbreakable`, `potion` and more beside its name, and all others in
`components` ([what else an item has](../guide/items.md#what-else-an-item-has)).
An entity's data can be said in [plain words](../guide/mobs.md#an-entitys-data-in-plain-words), too: `server.spawn_entity("zombie", at, {"name": "§cBoss",
"health": 200, "equipment": {"hand": "iron_sword"}})`. `snbt(server.entity_data(mob))["Health"]` reads what the game keeps of a mob, or of a chest with `server.block_data(pos)`.

The plugin's folder on the server is the current one: `open("settings.json")` reads the file there.

## What the plugin adds

`content(...)` takes lists, by the names of [`Content`](../guide/items.md#items-of-your-own): `items`, `blocks`, `recipes`, `loot`,
`sounds`, `mobs`, `land`, `world_files` and so on. It can be called several times. `tags` is there for ease:
`content(tags={"block": {"minecraft:logs": ["my-plugin:log"]}})`.

All that is to be said of a thing can stand beside its name, and need not be in the part of it where the server looks for it:

```python
from flint_plugin import *

ruby = file("ruby.png")
content(
    items={
        "ruby": ruby,
        "ruby_sword": {"texture": ruby, "attack_damage": 8, "durability": 900, "lore": "Very sharp"},
        "ruby_pickaxe": {"texture": ruby, "tool": "pickaxe", "tier": "diamond", "durability": 1800},
        "ruby_helmet": {"texture": ruby, "armor": 3},
        "pie": {"texture": ruby, "nutrition": 8, "eat_ticks": "1s"},
    },
    blocks={"crate": {"textures": {"top": file("top.png"), "side": file("side.png")}, "hardness": 2, "inventory": 27, "drops": {"item": "ruby", "count": (1, 3)}}},
    mobs={"knight": {"made_like": "zombie", "health": 100, "damage": 12, "equipment": {"hand": "iron_sword"}}},
    loot={"chests/simple_dungeon": [{"item": "ruby", "chance": 0.1, "count": (1, 2)}]},
    recipes={"ruby_sword": {"shape": ["R", "R", "S"], "ingredients": {"R": "ruby", "S": "stick"}, "output": "ruby_sword"}},
)
```

Whatever of it cannot be meant is told all at once when the plugin is built, with what is meant most likely.

What an item, a block or a mob does itself can stand with it: `"on_use": use_wand` is `@on.interact(item="wand")` before that
function. An item has `on_use`, `on_hit`, `on_eat`, `on_drink`, `on_drop`, `on_pickup`, `on_release` and `on_break`; a block
`on_use`, `on_hit`, `on_break` and `on_place`; a mob `on_use`, `on_spawn` (also when the plugin spawns it), `on_damage` and
`on_death`; and all of them every other event that names one.

**Your files run once, when the plugin is built**, and what they made is kept in the `.wasm`: big tables and pictures cost the
server no time at the start. The server is not there yet then: ask it things from `on.enable` on. `file("name")` reads one
of the plugin's own files at that time.

For the same reason a module has to be imported somewhere in your files to be there later (inside a function will do):
`importlib.import_module` with a name that is only known later finds nothing.

## Editors and types

`flint-plugin build` writes every call, event and class with its description where editors, mypy and pyright find them, so an
editor in which the `venv` from above is chosen completes and explains them.

Packages from PyPI work as long as they are written in Python alone and need neither threads nor the network: install them
into the same `venv`, and what you import goes into the plugin.

## What it costs

Python is a good deal slower than Rust. On the machine this was written on, a call such as `server.block` takes about
6 microseconds and a loop of a million steps some 65 milliseconds. That is plenty for commands, menus, shops, claims and
most games. For work on every block of a chunk, use the calls that do many at once (`Area`, `server.fill_blocks`,
`server.read_chunk`), jobs, or Rust.

The first time Flint sees a new plugin it makes machine code of it, which takes some seconds for one with Python in it (all
cores help); after that it starts in less than a tenth of a second. It takes about 25 MB of memory while it runs.
