# Flint plugins in Java and Kotlin

A plugin written in Java or Kotlin is a `.wasm` file like any other: it runs on every system Flint runs on, for Java
Edition and Bedrock Edition players, and nobody installs anything but that file. No Java is needed on the server.
[TeaVM](https://teavm.org) turns the classes into WebAssembly, with what they use of Java's library, which makes a small
plugin about 350 kB.

Everything in the [plugin guide](../README.md) goes for these plugins too: what there is to know about items, blocks,
events, menus and so on is written there once, with examples in Rust. This page says how the same things look in Java.

These are Flint's own plugins. Those made for Bukkit, Paper, Fabric or Forge do not run on Flint, but much of what you know
from them is here under similar names.

## A first plugin

You need a JDK, 21 or newer ([Amazon Corretto](https://aws.amazon.com/corretto/) is one), and
[Gradle](https://gradle.org/install) 9.1 or newer (8.14 will do with JDK 21 to 24). IntelliJ IDEA brings both: open the folder that the first command makes.

```sh
flint --new-plugin my-plugin java      # or kotlin
cd my-plugin
gradle build
```

That makes `build/my-plugin.wasm`. Put it into the server's `plugins/` folder and type `/plugins reload changed`.
`flint --test-plugin` in the plugin's folder plays its tests, without a game: files in `tests` that say in plain words what
players do and see ([Testing a plugin](../README.md#testing-a-plugin)).

The folder has a copy of this SDK in `flint-plugin`. `flint --new-plugin my-plugin` with a newer Flint renews it, for what
newer versions of the API have. Plugins go on running on newer servers without that.

This is what a plugin can look like:

```java
package rubies;

import flint.*;

public class RubiesPlugin extends Plugin {
    @Override
    public Content content() {
        CustomItem ruby = new CustomItem("ruby", "Ruby", Resources.bytes("ruby.png"))
            .withTraits(new ItemTraits().withRarity(Rarity.RARE));
        return new Content().withItems(ruby);
    }

    @Override
    public void onEnable() {
        new Command("ruby").description("A ruby for whoever dares").run(call -> {
            Player player = call.player();
            if (player == null) {
                call.refuse("Only for players.");
                return;
            }
            Forms.ask(player, new ConfirmForm("Do you dare?"), yes -> {
                if (yes) player.giveItem(new ItemStack("rubies:ruby"));
            });
        });
    }

    @Override
    public void onJoin(Player player) {
        int visits = Storage.get(player.uuid(), 0) + 1;
        Storage.set(player.uuid(), visits);
        player.sendMessage("§eWelcome, " + player.name() + "! Visit number " + visits + ".");
    }

    @Override
    public Outcome onBlockBreak(Player player, BlockPos pos, String block) {
        return block.equals("minecraft:gold_block") ? Outcome.CANCEL : Outcome.ALLOW;
    }
}
```

and this its `build.gradle.kts`:

```kotlin
plugins { id("flint.plugin") }

version = "0.1.0"
description = "Rubies"

repositories { mavenCentral() }

flint {
    main = "rubies.RubiesPlugin"
    name = "Rubies"                    // what players see it called; its id if this is not said
    authors = listOf("Alex")
    impact = 1                         // how heavy it is on a server, from 1 to 10
}
```

The plugin's id is the project's name in `settings.gradle.kts`. Which number to take for `impact` stands in
[How heavy your plugin is](../README.md#how-heavy-your-plugin-is). What else there is to say about it, such as `needs`,
`clashes` and `offers` ([Plugins that go together](../README.md#plugins-that-go-together)) or where
[newer versions](../README.md#newer-versions-of-your-plugin) are, is said in its class:

```java
@Override
public PluginInfo info() {
    return super.info().withNeeds(new PluginNeed("bank"));
}
```

Two whole plugins: [`examples/contest`](examples/contest/src/main/java/contest/ContestPlugin.java) in Java (digging contests
with a medal, settings and a bar across the screen) and
[`examples/homes`](examples/homes/src/main/kotlin/homes/HomesPlugin.kt) in Kotlin (`/home`, with a database and a menu).

## How things are named and written

Names are those of [`flint.wit`](../wit/flint.wit) and of the guide, the way Java writes them. Every class and method has its
description where your editor shows it.

| In the guide | In Java |
| --- | --- |
| `server::send_message(&player, ..)` | `player.sendMessage(...)`, or `Server.sendMessage(player, ...)`. What is about a player, an entity or a place is a method there too. |
| `CustomItem::new("ruby", "Ruby", png).max_stack(16)` | `new CustomItem("ruby", "Ruby", png).withMaxStack(16)`. A `with...` gives a changed copy: go on with what it returns. |
| `player.name`, `item.count` | `player.name()`, `item.count()` |
| `Direction::North`, `Rarity::Epic` | `Direction.NORTH`, `Rarity.EPIC` |
| `ItemBehaviour::Food(FoodSpec::new(2, 0.4))` | `ItemBehaviour.food(new FoodSpec(2, 0.4f))` |
| `match event { TcpEvent::Data(bytes) => .. }` | `switch (event) { case TcpEvent.Data d -> d.value() ... }`, or `event.data()`, which is null for another kind of event |
| `Option<String>`: `None` | `null` |
| `Vec<u8>`, `include_bytes!("ruby.png")` | `byte[]`, `Resources.bytes("ruby.png")` for a file in `src/main/resources` |
| `Result<T, Error>` | the `T`; what cannot be done throws a `ServerError` that says why, with its `kind()` |
| `Result<(), Error>` | `true`; `false` if the player or the entity is not there any more; anything else throws a `ServerError` |
| `Some(&[player.id])` for who hears a sound | as many as you like at the end: `Server.playSound(sound, at, 1, 1, player, other)`, or a list of them. Nobody named is everybody. |

- Where a player or an entity is asked for, a `Player` and an `Entity` both do.
- What is as usual can be left out at the end of a call: `player.sendTitle("Go!")`. The Javadoc says what it is then.
- A list can be given as such or one after another: `withItems(ruby, sapphire)`.
- Records are equal if what is in them is, so they can be keys of a map. A `Player` or an `Entity` is equal to every other of the same
  one, also after they left and came back: `playing.contains(player)`, `wins.get(player)`. What it says is how they were when it was
  made: ask `Server.getPlayer(player.id())` how they are now (null if they left).

In Kotlin it is all the same, with `Command("home").run { call -> ... }` and `val name = call.player()?.name()`. (What only says
whether it was done returns a `Boolean`, so in a function that returns nothing `return player.sendMessage(...)` is two lines.)

## When something does not work

A call that cannot be done throws a `ServerError`. Its message says what is wrong, for the log or for whoever ran the command, and
its `kind()` what kind of thing it is:

- `ErrorKind.GONE`: the player or the entity is not there any more. Calls that return nothing else say `false` for it and throw
  nothing, as it is seldom worth a word: `player.sendMessage(...)` to somebody who has just left does nothing. `damage` says `false`
  too, and `teleport` null;
- `ErrorKind.NOT_LOADED`: the place is in land that is not loaded;
- `ErrorKind.NOT_ALLOWED`: the server's owner does not let the plugin do it;
- `ErrorKind.OTHER`: everything else, such as a block that there is none of.

```java
try {
    Server.setBlock(pos, "stone");
} catch (ServerError error) {
    if (error.kind() != ErrorKind.NOT_LOADED) throw error;
    player.sendMessage("Nobody is near enough to that place.");
}
```

## Events

A plugin has the methods of `Events` that it wants to hear of: `onJoin`, `onBlockBreak`, `onChat` and
[all the others](../guide/events.md#events). Most only tell of what has happened, and return nothing. Where the plugin has a say,
what the method returns decides:

- `Outcome.ALLOW`: it happens, as if the plugin were not there;
- `Outcome.CANCEL`: it does not;
- for those that take more, what they take: `ChatOutcome.rewrite(message.toUpperCase())`, `LoginOutcome.deny("Closed today")`.

A plugin is not even asked about events it has no method for, so they cost nothing.

`onEnable` is for what is to happen when the server starts (or the plugin is loaded again), `onDisable` for when it stops.
If `onEnable` throws something, the plugin does not run. If another method does, the log has the exception with the methods it
came through, and the event goes on.

## Commands

`form` says one way to write a command, part by part. The game reads each part as what it is said to be, both editions show
and complete it, and a line that does not fit never gets to the plugin:

```java
new Command("reward")
    .description("Gives somebody diamonds")
    .opLevel(2)
    .form(Part.player("who"), Part.whole("count", 1, 64))
    .form(Part.word("everyone"))
    .run(call -> {
        if (call.has("everyone")) Server.onlinePlayers().forEach(p -> p.giveItem(new ItemStack("minecraft:diamond")));
        else call.player("who").giveItem(new ItemStack("minecraft:diamond", call.whole("count")));
        call.reply("§bDone.");
    });
```

| Part | Typed | Read with |
| --- | --- | --- |
| `Part.word("set")` | the word itself | `call.has("set")` |
| `Part.choice("mode", "on", "off")` | one of these words | `call.text("mode")` |
| `Part.whole("count", 1, 64)`, `Part.number(...)`, `Part.yesNo("loud")` | a number, `true` or `false` | `call.whole`, `call.number`, `call.yesNo` |
| `Part.time("time")` | `90s`, `2d` or ticks | `call.whole`: the ticks |
| `Part.player("who")`, `Part.players("who")` | somebody who is here; `@a[distance=..5]` | `call.player("who")`, `call.players("who")` |
| `Part.entity("what")`, `Part.entities("what")` | `@n[type=cow]` | `call.entity`, `call.entities` |
| `Part.position("at")`, `Part.blockPosition("at")` | `10 64 -3.5`, `~ ~1 ~` | `call.position`, `call.blockPosition` |
| `Part.item("item")`, `Part.block("block")`, `Part.dimension("world")` | `gems:ruby`, `oak_stairs[facing=east]`, `the_nether` | `call.item`, `call.text`, `call.dimension` |
| `Part.name("home", "homes")` | a word, completed from the list that `Server.setCommandNames("homes", ...)` keeps | `call.text` |
| `Part.text("title")`, `Part.rest("message")` | a word or `"several words"`; the rest of the line | `call.text` |

A command without a form gets its words as they are, in `call.args()` and `call.arg(0, otherwise)`, and `complete` can say which
words could come next (Java Edition only). `call.reply` answers whoever ran it, also later; `call.refuse` tells them why
not, in red, and the command has failed; `call.player()` is the player, or null for the console and command blocks.
There are `aliases`, `usage` and `permission` besides.

## Later, and answers that take a while

Nothing in a plugin may wait: the game would stand still. What takes a while is given something to do when it is there.

| | |
| --- | --- |
| `Timers.after(20, () -> ...)` | a second later (20 ticks); `.cancel()` on what it returns ends it |
| `Timers.every(20, () -> ...)` | again and again |
| `Forms.ask(player, form, answer -> ...)` | asks with a [form](../guide/screens.md#menus-and-the-screen): the number of the button, yes or no, or what each field holds |
| `Menus.open(player, menu).onClick(click -> ...).onClose(items -> ...)` | an [item menu](../guide/screens.md#menus-and-the-screen): `click.slot()` and `click.click()`, and what was in its open slots |
| `Http.send(new HttpRequest(url), answer -> ...)` | a [web request](../guide/data.md#web-requests) to the hosts the owner allows: `answer.worked()`, `answer.get().text()` |
| `Jobs.start("count", input, made -> ...)` | long work [on another core](../guide/events.md#work-on-other-cores), done by `runJob` in a copy of the plugin |
| `Places.find(near, PlaceKind.BIOME, "minecraft:desert", found -> ...)` | the nearest [biome, structure or point of interest](../guide/players.md#records-borders-and-finding-places) |

After a wait the world has moved on, and a player may have left. [Web sockets](../guide/data.md#web-sockets) and
[TCP lines](../guide/data.md#tcp-lines) are there as in the guide: `Server.tcpConnect(...)`, then `onTcp` hears of each line.

## Settings for the server's owner

What an owner can set is said in `info()`. Flint writes `plugins/<id>/config.toml` with it, checks what is put there, and
shows operators forms for it in the game ([the guide](../guide/server.md#settings-for-the-servers-owner) has the rest):

```java
@Override
public PluginInfo info() {
    return super.info().withSettings(
        Settings.toggle("welcome", true, "Greet players who join."),
        Settings.whole("homes.most", 3, 1, 20, "How many homes a player may have."),
        Settings.time("homes.wait", "3s", "How long to stand still before going home."));
}

@Override
public void onJoin(Player player) {
    if (Settings.toggle("welcome")) player.sendMessage("Welcome! You may have " + Settings.whole("homes.most") + " homes.");
}
```

There are `toggle`, `whole`, `number`, `text`, `secret` (a password or a token, which nobody is shown), `choice` (read with
`text`), `time` (read as ticks), `texts` (a list), and `numbers` and `words` (maps). The same names with nothing but the setting's
name say what it is now. `Settings.set("welcome", false)` changes one, in the owner's file, too, and
`onSettingsChange` hears of what the owner changed.

## Keeping things

`Storage` keeps small things under names, also when the server stops: `Storage.set("round", 3)`, `Storage.get("round", 0)`. For
more, there is the [database](../guide/data.md#a-database):

```java
Db.batch("CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, x REAL, y REAL, z REAL, PRIMARY KEY (owner, name))");
Db.execute("INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?, ?)", player.uuid(), "home", at.x(), at.y(), at.z());
for (var row : Db.query("SELECT name, x FROM homes WHERE owner = ?", player.uuid()).rows()) {
    String name = row.get(0).text();
    double x = row.get(1).real();
}
```

The plugin's folder on the server is the current one: `new FileReader("settings.properties")` reads the file there, as does
`Files.text("settings.properties")`. No other files are to be seen.

An owner writes `Hello {player}, you have {bank.balance|no} coins` in your plugin's settings, and `Words.fillIn(text, player)`
fills it in, with the game's words and those of other plugins
([the guide](../guide/texts.md#words-that-stand-for-something) has the rules). `Words.add` makes a word of your own.

## Land, many blocks at once, buildings

A world whose land your plugin makes has an `OwnLand` as its ground, and `makeChunk` makes each of its chunks:

```java
var land = new OwnLand("gentle").withBiomes("meadow", "cherry_grove").withFeatures(true);
Dimension hills = Server.createWorld(new NewWorld("hills", WorldGround.own(land)));

@Override
public ChunkOutcome makeChunk(WantedChunk wanted) {
    var chunk = new LandChunk(wanted);
    var hills = new Noise(chunk.seed(), 4);
    chunk.columns((x, z) -> chunk.fill(x, z, chunk.minY(), 70 + (int) (hills.at(x / 200.0, z / 200.0) * 40), "stone"));
    chunk.dress(); // grass, earth, deepslate and bedrock
    return chunk.made();
}
```

It runs in copies of the plugin that were never enabled, on several cores, without the game: everything comes from the chunk, its
`seed()` and its `land()`, the text you gave. `chunk.dice(salt)` falls the same way each time.
[The guide](../guide/land.md#land-you-make-yourself) says what else is to be known.

`BlockArea.read` takes up to a million blocks at once, which can be changed and put down again, turned or not:

<!-- code: let plot: BlockPos -->
```java
var house = BlockArea.read(corner, otherCorner);
house.replace("oak_planks", "birch_planks");
int changed = house.place(plot, new AreaPlacing().withTurn(TemplateTurn.RIGHT));
```

`Server.copyBuilding` takes who lives there along, and `Building.read` reads a `.schem`, `.litematic`, `.nbt` or
`.mcstructure` file; `building.write(BuildingFormat.SCHEMATIC)` makes one. What is large goes down in
`building.parts(at, how)`, one each tick, so that nobody notices.

## What there is of Java

TeaVM has its own version of Java's library, with what most plugins need: collections and streams, `String.format`,
regular expressions, records, sealed types, `BigInteger`, `Random`, `Base64`, `java.io` with files, `Properties`,
`SimpleDateFormat`, and Kotlin's standard library. If something is missing, the build says so and names the place in your
code. What to know:

- `java.time` and `java.nio.file` are not there (use `System.currentTimeMillis()`, `java.util.Calendar`, `java.io.File`), nor is `java.net`
  (use `Http`).
- There are no threads, and `Thread.sleep` and `wait` do not build. Use `Timers` and `Jobs`.
- Libraries work if they are plain Java: add them to `dependencies` as usual. Those that look into classes at run time (Gson,
  Jackson, dependency injection) mostly do not. For JSON, `com.eclipsesource.minimal-json:minimal-json:0.9.5` does well.
- `new Random(5)` gives other numbers than on a computer's Java, though always the same ones.
- `System.out.println` writes into the server's log, as `Log.info` does.

## What it costs

- A plugin starts in a few hundredths of a second. The first time Flint sees a new file it makes machine code of it, which
  takes a second or two.
- A call such as `Server.block` takes about 2 microseconds. For many blocks at once use `Server.readBlocks`,
  `Server.fillBlocks` and the like ([Many blocks at once](../guide/events.md#many-blocks-at-once)).
- Java's objects are looked after by Flint: those that nobody needs any more go by themselves. At most half of the memory
  that the owner allows (`max_memory_mb` in `[plugins]`, 64 if nothing is said) can be taken by objects that are in use, which is
  room for some hundred thousand entries of a map. Keep more than that in the database.
- An endless loop, an endless recursion or too many objects stop the plugin and not the server. The log then names the
  methods that were running.

What TeaVM and Kotlin put into your file of their libraries is under the Apache License 2.0; your plugin can have any
license.
