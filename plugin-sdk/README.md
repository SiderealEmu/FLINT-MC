# Flint plugins

A Flint plugin is one WebAssembly file (`.wasm`). Drop it into the server's `plugins/`
folder and it runs. Plugins run **only on the server**: Java and Bedrock players connect
with their normal, unmodified game and the plugin works for both. Flint turns everything a
plugin does into each edition's own packets. Messages, titles, commands in the command
list, items and blocks (including [items](#items-of-your-own) and
[blocks](#blocks-of-your-own) of the plugin's own), mobs, sounds and particles all work
this way.

The same `.wasm` file runs on Windows, macOS and Linux, on x86 and ARM. Each plugin runs in
its own sandbox, so a broken or hostile plugin cannot crash the server or read its files,
and reaches the network only where the server's owner allows it (see
[Limits](#limits-and-the-sandbox)).

The format is defined in [`wit/flint.wit`](wit/flint.wit) (API version 0.117.0). This folder
also holds the Rust SDK (`flint-plugin`), one for [Java and Kotlin](java/README.md), one for
[JavaScript and TypeScript](js/README.md), one for [Python](python/README.md), and example plugins.

Flint's official plugins are in their own repository,
[FLINT-MC-PLUGINS](https://github.com/SiderealEmu/FLINT-MC-PLUGINS).

## Running plugins

Put the files into `plugins/` and restart the server, or type `/plugins reload changed`
(operator level 4, or the console). There is no load order to work out: every plugin says which others
it needs, and Flint starts them in an order that fits. When something does not fit, only the
plugins it concerns stay off, and you are told which, why, and what to do about it: in the
log, by `/plugins`, and in one line when you join.

| Command | What it does |
| --- | --- |
| `/plugins` | lists the plugins (for everyone); for level 4 also what is wrong and where plugins get in each other's way |
| `/plugins menu`, `/plugins menu <plugin>` | [all of this on buttons](#looking-after-plugins-in-the-game), for players of level 4 on both editions |
| `/plugins check` | says what the files in the folder would change, without changing anything: try a new or updated plugin's file there first |
| `/plugins reload changed` | puts the files in the folder to use: only plugins whose file is new, another one or gone start or stop, and those that need them; [all others go on](#one-plugin-starts-anew-the-others-go-on) |
| `/plugins reload <plugin>` | the same, and starts this one anew in any case |
| `/plugins reload` | starts all plugins anew, as if the server had just started |
| `/plugins <plugin>` | one plugin: whether it runs, what it needs, who uses it, its commands, [what it may do](#what-a-plugin-may-do) |
| `/plugins off <plugin>`, `/plugins on <plugin>` | switches one off, or on again, without touching its file (`plugins/off.txt` has the list) |
| `/plugins stopped` | which plugin kept something from happening lately, such as a block that would not break |
| `/plugins times`, `/plugins times <plugin>` | how much of each tick the plugins took in the last minute, or one of them, what for, and how long it took to start |
| `/plugins settings`, `/plugins settings <plugin>` | what you can [set about the plugins](#settings), in forms; also `/plugins settings <plugin> <setting> <value>`, on the console too |
| `/plugins room` | how many blocks, items and pictures the plugins add, and [how many more there can be](#room-for-more-blocks) |
| `/plugins updates` | asks which plugins there is a newer version of |
| `/plugins update <plugin>`, `/plugins update all` | gets the newer version and puts it to use |
| `/plugins back <plugin>` | puts the version back that was there before; once more, and the newer one is back |
| `/plugins get <address> [<plugin>]` | installs a plugin from the network |
| `/plugins words`, `/plugins words <text>` | lists the [words](#words-that-stand-for-something) texts can hold, such as `{player.health}`, or says what becomes of a text |
| `/plugins forbid <plugin> <what>`, `/plugins allow <plugin> <what>` | what a plugin may not do, such as ban players, and that it may again |

Both editions complete these, and `/perm` below, word by word: the plugins you have, groups and
permissions included. `/give`, `/setblock` and the like complete plugins' items and blocks.

`flint --check-plugins`, with the server's program and in its folder, says whether that Flint
runs the plugins that are there, without starting the server: ask a new version before you
update to it.

### Looking after plugins in the game

`/plugins menu` puts the plugins before you as buttons, those that need a look first, with what is wrong
above them. Behind each plugin is what `/plugins <plugin>` says, and buttons to change its settings, choose
what it may do, see how much it takes of each tick, get its newest version, put the version from before
back, restart it, or switch it off or on. When others need a plugin that you switch off, you are told which and asked
first. What takes a moment, such as getting a newer version, says there how it went. Close the form instead
of waiting, and the chat tells you.

It is made for phones and controllers, where typing is slow, and is the same on Java. It does nothing that
the commands do not, and what flint.toml forbids in `[plugins] downloads` it does not offer.

### One plugin starts anew, the others go on

Whatever changes one plugin (`/plugins reload <plugin>`, `on`, `off`, `update`, `back`, `get`, or a new file
in the folder and `/plugins reload changed`) leaves the others alone. The round of a minigame that another
plugin runs goes on, menus stay open, and nothing is lost that a plugin has in its memory. You are told
which ones it was: `Restarted bank and bakery (it uses bank). 25 others went on`.

- Plugins that need or use the one that changes start anew with it, before anybody can notice.
- What the plugin did to players ends with it: whom it hid is seen again, and a night that only one player saw
  is over. What others did stays.
- `/plugins check` says beforehand what all of this would do.
- Items, blocks and the like that a new file brings are there from the next start of the server on, and
  you are told so.

### Settings

What a plugin lets you set is in `plugins/<plugin>/config.toml`. Flint writes that file when the
plugin first runs, with what each setting is for, and adds what a newer version brings without touching
your own lines and remarks. What you change there counts as soon as you save the file.

In the game, `/plugins settings` (operator level 4) shows the same as forms, on both editions, and writes
what you change into the file. On the console:

```
/plugins settings homes                  what there is to set, what each is now and what it is for
/plugins settings homes most 5
/plugins settings votes rewards + give @s diamond     adds to a list; - takes away
/plugins settings hub servers + lobby play.example.org     a name and what belongs to it
```

A value that does not fit does no harm: the log and `/plugins` name the line and what belongs there, and the
setting stays what it was. Where a plugin asks for a password or a token, neither the game nor the log shows it.

(A plugin can also bring a file of its own making. Then only the plugin knows what is in it, and these
commands do not.)

### Getting plugins and newer versions

`/plugins get` takes the address of a project on GitHub, `github:owner/name`, whose newest
release has the plugin's file, or the web address of a plugin's file. Where several plugins live
in one place, name the one you want after it:

```
plugins get github:someone/shop
plugins get github:someone/many-plugins shop
plugins get https://example.org/shop.wasm
```

`plugins/sources.txt` keeps where each plugin came from, a line with its id and the address, and
that is where `/plugins updates` and `/plugins update` look. You can write lines there for plugins
you put into the folder yourself. For the others it goes by what the plugin says of itself, if it
says something: `/plugins <plugin>` shows it.

- A file is looked at before it is used: it has to be that plugin, newer than the one you have,
  and run on this Flint. If its author names a check sum (GitHub does so by itself), it has to be
  right. The one that was there goes to `plugins/previous.versions`, for `/plugins back`.
- Nothing is asked or got unless you type one of these commands, and no plugin can type them.
- New plugins are got only from the console and RCON, newer versions of those you have by
  operators of level 4 too. `downloads` under `[plugins]` in `flint.toml` changes that:
  `"operators"` lets them do both, `"nobody"` switches all of it off.
- Addresses need https and lead out into the internet. Only one that you type yourself, or write
  into `sources.txt`, may be of your own network or start with `http://`.
- What a plugin adds to the game, such as items and blocks, changes with the next restart, as
  with every reload. You are told when that is so.

### What a plugin may do

A plugin never reaches the machine the server runs on: no files but its own store, no programs, and
only the hosts and ports that `flint.toml` names. In the game it can do a lot, though, and some of it
is more than most plugins need. `/plugins <plugin>` says which of these a plugin is able to ask for:

| `<what>` | A plugin that has it may |
| --- | --- |
| `commands` | type any command, as the console or as a player |
| `operators` | make operators and change permissions (`set-group`, `set-member`) |
| `bans` | kick and ban players and change the allow list |
| `settings` | change server settings and game rules |
| `worlds` | make worlds of its own |
| `away` | look into and change what players have who are away |
| `addresses` | see players' internet addresses |
| `transfers` | send players to other servers |
| `network` | use the network, as far as `flint.toml` lets it |

`/plugins forbid shop bans` stops that at once: the plugin gets an error that says so, the first time
is in the log, and everything else about it goes on. `everything` stands for the whole list and `all`
for every plugin, so this lets only one of them type commands:

```
plugins forbid all commands
plugins allow helper commands
```

- It is kept in `plugins/forbidden.txt`, also for newer versions of the plugin and for plugins that
  come later. No plugin can type these two commands.
- What `/plugins get`, `update` and `check` say of a plugin includes what is new in this list, so an
  update that suddenly wants to make operators does not go unnoticed.
- `commands` is the big one. Who can type `/op` and `/ban` needs neither `operators` nor `bans`.
- What a plugin is able to ask for is read from its file. The files of plugins in JavaScript and Python do
  not tell; for those, `/plugins <plugin>` says what they have done of it since they started.
- A plugin that decides who may log in (`on_login`) sees the addresses too, until you forbid it. It can
  still turn somebody away then.
- This keeps a plugin to what you got it for. It does not make a plugin harmless that means harm: any
  plugin can change the land and what players carry. Get plugins from people you trust.

### When the game stutters

`/plugins times` says whether a plugin is behind it:

```
In the last minute the plugins took 6.41 ms of each tick, 12.8% of what it has
guards 5.92 ms (11.8%), the longest call 31.4 ms: on_move, on_timer
shop 0.48 ms (1.0%), the longest call 2.10 ms: on_timer
Next to nothing: homes, chatter
Besides the game, on other cores: guards 12 jobs in 3204 ms
```

The game has 20 ticks a second, so 50 ms for each. The time of a plugin is that of its own code
and of what it has the server do. `/plugins times guards` has a line for each kind of call, and
says how long the plugin took to start. The log tells you without being asked when a plugin takes
15 ms of every tick, or keeps the game waiting for 150 ms at once.

### Room for more blocks

Java's game takes no new blocks from a server. Flint shows each plugin block as a state of one of the
game's own blocks that nobody would miss, and there are only so many of those: about 1,300 for
solid blocks, fewer for see-through ones, and few for plants, stairs or doors. A block takes one for
each way it turns and looks. `/plugins room` says how many are taken, kind by kind, and which plugins
add the most.

Past the last one there can be more blocks of every kind. The ones with the most looks are then
drawn for Java players by an entity each, which they cannot tell from a block but for small things
(such blocks show no cracks while they are dug). It takes more of their computers, though: a few thousand of
them in sight are fine, a mountain range of them is not. `/plugins room` names these blocks. Bedrock
players get real blocks, however many there are. (Only [liquids](#liquids-of-your-own) have an end:
past the last one they look like water to Java players. And Java players older than 1.21.4 see
stairs, fences, walls and panes past the last one as vanilla's of about the same material.)

Which of the game's blocks a plugin's is shown as also decides what players on older Java versions
see. Full cubes, see-through ones, plants, slabs, stairs, doors, trapdoors, gates, fences and walls
look the same for them, back to 1.20 (copper doors to 1.20.3), but for the last of a server with
very many. So do buttons, levers and torches. Rods, panes, chains, lanterns and boards on walls look
like one of vanilla's to players older than 1.21.9, because the blocks that carry them came with that
version.

A server holds up to 27,695 ways that blocks can be, of all its plugins together: a full cube has one,
a slab 6, a door or trapdoor 64, stairs 80 and a wall 324. It holds up to 16,384 items, blocks'
among them. `/plugins` says so when that is nearly full.

### What Flint sorts out by itself


- **Two copies of a plugin.** The newer version runs, whatever the files are called.
- **Two plugins with the same command.** The one that starts first keeps `/home`. Every
  command also works with its plugin's name in front, `/warden:home`, and that spelling is
  in the command list where it is needed. Name the commands of plugins you use in command
  blocks and scripts that way.
- **Two plugins with the same recipe.** `/plugins` names both, and says which one players
  get.
- **Two plugins that shape the land.** They work together as long as they change different
  things: hills from one, biomes from another. Where both set the same thing, `/plugins`
  says what, and whose counts.
- **Who has the first say.** Plugins that protect things are asked before the others, and
  plugins that only watch come last, so a shop does not sell in somebody's claim and a log
  holds what really happened.
- **A plugin that is gone, switched off or too old.** The blocks it added stay in the world.
  Until it is back they stand as bedrock, which nobody breaks by accident, and then they are
  what they were, with what was in them. Its items stay where they are too, only without
  their looks. Plugins that are there but do not run keep their blocks and items as they
  are; only their recipes, loot, ores and world generation are left out. When a plugin that
  helped to make a world's land does not run, `/plugins` says so, because land that is made
  meanwhile does not fit the rest.

## Writing a plugin in Rust

You need [Rust](https://rustup.rs) 1.89 or newer and the server's program, which makes a
folder to write a plugin in:

```sh
flint --new-plugin my-plugin
cd my-plugin
cargo build --release
```

That is a whole plugin already: `target/wasm32-wasip2/release/my_plugin.wasm` greets players
and has a command. The folder holds the plugin's code (`src/lib.rs`) and its first tests (`tests/`,
see [Testing a plugin](#testing-a-plugin)), a copy of the SDK as this Flint has it, with this guide
(`flint-plugin/`), and the settings that make `cargo` build WebAssembly. With a newer Flint, `flint --new-plugin my-plugin` renews the SDK in the folder and
touches nothing else. The folder's name is the plugin's id: lowercase letters, digits, `-` and
`_`.

While you write, let the server take in every change by itself: set `watch = true` under
`[plugins]` in `flint.toml` and link the built file into its `plugins` folder
(`ln -s "$PWD/target/wasm32-wasip2/release/my_plugin.wasm" /path/to/server/plugins/`). Half a
second after a build the plugins are loaded again, and operators who are in the game are told.
What a plugin adds to the game, such as items and blocks, changes only with a restart.

Without the server's program at hand, the same by hand:

```sh
rustup target add wasm32-wasip2
cargo new --lib my-plugin
```

`Cargo.toml`:

```toml
[package]
name = "my-plugin"          # the plugin's id: lowercase letters, digits, - and _
version = "0.1.0"
edition = "2024"
description = "What it does"
authors = ["You"]

[lib]
crate-type = ["cdylib"]

[dependencies]
flint-plugin = { git = "https://github.com/SiderealEmu/FLINT-MC" }

[profile.release]
opt-level = "s"
lto = true
strip = true
```

`src/lib.rs`:

```rust
use flint_plugin::prelude::*;

struct MyPlugin;

impl Plugin for MyPlugin {
    fn enable() -> Result<Self, String> {
        Command::new("hello").description("Say hello").usage("/hello [name]").register()?;
        flint_plugin::info!("ready");
        Ok(MyPlugin)
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        player.send_message(&format!("§aWelcome, {}!", player.name));
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let who = args.first().map(String::as_str).unwrap_or(sender.name());
        server::reply(&format!("§eHello, {who}!"));
        Outcome::Allow
    }
}

flint_plugin::export!(MyPlugin);
```

Build it and install it:

```sh
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/my_plugin.wasm /path/to/server/plugins/
```

Then restart the server, or type `/plugins reload changed` (operator level 4, or the console). A new
or changed plugin takes about a second to be made ready for the server's processor; the game
and the plugins it has go on meanwhile. The result is kept in `cache/plugins`, so the next
start takes no such time. (That folder holds code the server runs as it is: never put a file
from somebody else there. The `plugins` folder is the one for those.)
The plugin's name, version, description and authors come from `Cargo.toml`.

### When a plugin starts and stops

| What happens | The plugin that ran sees | The one that starts sees |
| --- | --- | --- |
| The server starts | | `enable`, then `on_join` of whoever comes |
| The server stops | `disable`, with everybody still online | |
| `/plugins reload`, or it is [reloaded, switched or updated](#one-plugin-starts-anew-the-others-go-on) on its own | `disable`, with everybody still online | `enable`, with everybody online already |
| The same happens to another plugin | nothing, or [`on_plugin_stop`](#when-another-plugin-stops) if it goes on | |
| A [live update](../docs/live-updates.md) of Flint | `on_quit` of everybody, then `disable` | `enable`, then `on_join` of everybody |

- What a plugin has in its memory goes with it. What is to stay belongs in a file, a
  [database](#a-database) or on the [player, mob or block](#blocks-of-your-own) it is about. Whoever saves
  something for a player when they leave does it in `on_quit` and, for everybody who is still
  online, in `disable`.
- What it has put on players' screens goes too: sidebars, boss bars, open menus and the like. Put it
  back in `on_join`, and for a reload in `enable`: `for player in server::online_players()`. So does
  what it did to players, such as [hiding them](#looking-after-players), unless another plugin did the
  same to them since.
- In a live update nobody leaves and nobody comes, and the server says nothing of the kind. So ask
  `player.carried_over()` in `on_quit` and `on_join` before you greet somebody or tell others about
  them. The examples [`hello`](examples/hello/src/lib.rs) and [`bridge`](examples/bridge/src/lib.rs)
  do.

A test can play all of it: `the server restarts`, `the server is updated` and
`console runs /plugins reload`, or `/plugins reload bank` for one of them.

### Testing a plugin

A plugin is tried out without a game, and without a server to look after:

```sh
cargo build --release
flint --test-plugin
```

That plays the tests in the folder `tests`, each on a server of its own that is made for it and
gone after it. A test is a few lines of plain words in a file that ends in `.test`:

```text
before every test
  Alex joins

test A kit from the menu
  Alex runs /kits
  Alex sees "Pick the kit you want." in the form
  Alex presses "Miner"
  Alex sees "You picked the Miner kit"
  Alex has 1 minecraft:iron_pickaxe

test The backpack keeps what is in it
  console runs /give Alex minecraft:diamond 5
  Alex runs /backpack
  Alex clicks minecraft:diamond in the inventory with shift
  Alex closes
  the server restarts
  Alex joins
  Alex runs /backpack
  Alex sees "Diamond" in the menu
```

Every test is played twice, once with Java players and once with Bedrock players (unless it says
for everybody who joins which they are). When one fails, you read on which line, and what the player
saw instead:

```text
tests/kits.test
  ok    A kit from the menu (Java) (4 ticks, 0.14 s)
  FAIL  A kit from the menu (Bedrock)
        line 8: Alex sees "You picked the Miner kit"
        Alex saw since line 7 (Alex presses "Miner"):
          chat: Your inventory is full
```

`flint --test-plugin` takes the plugin that was built last. It can also be told what to test:
plugins and tests, as files or folders, and words that are in a test's name
(`flint --test-plugin shop.wasm tests/kits.test backpack`). It ends with an error if a test fails,
so it works in GitHub's checks and the like as well. The first time it gets the game's data, as a
server does. The [example plugins](examples) have tests to look at.

**What players do**

| Line | |
|---|---|
| `Alex joins` | also `on java`, `on bedrock`, `as an operator`, `in survival` (`creative`, ...), `at 5 -60 5`, `speaking de_de` |
| `Alex leaves` | |
| `Alex says hello` | in the chat |
| `Alex runs /shop` | |
| `Alex walks to 5 -60 5` | over what is one block high, but not around things |
| `Alex looks at 2 -60 0` | or at somebody: `Alex looks at @e[type=cow]` |
| `Alex sneaks`, `Alex stands up`, `Alex jumps` | |
| `Alex selects minecraft:stick` | takes it into the hand, from the hotbar; also `slot 3` |
| `Alex uses` | what is in the hand; `Alex releases` lets go of it (a bow) |
| `Alex uses 2 -60 0 on the west` | a side of a block (its `top`, if none is named), with whatever is in the hand |
| `Alex uses @e[type=pig]` | the nearest one, or a player by name |
| `Alex hits @e[type=pig]`, `Alex hits 2 -60 0` | |
| `Alex breaks 2 -60 0` | for as long as that takes |
| `Alex drops`, `Alex drops all` | what is in the hand |
| `Alex respawns` | |

**Forms and menus**

| Line | |
|---|---|
| `Alex presses "Miner"` | a button of a form |
| `Alex fills "Nickname" with "Lex"` | a field: a text, `on` or `off`, one of the choices, or a number |
| `Alex sends` | a form with fields |
| `Alex clicks "Free bread"` | an item of the open menu by the name it shows, `Alex clicks minecraft:bread` by what it is, `Alex clicks slot 11` by its place |
| | after it: `with shift`, `with the right button`, and `in the inventory` for what the player has |
| `Alex closes` | the form or the menu |

**What is to be so**

| Line | |
|---|---|
| `Alex sees "You have * coins"` | `*` stands for anything. Behind it, where: `in chat`, `in the action bar`, `sidebar`, `boss bar`, `form`, `menu`, `book`, `player list`, `death screen`, `goodbye` (why they were sent away), `as a title`, `subtitle`, `toast`, `on the button` ([what phones show](#clicks-on-a-phone) for whom a Bedrock player looks at) |
| `Alex does not see "coins"` | |
| `Alex hears minecraft:block.bell.use` | and `does not hear` |
| `Alex sees minecraft:flame particles` | and `does not see`; [your own](#particles-of-your-own) go by their id too |
| `Alex has 3 minecraft:emerald` | that many; `Alex has minecraft:emerald` some, `Alex has no minecraft:emerald` |
| `Alex holds gems:wand` | or `nothing` |
| `Alex is at 5 -60 5` | also `online`, `offline`, `alive`, `dead` |
| `check block 2 -60 0 minecraft:chest` | any condition of `/execute if`; `check not entity @e[type=cow]` |
| `console sees "Hello"` | in the answers to its commands, and in the log |

**Everything else**: `console runs /give Alex minecraft:apple`, `wait 3 seconds` (or `5 ticks`),
`the server restarts` (everybody is gone after it, and what was saved is there), `the server is
updated` (a new version of Flint takes over while everybody stays), and `#` before a remark.

What to know:

- A line that looks waits for it, up to five seconds of the game, and longer while a job or an answer
  from the web is still to come. `does not see` looks for one second. What players see counts from the
  last line in which something was done.
- The world is flat, and the grass is at `y = -61`. Players join in the middle, at `0 -60 0`; what is
  32 blocks around it is there before anybody joins. It is noon, the weather is fine, and no animals or
  monsters come by themselves.
- Time does not take its time: a test goes as fast as it can, and a minute of the game takes a
  fraction of a second. Only while the plugin waits for the web, a job or a line does it go at the
  game's own speed.
- An error in the log fails a test, and so does a command of the console that fails, unless
  `console sees "..."` names it. So a plugin that crashes on the way is noticed.
- Other plugins that yours needs, settings (`flint.toml`, `plugins/<id>/config.toml`), data packs
  and whatever else the server should have go into `tests/server`: every server begins as a copy of
  that folder. The tests run side by side, so a port that a plugin opens is free for only one of
  them.
- The players are not whole games. They are told what a game is told and answer as one of their
  edition would, but nothing is drawn: look at models, pictures and sounds in the game.

The [examples](examples) have tests too: see [`menus/tests`](examples/menus/tests).

### Plugins that go together

A plugin says in `info` what it has to do with others. That is all an owner needs for
putting them together:

```rust
impl Plugin for Shop {
    fn info(info: PluginInfo) -> PluginInfo {
        info.needs("economy", "*")            // does not run without one
            .can_use("claims", "2.1")         // starts after it, if it is there
            .clashes_with("old-shop", "*", "both take over signs")
    }
    // ...
}
```

- **`needs(id, versions)`**: the other one starts first. Without it, or with another
  version, this plugin stays off and the owner reads why. Versions are written as in
  `Cargo.toml`: `"1.2"` is 1.2 or newer but not 2, `">=1.2, <1.5"`, `"*"` any.
- **`can_use(id, versions)`**: the other one starts first if it is there, which
  `server::plugins()` says, with its version. The owner reads when that is one that does not
  fit.
- **`clashes_with(id, versions, why)`**: the two never run side by side. `why` is for the
  owner.
- **`offers(what)`**: a plugin can be needed by what it does instead of by its name. The
  bank example offers `economy`, so a shop that needs `economy` runs with any plugin that
  offers it.
- **`asked_first()`** is for plugins that forbid things (claims, protected blocks) and
  **`asked_last()`** for those that only watch (logs, statistics, maps). Among the others the
  ones that are needed come first, then it goes by the alphabet.
- **`named(name)`**: a name for people, such as `"Ruby Gems"`. The id stays.
- **`updates(from)`**: where newer versions are, see [below](#newer-versions-of-your-plugin).

Everything a plugin adds is under its own id (`gems:ruby`), so two plugins never overwrite
each other's items and blocks. To work together, plugins ask each other: see
[asking another plugin](#asking-another-plugin) and the
[`bakery`](examples/bakery/src/lib.rs), which sells bread for the coins of the
[`bank`](examples/bank/src/lib.rs).

### Newer versions of your plugin

Say in `info` where they are, and whoever has your plugin gets the next one with
`/plugins update`:

```rust
fn info(info: PluginInfo) -> PluginInfo {
    info.updates("github:someone/shop")
}
```

- **`github:owner/name`**: the newest release there that is no draft or pre-release, with the
  plugin's file: `shop.wasm`, `shop-1.4.0.wasm`, or whatever name if it is the only `.wasm`. The
  release's tag is the version (`v1.4.0`, `shop-v1.4.0`). A release may have several plugins, and
  each plugin may have releases of its own.
- **An https address** of a file such as this, on any web site:

  ```json
  {"version": "1.4.0", "file": "shop-1.4.0.wasm", "sha256": "…", "news": "Shops can be rented"}
  ```

  `file` is the plugin's file, seen from there or a whole address. `version` lets Flint tell
  without loading the file, `sha256` is the file's check sum and `news` a few words for the
  owner; all three may be left out. For several plugins in one file, put each under its id:
  `{"shop": {…}, "bank": {…}}`.
- **An https address that ends in `.wasm`**: the file alone. Only `/plugins update` can tell
  whether it is newer.

Versions are compared like those of Cargo: 1.10.0 is newer than 1.9.0. The version inside the
file is the one that counts, so raise it in `Cargo.toml` before you publish.

## What a plugin can do

Everything below works the same for Java and Bedrock players. Names are vanilla Java
names (`minecraft:oak_stairs[facing=east]`, `minecraft:zombie`,
`minecraft:entity.enderman.teleport`), and Flint translates them for Bedrock.

| About | Read |
| --- | --- |
| Hear of things and act | [Events](#events), [Only the changes you need](#only-the-changes-you-need), [Calls](#calls), [Many blocks at once](#many-blocks-at-once), [Whole chunks](#whole-chunks), [Breaking blocks for a player](#breaking-blocks-for-a-player), [Work on other cores](#work-on-other-cores) |
| Commands and texts | [Commands with parts](#commands-with-parts), [Words to click on](#words-to-click-on), [Words that stand for something](#words-that-stand-for-something), [Icons in text](#icons-in-text), [Several languages](#several-languages) |
| What players see | [Menus and the screen](#menus-and-the-screen), [What only one player sees](#what-only-one-player-sees), [Marks on the locator bar](#marks-on-the-locator-bar), [Scenes: the camera and the dark](#scenes-the-camera-and-the-dark), [Pictures and maps](#pictures-and-maps), [Fog for one Bedrock player](#fog-for-one-bedrock-player), [The server list](#the-server-list) |
| Players | [Looking after players](#looking-after-players), [What the anti-cheat finds](#what-the-anti-cheat-finds), [Scores and teams](#scores-and-teams), [Records, borders and finding places](#records-borders-and-finding-places), [Fights](#fights), [Protecting land](#protecting-land), [Disguises](#disguises), [Skins for players](#skins-for-players), [Animations for players](#animations-for-players), [Players see their own body](#players-see-their-own-body), [Clicks on a phone](#clicks-on-a-phone) |
| Items | [Items of your own](#items-of-your-own), [Food, tools, armour and shields](#food-tools-armour-and-shields), [Items held in use](#items-held-in-use), [Larger in the hand](#larger-in-the-hand), [What an item is good for, and what its tooltip says](#what-an-item-is-good-for-and-what-its-tooltip-says), [Enchanting and repairing](#enchanting-and-repairing), [Enchantments of your own](#enchantments-of-your-own), [Recipes](#recipes), [Where things come from](#where-things-come-from) |
| Blocks | [Blocks of your own](#blocks-of-your-own), [Plants and crops](#plants-and-crops), [Trees](#trees), [Liquids of your own](#liquids-of-your-own), [Models that turn and spin](#models-that-turn-and-spin), [Machines](#machines), [Structures that move](#structures-that-move) |
| Mobs and people | [Mobs of your own](#mobs-of-your-own), [Guards and companions](#guards-and-companions), [Pets, young ones and leads](#pets-young-ones-and-leads), [People who are no players](#people-who-are-no-players), [Raids](#raids) |
| The land | [Worlds of your own](#worlds-of-your-own), [Ores and plants in the land](#ores-and-plants-in-the-land), [Templates, trees and structures](#templates-trees-and-structures), [Buildings from other programs](#buildings-from-other-programs), [World generation and other data pack files](#world-generation-and-other-data-pack-files) |
| Changing the game itself | [Loot](#loot), [What is left behind](#what-is-left-behind), [The game's own screens](#the-games-own-screens), [What the game does by itself](#what-the-game-does-by-itself) |
| Sound and looks | [Sounds of your own](#sounds-of-your-own), [Music discs, goat horns and paintings](#music-discs-goat-horns-and-paintings), [Particles of your own](#particles-of-your-own), [Blocks that smoke, spark and hum](#blocks-that-smoke-spark-and-hum), [Files of your own in the resource packs](#files-of-your-own-in-the-resource-packs), [Mods in players' games](#mods-in-players-games) |
| The server and its owner | [Settings for the server's owner](#settings-for-the-servers-owner), [Permissions](#permissions), [Running the server](#running-the-server) |
| Data, other plugins and the network | [A database](#a-database), [Asking another plugin](#asking-another-plugin), [Web requests](#web-requests), [A web site](#a-web-site), [Web sockets](#web-sockets), [TCP lines](#tcp-lines) |
| Ready to read and to copy | [Examples](#examples) |

### Events

Implement any of these `Plugin` methods. Leave out the ones you don't need: Flint stops
sending an event that no plugin handles, so unused events cost nothing.

A method you do write answers `Outcome::Allow` when one event is none of its business.
`Outcome::Unhandled` is what the methods you leave out answer: Flint takes it as "never tell me
of these again".

An event that comes often and matters only at times need not be heard in between.
`server::hear("on_block_hit", false)` stops it from the next one on, whatever its method would say,
and `true` has it come again:

```rust
server::hear("on_block_hit", true)?; // the duel begins: blows on blocks matter now
```

A plugin that starts, or starts anew, hears of everything it has a method for. What was asked for by
itself (timers, forms, commands, settings, answers from the web) can't be stopped this way. `herald`
hears of what shots hit only as long as that is forbidden.

| Method | When | Can cancel |
| --- | --- | --- |
| `on_login` | someone is about to join (name, UUID, edition, address) | `LoginOutcome::Deny(reason)` |
| `on_join`, `on_quit` | a player joined or is leaving | |
| `on_announce` | the server is about to tell everyone that a player joined, left or died (`Announcement`) | yes (nothing is said), or other words (`ChatOutcome::Rewrite`) |
| `on_chat` | a chat message | yes, or rewrite it (`ChatOutcome::Rewrite`), or say how the whole line looks (`ChatOutcome::Format("§6[VIP] Alex§7: §f{message}")`) |
| `on_command`, `on_complete` | one of your commands is used, or tab-completed (Java) | `Cancel` shows the usage |
| `on_player_command` | a player runs any command, vanilla ones too (operators may write those `minecraft:pardon`) | yes |
| `on_block_break`, `on_block_place` | a player breaks or places a block, or pours out a bucket (`face`: the side of the clicked block a new one goes against) | yes |
| `on_block_drops`, `on_entity_drops` | a block that goes, or a mob that dies, is about to drop its items and experience (see [what is left behind](#what-is-left-behind)) | `DropsOutcome::Cancel` (nothing drops), or other drops (`Change`) |
| `on_block_hit` | a player hits a block, which starts to dig it (`face`: the side they hit) | yes (the block stays whole) |
| `on_shown_block_click` | a player clicked on a block that only they are shown (`attack`: with the button that hits) | |
| `on_interact` | a player uses an item or right-clicks a block (`server::clicked()` tells which side, and where on it; for a bucket or a boat used in the air, where it will act) | yes |
| `on_interact_entity` | a player right-clicks a mob or another entity | yes |
| `on_move` | a player moved (every movement packet, so keep it quick) | yes (they are put back) |
| `on_toggle_sneak` | a player starts or stops sneaking | |
| `on_jump`, `on_toggle_sprint` | a player jumped; started or stopped sprinting | |
| `on_toggle_flight` | a player who may fly takes off, or stops flying in the air. With `set_flight` anybody may, so a plugin that lets them and cancels the take-off hears of a second jump in the air | yes (they go on as they were) |
| `on_toggle_glide` | a player starts to glide with an elytra, or has stopped | starting: yes |
| `on_wear` | a player's armour or off hand is another item than before (`was`), whichever way it came to be | |
| `on_item_break` | something a player held or wore is worn out and gone | |
| `on_effect`, `on_effect_end` | a player is about to get an effect, or a stronger one than they have (`source` is the entity that gives it, if one does); one ran out or was taken away | getting one: yes |
| `on_heal` | a player who is hurt is about to get health back (`HealCause`: food, a peaceful world, regeneration or a potion) | `HealOutcome::Cancel`, or another amount (`Change`) |
| `on_experience` | a player is about to get the experience of an orb they picked up | `ExperienceOutcome::Cancel`, or another number (`Change`) |
| `on_swap_hands` | a player presses the swap-hands key (handy for opening a menu) | yes |
| `on_emote` | a Bedrock player does an emote; its id is a UUID (a way to open a menu without a command, where there is no key for it) | yes (others do not see it; the player's own game plays it anyway) |
| `on_drop_item`, `on_pickup_item` | a player throws an item out, or walks over one | yes |
| `on_consume` | a player finishes eating or drinking | yes |
| `on_item_release` | a player lets go of an item they held in use for `ticks` ticks: one of your own that is held, or a bow, a trident, a shield, a meal they did not finish (see [items held in use](#items-held-in-use)) | |
| `on_game_mode_change` | a player's game mode is about to change | yes |
| `on_change_dimension` | a player arrived in another dimension | |
| `on_teleport` | a command, an ender pearl or a chorus fruit is about to put a player somewhere else (`TeleportCause`; portals: `on_portal`) | yes (they stay) |
| `on_sleep`, `on_wake` | a player lies down in a bed, or got up from it | sleeping: yes (they stay up) |
| `on_hold_slot` | a player turned to another slot of the hotbar | |
| `on_hunger` | a player is about to lose a point of food | yes |
| `on_swing` | a player swung their arm at nothing: a click of the attack button with no block or entity in reach (`item` is what they hold; `Player::looking_at` finds what is further away) | |
| `on_blow` | a player swung their arm at somebody or at nothing: whom it struck and how far the weapon had recharged | |
| `on_level_change` | a player's experience level changed | |
| `on_craft` | a player crafted something, at any table that makes things from a recipe (`item` with how many; `recipe` is its id) | |
| `on_make` | a machine made something: a furnace, a smoker, a blast furnace or a campfire cooked, a brewing stand brewed, a crafter crafted (`used` and `made` are the items; once for each time) | |
| `on_prepare_make` | one of those machines is done and about to give what it made (see [what the game does by itself](#what-the-game-does-by-itself)) | `MachineOutcome::Cancel` (it makes nothing and starts anew), or other items (`Change`) |
| `on_enchant` | a player enchanted an item at an enchanting table | |
| `on_prepare_enchant` | an enchanting table is about to offer a player something for the item in it (see [what the game does by itself](#what-the-game-does-by-itself)) | `EnchantOutcome::Cancel` (it offers nothing), or other offers (`Change`) |
| `on_item_wear` | something a player holds or wears is about to wear down by `amount`, with `left` until it breaks | `AmountOutcome::Cancel` (it does not), or another amount (`Change`) |
| `on_trade` | a player bought something from a villager or a wandering trader | |
| `on_advancement` | a player finished an advancement (its id, and its title when it has a place on the screen) | |
| `on_open_container`, `on_close_container` | a player looks into a block or an entity: a chest, a furnace, a cart, a villager's trades (`screen` is the game's name for it, `minecraft:generic_9x3`); or closed that screen | opening: yes (it stays shut) |
| `on_move_items` | a player is about to move items on a screen of the game's, their own inventory too (`changes` are the slots that will hold something else; see [the game's own screens](#the-games-own-screens)) | yes (nothing moves) |
| `on_prepare_result` | something is about to come out of a crafting grid, an anvil or another work block (see [the game's own screens](#the-games-own-screens)) | `MadeOutcome::Cancel` (nothing does), or something else (`Change`) |
| `on_hopper_move` | a hopper, a cart with a hopper or a dropper is about to move an item from one block or entity into another | yes (it stays, and a hopper asks again after its usual pause) |
| `on_damage` | a player is about to be hurt (`cause` is the vanilla damage type, `amount` is before armor) | `DamageOutcome::Cancel`, or another amount (`Change`) |
| `on_shield_block` | a player's raised shield, vanilla's or a plugin's, is about to stop `amount` of a hit (`on_damage` came before) | yes (the hit goes past the shield, which takes no harm) |
| `on_player_drops` | a player died and is about to drop what they had (see [what is left behind](#what-is-left-behind)) | `PlayerDropsOutcome::Cancel` (they keep it all), or some of it (`Change`) |
| `on_dying` | a player or a mob is about to die (`totem`: what would save them; see [fights](#fights)) | `DyingOutcome::Save` (they live on), or `Die` in spite of a totem |
| `on_knockback` | a blow or a shot is about to throw a player or a mob back (`push` is what it adds to their speed; see [fights](#fights)) | `KnockbackOutcome::Cancel` (they stay), or another push (`Change`) |
| `on_ignite` | a player or a mob that did not burn is about to (`FireCause`: flames, lava, the sun, a blow, a shot, lightning) | `AmountOutcome::Cancel`, or for longer or shorter (`Change`) |
| `on_death`, `on_respawn` | a player died (`Player::killer` tells by whose hand) or came back | |
| `on_entity_spawn` | a mob, dropped item, projectile or other entity appears (mobs that spawn by themselves and items are asked about together at the end of the tick, before anybody sees them) | yes |
| `on_entity_damage`, `on_entity_death` | a mob is about to be hurt (by a player, a mob, an explosion, a fall, fire, lava or drowning), or died (with its killer) | damage: `Cancel`, or another amount (`Change`) |
| `on_target` | a mob goes after someone now | yes (it leaves them alone, and asks again after five seconds at the earliest) |
| `on_arrive` | a mob or a person is where `walk_to` sent it, or at a place of its rounds (`there` is false when it gave up on the way): see [guards and companions](#guards-and-companions) | |
| `on_transform` | a mob is about to turn into another: a villager into a zombie villager, a pig struck by lightning, a zombie under water, a tadpole that grows up (`into` is the kind) | yes (it stays what it is, and asks again after five seconds at the earliest) |
| `on_item_despawn` | an item has lain on the ground for five minutes and is about to vanish | yes (it lies there for another five) |
| `on_mount`, `on_dismount` | a player or a mob is about to get on something, or got off | getting on: yes |
| `on_plate_press` | somebody or something is about to press a pressure plate, vanilla's or a plugin's (a player comes as an entity of the kind `minecraft:player` with their player id) | yes (it stays up, and asks about the same one again after a second) |
| `on_fluid_touch` | somebody or something is in a [liquid of a plugin's own](#liquids-of-your-own): within half a second of getting in, and every half second while they stay (`eyes`: in over their head) | |
| `on_tame` | a player tamed an animal | |
| `on_breed` | two animals had a young one, or laid eggs (`player` fed them) | (cancel the young one's `on_entity_spawn`) |
| `on_lead` | a player is about to put something on a lead, to tie it to a fence or another mob, or to take the lead off ([pets and leads](#pets-young-ones-and-leads)) | yes |
| `on_lightning` | lightning is about to strike, from a storm or a trident with Channeling | yes (no bolt, no fire, no charged creeper) |
| `on_bell` | a bell is about to ring: a player clicked on it or shot at it, a villager warns of a raid, or redstone does it (`by` is none) | yes (nobody hears it) |
| `on_note` | a note block is about to play: which note on which instrument, and the player who clicked or hit it (none: redstone) | yes (it is silent) |
| `on_raid` | a [raid](#raids) begins, sends a wave, is won, lost or called off | that a player's omen starts one: yes |
| `on_ban` | somebody was banned or their ban was lifted, by a command, a plugin or a tool that manages the server | |
| `on_allow` | somebody was put on the allow list (whitelist), or taken off it | |
| `on_operator` | somebody became an operator, is one of another level now, or is none any more | |
| `on_suspicion` | the server's anti-cheat finds something wrong with a player, maybe many times a second (see [What the anti-cheat finds](#what-the-anti-cheat-finds)) | `SuspicionOutcome::Cancel` (it does not happen), or `LetThrough` |
| `on_weather_change` | the weather is about to turn: by itself, by a command, or after a night's sleep | yes (it stays as it is) |
| `on_fish` | a player reels in a catch | `FishOutcome::Cancel` (an empty hook), or another item (`Replace`) |
| `on_fish_wait` | a bobber starts to wait for a fish (`ticks`, with Lure counted) | another wait (`FishWaitOutcome::Change`) |
| `on_launch` | a player or a mob shot or threw a projectile, which is on its way (change its speed or its data right there) | yes (it is gone) |
| `on_projectile_hit` | an arrow, trident, snowball or other projectile hit a block or an entity (`ProjectileHit`) | it flies on through the entity as if nobody were there; a block does nothing (a target gives no signal, a pot does not break), but still stops it, and a potion, an egg, a pearl or a wind charge breaks without doing anything |
| `on_portal` | a player, mob or item is about to go through a portal (`to` is where it leads) | yes (it stays) |
| `on_portal_open` | a portal is about to be made: somebody lit its frame, or needs one at the other end (`blocks` are all that change for it) | yes |
| `on_sign_change` | a player finished writing on a sign | yes, or other lines (`SignOutcome::Rewrite`) |
| `on_book_sign` | a player is signing a book and quill | yes (it stays a book and quill) |
| `on_explode` | something is about to explode | `Cancel`, or `KeepBlocks` (hurts, breaks nothing) |
| `on_push` | a blast, a wind charge or a mace's smash is about to push somebody or something, hurt or not | yes (it stays where it is) |
| `on_block_change` | a block is about to change by itself (see below); say which ones with `hear_changes` | yes |
| `on_tree_grow` | a sapling, a mushroom or a fungus is about to turn into a tree (`blocks` are all that will change; `player` used bone meal on it) | yes (it stays, and tries again some other time) |
| `on_piston` | a piston is about to push or pull blocks (`blocks` are where they are now) | yes (nothing moves) |
| `on_dispense` | a dispenser or dropper is about to fire an item | yes (the item stays) |
| `on_redstone` | a plugin's block now gets a different redstone power from the blocks around it (`power`, and `was` before; see [blocks](#blocks-of-your-own)) | |
| `on_contents_change` | the items in a plugin's block that holds some changed: a hopper, a player or a command did it (once a tick; also when its chunk comes into play with items in it; see [blocks](#blocks-of-your-own)) | |
| `on_structure_arrive` | a moving structure got to where `move_structure` sent it (see [structures](#structures-that-move)) | |
| `on_structure_click` | a player clicked, with either button, on a block of a moving structure that can be clicked on (see [structures](#clicks-and-chests-on-the-way)) | |
| `on_structure_shot` | an arrow, trident, snowball or other projectile hit a block of a solid moving structure (see [structures](#shots-and-hoppers)) | it flies on through that structure |
| `on_chunks_ready` | chunks the plugin asked for with `hold_chunks` are all there, with who lives in them (only that plugin hears of it) | |
| `on_followed_blocks` | blocks the plugin follows with `follow_blocks` came, went or turned, whatever did it, or the land they are in came into play or left it (only that plugin hears of it; see [where your machines are](#where-your-machines-are)) | |
| `on_chunk_load`, `on_chunk_unload` | a chunk came into play because a player came near (`new` when it was just made), or left play | |
| `on_settings_change` | the owner changed [settings](#settings-for-the-servers-owner) of this plugin, in the file or in the game: their names (only that plugin hears of it) | |
| `on_form_response` | a player answered or closed a form the plugin showed (see below) | |
| `on_menu_click`, `on_menu_close` | a player clicked a slot of an item menu the plugin showed, or the menu went from their screen | |
| `on_menu_take`, `on_menu_change` | a player is about to take what is in a `take_only` slot of such a menu; they changed what is in its open slots | `on_menu_take` |
| `on_timer` | a task from `server::schedule` is due | |
| `on_job_done`, `on_job_progress` | a job the plugin started on another core is over, or says how far it is (see [work on other cores](#work-on-other-cores)) | |
| `on_message` | another plugin published a message | |
| `on_plugin_stop` | another plugin stopped or starts anew while this one goes on (see [when another plugin stops](#when-another-plugin-stops)) | |
| `on_mod_message` | a mod in a Java player's game said something on a channel the plugin opened (see [mods in players' games](#mods-in-players-games)) | |
| `on_ask` | another plugin asks this one something and waits for the answer (see [asking another plugin](#asking-another-plugin)) | `Reply` is the answer |
| `on_http_response`, `on_socket`, `on_tcp` | an answer to a web request, or news from a web socket or a TCP line (see [web requests](#web-requests)) | |
| `on_offer_taken` | a player took an offer of the trade screen the plugin opened (see [trade screens](#trade-screens)) | |
| `on_place_found` | the nearest structure or biome a plugin looked for (see [records, borders and finding places](#records-borders-and-finding-places)) | |

Return `Outcome::Allow` to let it happen or `Outcome::Cancel` to stop it. When several
plugins handle the same event, they are asked in file-name order and the first `Cancel`
wins.

What cannot be cancelled is told a moment later, when the plugins have their turn in the
same tick or the next: the player or the entity is as it was when it happened, and the
world as it is by then. What a plugin does itself (its teleports, `set_weather`, seats it
puts someone on) does not ask any plugin.

`on_block_change` is how a plugin controls what the world does on its own. It carries the
block before and after and a `BlockCause`:

| Cause | Examples |
| --- | --- |
| `RandomTick` | crops and saplings growing, fire spreading, ice melting, leaves decaying |
| `BlockTick` | redstone parts switching, fire burning out, furnaces lighting, farmland drying |
| `Fluid` | water and lava flowing or drying up |
| `Entity` | sand landing, an enderman taking a block, a mob or a player trampling crops, boots that freeze water |
| `Explosion` | each block an explosion breaks |
| `Deed` | what a player does further away than where they clicked: plants from bone meal, a sponge's water, a dragon egg that jumps |
| `Piston`, `Other` | pistons, commands and everything else: reported, but not cancellable (stop a piston with `on_piston`) |

Blocks that players break or place come through `on_block_break` and `on_block_place`
instead, and blocks a plugin changes are not reported back to plugins. To know where all blocks of
a kind are, whatever put them there, [follow them](#where-your-machines-are).

`server::get_origin()` tells, inside such an event, what is behind it: `block` is the block whose turn
it is (the water that flows on, the fire that spreads, the catalyst under the sculk) and `entity` whoever
does it (the player who walks over the farmland, the mob, or for an explosion the player who lit the
TNT). See [protecting land](#protecting-land).

### Only the changes you need

A busy world changes dozens of blocks in every tick. A plugin with an `on_block_change` is asked about each of
them, and each waits for its answer; parts of the world that could go on side by side on several cores
wait for each other too. Most plugins want to know of a few. Say of which, and the others cost nothing:

```rust
fn enable() -> Result<Self, String> {
    server::hear_changes(&[
        // Water or lava is about to turn into stone, wherever that is.
        ChangeRule::after(["minecraft:stone", "minecraft:cobblestone"]).caused_by([BlockCause::Fluid]),
        // One of this plugin's lamps went, or was lit or put out. It is enough to know that.
        ChangeRule::before(["gems:*"]).with_turns().afterwards(),
        // Whatever happens at the spawn.
        ChangeRule::any().with_turns().within(BlockPos::new(-50, -64, -50), BlockPos::new(50, 319, 50)),
    ])?;
    Ok(Self::default())
}
```

- `on_block_change` then comes for a change that fits any one of the rules, and can stop it as before. A change fits a
  rule when all that the rule says is so: what the block was (`before`), what it turns into (`after`, or
  `into_one_of` for a rule that has a `before` already), why (`caused_by`) and where (`within`, once for each place).
- Kinds are ids of blocks, tags (`#minecraft:beds`) and all blocks of a plugin (`gems:*`). A block that goes turns
  into `minecraft:air`, or into the water it stood in.
- A change of the state alone, such as a crop that grows, a wire whose power changes or a lamp that is lit, fits only a rule
  with `with_turns()`.
- **`afterwards()`** belongs on each rule that is not there to stop something. The change is told at the end of the
  tick then, with all others of that tick and in their order, and nothing in the world has to wait for your
  plugin. It cannot be cancelled any more, the world is already as it is after that tick, and `get_origin()` knows
  nothing of it. A change that fits a rule without it as well is only asked about.
- Another call takes the place of the one before, so change the rules whenever something else matters: a plugin that
  protects land gives the places there are now. Thousands of them cost no more than one. With no rules
  (`&[]`) you are asked about nothing.
- A plugin that never calls this is asked about everything, as always. After an answer `Outcome::Unhandled`, which
  ends the event for good, a call to `hear_changes` begins it anew.

### Breaking blocks for a player

An axe that fells the whole tree breaks many blocks for one the player dug. With
`break_block` nobody would hear of the others: a plugin that protects land would only be
asked about the first. `Player::break_block` breaks a block as if the player had just dug it:

```rust
fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
    if player.sneaking && server::has_tag(TagKind::Block, &block, "minecraft:logs") {
        for log in the_trunk_above(pos) {
            let _ = player.break_block(log); // an error says why they could not
        }
    }
    Outcome::Allow
}
```

- Every other plugin hears `on_block_break` for each block and can cancel it. Yours does not
  hear of those it asked for, so the code above does not start again at every log.
- The drops, the experience and the wear are those of what the player holds, and the
  statistics count the blocks. If the tool breaks on the way, the rest is dug with an empty
  hand: ask for no more blocks than the tool will last where that matters.
- It is done at the end of the tick, in the order you asked, not during the call.
- For a machine there is no player: that is `break_block`.

A few of the newer events, from the warden example:

```rust
fn on_sign_change(&mut self, _player: Player, _pos: BlockPos, _front: bool, lines: Vec<String>) -> SignOutcome {
    if lines.iter().any(|l| l.contains("darn")) {
        return SignOutcome::Rewrite(lines.iter().map(|l| l.replace("darn", "d*rn")).collect());
    }
    SignOutcome::Allow
}

fn on_piston(&mut self, _pos: BlockPos, _direction: Direction, _extending: bool, blocks: Vec<BlockPos>) -> Outcome {
    // Nothing pushes or pulls an emerald block.
    if blocks.iter().any(|&b| server::get_block(b) == "minecraft:emerald_block") {
        return Outcome::Cancel;
    }
    Outcome::Allow
}

fn on_chunk_load(&mut self, chunk: ChunkPos, new: bool) -> Outcome {
    info!("chunk {} {} is in play{}", chunk.x, chunk.z, if new { " (just made)" } else { "" });
    Outcome::Allow
}
```

A chunk is in play while a player is near enough for its mobs to move: that is when
its mobs, items and other entities are in the world.

### Calls

All in `flint_plugin::server`, with helpers on `Player`, `Entity`, `ItemStack`,
`Location` and `BlockPos`. Every position names its dimension (`Dimension::Overworld`,
`Nether`, `TheEnd`, one that a data pack adds, or a [world of the plugin's
own](#worlds-of-your-own)), and calls work in any of them.

- **Dimensions:** `dimensions` lists the ones the world has, each with its id
  (`minecraft:the_nether`, `mypack:moon`), the lowest and highest y a block can have, whether
  it has a sky or a ceiling, and how many blocks of the overworld one of its blocks stands
  for. `Dimension::named("mypack:moon")` finds one by its id, `location.dimension.id()` gives
  the id back and `.info()` the rest. Three things to know:
  - A data pack's dimension is `Dimension::Other` with a number that holds until the server
    stops. **Save the id, never the number** (the warden example's homes do).
  - Don't count on -64 to 319: the Nether and the End differ, and a data pack may go from
    -2032 to 2031. Ask `info()`.
  - A `match` on `Dimension` needs an arm for `Dimension::Other(_)`, and one of vanilla's
    three may be missing from a world: then `info()` is `None`.

  ```rust
  let here = player.location.dimension;
  if let Some(d) = here.info() {
      player.send_message(&format!("{} goes from {} to {}", d.id, d.lowest, d.highest));
  }
  ```

- **Players:** `online_players`, `get_player`, `find_player`, `player_by_uuid`, `kick`,
  `teleport` (also across dimensions), `set_game_mode`, `set_health`, `set_food`,
  `add_exhaustion` (tires them, which costs hunger), `set_experience`, `give_experience`,
  `set_frozen_ticks`, `breath`, `set_breath`, `absorption` (golden hearts), `set_absorption`,
  `rest_after_hurt`, `set_rest_after_hurt` ([fights](#fights); all of them for mobs too), `ping`, `language` (see [Several languages](#several-languages)).
  `Player::looking_at(range)`, `target_block` and `target_entity` tell what they point
  at.
- **One player at a time:** `set_flight` and `get_flight`, `hold_still`, `hide_player`, `show_player`,
  `can_see` and `set_unnoticed_by`, `set_player_time` and `set_player_weather`, `set_list_name`,
  `set_list_order`, `set_name_tag`,
  `open_inventory`, `open_workstation`, `open_disposal`, and `known_players` and
  `get_away_player` for those who are not here: see "Looking after players" below.
- **Who may come in, and the server's settings:** `bans`, `add_ban`, `lift_ban`, `allow_list`,
  `set_allowed`, `operators`, `set_operator`, `player_address`, `server_setting` and
  `set_server_setting`: see "Running the server" below.
- **What the game counts, and where things are:** `statistic` and `set_statistic`,
  `advancements`, `get_advancement`, `grant_advancement` and `revoke_advancement`,
  `respawn_point`, `player_border` and `set_player_border`; `find_place`, `set_biome`, `light`,
  `roll_loot`, `get_border` and `set_border`: see "Records, borders and finding places" below.
- **Text:** `broadcast`, `send_message`, `send_action_bar`, `send_title`, and `reply` to
  answer whoever ran the current command (a player or the console). Text is a plain string
  with `§` color codes (`flint_plugin::color` has them), which both editions show.
  `send_parts` and `broadcast_parts` send words that can be clicked on: see "Words to click
  on".
- **The server list:** `set_server_list` has it say something else than `flint.toml` does.
- **Scores and teams:** `set_objective`, `show_objective`, `set_score`, `add_score`,
  `scores`, `set_team`, `join_team`, `team_of` and the rest: see "Scores and teams" below.
- **The screen:** `show_form` and `close_form`, `show_menu`, `set_menu_item` and
  `close_menu`, `open_trades` and `set_trades`, `set_boss_bar` and `remove_boss_bar`, `set_sidebar` and `clear_sidebar`,
  `set_tab_list`, `show_toast`, `show_book`: see "Menus and the screen" below.
  `show_picture`, `show_full_picture`, `new_map`, `draw_map`: see "Pictures and maps" below. `set_mark` and
  `remove_mark`: see "Marks on the locator bar" below. `move_camera`, `release_camera` and
  `fade_screen`: see "Scenes: the camera and the dark" below. `icon`
  gives the text that shows a picture of the plugin's own: see "Icons in text".
- **Items:** `give_item`, `take_item`, `inventory` and `set_slot` (hotbar 0-8, main 9-35,
  armor 36-39, offhand 40), `held_slot` and `set_held_slot` (which of the hotbar's nine is in the hand), `ender_chest` and `set_ender_slot`, `drop_item` (an item lying
  in the world), `learn_recipe`, `forget_recipe` and `knows_recipe` (the recipe book). An `ItemStack` carries a custom name, lore, enchantments and damage, and
  every other data component as text, so a plugin can keep its own data on an item.
  `item_in_use`, `wear_item`, `set_item_cooldown` and `item_cooldown` are about using
  items, `shoot` is about what flies from them: see [items held in use](#items-held-in-use).

  ```rust
  let sword = ItemStack::new("minecraft:diamond_sword", 1)
      .named("§6Excalibur")
      .lore("§7Forged by a plugin")
      .enchant("minecraft:sharpness", 5)
      .components("{\"minecraft:custom_data\":{quest:3}}");
  player.give_stack(&sword)?;
  ```
- **Entities:** `entities(dimension)`, `entities_near(center, radius)`, `get_entity`,
  `entity_by_uuid`, `spawn_entity(kind, at, data)` (any vanilla entity or a mob of a plugin's own, with optional NBT such as
  `{CustomName:"Rex",NoAI:1b}`), `remove_entity`, `damage`, `set_health`, `teleport`,
  `velocity`, `set_velocity` and `add_velocity` (on top of how it moves already: a player
  who walks goes on walking; a boat or animal a player steers is moved by that player's
  game, which is told of the throw and carries it out), `on_ground`, `set_on_fire` and `fire_ticks`, `eye_location`,
  `set_entity_name`, `entity_data` and `merge_entity_data` (the entity's NBT, as `/data`
  shows it). `equipment` is what a mob holds and wears, and
  `set_equipment` changes one slot of it, with the chance that it drops:
  `server::set_equipment(id, EquipmentSlot::Head, Some(&ItemStack::new("gems:ruby_helmet", 1)), Some(0.0))`.
  `spawn_reason` says why a mob is there (`natural`, `spawner`, `spawn_item_use`), so that
  `on_entity_spawn` can leave spawners alone and a mob from a spawner gives no experience,
  however often its chunk was put away meanwhile. A dropped item's `Entity` carries its stack in
  `item` (a plugin item keeps its own id), and `set_item_entity` changes that stack in
  place (count 0 removes it). `play_animation` and `stop_animation` (or `Entity::play`)
  move a mob with a shape of its own. `spawn_model`, `pose_model` and `spin_model` put models of
  your own into the world and turn them (see [models](#models-that-turn-and-spin)).
- **Telling mobs what to do:** `walk_to`, `is_walking`, `stop_walking`, `look_at`,
  `swing_arm`, `attack_target` and `set_attack_target`; `attribute` and `set_attribute` for
  the strengths of mobs and players: see [mobs of your own](#mobs-of-your-own).
  `enchantment` of a player or an entity is the level of one on what they hold and wear.
- **Mobs and persons with a job:** `Entity::set_task` has them follow somebody, stay near a place, walk
  their rounds or keep away from others; `Entity::set_fighter` says whom they fight, and how: see
  [guards and companions](#guards-and-companions).
- **Whose a mob is, and what it is like:** `Entity::mob`, `belongs_to`, `set_owner`, `set_sitting`, `set_baby`,
  `set_in_love`, `set_lead`, `set_thinks`, `set_stays`, `set_saddle` and `set_body_gear`: see
  [pets and leads](#pets-young-ones-and-leads).
- **People who are no players:** `Npc::new("Otto").spawn(at)` puts somebody into the world
  with a skin of your own or a player's, `Entity::npc` and `set_npc` read and change them:
  see [people](#people-who-are-no-players).
- **Clicks on phones:** `set_touch_button` of an entity or a player says what stands on the button with
  which players on touch screens click on them: see [clicks on a phone](#clicks-on-a-phone).
- **Raids:** `Raid::all`, `Raid::start` and `stop`: see [raids](#raids).
- **Disguises:** `Player::disguise` makes a fox, a mob of your own or somebody else of a player,
  for everybody but themself: see [disguises](#disguises).
- **Skins:** `Player::set_skin` gives a player another skin, one of your own or anybody else's, for
  everybody and themself: see [skins for players](#skins-for-players).
- **Riding:** `mount(entity, vehicle)` seats a player or mob on any entity that takes
  riders (a display or a model of your own too), `dismount` gets it off, `vehicle` and
  `passengers` say who rides what. `held_keys(player)` gives the movement keys a rider
  holds (forward, backward, left, right, jump, sprint) on both editions, so a plugin can
  steer a vehicle of its own: read them each tick and `teleport` the vehicle; the riders
  come along. Sneaking always gets a player off. (The gems example's `/gems ride`.)
- **Controls:** `held_keys` tells the keys of a player on foot too, and `p.hold_still(true)`
  keeps those keys from moving them. So a player can stand at a machine and steer it: hold
  them still, read the keys each tick, and let them go with `p.hold_still(false)`. They look
  about, click and use things meanwhile, and what pushes or carries them still does. In deep
  water a Java player still swims, slowly. (The gems example's `/gems steer`.)
- **Effects:** `add_effect`, `remove_effect`, `clear_effects`, `effects`, for players and
  mobs (`Effect::new("minecraft:speed", seconds, amplifier)`).
- **Blocks:** `get_block` (air where the land is still to be made; `is_loaded` tells), `set_block`,
  `set_block_property`, `break_block` (with or without drops),
  `block_data` and `merge_block_data` (signs, spawners and other block entities),
  `container` and `set_container_slot` (chests, barrels, hoppers, furnaces, jukeboxes,
  campfires, bookshelves, shelves, pots and lecterns, and blocks of your own that hold
  items),
  `insert_item` and `extract_item` (as a hopper does; see [machines](#machines)),
  `highest_block`, `biome`, `is_loaded`, `load_chunk` (asks for a chunk nobody is near; it
  is there a moment later), `hold_chunks` and `release_chunks` (keep them loaded; see
  [worlds](#chunks-that-stay-loaded)), `hear_changes` (which changes of blocks to be asked
  about; see [only the changes you need](#only-the-changes-you-need)), `follow_blocks` (hear of every block of some kinds,
  wherever it is; see [where your machines are](#where-your-machines-are)), `fill_blocks` (a whole box at once, up to 32,768
  blocks), `redstone_power` (the power a block there would receive, 0 to
  15), `set_redstone_output` (the signal a block of your own gives off),
  `set_side_redstone_output` and `side_redstone_power` (the same for one side only, as a
  repeater gives from its front and hears its back),
  `block_hardness` and `get_block_info` (hardness, tool, light and more of any block or
  state), `block_boxes` (the boxes it is made of: what one bumps into, or what one aims at),
  `break_block_as` (see [below](#breaking-blocks-for-a-player)), `show_cracks`, `clicked` (the side of a block being clicked),
  `other_half` (where the rest of a bed, a door, a large chest is). Many blocks at once:
  `read_blocks` and `set_blocks` (see [below](#many-blocks-at-once)); files of WorldEdit, Litematica and
  others: `read_building`, `write_building` (see [below](#buildings-from-other-programs)); `read_chunk`,
  `changed_chunks`, `saved_chunks` (see [whole chunks](#whole-chunks)).
- **Tags:** `has_tag(TagKind::Block, &block, "minecraft:logs")` and `tag_members`, for
  blocks, items, entity types, fluids, biomes and damage types, with what the server's data
  packs changed.
- **Water and lava:** `get_fluid` (what is at a position, how high it stands and which way
  it pushes), `take_fluid` and `place_fluid` (as a bucket does): see [machines](#machines).
- **Structures that move:** `lift_structure`, `spawn_structure`, `drive_structure`,
  `move_structure`, `land_structure`, `get_structure`, `structure_blocks`, `structures`:
  blocks that move and turn as one, also to stand on and ride (`set_structure_solid`,
  `structure_standing`), with clicks on them (`set_structure_clicks`,
  `raycast_structures`), changes to them (`StructurePos::set_block`) and what they hold
  (`StructurePos::items`, `insert`, `extract`; see [structures](#structures-that-move)).
- **Lines:** `raycast(start, direction, distance, stops, ignore)` finds the first block or
  entity on a line, with the point where it meets it and the side of the block.
- **World:** `time_of_day` and `set_time_of_day`, `game_time`, `get_weather` and
  `set_weather`, `game_rule` and `set_game_rule`, `spawn_location` and `set_spawn_location`,
  `explode`, `strike_lightning`, `play_sound`, `stop_sound`, `spawn_particle` (the game's, or
  [your own](#particles-of-your-own)), `set_block_effects` ([blocks that smoke, spark and
  hum](#blocks-that-smoke-spark-and-hum)).
- **Server:** `get_server_info` (versions, seed, view distance, player limit) and
  `plugins` (what else is loaded).
- **Commands:** `register_command` (or the `Command` builder) adds a command to both
  editions' command lists; with [forms](#commands-with-parts) the game reads, completes and
  checks its parts. `op_level(n)` hides it from players below that operator level;
  `permission("myplugin.node")` lets the server's owner decide who may use it instead
  (see "Permissions" below). `run_command` runs any command as the console and returns
  its output. `run_command_as` runs one as a player. (`/plugins` and plugins' commands run
  after the call that asked for them.) Where a plugin has a command of the same name as one of the
  game's, that is the one that runs: if your plugin has a `/pardon`, `run_command("pardon Alex")` is
  your own again. `run_command("minecraft:pardon Alex")` is always the game's, also behind
  `execute ... run`. (The console and operators can type it so too, others cannot.)
- **Time:** `schedule(delay, period)` in ticks (20 a second), `cancel_task`,
  `current_tick`. Timers also run while nobody is online.
- **Saved data:** `flint_plugin::storage` is a key-value store that survives restarts
  (`storage::set("home/<uuid>", "...")`, `get`, `get_as::<u32>`, `delete`, `keys(prefix)`).
  Flint keeps it in `plugins/<id>/storage.json`. For anything bigger, `std::fs` works
  inside the plugin's own data folder, `plugins/<id>/`, which the plugin sees as `/`.
  Data with more shape goes into the plugin's own SQL database: see
  "A database" below. What belongs to one block or entity is best kept there, with
  `pos.set_data(key, value)`: see ["Blocks that keep data"](#blocks-of-your-own).
- **What the owner can set:** `settings::toggle("welcome")` and the like: see
  [settings for the server's owner](#settings-for-the-servers-owner).
- **The network:** web requests to the hosts the server's owner allowed the plugin: see
  "Web requests" below; [web sockets](#web-sockets) and [TCP lines](#tcp-lines), also from
  outside to a port of the plugin's own; and a web site: see "A web site" below.
- **Work on other cores:** `start_job(name, input)` has long work done beside the game: see
  [work on other cores](#work-on-other-cores).
- **The plugins folder:** `plugin_standings` lists every plugin in it, also those that are
  switched off or cannot run and why, each with its file and its commands, and
  `plugin_problems` says what else the owner should know. A plugin for the owner switches
  them with `run_command_as(player, "plugins off gems")`: the player needs the level for it as
  always, and the plugins that need that one stop too.
- **Other plugins:** `ask(who, question, details)` asks one of them and has the answer at
  once, `publish(topic, payload)` tells all of them something (`on_message`): see
  [asking another plugin](#asking-another-plugin).
- **Words in texts:** `words::fill_in` puts in what stands for `{player}` or `{bank.balance}`,
  whoever knows it: see [words that stand for something](#words-that-stand-for-something).
- **Logging:** `info!`, `warn!`, `error!` write to the server log, labelled with the
  plugin's id.

### Commands with parts

A command that says how it is written is shown, completed and checked by the game, on both
editions, before the plugin hears of it:

```rust
Command::new("warp")
    .description("Go to a place by its name")
    .form([part::name("name", "places")])
    .form([part::name("name", "places"), part::players("who")])
    .register()?;

fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
    let given = Command::given();
    let Some(place) = self.place(given.text("name").unwrap_or_default()) else {
        server::refuse("There is no such warp");
        return Outcome::Allow;
    };
    for p in given.players("who") { p.teleport(place); }
    Outcome::Allow
}
```

Each `form` is one way to write it, made of parts that each have a name of their own, words included.
`form([])` is the command alone. A line that fits no form is refused with the game's own words ("Expected
whole number") and never reaches the plugin.

| Part | Typed | `given.` |
| --- | --- | --- |
| `word("give")` | this very word | `has("give")` |
| `choice("colour", &["red", "blue"])` | one of these words | `text` |
| `yes_no("on")` | `true`, `false` | `yes_no` |
| `whole("count", 1..=64)`, `number("chance", 0.0..=1.0)` | a number between the two | `whole`, `number` |
| `time("for")` | `90s`, `2d`, `40` (ticks) | `whole`, in ticks |
| `player("to")`, `players("who")` | a name, `@p`, `@a[level=5..]` | `player`, `players` |
| `entity("what")`, `entities("which")` | the same, and `@e[type=cow]` | `entity`, `entities` |
| `position("where")`, `block_position("at")` | `10 64 -3.5`, `~ ~1 ~`, `^ ^ ^5` | `position`, `block_position` |
| `item("item")`, `block("block")` | `diamond`, `gems:ruby`, `oak_stairs[facing=east]` | `item`, `block` |
| `dimension("world")` | `the_nether`, `arenas:plots` | `dimension` |
| `name("warp", "places")` | a word or `"several words"`, completed from a list of yours | `text` |
| `text("title")`, `rest("reason")` | a word or `"several words"`; everything to the end of the line | `text` |

- **Players who are not here** are no answer to `player`: the game says so by itself. A plugin that
  wants the names of people who are away takes `text` or `name`. Selectors such as `@a` are for
  operators of level 2 and up, as in the game's own commands.
- **Lists of names:** `server::set_command_names("places", &names)` says what `name("...", "places")` is
  completed with. Set it again whenever it changes: Bedrock players' lists follow within two seconds.
  It is only an offer: the plugin says whether there is such a name.
- **`text` and `rest`** are completed by the plugin itself, in `on_complete` (Java only).
- **Refusing:** `server::refuse("why")` tells the player so in red, and the command counts as failed for
  command blocks, functions and `/execute store success`. `server::reply` is the answer of one that
  worked.
- **The place:** `server::command_place()` is where the command is used: at the player's feet, on a
  command block, or where `/execute at` puts it. `~ ~ ~` means the same place.
- Bedrock lists what fits its own command screen: a name, a number, a choice, a player. For the
  rest (items with components, times) it shows a field for text, and Flint reads the line as ever.

Plugins' commands, with forms or without, work wherever commands do: `/execute as @a run warp home`,
command blocks, functions of data packs, `/schedule`. There the sender is the player the command is
run as, or else the console. The answer goes to whoever typed the command; a command block keeps it
as its last output, and in a function nobody reads it. When a plugin's command has the name of one of the game's, players and the console get the
plugin's; data packs and command blocks, which were written for the game's, keep that one, and reach
the plugin's as `<plugin>:<command>`. The example `warps` has a command with every kind of part.

### Asking another plugin

Plugins offer each other services without sharing code. One asks:

```rust
match server::ask("economy", "take", &format!("{} 30 a new sign", player.uuid))? {
    Some(left) => player.send_message(&format!("Paid. You have {left} coins left.")),
    None => { /* nobody here knows that question */ }
}
```

and the other one answers, while the first one waits:

```rust
fn on_ask(&mut self, from: String, question: String, details: String) -> Reply {
    match question.as_str() {
        "balance" => self.balance(&details).into(), // a Result<String, String> is an answer
        _ => Reply::Pass,                           // not mine
    }
}
```

- `who` is a plugin's id, or something it `offers` (above). If several offer it, they are asked in
  the order they started until one answers.
- `Ok(Some(answer))`: it was answered. `Ok(None)`: nobody by that name runs here or knows the
  question (say [`needs`](#plugins-that-go-together) if you cannot do without the other one).
  `Err(why)`: it refused (`Reply::Refuse`).
- Questions, details and answers are text, up to 1 MiB each: words, numbers or JSON, as the two
  agree. Say in your plugin's own guide which questions it answers.
- Nothing else happens in the game until the answer is there, so answer from what you know. The
  time an answer takes counts for the one who answers, not for the one who waits.
- The one who is asked may ask others, four deep. A plugin that is busy cannot be asked: if A asks
  B, B cannot ask A back meanwhile, and gets an error.
- `publish(topic, payload)` is for news that is nobody's in particular: every other plugin hears
  it in `on_message` a moment later, and nobody answers.

Plugins that offer the same thing should answer the same questions. For **`economy`** these are
the ones the [`bank`](examples/bank/src/lib.rs) answers. Amounts are whole numbers:

| Question | Details | Answer |
| --- | --- | --- |
| `balance` | `<uuid>` | how much the player can spend |
| `take` | `<uuid> <amount> <what for>` | how much is left; refused if they have too little |
| `give` | `<uuid> <amount> <what for>` | how much they have now |
| `hold` | `<uuid> <amount> <what for>` | sets coins aside until you `take` them for good: how much the player can spend meanwhile |
| `release` | `<uuid>` | lets go of all that you had set aside for the player: how much they can spend now |
| `show` | `<amount>` | the amount in words for players, such as `30 coins` |

#### When another plugin stops

A plugin can be started anew [while yours goes on](#one-plugin-starts-anew-the-others-go-on). If yours says
that it `needs` or `can_use` the other one, it is started anew with it, and there is nothing to do: do in
`enable` what you have to do with the other one. It is different the other way round, for a plugin that
others tell something it keeps, such as the jobs, shops or map marks they want there. It goes on, and
hears of it in time to let go of what is not so any more:

```rust
fn on_plugin_stop(&mut self, id: String, why: PluginEnd) -> Outcome {
    self.shops.retain(|shop| shop.owner != id);
    Outcome::Allow
}
```

`why` says whether it `Restarts` (then it can tell you all of it again, right after this), is `Gone`
(switched off, or its file was taken away), or `Failed` by a mistake of its own. The example
[`bank`](examples/bank/src/lib.rs) gives players back what a plugin had set aside for something
that will not come now, such as bread that is still in the bakery's oven.

### Settings for the server's owner

Name in `info` what an owner can set. Flint does the rest: it writes `plugins/<id>/config.toml` with
what each is for, checks what is put there, tells the owner about mistakes, and makes
[forms](#settings) for operators in the game.

```rust
impl Plugin for Homes {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::toggle("welcome", true, "Greet players who join."),
            Setting::whole("homes.most", 3, 1..=20, "How many homes a player may have."),
            Setting::time("homes.wait", "3s", "How long to stand still before going home."),
        ])
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        if settings::toggle("welcome") {
            player.send_message("Welcome!");
        }
        Outcome::Allow
    }
}
```

```toml
# Greet players who join. True or false. At first: true.
welcome = true

[homes]

# How many homes a player may have. A whole number, 1 to 20. At first: 3.
most = 3
```

| | In the file | Read with |
| --- | --- | --- |
| `Setting::toggle` | `true` or `false` | `settings::toggle(name)` |
| `Setting::whole`, `Setting::number` | `5`, `2.5`; a range such as `1..=20` or `0..` says what goes | `settings::whole(name)`, `settings::number(name)` |
| `Setting::text` | `"Hello"` | `settings::text(name)` |
| `Setting::secret` | a password or a token: a text that neither the game nor the log shows | `settings::text(name)` |
| `Setting::choice` | one of the words you name | `settings::text(name)` |
| `Setting::time` | `"30s"`, `"10m"`, `"1h 30m"`, `"7d"` | `settings::time(name)`, in ticks |
| `Setting::texts` | `["give @s diamond"]` | `settings::texts(name)` |
| `Setting::numbers`, `Setting::words` | a table with names and a number or a text each, such as prices or servers | `settings::numbers(name)`, `settings::words(name)`; `number_of(name, entry)` and `word_of(name, entry)` for one entry |

- A name is lowercase, with `-` or `_`; `homes.most` is `most` in the table `[homes]`. The name is what the file
  and the forms show, so take a plain word. What it is for is a sentence to the owner.
- Ask for a setting whenever it matters instead of keeping it: that costs next to nothing, and what the owner
  changes counts at once. Where something has to be done about it, such as opening another port,
  `on_settings_change` has the names of those that changed.
- You never see a value that does not fit. While one in the file does not, it is what it was before.
- `settings::set(name, value)` changes one yourself, for a command or a form of your own. It is in the
  owner's file afterwards. The plugin does not hear of its own changes.
- Settings can be read everywhere but in `info`, also in `content`, in jobs and where land is made. What a plugin
  adds to the game stays as it is while the server runs, so a setting that `content` asks for counts from the next
  start on: say so in what it is for. (JavaScript and Python put `content` together when the plugin is built, without
  settings.)
- A newer version of the plugin may have more settings: Flint adds them to the file. One that is gone stays there, and
  the owner is told that nobody knows it.
- In tests: `console runs /plugins settings homes homes.most 1`.

The [`bank`](examples/bank/src/lib.rs), [`votes`](examples/votes/src/lib.rs), [`hub`](examples/hub/src/lib.rs) and
[`bridge`](examples/bridge/src/lib.rs) examples have settings. Should these kinds not do, a file of your own does:
`flint_plugin::config_text(default)` reads `config.toml` in the plugin's folder, or writes the default the first time. It is
not for plugins that have settings.

### Permissions

Operator levels decide who may use a plugin's commands by default. Permissions let the
server's owner decide it player by player, and let a plugin ask about any right it
defines:

```rust
fn enable() -> Result<Self, String> {
    // Who may hand out gems: operators of level 2, unless the owner says otherwise.
    permission::declare("gems.give", "Get a magic wand and gems with /gems", 2)?;
    // A command that names a permission: the permission decides, its level is the default.
    Command::new("gemshop").op_level(2).permission("gems.shop").register()?;
    Ok(Gems::default())
}
// Later, for any player:
if p.has_permission("gems.give") { /* ... */ }
```

- A plugin's permissions start with its id and a dot (`gems.give`), then lowercase
  letters, digits, `-` and `_` between dots. Other names are refused.
- `declare(node, description, level)` gives a permission its default: players of that
  operator level and above have it until the owner says otherwise (0 means everyone).
  A command's permission that the plugin does not declare gets the command's level.
- Players see a command in their command list (both editions) only when they may use it,
  and each player's list changes as soon as the owner changes their permissions.

The owner sets them with `/perm` (operators of level 4 and the console), and Flint keeps
them in `permissions.json` in the server's folder:

```
/perm player Steve add gems.give          give one player a permission
/perm player Steve add -gems.give         take it away, even from an operator
/perm group builders add gems.*           a group: every gems permission
/perm player Steve group add builders     put a player in a group
/perm group builders parent add helpers   a group has what another group has
/perm player Steve group add vip for 30d  a rank for a while (45m, 12h, 1w3d; +30d: so much longer)
/perm player Steve add gems.fly for 2h    a permission for a while
/perm check Steve gems.give               see whether a player has it
/perm group builders delete               a group is gone, and nobody is in it
/perm player Steve | group builders | groups | nodes | reload
```

A player's own entries count first, then their groups in order (each with the groups it
inherits from), then the group `default`, which every player is in, then the declared
level. Within one of these the most specific entry wins (`gems.give` before `gems.*`
before `*`), and a refusal (`-gems.give`) beats a grant at the same place.

What is given for a while goes by the clock on the wall, also while the player is away or the server
is off, and then it is taken from them and their commands go with it. Given again without a time, it
is theirs for good. `/perm player Steve` says how long they have it still.

Vanilla's commands have permissions too, without any plugin: `minecraft.command.<name>`,
whose default is the operator level vanilla asks for. An alias shares its command's
permission (`/tp` is `minecraft.command.teleport`, `/tell` and `/w` are
`minecraft.command.msg`).

```
/perm group helpers add minecraft.command.teleport   helpers may use /tp and /teleport
/perm player Steve add -minecraft.command.stop       an operator who may not stop the server
```

A player sees and may use the vanilla commands their permissions give them, on both
editions, also through `/execute`. Inside a command vanilla's own rules still hold: a
player below level 2 cannot use entity selectors such as `@p`, so they give names or
coordinates. A `*` entry covers vanilla's commands as well. The console, RCON, command
blocks and functions keep their own levels.

**What there is to say about a group or a player** is kept there, too: a prefix, a suffix, or anything
else under a name of its own. It gives nobody a right; plugins show it.

```
/perm group vip set prefix "&6[VIP] "     &6 is a colour; the quotes keep the space at the end
/perm player Steve set prefix "&c[Boss] " a player's own comes before their groups'
/perm player Steve unset prefix           and the group's is back
```

Plugins read them with `player.value("prefix")`, which goes by the same order as permissions, or
with `{player.prefix}` in a text (below). `set_value` says something about a player, such as a title
they earned. `player.groups()`, `join_group` and `leave_group` are for shops that sell ranks and
the like, and `join_group_for("vip", true, Duration::from_secs(30 * 86400))` for those that sell them by the
month: who buys it again has it a month longer (`group_ends` says until when). `server::groups`, `set_group`, `remove_group`, `get_member`, `set_member`, `endings` and `set_ending` are all
there is, for players who are away as well. An owner can forbid a plugin to change permissions and
groups (`/plugins forbid shop operators`).

### Words that stand for something

An owner writes in your plugin's settings: `Hello {player}, you have {bank.balance} coins`. You have
never heard of a bank, but one is running, and it knows. One call puts it all in:

```rust
let line = words::fill_in(self, &settings::text("greeting"), Some(&player));
```

- The game has words of its own: `{player}`, `{player.health}`, `{player.world}`, `{player.ping}`,
  `{player.prefix}`, `{player.score:kills}`, `{player.statistic:custom/deaths}`, `{server.online}`,
  `{server.tps}`, `{server.time}` and more. `/plugins words` lists them with those of all plugins,
  and `/plugins words Hello {player}` tries a text out. `server::known_words` has the list.
- `{word|otherwise}` says what stands there when there is nothing to say, or no such word:
  `{bank.balance|no bank}`. Without that, a word nobody knows stays as it is, so a mistake is
  seen; so do braces that are no word, such as JSON.
- `{word:more}` tells the word more: which score, which place on a list.
- The last value is the player the text is about, if there is one.
- Fill in what owners and plugins wrote, never what a player typed: they could ask about others.
  What a word stands for is not looked through again, so a name with braces in it does nothing.

A plugin that knows something others may want to show has words, too. Their names begin with its id
and a dot:

```rust
fn enable() -> Result<Self, String> {
    words::register("bank.balance", "how many coins the player has")?;
    // …
}

fn on_word(&mut self, word: String, detail: String, about: Option<Player>) -> Option<String> {
    match word.as_str() {
        "bank.balance" => Some(self.coins(&about?).to_string()),
        "bank.richest" => self.richest(detail.parse().unwrap_or(1)), // {bank.richest:3}
        _ => None, // nothing to say
    }
}
```

- What a plugin `offers` works as well: whatever bank a server has, `{economy.balance}` is the
  `balance` of the one that offers an `economy`.
- Answer from what you know: texts on the screen are filled in again and again.
- `fill_in` does your own words itself. `server::fill_in` leaves them as they are, because a plugin
  cannot be called while it is calling.
- A plugin that waits for an answer itself cannot be asked meanwhile: its words are unknown then.

The [`board`](examples/board/src/lib.rs) example is all this at once: a sidebar, the player list, names
above heads and lines of chat, as the owner writes them in a text file.

### Words to click on

A message can be made of pieces, and a piece can do something when a player clicks on it or
say more while the mouse is on it.

```rust
p.send_parts(&[
    MessagePart::new("§eAda wants to trade. "),
    MessagePart::new("§a[Accept]").hover("Opens the trade").runs("trade accept"),
    MessagePart::new(" "),
    MessagePart::new("§b[Write back]").suggests("/msg Ada "),
    MessagePart::new(" "),
    MessagePart::new("§n§9the rules").opens("https://example.org/rules"),
])?;
```

A click runs the command as the player, with their permissions: anyone can type it too, so
check in the command whether they may. Other clicks put text into the chat line
(`suggests`), offer to open a web page (`opens`) or copy something (`copies`).

Bedrock's chat cannot be clicked on. Its players read what a click would do behind the words
(`[Accept] (/trade accept)`), unless the words say it already; `hover` is for Java alone. For
a question that has to be answered on both, use a form ("Menus and the screen").

A piece starts without a colour, whatever the one before it had. Nothing is sent when a piece
is wrong, and the error says why: web addresses in particular have to be written the way Java
wants them (only plain letters, the rest as `%20` and so on).

### The server list

```rust
server::set_server_list(Some(&ServerList::new()
    .motd("§6Build contest tonight\n§7Doors open at eight")
    .line("§eAda leads with 12 points")))?;
```

What the entry leaves out stays as the owner set it: the text (`motd`, up to two lines; Bedrock
shows the first as the server's name), the numbers of players (only what is said: more than
`max_players` never get in), the lines Java shows at the mouse and Java's picture (`icon`, a
PNG of 64 by 64). It is asked for by people who are not on the server, so the plugin is not
called: set it again when it should say something else. It ends when your plugin stops.

### Scores and teams

The game's own scoreboard is open to plugins: what `/scoreboard` and `/team` show and change.
It is saved with the world, both editions' players see it, and data packs and the owner's
commands work on the same scores.

```rust
Objective::new("arena.points", "§6Points").show(ScorePlace::Sidebar)?;
player.add_score("arena.points", 1)?;
for (who, points) in server::scores("arena.points") { /* the highest first */ }

Team::new("arena.red", "Red").colour(TextColour::Red).no_friendly_fire().set()?;
player.join_team("arena.red")?;
```

- **An objective** is a score with a name. `new` makes one that only plugins and commands
  count; with `counting("playerKillCount")` (`deathCount`, `health`,
  `minecraft.mined:minecraft.stone`...) the game counts by itself. `show` puts it in the
  sidebar, in the player list or below the names above heads, for everybody. A sidebar for
  one player alone is `set_sidebar`.
- **`set`** can be called again at any time, in `enable` for example: it makes the objective
  or the team only if there is none of that name, and otherwise changes how it looks. Scores
  and members stay.
- **Who has a score** is named by a string: a player's name (also while they are away), an
  entity's `uuid`, or any word, for a line in the sidebar that is nobody's.
- **A team** gives its players' names a colour and something before and after them, says
  whether they can hurt each other, and who sees the names above their heads, hears of
  their deaths and is pushed out of the way: `TeamSide::{Everyone, Nobody, OwnTeam,
  OtherTeams}`.
- There is one list for everybody, so begin the names with your plugin's id, and take away
  with `remove_objective` and `remove_team` what is not to outlast the plugin.
- Bedrock knows no teams of its own: its players see the colours and the words around the
  names, and the rules hold for them too, but for who sees which name: there, a name is
  hidden from everybody or from nobody.

### Records, borders and finding places

**Statistics** are what the game counts for each player, as in Java's statistics screen. The
kinds are `mined` (blocks), `crafted`, `used`, `broken`, `picked_up` and `dropped` (items),
`killed` and `killed_by` (kinds of entity), and `custom` for the rest (`play_time`, `jump`,
`walk_one_cm`, `deaths`...). **Advancements** are those of the game and of data packs:

```rust
let stone = p.statistic("mined", "minecraft:stone");
let hours = p.statistic("custom", "play_time") / 72_000;
p.set_statistic("custom", "jump", 0)?;
for (kind, what, count) in server::statistics(p.id) { /* all that are not 0 */ }

if !p.has_advancement("minecraft:story/mine_diamond") { /* ... */ }
p.grant_advancement("mypack:welcome")?;                  // with its toast and its rewards
p.grant_step("minecraft:adventure/adventuring_time", "minecraft:plains")?;
for a in server::advancements() { /* a.id, a.title, a.parent, a.criteria */ }
```

An advancement of the plugin's own is a file (`data/<plugin>/advancement/welcome.json`): see
[data pack files](#world-generation-and-other-data-pack-files). Bedrock players have no
advancements screen: they get the message in the chat and the rewards.

**Where players come back:** `p.set_respawn_point(Some(location))` works without a bed there, and
`None` sends them to the world's spawn, which is `server::set_spawn_location(location)`.

**Borders** are the world border of a dimension, or one that a single player has in its place:

```rust
Dimension::Overworld.set_border(Border::around(0.0, 0.0, 2000.0))?;                 // for all
let ring = Border::around(x, z, 200.0).moving_to(20.0, 5 * 60 * 20).harm(1.0, 0.0); // 5 minutes
p.set_border(Some(ring))?;                                                          // for p only
p.set_border(None)?;
```

Bedrock's own game has no world border: Flint shows its players a wall that they cannot walk
through either. A player's own border holds in the dimension they were in when they got it, is
what they see, are stopped and harmed by, and cannot build past, and ends when they leave or
your plugin stops. Mobs, arrows and blocks go by the dimension's.

**Finding places:** the nearest structure or biome, or the nearest of a tag. This can take
seconds, so it goes on in the background, and the answer comes later:

```rust
self.search = p.block_pos().find_structure("#minecraft:village")?;

fn on_place_found(&mut self, request: u32, found: Option<FoundPlace>) -> Outcome {
    // found.id: "minecraft:village_plains"; found.pos (a structure's y says nothing)
    Outcome::Allow
}
```

A search asks what the world generator would build, so it finds land nobody has been to, as
`/locate` does. A plugin can have four under way.

**The land:** `server::set_biome(from, to, "minecraft:cherry_grove")` changes the biome of a box
of blocks (its colours and weather, and which mobs come), `pos.light()` says how light it is from
torches, from the sky, and as a mob feels it now, and `server::roll_loot(table, location, who,
luck)` gives what a chest, a mob or a data pack's own table would hold.

The [`scout`](examples/scout/src/lib.rs) example has a command for each of these.

### Templates, trees and structures

A template is a piece of land to put down as often as one likes. The server has the game's own
(every house of every village), those among a plugin's
[data pack files](#world-generation-and-other-data-pack-files), and those saved in the world with
a structure block or by a plugin:

```rust
template::save("stall", corner, corner.offset(4, 3, 4), true)?; // true: with who lives in it
template::place("market:stall", at, TemplatePlacing::turned(TemplateTurn::Right))?;
template::place("market:stall", at, TemplatePlacing::default().integrity(0.4))?; // a ruin
template::show(&player, "market:stall", at, TemplatePlacing::default())?; // only they see it
```

- `at` is where the corner with the smallest x, y and z goes. A turned template lies round that
  corner, as with `/place template`, so a quarter to the right reaches to the west of it.
  `template::blocks` says what would go where: look there first if something is in the way.
- A template of a plugin's own is called `<plugin>:<name>`, is at most 48 blocks a side, stays
  with the world, and is there for structure blocks and `/place template` too.
  `template::remove(name)` throws it away. `template::ids` and `template::size` are about all of
  them. Files of other programs become templates as [buildings](#buildings-from-other-programs), larger
  ones too.
- `pos.place_feature("minecraft:cherry")` lets a tree, a flower patch or a lump of ore grow at a
  block, `pos.place_structure("minecraft:igloo")` builds a whole structure in its chunk, and
  `pos.bone_meal()` helps what grows there.
- All of it needs loaded chunks, and happens at once: a large structure takes the server a
  moment, in which nothing else happens.

The [`market`](examples/market/src/lib.rs) example saves a stall, shows it and builds it.

### Looking after players

What a server's staff needs is about one player at a time. All of it works for Java and
Bedrock players, and ends when your plugin stops or the player leaves.

```rust
p.allow_flight(true);                                   // fly in survival
p.set_flight(Flight { allowed: true, flying: true, speed: 4.0 });
p.hold_still(true);                                     // their keys move them no more
p.hide(Some("staff.vanish"));                           // seen only with that permission
p.show();
p.open_inventory(&other, PlayerItems::Inventory, true)?; // move things in and out of it
p.open_workstation(Workstation::Anvil)?;                 // an anvil, with no anvil
server::open_disposal(p.id, "Trash", 3)?;                // a chest that forgets
server::set_player_time(p.id, Some(PlayerTime { ticks: 18000, moving: false }));
server::set_player_weather(p.id, Some(Weather::Clear));
p.set_list_name(Some("§c[Admin] §fSteve"));
p.set_list_order(10);                                    // near the top of Java's list
p.set_name_tag(Some(&NameTag::new().prefix("[Admin] ").colour(TextColour::Red)))?;
```

- **Flying:** a player who may fly takes no fall damage. `speed` is a multiple of creative
  mode's, 0 to 10. It outlives a change of game mode; creative and spectator players may
  always fly.
- **Hiding:** other players lose the hidden one from the world and from the player list,
  and are not told when they come or go in it. With a permission named, whoever has it
  sees them still, and that follows `/perm` within a second. A player who joins is shown
  to the others *after* `on_announce`, so hide them there to have nobody catch a glimpse.
  `online_players` still lists them: ask `can_see` before you tell one player about
  another.
- **Unnoticed:** hiding is for the eyes alone: mobs still attack a hidden player, commands
  find them, a pressure plate gives them away. `p.set_unnoticed_by(Onlookers::all())` ends that,
  or name what you mean: `Onlookers::MOBS`, `BLOCKS` (plates, tripwires, sculk), `ITEMS` (nothing is
  picked up), `SLEEPERS`, `COMMANDS` (of players who may not see them: names, selectors, `/list`)
  and `PLAYERS` (the same players hear and see nothing of what they do; a block that is
  placed or broken is there or gone all the same). `p.vanish(seen_by)` does both, `p.appear()` takes both back.
- **Another player's things:** `open_inventory` shows the real inventory (backpack, then
  hotbar, then armour from the head down and the offhand) or ender chest, wherever its
  owner is. Changes go both ways at once. With `can_change` false nothing can be moved.
  It closes when the owner leaves.
- **Players who are away** are found with `KnownPlayer::find(name or UUID)`, or
  `server::known_players()` for the names of everybody the server remembers:

  ```rust
  let who = KnownPlayer::find("Steve").ok_or("never been here")?;
  if let Some(a) = who.away() {
      // a.location, a.game_mode, a.health, a.food, a.level, a.last_seen (seconds since 1970)
  }
  let carried = who.items(PlayerItems::Inventory)?;       // 41 slots, or 27 of the ender chest
  who.set_item(PlayerItems::Inventory, 0, None)?;
  who.move_to(spawn)?;                                     // they come back there
  p.open_items_of(&who, PlayerItems::EnderChest, true)?;   // like `open_inventory`
  ```

  All of these do the same for a player who is online, so a command need not ask. What is
  changed is in the player's file within a second, and is what they find when they come
  back, even in the next moment. Each player who is asked for is read from the disk: go
  through hundreds of them over several ticks, not in one call.
- **Workstations:** crafting table, anvil, grindstone, cartography table, loom, smithing
  table and stonecutter. What is left in them goes back to the player, and an anvil opened
  this way never wears down.
- **A sky of their own:** `ticks` is the time of day it starts at. It goes on from there as
  the world's time does when `moving` is true, and stands still when it is false.
- **The player list:** `set_list_name` has it show another name (Java's Tab key, Bedrock's
  pause screen). A Bedrock player is sent the renamed player's skin again with it, so do not
  use it for something that changes every second. `set_list_order` moves a player up or down
  in Java's list; Bedrock sorts its own.
- **The name above a player's head:** `set_name_tag` puts text before and after it, gives it
  a colour, or shows none at all (`NameTag::new().hidden()`). Everyone else sees it, on both
  editions; the name itself stays, for commands and in the chat. Java's list shows the same
  unless `set_list_name` says otherwise. Java knows such names from teams alone, so for its
  clients the player is on a team of their own: the rules of the team they really are on
  (`/team`) stay, but teammates no longer see them while they are invisible.
- **Lines about players:** answer `on_announce` with other words or with silence.
- **Other servers:** `p.transfer("play.example.org", 25565)` sends a player there: their game leaves
  this server and joins that one by itself, on both editions. Java and Bedrock players most often
  need another port or address (`p.edition`), and a Java server must let such players in
  (`accepts_transfers = true` in Flint's `flint.toml`). Nothing goes along with them, so servers that
  share anything do it themselves, with web requests or a database. The example
  [`hub`](examples/hub/src/lib.rs) has a menu of servers.

### What the anti-cheat finds

Flint knows how fast players can run, how far their arms reach and how long digging takes, and
undoes what no honest game does ([docs/anti-cheat.md](../docs/anti-cheat.md)). Plugins hear of
each such thing, and may see it another way than the server's settings do:

```rust
fn on_suspicion(&mut self, player: Player, what: Suspicion, details: String, times: u32, prevents: bool) -> SuspicionOutcome {
    if self.testers.contains(&player.uuid) {
        return SuspicionOutcome::LetThrough;      // nothing is undone, written down or counted
    }
    if what == Suspicion::Reach && times == 10 {
        flint_plugin::warn!("{} {details}", player.name);   // hits from too far away: 4.12 blocks at least, ...
    }
    SuspicionOutcome::Allow                       // as the server's owner set it up
}
```

- `times` is how often it was the same thing within a minute. It can come with every tick of a
  player who flies, so do little, and wait for a few of them before you tell anybody: a bad line
  alone can look odd now and then.
- `prevents` says what is going to happen: whether it is undone, or only watched (as with Bedrock
  players, unless the owner wants it otherwise). `Cancel` undoes it in any case.
- When several plugins answer, `LetThrough` counts more than `Cancel`.
- Kinds that the owner switched off are not looked for, and players who may fly or are in creative
  mode are left alone anyway: a plugin that moves players in its own way needs none of this if it
  pushes them (`set_velocity`), moves them (`teleport`) or lets them fly.
- `player.suspicions()` is what there was since they joined, and how often.

The [`staff`](examples/staff/src/lib.rs) example tells whoever has its permission, with a word to
click on that takes them there, and has `/suspects` and `/trust <player>`.

### Running the server

Plugins see and change who may come in, who is an operator and how the server is set. The lists are the
server's own: `/ban`, `/whitelist`, `/op` and tools that manage the server show and change the same ones, and
they are in the same files as a vanilla server's.

```rust
let anna = KnownPlayer::find("Anna").ok_or("never been here")?;
anna.ban("Griefing at spawn", Some(3 * 86_400), "Bodo")?;   // three days; `None` is for good
server::add_ban("203.0.113.7", Some("a proxy"), None, None)?; // everybody at an address
for ban in server::bans() {
    // ban.name, ban.reason, ban.source, ban.created, ban.until, ban.left()
}
server::lift_ban("Anna");

server::set_allowed("Anna", true)?;                          // on the allow list
server::set_operator("Bodo", 3)?;                            // level 1 to 4, 0 for none
server::set_server_setting("use_allowlist", "true")?;
```

- **Who:** a name in any letter case or a UUID, whether they are here or away. Where accounts are checked
  (`online_mode = true`) a name that has never been here is an error: give the UUID. Of two
  [linked accounts](../docs/cross-save.md) it is always the one that plays.
- **Who is banned** leaves at once and reads the reason and when the ban ends, then and whenever they try
  to come in. A ban with an end is lifted by itself, and nobody is told of that. Banning somebody again
  puts the new ban in the old one's place.
- **`source`** is who does it, as `/banlist` shows it: the name of the player who typed your command,
  say. Left out, it is your plugin's id.
- **`p.address()`** is where a player plays from. It is somebody's private matter: do not show it to
  other players.
- **Hearing of it:** `on_ban`, `on_allow` and `on_operator` tell of every change, whoever made it, your
  own plugin too.

`server::server_setting(name)` reads a setting as text, and `set_server_setting` changes it at once and in
`flint.toml`, so it stays. What the setting cannot be is an error that says what it can.

| Setting | What it is |
| --- | --- |
| `difficulty` | `peaceful`, `easy`, `normal`, `hard` |
| `game_mode`, `force_game_mode` | the mode that new players start in, and whether everybody gets it whenever they join |
| `max_players`, `motd`, `accept_transfers` | |
| `use_allowlist`, `enforce_allowlist` | only who is on the allow list may come in; who is taken off it has to leave |
| `view_distance`, `simulation_distance` | in chunks, 2 to 32 |
| `player_idle_timeout`, `pause_when_empty_seconds` | minutes until who does nothing has to leave, and seconds until an empty server rests; 0 for never |
| `spawn_protection_radius`, `allow_flight`, `operator_user_permission_level`, `entity_broadcast_range` | as in vanilla's `server.properties` |
| `autosave`, `hide_online_players`, `status_replies`, `status_heartbeat_interval` | |

The owner of a server may [forbid](#what-a-plugin-may-do) your plugin any of this, or commands, or the
network. The calls that give a `Result` say so in their error, so show it to whoever asked for the thing;
the others do nothing.

The [`sheriff`](examples/sheriff/src/lib.rs) example has warnings that end in a ban, timeouts, a list of
bans to press on, and a server closed to guests.

### What only one player sees

Blocks and entities can be on one player's screen and on nobody else's: the outline of what
they are about to build, a path to follow, words that float for them, a find that is only
theirs.

```rust
p.show_block(pos, Some("minecraft:gold_block"))?;        // nothing in the world changes
p.show_blocks(outline, Some("minecraft:lime_stained_glass"))?;
p.show_block(pos, None)?;                                // the real one again
p.show_real_blocks();                                    // everywhere

let words = server::spawn_entity("minecraft:text_display", over, Some("{billboard:\"center\",text:\"Yours\"}"))?;
let words = server::get_entity(words).ok_or("gone")?;
words.show_only_to(&[&p.uuid])?;
words.set_saved(false)?;                                 // not left behind in the world
self.words = words.uuid;                                 // server::entity_by_uuid finds it again
```

```rust
fn on_shown_block_click(&mut self, player: Player, pos: BlockPos, block: String, attack: bool) -> Outcome {
    player.show_block(pos, None).ok();
    Outcome::Allow
}
```

- **Lights** (`p.show_lights([(pos, 14)])`) light up what is around for them, as a lamp there would: the torch
  in a hand, a burning mob, the lanterns of a ship. Each call says all the lights your plugin shows them from now on. A light
  gives way to every block, real or shown, and is only there in air and still water; the player walks and
  builds through it. In the world it stays dark: mobs spawn there as before. The `light` blocks of `show_blocks` would
  hide what is really built there, so take this for anything that moves.
- **Blocks** stay on the player's screen whatever happens to the real ones meanwhile, when the
  player walks away and comes back, and through a trip to another dimension. They go when the
  plugin shows the real ones, when it stops and when the player leaves. A player can be
  shown 65536 at a time. Blocks of a plugin's own go too. Where many change all the time, a weak
  device and whoever plays over a slow line are told of fewer of the steps, each time how the
  blocks look then: nothing has to be done for them, and it ends with the right ones.
- **They are pictures.** The world, its mobs and its light know nothing of them, and the server
  goes by the real blocks: a wall shown as air still stops whoever walks into it, and a floor
  that is only shown does not hold them. (Two things follow what the player sees: with the eyes
  in a place shown as air they breathe, and nobody is thrown out of the boat they steer because
  the real water stands over it. So a plugin can show a sea with waves.) For something everybody can stand on, see
  [Structures that move](#structures-that-move).
- **A sea with waves or tides** goes chunk by chunk, as far as the player sees: `show_sea` takes how much
  higher (or lower, below zero) the water stands in each column of a chunk, in eighths of a block.
  A whole sea costs little that way, and it also covers the chunks that a player only sees from
  afar (`[far_terrain]`), which are not loaded and whose blocks a plugin cannot show one by one. Give
  0 for all columns that are not open water: Flint does not look what is there. Whatever is shown
  by `show_block` goes before the sea at the same place.

  ```rust
  // x + z * 16; y is that of the still sea's highest blocks of water.
  let heights = (0..256).map(|i| wave(chunk.x * 16 + i % 16, chunk.z * 16 + i / 16)).collect();
  p.show_sea(&[ShownSea { chunk, y: 62, heights }])?;
  p.show_sea(&[ShownSea { chunk, y: 62, heights: vec![] }])?;   // as it is again
  ```
- **Clicks** on them, with either button, do nothing to the world and come as
  `on_shown_block_click`, to all plugins: compare `pos` with your own.
- **Entities** of any kind but players (`hide` is for those) can be shown to a list of players,
  by their UUIDs. Say so in the same call that spawns it, and nobody else catches a glimpse.
  Others may hear it, and mobs and blocks notice it as ever; an item can be picked up by anyone
  unless its data names an `Owner`. The world keeps the list with the entity.
- **Nothing left behind:** the world keeps every entity unless it is told not to. With
  `set_saved(false)`, which is good for any helper of a plugin's and not only for these, it is
  gone when its chunk goes out of play and when the server or your plugin stops. Take it away
  yourself when the player leaves (`remove_entity`).
- **An entity's id is not for keeping.** It gets another one each time its chunk comes back
  into play and when it changes dimensions. Remember its UUID and ask `entity_by_uuid`, which
  is none while the entity is not in play.

The [`hunt`](examples/hunt/src/lib.rs) example is made of these: gold that everybody looks for
on their own.

### Items of your own

A plugin can add items the game does not have. It says what they are once, in `content`,
and Flint builds what each edition needs and sends it to players while they join:

```rust
impl Plugin for Gems {
    fn content() -> Content {
        Content::new()
            .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
            .item(CustomItem::new("wand", "Magic Wand", include_bytes!("../assets/wand.png"))
                .max_stack(1)
                .handheld()
                .glint())
    }
    // ...
}
```

- **The id** is the plugin's id and the item's name: plugin `gems` and item `ruby` make
  `gems:ruby`. Use it wherever the API takes an item id (`give`, `take_item`,
  `drop_item`, `set_slot`, `ItemStack::new("gems:ruby", 3)`), and events report it the
  same way (`stack.id == "gems:ruby"`).
- **The picture** is a PNG file's bytes: square, 16x16 like the game's own items (up to
  512x512). Names use lowercase letters, digits and `_`.
- **Options:** `max_stack(n)` (64 unless you say otherwise), `handheld()` to hold it
  like a tool, `glint()` for the shimmer of an enchanted item.
- **What the item does** is up to the plugin. A plain item is inert: it stacks, drops,
  sits in chests and is saved with the world. Give it a use through the usual events,
  for example `on_interact` when a player uses it or `on_block_break` to drop it, or
  make it food, a tool, armour or something to hold in use (below).

How it reaches players, with nothing installed on their side:

- **Bedrock** players get real items of their own. Flint builds a resource pack and sends
  it over the game connection while the player joins, as a server with add-ons does. The
  items are also in the creative inventory, where every plugin has a category with its name:
  its blocks under Construction, its plants under Nature, everything else under Items, in the
  order the plugin declares them. The first one is the category's picture. The name is the
  one your `info` gives (`PluginInfo { name: "Unique Mobs".into(), ..info }`), or else made
  from the plugin's id.
- **Java** players are offered a resource pack while they join, as on any server with a
  pack. Flint builds it and serves it **on the game port itself**, so there is no web
  host to set up and no second port to open. A player who declines the pack still plays:
  the items then look like recovery compasses, with the right names.

Server owners have two settings for this in `flint.toml`:

```toml
[plugins]
require_pack = false   # true: players must accept the pack to play
java_pack_url = ""     # the pack's address for Java players, when the server is not
                       # reached directly (a proxy, a tunnel): host the file
                       # plugins/resource.packs/java.zip there
```

Good to know:

- Commands take the id: `/give @s gems:ruby 3`, `/clear @s gems:ruby`,
  `/execute if items entity @s container.* gems:ruby`. (A Java client marks an id it
  does not know in red while you type and offers no completion for it; the command
  works all the same.)
- In the world a plugin item is a vanilla recovery compass carrying the item's look, name
  and a mark, so saves stay readable by vanilla tools.
- `content` is asked once when the server starts, before `enable`, and the server is not
  there yet: calls to it do nothing. `/plugins reload` reloads a plugin's code but keeps
  the items the server started with, and says so when a plugin's items changed. Restart
  the server to apply new or changed items.
- An item that breaks a rule (a name with other characters, a picture that is not a
  square PNG, the same name twice) is left out with an error in the log, and the rest of
  the plugin still loads.
- Checked so far with scripted clients of both editions, which read the packs and the
  items as the games would, and seen in the real Java game. Not yet looked at in a real Bedrock game.

### Food, tools, armour and shields

An item can be food, a tool or a weapon, an armour piece or a shield. It then works like the
vanilla item it is modelled on, with numbers of your own, and needs no events at all:

```rust
use flint_plugin::prelude::*;

Content::new()
    // Digs like an iron pickaxe (speed, what it gets drops from), but lasts 800 uses.
    .item(CustomItem::new("ruby_pickaxe", "Ruby Pickaxe", include_bytes!("../assets/ruby_pickaxe.png"))
        .tool(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron).durability(800)))
    // A diamond sword that hits for 9 (4.5 hearts).
    .item(CustomItem::new("ruby_sword", "Ruby Sword", include_bytes!("../assets/ruby_sword.png"))
        .tool(ToolSpec::new(ToolKind::Sword, ToolTier::Diamond).attack_damage(9.0)))
    // Worn on the head with 3 armour points; looks like an iron helmet when worn.
    .item(CustomItem::new("ruby_helmet", "Ruby Helmet", include_bytes!("../assets/ruby_helmet.png"))
        .armour(ArmourSpec::new(ArmourPiece::Helmet, ArmourLook::Iron).protection(3)))
    // A shield that covers a little less than vanilla's and lasts longer.
    .item(CustomItem::new("ruby_shield", "Ruby Shield", include_bytes!("../assets/ruby_shield.png"))
        .shield(ShieldSpec::new(include_bytes!("../assets/ruby_shield_worn.png")).durability(500).arc(150)))
    // Fills 6 hunger and 9.6 saturation in 24 ticks, even when full, and gives Speed.
    .item(CustomItem::new("candied_ruby", "Candied Ruby", include_bytes!("../assets/candied_ruby.png"))
        .food(FoodSpec::new(6, 9.6).eat_ticks(24).always_edible().effect(Effect::new("minecraft:speed", 10, 0), 1.0)))
```

- **Food** (`FoodSpec::new(nutrition, saturation)`): `eat_ticks(n)` (32 unless you say
  otherwise), `always_edible()`, `drink()` for the drinking look and sound, and
  `effect(effect, chance)` for effects it gives (up to 16).
- **Tools and weapons** (`ToolSpec::new(kind, tier)`): a pickaxe, axe, shovel, hoe or
  sword like vanilla's of that tier (wood, stone, copper, iron, gold, diamond,
  netherite): how fast it digs, which blocks it gets drops from, its durability, damage
  and attack speed. Change these with `durability(uses)`, `attack_damage(half hearts)`
  and `attack_speed(hits per second)`. A sword breaks nothing in creative mode. Tools
  are held like tools and stack to 1.
- **Armour** (`ArmourSpec::new(piece, look)`): a helmet, chestplate, leggings or boots
  with the numbers of vanilla's piece of that look (leather, chainmail, copper, iron,
  gold, diamond, netherite), and that look when worn. Change them with
  `protection(points)`, `toughness(t)`, `knockback_resistance(r)` and
  `durability(hits)`. Armour stacks to 1.

  `worn(picture)` gives it a look of your own when worn: a PNG laid out as the game's
  armour pictures are, 64x32 (or two, four or eight times that). A helmet, chestplate or
  boots use the layout of `textures/entity/equipment/humanoid/iron.png`, leggings that of
  `humanoid_leggings/iron.png`. See-through parts show the wearer. Zombies, skeletons and
  other mobs with a body like a player's wear it too, so this is also how to give a mob
  another face or clothes. Baby mobs have a body of another shape on Java; give them
  `worn_by_babies(picture)`, 64x64 like `humanoid_baby/iron.png`, or they show nothing.
  `no_shade()` is for a mask: an undead mob that wears it still burns in daylight.

  A smithing table puts trims on it as on vanilla's armour, over the look it has.
- **Shields** (`ShieldSpec::new(picture)`): raised as vanilla's is (Java players hold the use
  button, Bedrock players sneak), from either hand, with vanilla's numbers. Change them with
  `durability(hits)`, `delay(ticks)` from raising it until it stops anything, `arc(degrees)` it
  covers (180 is all that comes from ahead, 360 all round), `stops(share)` of the damage it
  takes, and `disabled_for(ticks)` when an axe hits it (0: axes do nothing to it). The picture
  is what the shield looks like on the arm, a PNG laid out as the game's
  `textures/entity/shield/shield_base_nopattern.png`, 64x64 (or two, four or eight times that). Who
  holds it sees its back, as with vanilla's, so give that the look of the front;
  the item's own picture is what lies in a slot. `on_shield_block` hears each hit a shield is
  about to stop, vanilla's too: the example's ruby shield burns whoever strikes it. Shields
  stack to 1 and carry no banners. (Seen in the official Java game beside vanilla's shield; on
  Bedrock checked with a scripted client.)

Players eat, dig, fight with, wear and raise these items as they would vanilla's, on both
editions: Java clients get the item components vanilla's own items carry for the same
thing, Bedrock clients get the matching item components in the item list and, for
armour and shields, a model in the pack. They wear down and break, and the server works out digging
speed, damage, armour and hunger with the same rules as for vanilla's items.

Good to know:

- The numbers are not saved with the stacks: change them and restart, and every stack
  of the item follows.
- Where the game goes by what an item is, a tool or armour piece counts as the vanilla one it
  is modelled on. An axe strips logs, scrapes copper and disables shields, a shovel makes
  paths, a hoe tills, a sword sweeps (where the server's combat rules have that), leather keeps
  the cold out and gold calms piglins. `server::has_tag(TagKind::Item, ..)`, commands and data
  packs see it in that item's tags (`#minecraft:axes`). It is still an item of its own: no
  vanilla recipe takes it in that one's place.
- Checked with scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

### Larger in the hand

An item may lie in the hand larger than the game's own do, with another picture than in a slot, and
its blows may take another time or go straight ahead:

```rust
CustomItem::new("claymore", "Claymore", include_bytes!("claymore.png"))
    .tool(
        ToolSpec::new(ToolKind::Sword, ToolTier::Iron)
            .attack_damage(10.0)
            .attack_speed(1.0)
            .swing(ArmMotionKind::Whack, 10), // ticks; `Stab` goes straight ahead
    )
    .texture_in_hand(include_bytes!("claymore_hand.png")) // or the one it has in a slot
    .size_in_hand(1.8) // next to one of the game's swords
    .grip(0.15) // where the hand holds it, from the lower left corner to the upper right one
    .lean(0.0) // how far it leans forward: a lance at 80 points where the arm does
```

The picture goes from the lower left (the grip) to the upper right, as the game's swords do. A bow
or crossbow is held as the game's are; Bedrock players see it there in its plain size. Bedrock also
has one blow for everything, so `swing` is for Java. How a blow really looks is up to
[animations](#animations-for-players).

### Enchanting and repairing

Tools and armour take the enchantments of the vanilla item they are modelled on: at an
enchanting table, from books at an anvil, from `/enchant` and from loot. The enchantments do
what they always do. An anvil repairs them with that item's material, iron ingots for an iron
one, and two of a kind go together at an anvil, a grindstone or in a crafting grid. Two things
can be said about any item:

```rust
Content::new()
    .item(CustomItem::new("ruby_axe", "Ruby Axe", include_bytes!("../assets/ruby_axe.png"))
        .tool(ToolSpec::new(ToolKind::Axe, ToolTier::Iron).durability(800))
        // Rubies instead of iron ingots: each gives back a quarter of its durability.
        .repaired_by(&["gems:ruby"]))
    .item(CustomItem::new("ruby_bow", "Ruby Bow", include_bytes!("../assets/ruby_bow.png"))
        .held(HeldSpec::bow().durability(500))
        // Power, Punch, Flame, Infinity and what else a bow takes.
        .enchanting("minecraft:bow", 1)
        .repaired_by(&["gems:ruby", "minecraft:string"]))
```

- **`repaired_by(items)`**: ids of vanilla's items and of plugins', and item tags
  (`#minecraft:planks`), at most 32. An empty list: no material repairs it. Only an item that
  wears down can be repaired.
- **`enchanting(like, value)`**: the vanilla item whose enchantments it takes, and how good
  those are that the table gives it: a bow or a book 1, stone 5, diamond 10, iron 14, gold 22.
  With 0 the table does not take it, but books do.
- **What an item says nothing about:** a held item with a durability takes Unbreaking, Mending
  and Curse of Vanishing from books, as a brush does. Everything else takes none.
- **What an enchantment does** is the game's business for a tool, a weapon and armour. For an
  item held in use it is the plugin's: read it with `item.enchantment("minecraft:power")`
  (the example's bow does). Unbreaking and Mending work by themselves.

### Enchantments of your own

A plugin can bring enchantments that nobody has seen before. They are enchantments like the
game's: they stand on the item in both editions, turn up at enchanting tables, in chests and with
librarians, go from book to tool at an anvil and come off at a grindstone, and `/enchant` knows
them (`/enchant @s runes:ember`). From [`runes`](examples/runes/src/lib.rs):

```rust
Content::new()
    // For everything that digs. Never together with Silk Touch.
    .enchantment(CustomEnchantment::new("ember", "Ember Touch", &["#minecraft:enchantable/mining"])
        .cost(15, 0, 50).weight(2).anvil_cost(4)
        .excludes(&["minecraft:silk_touch"])
        .works_in(&[EquipmentSlot::MainHand]))
    // The game does all of this one.
    .enchantment(CustomEnchantment::new("leap", "Leap", &["#minecraft:enchantable/foot_armor"])
        .levels(3)
        .works_in(&[EquipmentSlot::Feet])
        .attribute("minecraft:jump_strength", AttributeChange::AddShare, 0.2, 0.2)
        .attribute("minecraft:safe_fall_distance", AttributeChange::Add, 2.0, 2.0))
    // For an item of the plugin's own.
    .enchantment(CustomEnchantment::new("echo", "Echo", &["runes:wand"]).levels(4).cost(1, 8, 40))
```

**What it does** is said in one of three ways, or in all of them:

- **In your events.** `player.enchantment("runes:ember")` (and the same of an `Entity`) is the
  highest level of it on what they hold and wear, counting only where it `works_in`. When an event
  hands you the item, ask that: `item.enchantment("runes:rust")`. Both know the game's
  enchantments too.

  ```rust
  fn on_block_drops(&mut self, player: Option<Player>, _pos: BlockPos, _block: String, mut drops: Drops) -> DropsOutcome {
      if player.is_none_or(|p| p.enchantment("runes:ember") == 0) {
          return DropsOutcome::Allow;
      }
      // ... what a furnace makes of each item in `drops.items`
      DropsOutcome::Change(drops)
  }
  ```

- **With `attribute(name, change, amount, per_level)`**: a strength of whoever has the item where it
  works is more or less by `amount` at level 1 and by `per_level` more for every level after that.
  The game sees to it, and players' own games know it: a higher jump feels like one.
- **With `effects(json)`**: whatever a data pack's enchantment can do, as it stands under `effects`
  in its file (more damage to some mobs, fire on arrows, a sound). A mistake in there stops the
  start of the server with a report, as one in a data pack does.

**Who takes it and where it is found:**

- `fits` names items (`"minecraft:bow"`), plugins' items (`"runes:wand"`) and item tags
  (`"#minecraft:swords"`). A plugin's own tool, armour or shield also takes what the vanilla item it
  is modelled on takes. For an enchanting table to accept any other item of a plugin's, the item
  needs a value: `.enchanting("minecraft:stick", 15)` gives it one and none of the game's
  enchantments. `at_table` narrows down what the table gives it to.
- `found(...)` says where it turns up: `EnchantmentFound::TABLE`, `LOOT`, `TRADES` and `GEAR`
  (on what mobs carry), joined with `|`; everywhere unless you say. Without `TABLE` it is a treasure
  as Mending is. `EnchantmentFound::empty()`: only from commands and plugins.
- `weight` is how often it comes next to others, `cost(first, per_level, span)` how strong an
  enchantment must be to be this one. For the table to say exactly what you want, answer
  [`on_prepare_enchant`](#what-the-game-does-by-itself).
- `curse()` makes it red, and no grindstone takes it off.

**On Bedrock** the game itself only knows its own enchantments. Flint writes a plugin's under the
item's name, lets the item shimmer, and does all the rest on the server. Higher jumps come as Jump Boost
(whole levels of 0.1, and its icon shows); other strengths that only Java's game knows, such as
`gravity` and `step_height`, change nothing for Bedrock players. Two more things they
do without: the button of an enchanting table does not say that it is a plugin's enchantment, and
their anvil may show no result for a book that has only such ones, as it works that out by itself
(giving the item a new name at the same time should bring the result up; tested with scripted
players only). An enchanting table there takes only what Bedrock's own takes, and plugins' items
that have a value.

Enchantments are fixed when the server starts, like the rest of `content`. While a plugin is
switched off its enchantments stay on their items and do nothing. If it is gone for good, they are
no longer shown, and are there again should it come back.

### What an item is good for, and what its tooltip says

Whatever else it does, an item can burn in a furnace, go into a composter, stay in the
crafting grid it was used in, and be described:

```rust
Content::new()
    .item(CustomItem::new("ruby_crown", "Ruby Crown", include_bytes!("../assets/ruby_crown.png"))
        .description("Fit for a king of the hill.\n§cOpen at the top: no shade.")
        .rarity(Rarity::Epic)
        .fireproof())
    .item(CustomItem::new("hammer", "Hammer", include_bytes!("../assets/hammer.png"))
        .tool(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron).durability(200))
        // Each time something is made with it in a grid, it is worn by one.
        .leaves(Leftover::Worn(1)))
    .block(CustomBlock::new("ruby_planks", "Ruby Planks", include_bytes!("../assets/ruby_planks.png"))
        .material(BlockMaterial::Wood)
        .item_traits(ItemTraits::new().burns(300)))
```

- **`description(text)`**: the lines under its name, at most 16 of up to 128 characters. They
  are grey unless `§` codes in them say otherwise. Lines that a stack has of its own
  (`ItemStack::lore`) come below them.
- **`rarity(..)`**: the colour of its name in the tooltip and in the chat: `Common` white,
  `Uncommon` yellow, `Rare` light blue, `Epic` pink.
- **`burns(ticks)`**: it is fuel. A stick burns for 100 ticks, planks for 300, coal for 1600;
  cooking one thing takes 200. A smoker and a blast furnace burn it twice as fast, as they do
  everything. A hopper beside a furnace brings it to the fuel, too.
- **`composts(chance)`**: a composter takes it, by hand and from a hopper, and it adds a layer
  with this chance: seeds 0.3, crops 0.65, bread 0.85, cake 1.0.
- **`leaves(..)`**: what stays where one is used up to make something, in a crafting grid, a
  crafter, a furnace or a brewing stand: `Leftover::Item("minecraft:bucket".into())` for
  anything in a bucket, `Leftover::Itself` for a mould or a pattern, `Leftover::Worn(n)` for a
  hammer or a saw, which breaks in the end.
- **`leaves_eaten(item)`**: what is left in the hand after eating or drinking it, such as
  `minecraft:bowl`.
- **`fireproof()`**: neither fire nor lava destroys it where it lies, as with netherite. (For a
  block, `CustomBlock::fireproof` says that the block in the world does not burn; its item is
  fireproof when its traits say so.)

A block's item has the same as `CustomBlock::item_traits(ItemTraits::new()...)`. A wooden block
is no fuel by itself: say how long it burns.

### Items held in use

A bow, a wand that charges, a horn: `held(..)` makes an item one that a player holds in use
for as long as they keep the button down. When they let go, `on_item_release` tells the
plugin for how many ticks they held it, and the plugin does the rest:

```rust
Content::new()
    .item(CustomItem::new("ruby_bow", "Ruby Bow", include_bytes!("../assets/ruby_bow.png"))
        .held(HeldSpec::bow()
            // Other pictures while it is drawn, each from a number of ticks on.
            .stage(0, include_bytes!("../assets/ruby_bow_1.png"))
            .stage(13, include_bytes!("../assets/ruby_bow_2.png"))
            .stage(18, include_bytes!("../assets/ruby_bow_3.png"))
            .durability(500)))

fn on_item_release(&mut self, player: Player, item: ItemStack, hand: Hand, ticks: u32, _finished: bool) -> Outcome {
    if item.id == "gems:ruby_bow" && ticks >= 5 {
        let power = (ticks as f32 / 20.0).min(1.0);
        let _ = player.shoot(&Shot::new("minecraft:arrow", 3.0 * power).damage(9.0 * power));
        let _ = server::wear_item(player.id, hand, 1);
        let _ = server::set_item_cooldown(player.id, "gems:ruby_bow", 20);
    }
    Outcome::Allow
}
```

- **How it is held:** `HeldSpec::new(pose)` with `HeldPose::Bow` (drawn with both arms),
  `Spear` (raised to throw), `Block` (held before the body), `Crossbow`, `Brush` or `Still`.
  `speed(share)` is how fast they walk meanwhile (0.2 as with a drawn bow), and `lasts(ticks)`
  ends it by itself, which also comes as `on_item_release`, with `finished` set.
- **Pictures:** `stage(after, picture)`, at most eight. Java players see them. Bedrock
  players see the pose, and the item keeps its one picture.
- **Starting:** `on_interact` comes first, when the button goes down. Cancel it, and the
  player does not start (without ammunition, say). Turning to another slot ends the use
  without `on_item_release`.
- **While it is held:** `item_in_use(player)` tells the item, the hand and the ticks so far,
  for vanilla's items too, so a timer can show how far a wand is charged.
- **Wear:** `wear_item(player, hand, amount)` wears down the item in a hand by the game's
  rules (Unbreaking spares it now and then, creative mode always) and says whether that
  broke it. It works for any item that wears: your own tools, vanilla's swords.
- **Cooldowns:** `set_item_cooldown(player, item, ticks)` keeps a player from using an item, a
  vanilla one or your own, and greys it out for them; `item_cooldown` tells how long still.
  `on_interact` does not come for an item that rests, but it does for the block they click
  with it in hand: the block can still be used.
- **Shooting:** `shoot(shot)` on a player or a mob gives the id of what flies.
  `Shot::new(kind, speed)` takes arrows, tridents, snowballs, eggs, ender pearls, bottles,
  potions, wind charges, fireballs and skulls, which do on impact what they always do. It
  leaves the eyes the way the shooter looks, or `towards(direction)`; `spread(0.0)`
  makes it fly straight. An arrow can have a `damage` of its own, be `critical()`, and lie
  there for nobody (`no_pickup()`). `item(stack)` is what an arrow gives when it is picked
  up and what a thrown one looks like, a picture of your own included (for Java players).
- **When it hits:** mark what you shoot and look for the mark in `on_projectile_hit`:

  ```rust
  let arrow = player.shoot(&Shot::new("minecraft:arrow", 3.0))?;
  server::set_data(DataHolder::Entity(arrow), "burst", Some("yes"))?;
  // and in on_projectile_hit:
  if projectile.data("burst").is_some() { /* sparks */ }
  ```

Checked with scripted clients of both editions; not yet seen in a real game.

### Blocks of your own

Blocks work the same way: the plugin says what they are in `content`, and Flint does the
rest for both editions.

```rust
fn content() -> Content {
    Content::new()
        .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
        // Like vanilla's ores: an iron pickaxe or better, and it drops its gems.
        .block(CustomBlock::new("ruby_ore", "Ruby Ore", include_bytes!("../assets/ruby_ore.png"))
            .hardness(3.0)
            .blast_resistance(3.0)
            .needs(ToolLevel::Iron)
            .drops("gems:ruby", 1, 2))
        // Like a block of iron, with a top of its own and a faint glow.
        .block(CustomBlock::new("ruby_block", "Block of Ruby", include_bytes!("../assets/ruby_block.png"))
            .material(BlockMaterial::Metal)
            .top(include_bytes!("../assets/ruby_block_top.png"))
            .light(6)
            .needs(ToolLevel::Stone))
        // A pillar that lies along the face it is placed against, as a log does.
        .block(CustomBlock::new("ruby_pillar", "Ruby Pillar", include_bytes!("../assets/ruby_pillar.png"))
            .top(include_bytes!("../assets/ruby_pillar_top.png"))
            .bottom(include_bytes!("../assets/ruby_pillar_top.png"))
            .turns(BlockTurn::Axis))
        // A machine whose front faces the player who placed it, as a dispenser's does,
        // and that gives off a redstone signal while it works.
        .block(CustomBlock::new("gem_cutter", "Gem Cutter", include_bytes!("../assets/gem_cutter.png"))
            .material(BlockMaterial::Metal)
            .front(include_bytes!("../assets/gem_cutter_front.png"))
            .turns(BlockTurn::Facing)
            .emits_redstone())
        // Its picture has holes, and one sees through them.
        .block(CustomBlock::new("ruby_grate", "Ruby Grate", include_bytes!("../assets/ruby_grate.png"))
            .material(BlockMaterial::Metal)
            .see_through())
        // Not drawn at all: a rod (a model, see below) turns in its place.
        .block(CustomBlock::new("drive_shaft", "Drive Shaft", include_bytes!("../assets/gem_cutter.png"))
            .material(BlockMaterial::Metal)
            .hardness(2.0)
            .turns(BlockTurn::Axis)
            .unseen())
}
```

A block is a full cube with one picture on every side, unless you give it a model or another
shape (see "Models and shapes" below). Any side can have a picture of its own: `top`,
`bottom`, `front`, `back`, and `left` and `right`, as you see them when you look at the front.

- **The id** is made like an item's (`gems:ruby_ore`), and it is the block's name
  everywhere: `set_block("gems:ruby_ore")`, `get_block`, and the block events
  (`on_block_place`, `on_block_break`, `on_block_change`) name it the same way.
- **The item** that places the block comes with it, under the same id: `give(player,
  "gems:ruby_ore", 4)`. It is in the plugin's category of the creative inventory on Bedrock,
  and pick block finds it on both editions.
- **`material`** says what the block is like: `Stone` (the default), `Wood`, `Metal`,
  `Dirt` or `Wool`. It decides the tool that digs it fast (pickaxe, axe, pickaxe, shovel,
  none), its sounds, how it burns and how mobs and pistons treat it, and it sets a usual
  hardness that `hardness` and `blast_resistance` can change. A negative hardness makes a
  block that cannot be dug.
- **`needs(level)`**: the tool a player must use for the block to drop anything: `Hand`
  (no tool needed, the default), `Wood`, `Stone`, `Iron` or `Diamond`.
- **`light(0..=15)`** makes it glow.
- **`turns(...)`**: whether it turns when placed, as vanilla's blocks of that kind do.
  `BlockTurn::Axis` lies like a log along the line through the face it was placed
  against (its `top` and `bottom` pictures on its ends). `BlockTurn::Horizontal` faces
  the player like a furnace, one of four ways; `BlockTurn::Facing` like a dispenser, up
  and down too. The `front` picture is on the side that faces the player, and the others
  turn with it; a block that does not turn has its front to the north, its `left` to the
  east. (A block that lies along an axis has only a `top`, a `bottom` and sides.) Each way is a state
  of the block under vanilla's property, so its id can say which:
  `set_block("gems:gem_cutter[facing=up]")`, `/setblock ~ ~ ~ gems:ruby_pillar[axis=x]`,
  and `get_block` and the block events give it that way. `gems:gem_cutter` alone is the
  first way (north, or `y` for an axis).
- **`emits_redstone()`**: it can give off a redstone signal, as a block of redstone does,
  and redstone dust leads to it. It gives nothing until the plugin says
  `server::set_redstone_output(pos, power)` (0 to 15) for one placed block; that holds
  until changed or until the block goes. Only the plugin that owns the block can set it.
- **`fireproof()`**: fire and lava never set it alight. Wood and wool blocks burn like
  planks and wool otherwise; this keeps their sounds and tools without the burning.
- **`see_through()`** and **`unseen()`** are for blocks light goes through; see
  "Blocks light goes through" below.
- **`model(name)`** draws it with one of your models, and **`shape(...)`** says what players
  walk against and point at: a `Cube` (the default), a `Slab` or a `Rod`; see "Models and
  shapes" below.
- **Drops:** the block itself unless you say otherwise. `drops(item, min, max)` drops
  another item (vanilla's or your own), `drops_nothing()` nothing. `may_drop(item, chance)`
  adds one that comes only now and then: 0.05 is every twentieth time. Explosions drop it
  the way they drop vanilla blocks.
- **Tags** go with the content: `Content::tag(TagKind::Block, "minecraft:logs", &["gems:ruby_log"])`
  puts your block among the game's logs, and `TagKind::Item` its item. The game's own recipes go by
  those: an item in `minecraft:planks` makes sticks, chests and crafting tables, one in
  `minecraft:logs_that_burn` charcoal and campfires. See
  [data pack files](#world-generation-and-other-data-pack-files) and [recipes](#recipes).

In the game these are ordinary blocks. Players dig them at their own speed with the right
tool, pistons push them, TNT breaks them, mobs walk on them, light spreads from them, and
the world saves them under their own names. Commands know them: `/setblock ~ ~ ~
gems:ruby_ore`, `/fill`, `/execute if block`.

**Redstone.** A plugin's block hears the redstone around it as a dispenser does: when the
power it gets changes (a lever, a button, dust, a block of redstone next to it), plugins
are told with `on_redstone(pos, block, power, was)`. `power > 0 && was == 0` is a rising
edge, the moment to do one thing per pulse. `server::redstone_power(pos)` reads it at any
time. The gems example's gem cutter cuts a ruby out in front of it on each pulse, and gives
off a signal for a second while it works:

```rust
fn on_redstone(&mut self, pos: BlockPos, block: String, power: u8, was: u8) -> Outcome {
    if block.starts_with("gems:gem_cutter") && was == 0 && power > 0 {
        // ... drop the ruby ...
        if server::set_redstone_output(pos, 15).is_ok() {
            self.cutting.insert(server::schedule(20, 0), pos); // on_timer sets it back to 0
        }
    }
    Outcome::Allow
}
```

Dust that a block's own signal powers leads back into it, so a block that gives off
redstone hears its own signal (one less) too: look at `was` as above rather than at any
change. (How Bedrock draws dust beside a plugin block has not been seen in a real game
yet: the signal is the server's, so it works either way.)

**Blocks light goes through.** A block is solid unless you say otherwise: it stops light,
and what stands behind it is not drawn. Two kinds are not:

- `see_through()`: the block's pictures are drawn with their clear places clear. Fully
  clear pixels are holes, like glass or a grate; half-clear ones are tints, like stained
  glass. All pictures of a block are drawn one way on Bedrock, so one tinted pixel makes
  the whole block a tinted one there.
- `unseen()`: nothing is drawn in the world. Its pictures are still on its item and on the
  bits that fly when it breaks. Use it for the block of a machine that a model shows (a
  shaft, a cog, a wheel): the block does the work, is dug, pushed and powered, and the
  model turns in its place.

To the game both are like glass, whatever their material: light goes through and loses one
level, sky light too, redstone does not pass through them, mobs do not spawn on them and
nobody suffocates in them. Torches still stand on them. They are full cubes to walk on and
to click unless you give them another shape.

The gems example's drive shaft puts its rod where the block is placed:

```rust
fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
    if block.starts_with("gems:drive_shaft") {
        // axis() reads the way it lies from its id: "gems:drive_shaft[axis=x]".
        if let Ok(rod) = server::spawn_model("gems:shaft", middle(pos), ModelPose::along(axis(&block))) {
            let _ = server::spin_model(rod, ModelAxis::Y, 6.0);
        }
    }
    Outcome::Allow
} // ... and on_block_break finds the rod with entities_near and removes it.
```

**Models and shapes.** A block does not have to look like a cube, or take up one:

```rust
.block(
    CustomBlock::new("pedestal", "Pedestal", include_bytes!("../assets/gem_cutter.png"))
        .turns(BlockTurn::Horizontal)
        .model("pedestal")
        .shape(BlockShape::Slab),
)
.model(
    CustomModel::new("pedestal", include_str!("../assets/pedestal.json"))
        .texture("stone", include_bytes!("../assets/gem_cutter.png"))
        .texture("ruby", include_bytes!("../assets/ruby_block.png")),
)
```

- `model(name)` draws the block with a model of yours, made in Blockbench and declared as
  for "Models that turn and spin" below. It stands where the block does and turns with it:
  make it with its front on the north and its top up. For a block with `BlockTurn::Axis`
  make it standing up, as a log stands. The block's own picture is then only for the bits
  that fly when it breaks. The model may stick out of the block, but on Bedrock it must fit
  in 30 sixteenths of a block each way, and part of it must be inside the block's own cube.
  A model that does not fit, or that the plugin does not have, is left off with an error in
  the log, and the block is a cube with its pictures.
- `shape(BlockShape::Slab)` is the lower half of a cube: things stand on it half a block up.
  It can turn as `Horizontal` or not at all. A model for it has to cover all of the ground it
  stands on, if only with a thin plate: Java's game draws no ground under a slab, so one would
  look into the depths beside a smaller foot. (The log warns of such a model.)
- `shape(BlockShape::Rod)` is a thin rod through the middle, a quarter of a block thick,
  along the way the block lies or faces, and upright for one that does not turn.
- The two go together or alone. A model does not change what one walks against: a statue
  that is a full block to walk into has a model and no shape. A slab or rod without a model
  is drawn as a box of its shape with the block's pictures, on each side the part of the
  picture that lies over it.
- With `unseen()` the model is only on the item, and nothing is drawn in the world: that is
  how the gems example's drive shaft, a thin rod whose model turns, looks right in a hand.
- Light goes through a block with a model or another shape, so it counts as `see_through()`
  whether you say so or not; one that is not a full cube takes nothing from the light.
- Java has few places for the smaller shapes: 30 states of slabs, and 16 states of rods along
  each of the three axes (a rod that lies along an axis takes one of each, one that faces six
  ways two of each), all plugins of a server together. An entity shows any more
  ([room for more blocks](#room-for-more-blocks)).

**Stairs and slabs.** A block can have stairs and a slab that go with it, as vanilla's stone
bricks do:

```rust
let bricks = CustomBlock::new("ruby_bricks", "Ruby Bricks", include_bytes!("../assets/ruby_bricks.png")).hardness(2.0);
// Adds gems:ruby_bricks, gems:ruby_brick_stairs and gems:ruby_brick_slab, and the recipes
// that craft four stairs of six blocks and six slabs of three.
content.block_with_cuts("gems", bricks, "ruby_brick", "Ruby Brick")
```

- To players and to the game they are vanilla's stairs and slabs in all but their look: stairs
  go up away from who places them, hang upside down from the upper half of a side and make
  corners with other stairs, vanilla's too; a slab lies in either half, and a second one in the
  same place fills it and drops with it. Water can stand in both, light falls past them, and
  structures and plugins that turn blocks turn them.
- They have vanilla's states, so an id says which one it is:
  `gems:ruby_brick_stairs[facing=east,half=top,shape=outer_left,waterlogged=false]`,
  `gems:ruby_brick_slab[type=double,waterlogged=false]`. They are in the block tags
  `minecraft:stairs` and `minecraft:slabs`.
- `bricks.stairs(name, display_name)` and `bricks.slab(name, display_name)` give the two as
  blocks of their own, to change before you add them (what they drop, how hard they are) or to
  add only one. They take over the block's pictures for the sides, `top` and `bottom`, its
  material, hardness and light. `shape(BlockShape::Stairs)` and `shape(BlockShape::Halves)` make
  them from nothing. They cannot have a model, other pictures or properties of their own, and
  they turn by themselves.
- Java players see four kinds of stairs and four kinds of slabs, all plugins of a server together,
  as waxed copper ones, whose looks the real blocks do not need. An entity shows any more
  ([room for more blocks](#room-for-more-blocks)). The first by their ids, in the order of the
  alphabet, are the ones without.
- `shape(BlockShape::Slab)`, above, is the better choice for furniture and machines half a block
  high: it can have a model and properties.

**Doors, trapdoors and fence gates.** These too are vanilla's in all but their look:

```rust
.block(
    // A picture for the lower half and one for the upper, with the hinge on the left.
    CustomBlock::door("ruby_door", "Ruby Door", include_bytes!("../assets/ruby_door_bottom.png"), include_bytes!("../assets/ruby_door_top.png"))
        .material(BlockMaterial::Metal),
)
.block(
    CustomBlock::trapdoor("ruby_trapdoor", "Ruby Trapdoor", include_bytes!("../assets/ruby_trapdoor.png"))
        .material(BlockMaterial::Metal)
        .redstone_only(),
)
// The picture is what the gate is made of, as planks are for vanilla's.
.block(CustomBlock::gate("ruby_gate", "Ruby Gate", include_bytes!("../assets/ruby_planks.png")))
```

- Players open them by hand and redstone opens them. A door stands in two blocks and picks its
  hinge by what is beside it, two of them make a double door, villagers use one and zombies break
  one down as they do vanilla's. A trapdoor over a ladder can be climbed, and water can stand in
  it. A gate opens away from the player, is too high to jump over while it is shut, and fences
  and walls join it.
- With `redstone_only()` a door or trapdoor opens by redstone alone, as iron ones do. A gate has no
  such kind.
- What a door or trapdoor is made of (`material`) says how it opens: metal and stone sound like
  copper, everything else like oak, and one that only redstone opens like iron. They start out as
  wood of hardness 3.
- They have vanilla's states, so plugins and commands open them as they do vanilla's:
  `server::set_block_property(pos, "open", "true")`,
  `gems:ruby_door[facing=east,half=lower,hinge=left,open=false,powered=false]`. They are in
  the block tags vanilla's are in, such as `minecraft:doors` and `minecraft:fence_gates`.
- The pictures may have holes. They cannot have a model, pictures for other sides, or properties
  of their own, and they turn by themselves. A door drops itself once, whichever half is dug.
- A door's item is a flat picture made of its two; `item_texture(png)` gives it another one. That
  works for every block whose item should not look like the block.
- On Java each kind needs a vanilla door that opens the same way, whose look with redstone power
  Flint borrows (the game draws a powered door like any other). All plugins of a server together
  have eight doors and eight trapdoors that open like oak, as many that open like copper, one of
  each that opens like iron, and eight gates. An entity shows any more
  ([room for more blocks](#room-for-more-blocks)).

**Fences, walls and panes.** They go on to what is beside them, as vanilla's do:

```rust
// The picture is what the fence is made of, as planks are for vanilla's.
.block(CustomBlock::fence("ruby_fence", "Ruby Fence", include_bytes!("../assets/ruby_planks.png")))
// A wall with the look of a block's sides, its material, hardness and light.
.block(bricks.wall("ruby_brick_wall", "Ruby Brick Wall"))
// The picture of the pane, and one for its narrow sides.
.block(CustomBlock::pane("ruby_pane", "Ruby Pane", include_bytes!("../assets/ruby_pane.png"), include_bytes!("../assets/ruby_pane_edge.png")))
```

- A fence joins the fences of its kind, vanilla's too: those of wood when it is made of wood, as it
  is to begin with, and those of nether bricks when `material` says anything else. All of them join
  fence gates and full blocks. A mob on a lead can be tied to one. Walls join walls, panes and iron
  bars, are low or tall by what stands on them and have a post where vanilla's have one. Panes
  join panes, bars and walls. Fences and walls are too high to jump over, and water can stand in
  all three.
- Their states are vanilla's: `gems:ruby_fence[east=true,north=false,south=false,waterlogged=false,west=true]`,
  `gems:ruby_brick_wall[east=low,north=none,south=tall,up=true,waterlogged=false,west=none]`. They are
  in the block tags vanilla's are in, such as `minecraft:fences` and `minecraft:walls`.
- A pane's picture lies across the whole pane and may have holes, and its narrow sides have the
  middle stripe of the other picture. Its item is flat, with the picture of the pane or that of
  `item_texture(png)`. A fence and a wall look in the hand as vanilla's do. They have no recipes
  until you add some, no model, no other pictures and no properties of their own.
- Java has room for 16 fences and walls together and for four panes, all plugins of a server
  together. Fences and walls borrow the looks of vanilla walls that no wall has by itself (one that
  goes on to one side and has no post there), and panes those of waxed copper bars.
  A `BlockShape::Rod` that can stand upright takes some of the room fences and walls have. An entity
  shows any more ([room for more blocks](#room-for-more-blocks)).
- A fence or wall that joins nothing is as high as a block, not half a block higher, so one can jump
  onto a lone post. To a Java player who builds beside one it may look like vanilla's for a moment,
  until the server has answered. A Bedrock game decides by itself what its own fences, walls and
  panes join and knows only fences from all the rest, so one of them may look joined to a block
  of yours of another kind that it does not join.

**What lies flat: rugs, pressure plates and rails.** Nobody bumps into these:

```rust
// A sheet a pixel high, which turns with who lays it.
.block(CustomBlock::thin("ruby_rug", "Ruby Rug", include_bytes!("../assets/ruby_rug.png")).turns(BlockTurn::Horizontal))
// A pressure plate only players and mobs press, with another picture while it is down.
.block(
    CustomBlock::pressure_plate("ruby_plate", "Ruby Pressure Plate", include_bytes!("../assets/ruby_plate.png"), PressedBy::Mobs)
        .pressed(include_bytes!("../assets/ruby_plate_on.png")),
)
// A rail with a picture for the straight ones and one for corners, and one with redstone power.
.block(CustomBlock::rail("ruby_rail", "Ruby Rail", include_bytes!("../assets/ruby_rail.png"), include_bytes!("../assets/ruby_rail_corner.png")))
.block(CustomBlock::powered_rail("ruby_booster", "Ruby Powered Rail", include_bytes!("../assets/ruby_booster.png"), include_bytes!("../assets/ruby_booster_on.png")))
```

- A sheet lies on anything but air, as vanilla's carpets do, and drops when that goes, when a piston
  pushes it or water comes. It is a block like any other: it may have a `model`, `turns`,
  properties and light. One stands in it, not on it.
- Pressure plates work as vanilla's: `PressedBy::Anything` as one of wood, `Mobs` as one of stone and
  `Weight` as one of gold, whose signal grows with how many are on it. They give their redstone by
  themselves, so they have no `emits_redstone`. `on_plate_press` says who presses one, and may keep
  it up. The gems example's plate gives way to players who carry a ruby and to nobody else:

  ```rust
  fn on_plate_press(&mut self, _pos: BlockPos, block: String, by: Entity) -> Outcome {
      let may = block != "gems:ruby_plate" || by.kind == "minecraft:player" && rubies(by.id) > 0;
      if may { Outcome::Allow } else { Outcome::Cancel }
  }
  ```

  It is asked when the plate goes down, not for whoever else gets onto one that is down.
- Rails join each other and vanilla's, make corners and go up slopes, and carts run on them as on
  vanilla's. `rail`, `powered_rail`, `activator_rail` and `detector_rail` do what vanilla's of that
  name do; a powered rail hands its power on to others of its own kind only. Their pictures are
  seen from above with the north at the top: one that runs from the north to the south, and one that
  goes from the south round to the east. The powered ones have a second picture for when they have
  power instead, and no corners. Water can stand in a rail. Its item is flat, with the picture of
  the rail or that of `item_texture(png)`.
- The states of plates and rails are vanilla's: `gems:ruby_plate[powered=false]`,
  `gems:ruby_booster[powered=true,shape=ascending_north,waterlogged=false]`, and `power` from 0 to 15
  for `Weight`. They are in the block tags vanilla's are in, such as `minecraft:rails`. They have no
  model, no other pictures and no properties of their own, and no recipes until you add some.
- Java has room for 76 looks of them, all plugins of a server together (and of liquids): a sheet takes one for each
  way it turns and each value of its properties, a plate two, a plain rail ten and any other rail
  twelve. In water there is room for 25, which is two kinds of rails. An entity shows any more
  ([room for more blocks](#room-for-more-blocks)).
- Java players see them as pressed weighted plates, as tripwires tied to their hooks and in water as
  kelp. The line around the one they point at is that of those. A tripwire breaks at a touch, so
  a rail or rug shown as one may blink once when a player starts to dig it; it takes as long as
  it has to all the same.

**What hangs, and what one climbs: ladders, chains, lanterns and boards.** The rigging example has
one of each ([`rigging`](examples/rigging/src/lib.rs)):

```rust
// A chain of wool that players climb: a rope.
.block(
    CustomBlock::chain("rope", "Rope", include_bytes!("../assets/rope.png"))
        .material(BlockMaterial::Wool)
        .hardness(0.4)
        .climbable(),
)
.block(CustomBlock::ladder("iron_ladder", "Iron Ladder", include_bytes!("../assets/iron_ladder.png")))
.block(CustomBlock::lantern("ember_lantern", "Ember Lantern", include_bytes!("../assets/ember_lantern.png")).light(9))
// A gauge that hangs on a wall and shows how full a chest is.
.block(
    CustomBlock::panel("gauge", "Gauge", include_bytes!("../assets/gauge_empty.png")).property(
        "level",
        [BlockValue::new("empty"), BlockValue::new("full").front(include_bytes!("../assets/gauge_full.png"))],
    ),
)
```

- Ladders, chains and lanterns are vanilla's in all but their look: a ladder hangs on the side of a
  full block, a chain runs along the axis it is placed on and needs no hold, a lantern stands or
  hangs, and all three let water in. Their states are vanilla's too:
  `rigging:iron_ladder[facing=east,waterlogged=false]`, `rigging:rope[axis=y,waterlogged=false]`,
  `rigging:ember_lantern[hanging=true,waterlogged=false]`. They have one picture, no model, no
  properties of their own and no recipes until you add some.
- The pictures of a chain and a lantern are laid out as vanilla's. A chain's first three columns of
  pixels are the links seen from one side, the next three those from the other. A lantern has its
  lid and its glass from the side in the upper left corner (4 by 2 and 6 by 7 pixels), their ends
  below them, and the chain in the columns 12 to 14. The items are flat pictures cut out of these;
  `item_texture(png)` gives another one.
- `climbable()` lets players and mobs climb in a chain, or in a [plant](#plants-and-crops) one block
  high that says so: a vine. A ladder needs no such word.
- A board (`panel`) hangs on the side of a solid block, shows its front to who placed it and drops
  when what it hangs on goes. It may have properties, a front, a model and light like any other
  block, and water stands in it if it says `waterlogs()`. It is three sixteenths of a block deep.
- Java has few places for these, all plugins of a server together: 4 chains, 4 lanterns, 67 looks of
  what one climbs in (a ladder takes 4, a plant one for each of its states) and 39 looks of boards
  for each way they face. In water, ladders share the 25 places of rails. An entity shows any more
  ([room for more blocks](#room-for-more-blocks)). Only chains and ropes that an entity shows are
  not climbed on by Java players: the server's log names them.
- Java players see them as spare states of cave vines, of waxed copper chains and lanterns, and of
  crimson shelves. So a board has two ledges in the way, two sixteenths further out, at its top and
  its foot, as a shelf has.
- On Bedrock a plugin's ladders, ropes and vines are climbed by a part of blocks that Mojang still
  calls experimental, so a server that has any of them turns on the experiment "Upcoming Creator
  Features" for its Bedrock players. This has been tried with scripted clients only.

**Buttons, levers and torches.** From the same example:

```rust
.block(CustomBlock::button("brass_button", "Brass Button", include_bytes!("../assets/brass_button.png")).material(BlockMaterial::Metal))
// The picture of the stick, and that of what its foot is cut from.
.block(CustomBlock::lever(
    "belaying_pin",
    "Belaying Pin",
    include_bytes!("../assets/belaying_pin.png"),
    include_bytes!("../assets/belaying_pin_rail.png"),
))
// A torch that is burning or out.
.block(CustomBlock::torch("signal_light", "Signal Light", include_bytes!("../assets/signal_light.png")).property(
    "lit",
    [BlockValue::new("true"), BlockValue::new("false").texture(include_bytes!("../assets/signal_light_out.png")).light(0)],
))
```

- Buttons and levers are vanilla's in all but their look: they go on floors, walls and ceilings, give
  power through what they are on, and drop when that goes or water comes. A button of stone or metal
  works and sounds like vanilla's of stone (for a second, by hand alone), any other like one of oak
  (for a second and a half, and arrows press it too). `on_interact` comes first: cancel it and nothing
  is pressed, or do more than the game does. Their states are vanilla's:
  `rigging:brass_button[face=wall,facing=west,powered=true]`. They are in the block tags vanilla's are
  in, such as `minecraft:buttons`, and have no model and no properties of their own.
- A torch is one block, where vanilla has two: `facing` is `up` for one that stands on the ground, and
  for one on a wall the way it leans, `rigging:signal_light[facing=east,lit=true]`. It breaks at a touch
  and drops when what it is on goes. It has vanilla's light unless you say another, may have properties,
  and shows no flame that flickers and no smoke by itself: [say so](#blocks-that-smoke-spark-and-hum),
  `BlockEffect::torch()` is what vanilla's shows.
- A button shows the middle of a picture of what it is made of, as vanilla's do of planks. The
  pictures of a lever's stick and of a torch are laid out as vanilla's: the two columns of pixels in the
  middle, from the seventh row down. The items of levers and torches are flat pictures made of those;
  `item_texture(png)` gives another one.
- There is no end to those Java players can see. On floors and ceilings nine kinds of wooden buttons
  and two of stone are blocks to them, and on ceilings two kinds of levers; on the ground levers and
  torches share the places of [plants](#plants-and-crops); and on walls there is one place for all of
  them. Entities show the others ([room for more blocks](#room-for-more-blocks)), so on a server with
  several kinds those on walls are entities.
- To a Java player's game those on walls are hooks for strings, those on the ground sugar cane or
  saplings, and buttons on floors other buttons: the line around the one they point at is that of
  those. Real buttons of these kinds on floors and ceilings are shown turned half round on a server
  with such a plugin, which only their grain tells.

**What a block sounds like.** As what it is made of (`material`), or as you say:

```rust
.block(
    CustomBlock::new("bell_stone", "Bell Stone", include_bytes!("../assets/bell_stone.png")).sounds(
        BlockSounds::new()
            .breaks("minecraft:block.bell.resonate") // one of the game's
            .places("gems:chime")                    // or one of your own
            .steps("")                               // or none at all
            .volume(0.6)
            .pitch(1.4),
    ),
)
```

What you leave out stays as it is, but for the volume and the pitch, which are for all of them.
`BlockSounds::all("gems:chime")` is the same sound for everything. `hits` is heard again and again
while somebody digs the block, and `falls` when somebody falls onto it and is hurt. Players of both
editions hear them, but for a Java player's own steps: those sound like steps on the vanilla block
their game shows it as. (With the companion mod, all that a player does to the block themselves
sounds like its material.)

**Blocks that stand in water.** Water washes round a vanilla slab or fence; round a block of
yours it does when you say `.waterlogs()`:

```rust
CustomBlock::new("ruby_grate", "Ruby Grate", include_bytes!("../assets/ruby_grate.png"))
    .see_through()
    .waterlogs()
```

- Placed into water the block leaves the water there. Buckets, dispensers and
  `server::place_fluid` fill it, and take the water out again. Broken it leaves its water
  behind, and a piston pushes it dry, as with a vanilla slab.
- Water flows into and out of a rod or a slab. A full cube keeps its water in, as vanilla's
  leaves do, and none flows into it.
- Its id says whether water is in it: `gems:ruby_grate[waterlogged=true]`.
  `block_property(&block, "waterlogged")` reads it, and
  `server::set_block_property(pos, "waterlogged", "true")` changes it. The rest of the block
  stays as it is.
- It is for blocks light goes through: see-through and unseen ones, slabs and rods, and those
  drawn with a model. A solid cube leaves no room for water: it stays dry, with a warning in
  the log.
- The block has each of its states twice, dry and in water. Java has as many places for the
  ones in water as for the dry ones, so this takes nothing from the numbers here.

**Blocks that hold items.** `holds` gives a block slots for items, as a chest or a furnace
has them:

```rust
.block(
    CustomBlock::new("crusher", "Gem Crusher", include_bytes!("../assets/crusher.png"))
        .top(include_bytes!("../assets/crusher_top.png"))
        // Two rows that open like a chest: hoppers fill the upper one, empty the lower one.
        .holds(BlockHolds::chest(2).takes(0..9).gives(9..18)),
)
```

- `BlockHolds::chest(rows)` has one to six rows of nine slots. A player who uses the block
  sees them in a chest screen with the block's name on it, and can put anything in and take
  anything out. Answer `Cancel` to `on_interact` to keep it shut.
- `BlockHolds::new(slots)` has 1 to 54 slots that no screen shows: only the plugin, hoppers
  and commands reach them (a funnel, a depot, a machine with a menu of its own).
- `takes` and `gives` name the slots that hoppers, droppers and `insert_item` fill, and that
  hoppers and `extract_item` empty; all of them unless you say. The side does not matter.
- The world keeps the items, the block spills them when it breaks, a comparator reads how
  full it is, `/item` and `/data` work on it, and an item that is renamed on an anvil and
  placed gives its name to the screen. Pistons cannot move the block, as they cannot move a
  chest.
- `server::container(pos)` reads the slots and `set_container_slot` changes one.

`on_contents_change(pos, block)` tells the plugin that something was put in or taken out, at
the end of the tick and once however much changed, so a machine need not look all the time.
It also comes when the block's chunk comes into play with items in it, after a restart or
`/plugins reload` too: that is when a machine goes on with its work. What plugins change
themselves is not told. The gems example's crusher makes three rubies of each ruby ore:

```rust
fn on_contents_change(&mut self, pos: BlockPos, block: String) -> Outcome {
    let ready = block.starts_with("gems:crusher") && server::container(pos).is_some_and(|slots| next_ore(&slots).is_some());
    if ready && !self.crushing.values().any(|p| *p == pos) {
        self.crushing.insert(server::schedule(20, 0), pos); // on_timer swaps the ore for rubies
    }
    Outcome::Allow
}
```

A Bedrock game opens a chest screen on a chest only, so that player alone is shown one above
the head while the screen is open, as for [item menus](#menus-and-the-screen). Its screen
always has three rows or six: slots in rows the block does not have take nothing. Do not give
a block fewer slots in a new version of a plugin: what was in the last ones is lost.

**Blocks that keep data.** How fast a machine runs, whose it is, what it has done so far: a
block with `keeps_data` holds what a plugin puts there. It is saved with the world, goes
where the block goes (with a [structure](#structures-that-move) that moves, with `/clone`)
and is gone when the block breaks, so nothing has to be looked after:

```rust
CustomBlock::new("pedestal", "Pedestal", include_bytes!("../assets/pedestal.png")).keeps_data()

fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, _face: Direction) -> Outcome {
    if block.starts_with("gems:pedestal") {
        let _ = pos.set_data("owner", &player.uuid);
    }
    Outcome::Allow
}
// Later: pos.data("owner"), pos.remove_data("owner"), server::data_keys(DataHolder::Block(pos))
```

- Blocks that hold items keep data without asking for it, and so do vanilla's chests, signs,
  furnaces and all others that have data of their own. On any other block `set_data` fails.
- Entities keep data the same way: `entity.set_data("tame", "yes")`, for as long as they live.
  Players do not: keep that in `storage` under the player's uuid.
- Keys and values are text. Each plugin sees only its own, and may keep 64 KiB on one block
  or entity. No player's game is sent any of it.
- Pistons cannot push a block that keeps data or holds items.

**Blocks with properties of their own.** A machine that glows while it works, a plant that
grows, a valve that is open or shut: `property` gives a block a property with 2 to 16
values, each with the pictures, model and light it has then.

```rust
CustomBlock::new("crusher", "Gem Crusher", include_bytes!("../assets/crusher.png"))
    .top(include_bytes!("../assets/crusher_top.png"))
    .holds(BlockHolds::chest(2).takes(0..9).gives(9..18))
    .property("lit", [
        BlockValue::new("false"),
        BlockValue::new("true")
            .texture(include_bytes!("../assets/crusher_lit.png"))
            .top(include_bytes!("../assets/crusher_top_lit.png"))
            .light(7),
    ])
```

- The block is placed with the first value. `server::set_block_property(pos, "lit", "true")`
  changes it. It stays the same block: the way it is turned, the items it holds, an open
  screen and the redstone it gives stay as they are. (The call works on vanilla's blocks too:
  `("lit", "true")` on a furnace, `("open", "true")` on a door.)
- Its id says which value it has, in events, commands and `server::get_block`:
  `gems:crusher[lit=true]`. `block_property(&block, "lit")` reads it.
- What a value does not say is as the block itself says. The item looks like the first value.
- A block can have several, up to 6: say `property` again for each. It then has a state for
  each way to combine their values, at most 64: `gems:wind_rose[points=east,lit=true]`. What
  two of them say about different sides goes together; where both say something about the
  same side, the model or the light, the later one has the say. Here `points` turns the arrow
  on the top, and `lit` is about the light alone:

  ```rust
  CustomBlock::new("wind_rose", "Wind Rose", include_bytes!("../assets/wind_rose.png"))
      .front(NORTH).back(SOUTH).left(EAST).right(WEST) // a letter on each side
      .property("points", [
          BlockValue::new("north").top(TO_NORTH), BlockValue::new("east").top(TO_EAST),
          BlockValue::new("south").top(TO_SOUTH), BlockValue::new("west").top(TO_WEST),
      ])
      .property("lit", [BlockValue::new("false"), BlockValue::new("true").light(10)])
  ```
- Names are lowercase letters, digits and `_`. `facing`, `axis` and `waterlogged` are taken.
- A block has a state for each value (or each way to combine several properties') in each way it can be turned, and each of them counts
  against the limits below. For something with many looks, such as a gauge's needle, let a
  [model of your own](#models-that-turn-and-spin) stand on the block instead.

How they reach players, with nothing installed on their side:

- **Bedrock** players get real blocks of their own. The server names them when a player
  joins, with their textures in the same pack as the items, and the game draws them,
  digs them and plays their sounds by itself.
- **Java** players see them through the resource pack. A Java game cannot learn new
  blocks from a server, so each plugin block is shown as a note block state the game
  does not otherwise need, and the pack gives that state the plugin's model. Blocks light
  goes through are shown as spare states of leaves instead (the game lets light through
  those), rods as spare states of waxed lightning rods, slabs as spare states of sculk
  sensors, and stairs, doors, fences and the like as those of vanilla's, which have just those shapes. The real ones of all these keep working and look
  as always.

What follows from that on Java, for a game with nothing installed:

- There are 1,325 spare note block states for solid blocks. A block that turns uses one for each
  way (three for an axis, four or six for a front), times the values of each property of its own.
  Blocks light goes through have 182 states of their own, spare states of leaves; an unseen block
  needs only one of them for each value, whatever ways it turns (an unseen rod one for each axis it
  can lie along). There are as many again of each kind, solid cubes aside, for blocks that
  [stand in water](#blocks-of-your-own). Past those, an entity is a block's look
  ([room for more blocks](#room-for-more-blocks)).
- A block light goes through is a leaf block to the player's game, which shows in small
  ways: water drips from under it in the rain, a leaf may fall from one now and then
  (never from the first 12 states of a server), the bits that fly when it breaks may be
  tinted green, and walking on it sounds like leaves (grass, for most kinds). With the video option "Cutout
  Leaves" off, the game draws leaves solid, and see-through blocks with them: their
  holes are filled in. An unseen block shows nothing either way. Slabs and rods have
  smaller marks of the kind: they sound like a sculk sensor or copper to walk on, a slab
  gives off a light of 1, and a rod that is the highest thing around sparks in a
  thunderstorm.
- The server does the digging: while a player digs a plugin block the server counts the
  progress with the block's real hardness and tool, shows the cracks and breaks the
  block, because the player's game would dig it like a note block.
- Walking on a plugin block and hitting it sound like wood (the note block's sounds).
  Placing and breaking sound right, except to a creative player breaking one, who hears
  wood too.
- The server sends the light of a glowing plugin block: the player's game lights its
  world itself, takes the block for a note block, which gives none, and would take the
  glow away again whenever it works out the light around a change close by. So the
  light goes out when the block appears and again after every change near it.
- A player who declined the pack sees note blocks, or leaves for the blocks light goes
  through.

**The optional companion mod.** Java players who want plugin blocks to feel like real
blocks can install the Flint companion, a small Fabric mod (`companion/` in Flint's
repository; it needs Fabric Loader and nothing else). The server sends every Java player
a table of its plugin blocks while they join; a game without the mod drops it unread,
and the mod answers it. From then on that player's game knows which states are which plugin
blocks: it digs them itself at their real speed with the right tools
(the server still checks the time a dig took, as for any block), plays their own step,
hit, place and break sounds (those of their material), lights them itself, and lets no
leaves fall and no sparks fly from the ones light goes through. The plugin does nothing for this: the same block definition serves all three kinds of
player. The mod changes nothing on other servers and adds nothing to the game's
registries; it still shows the blocks through the pack, so a player with the mod who
declines the pack sees note blocks that dig like the plugin's blocks.

Good to know:

- Blocks are fixed when the server starts, like items. A world remembers a plugin block
  by name: start the server without the plugin and its blocks stay in the world, as [said
  above](#running-plugins).
- A block that breaks a rule (the rules for items, and light above 15) is left out with
  an error in the log. A block told to drop an item nobody knows drops itself instead,
  also with an error. Vanilla items are named in full: `minecraft:diamond`.
- A solid block whose picture has clear places gets a warning in the log: it probably
  wants `see_through()`.
- Not yet: beds, shapes of your own to walk against, and a block's own behaviour
  beyond the events.
- Checked so far with scripted clients of both editions: they place the blocks (a block
  that turns facing them), read the states and ids the server sends, dig them and
  collect the drops, and one plays the
  companion mod's part (reads the table, answers, digs at the real speed). They were
  seen in the real Java game, without the mod. The Bedrock block definitions follow the form the
  official server uses for its own blocks and, for the ones light goes through, for an
  add-on's blocks, not a custom block seen working in a game.

#### Furniture: blocks larger than a block, and seats

A table two blocks long, a wardrobe, a statue, a large machine: a block with a
[model](#models-that-turn-and-spin) can take more places than its own (API 0.105). `takes` says
how far each of the others is from it, -1 to 1 to the east, up and to the south, as the model
stands as made: with its front to the north, so that the east is to the left of who looks at it.

```rust
CustomBlock::new("sofa", "Sofa", include_bytes!("../assets/cloth.png"))
    .model("sofa") // 32 sixteenths wide
    .turns(BlockTurn::Horizontal)
    .takes(&[(1, 0, 0)])
    .seat(0.5, 0.45, 0.4)
    .seat(1.5, 0.45, 0.4)
```

It is one block with one item, and Flint does what is to be done for that:

- It is placed where there is room for all of it: with one of its lowest places on the ground that
  was clicked (its own, if there is room for the others then), or its highest under a ceiling.
- Whichever of its places is dug, blown up or replaced, it goes as a whole and drops once. Pistons
  do not move it.
- Its model goes over all its places, so it can be up to three blocks wide each way. A picture
  shows again in every block a box goes through, unless the face has a `uv` of its own.
- In a slot it is a picture that Flint draws of the model, or your `item_texture`.
- Players walk against a full cube in each of its places. Name those the model fills: the others
  may stay out (the space under a table's end, say, cannot be walked through if you name it).

In the world each place is a block with the property `part`: `0` is its own, `1` the first of the
list and so on. All that belongs to the block is in the first one: its data, its items, the
redstone it gives. Every event tells of that one, whichever was clicked, and the calls about data,
items and redstone find it from any of them, so most plugins never look at `part`.
`server::whole_block(pos)` tells all its places, and `server::set_block` puts it down whole (over
whatever is there). Only `on_block_place` is asked for each place, so that protected land stays
protected.

**Seats.** Any block can have up to 16, of one place or several: `seat(x, y, z)` is a point in
blocks from the lower corner of its own place, where whoever sits has their seat. A right click
without sneaking takes the free seat nearest to it, and sneaking gets up again, to a free place
before the block or beside it. They look to the block's front as they sit down; `seat_turned(x, y, z,
180.0)` is a seat that looks the other way, for a table with a bench on both sides. A block that opens
(`holds`) opens instead. What a plugin can do:

- `server::sit_down(entity, pos, 0)` seats a player or a mob, `server::sitters(pos)` tells who sits
  on each seat, and `server::dismount(entity)` has them get up.
- Who sits rides something nobody sees, so `on_mount` is asked first and can say no, and
  `on_dismount` tells that they got up. It is gone when they do, and never saved: whoever leaves the
  game sitting comes back standing beside the block.

On Java the whole model is drawn at the first place, and the others are barriers, which look like
nothing; the server does the digging. On Bedrock each place draws its part of the model. The example
[`parlour`](examples/parlour/src/lib.rs) has a table, a sofa, an armchair, a wardrobe, a clock and a
statue, and has creatures sit down beside you.

### Plants and crops

A flower, a sapling, a mushroom, a crop: `CustomBlock::plant` makes a block that is two
crossed sheets with its picture on them. Nobody bumps into it, it breaks at a touch, and it
comes off by itself when what it stands on is gone or water reaches it.

```rust
// A flower: it stands where the game's own do.
CustomBlock::plant("ruby_rose", "Ruby Rose", include_bytes!("../assets/ruby_rose.png")).light(3)

// A crop: planted with seeds on farmland, ripe after a while, and the seeds come back.
CustomBlock::plant("ruby_wheat", "Ruby Seeds", include_bytes!("../assets/ruby_wheat_0.png"))
    .item_texture(include_bytes!("../assets/ruby_seeds.png"))
    .grows_on(["minecraft:farmland"])
    .property("age", [
        BlockValue::new("0"),
        BlockValue::new("1").texture(include_bytes!("../assets/ruby_wheat_1.png")),
        BlockValue::new("2").texture(include_bytes!("../assets/ruby_wheat_2.png"))
            .drops("gems:ruby", 1, 2)
            .drops("gems:ruby_wheat", 1, 3),
    ])
    .grows("age", 8)
    .least_light(9)
    .bone_meal()

// Two blocks high: the picture of the lower one, and that of the upper one, which its item has too.
CustomBlock::tall_plant(
    "ruby_rose_bush",
    "Ruby Rose Bush",
    include_bytes!("../assets/ruby_rose_bush.png"),
    include_bytes!("../assets/ruby_rose_bush_top.png"),
)
.bone_meal_multiplies()
```

- `grows_on` names the blocks it can stand on, vanilla's, your own (`gems:ruby_soil`) or all in
  a `#tag`. Without it that is `#minecraft:supports_vegetation`: grass, dirt and farmland. (The
  game's tag `minecraft:dirt` has no grass blocks in it.) Commands and data packs' features ask
  the same question, so land you make with `LandAddition` has no flowers on stone.
  A plant that can stand on farmland keeps it from turning back to dirt.
- `replaceable()` lets another block be put right in its place, as with short grass.
- The item is a flat picture: the plant's, or the one `item_texture` gives (as for any block).
- `grows(property, one_in)` lets a block go through the values of one of its
  [properties](#blocks-of-your-own) by itself, from each to the next up to the last. A block
  gets a random tick every 68 seconds on average (the game rule `random_tick_speed`), and at one in
  `one_in` of those it takes a step. `least_light` is what it needs for that (vanilla's crops
  want 9), and `bone_meal()` lets bone meal help. Any block can grow, not only a plant.
  `server::set_block_property` changes its age as well, and never waits for light.
- `tall_plant` is two blocks high, as the game's rose bush is. Placing it puts both there if
  there is room, and when one goes so does the other, with one drop for both. Its property `half`
  is `lower` or `upper`: a plugin that places one by itself sets `gems:ruby_rose_bush[half=lower]`
  and, above it, `gems:ruby_rose_bush[half=upper]`. In a data pack's feature a `minecraft:simple_block`
  places both. A tall plant has no properties of its own, no model, and does not grow; a sapling
  can grow into one (a template of the two blocks as its tree).
- On a plant that does not grow, `bone_meal_turns_into(id)` says which other plant bone meal makes
  of it, vanilla's or yours, as short grass becomes tall grass, and `bone_meal_multiplies()` lets its
  item drop once more, as with the game's rose bush.
- `drops` on a value says what the block drops then, in place of its own drops: say it once for
  each item (the plant's own id is its seeds). `drops_nothing()` is for one picked too early.
- A plant can have a [model](#models-that-turn-and-spin), light, tags, redstone and data like any other
  block. It cannot turn, hold items or stand in water, and its material, hardness and tool do
  not matter: it sounds like grass and burns like a flower.
- **Java** players see a plant as a state of a vanilla one that their game does not need:
  sugar canes of other ages, saplings, then tripwires that hang free. There are 72 of those,
  and a plant takes one for each way to combine the values of its properties, and a tall one two,
  so that is 72 flowers or 18 crops with four ages. An entity shows any more
  ([room for more blocks](#room-for-more-blocks)). The
  first 24 sound like grass to break, the others like stone; the real canes, saplings and
  tripwires keep working and look as always. **Bedrock** players get real plants of
  the plugin's, as many as there are.
- Checked with unit tests and scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

### Liquids of your own

Honey, oil, acid: `CustomBlock::fluid` makes a block that flows. From
[`vats`](examples/vats/src/lib.rs):

```rust
.block(
    CustomBlock::fluid("honey", "Honey", include_bytes!("../assets/honey.png"))
        .pace(20)
        .reach(3)
        .hardens("minecraft:water", "minecraft:honeycomb_block")
        .hardens("minecraft:lava", "minecraft:magma_block"),
)
.block(
    CustomBlock::fluid("acid", "Acid", include_bytes!("../assets/acid.png"))
        .bucket_name("Bucket of Acid")
        .reach(5)
        .light(7)
        .hardens(HONEY, "minecraft:slime_block"),
)
```

- **It flows as water does**: down wherever it can, towards the nearest drop, round corners and
  through gaps, and dries up without its source. `pace` says how many ticks it takes for each
  block (5 for water, 30 for lava), `reach` how many blocks it goes on level ground (7 and 3), and
  with `renews()` a place between two sources becomes one too, as with water.
- **Where it meets another fluid** it turns into the block you name with `hardens`, whichever of
  the two came first: vanilla's water and lava, or another plugin's liquid by its id. What you
  do not name it stops at.
- **Its item is a bucket of it**, with the block's id. Players pour it out and take it up again
  with an empty bucket, dispensers do both, creative players find it with the items, and used in
  a recipe it leaves an empty bucket. Without `item_texture(png)` Flint draws a bucket with
  the liquid's own colour in it.
- **Whoever is in it swims** where it is deep, floats, holds their breath and stops burning, as in
  water, and wades through what flows or falls. What else it does is for you to say.
  `on_fluid_touch` tells within half a second who got in, and again every half second:

  ```rust
  fn on_fluid_touch(&mut self, entity: Entity, _pos: BlockPos, fluid: String, eyes: bool) -> Outcome {
      match (fluid.as_str(), &entity.item) {
          (ACID, Some(item)) => self.dissolve(&entity, item),
          // Twice as bad for who is in over their head.
          (ACID, None) => _ = entity.damage(if eyes { 4.0 } else { 2.0 }),
          ...
  ```

- **For your code** it is a block with water's property: `vats:honey[level=0]` is a source, 1 to 7
  flow (1 is the most), 8 falls, and 9 is a source with more of it on top. `get_fluid`,
  `take_fluid` and `place_fluid` know it by its id, so a pump that moves water moves honey too.
- **How it looks:** `texture` is the liquid itself, and `top(png)` another picture for its
  surface. It goes down in steps where vanilla's water slopes, and its picture stands still. Give it
  no see-through places: there is water behind it in the deep parts, and who dives sees blue. It
  has no shape, model, turns, properties or items of its own.
- **Java** players can see 12 liquids with a look of their own, all plugins of a server together.
  The rest look like water to them. What flows is shown on the same room as rugs, plates and rails,
  a liquid taking 8 of the 76 looks there. They see the deep parts as the tip of a kelp and the rest
  as a pressed plate, and aim at it as at those: a click on it reaches what is behind it all the
  same. **Bedrock** players see as many as there are, and look right through them.
- Liquids that new land comes with (a data pack's lake) flow once something next to them changes.
- Checked with unit tests and scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

### Trees

A tree of your own is a log, leaves and a sapling, and the tree itself:

```rust
Content::new()
    .block(
        CustomBlock::new("ruby_log", "Ruby Log", include_bytes!("../assets/ruby_log.png"))
            .top(include_bytes!("../assets/ruby_log_top.png"))
            .bottom(include_bytes!("../assets/ruby_log_top.png"))
            .turns(BlockTurn::Axis)
            .material(BlockMaterial::Wood),
    )
    // The game's rules go by its tags: this makes the log a trunk that leaves hold on to.
    // (`logs_that_burn` is in `logs`, and the recipes for charcoal and campfires ask for its items.)
    .tag(TagKind::Block, "minecraft:logs_that_burn", &["gems:ruby_log"])
    .tag(TagKind::Item, "minecraft:logs_that_burn", &["gems:ruby_log"])
    .block(
        CustomBlock::leaves("ruby_leaves", "Ruby Leaves", include_bytes!("../assets/ruby_leaves.png"))
            .may_drop("gems:ruby_sapling", 0.05),
    )
    .block(
        CustomBlock::sapling("ruby_sapling", "Ruby Sapling", include_bytes!("../assets/ruby_sapling.png"), Tree::feature("gems:ruby_tree"))
            .big_tree(Tree::feature("gems:big_ruby_tree"), 1),
    )
    // The trees, as a data pack writes them (`minecraft:tree`).
    .world_file("gems/worldgen/feature/ruby_tree.json", include_str!("../assets/ruby_tree.json"))
    .world_file("gems/worldgen/feature/big_ruby_tree.json", include_str!("../assets/big_ruby_tree.json"))
```

- **A sapling** is a [plant](#plants-and-crops), so `grows_on` says where it stands, and it can
  go through a few looks first (`grows`). Then it turns into its tree as vanilla's do: at one in
  14 random ticks (`turns_into_tree(n)` for another number), in a light of 9 or more
  (`least_light`), and with bone meal in 45 of 100 cases. If there is no room it stays a sapling.
- `or_tree(tree, weight)` adds another tree that it becomes `weight` times as often as the first,
  and `big_tree(tree, weight)` one that four saplings in a square become.
- **A tree** is a `Tree::feature`, one of the game's (`minecraft:cherry`) or of a data pack file
  of yours, or a `Tree::template`: a file (`gems/structure/ruby_tree.nbt`), or what your plugin
  saved with [`template::save`](#templates-trees-and-structures). A template is turned any way by
  chance, stands with the middle of its lowest layer where the sapling was, and grows only where all of its
  blocks find air, leaves or plants. It is at most 32 blocks wide.
- **Leaves** go away by themselves, at a random tick, when no block of the tag `minecraft:logs` is
  within six blocks, from leaves to leaves, vanilla's too. The game's own leaves do not hold on
  through yours. Those a player places stay: they have a property `persistent`, `true` for those.
  They drop only what you say, and shears and Silk Touch take them whole. A hoe digs them quickly.
- In the block tags the leaves are where oak leaves are, and the sapling where oak saplings are.
- Let trees grow in new land with [`LandAddition::surface`](#ores-and-plants-in-the-land), as
  the gems example does in birch forests, or put one down at any time with `server::place_feature`.
- Leaves take two of Java's places for blocks light goes through, and a sapling one of those for
  plants.
- Checked with unit tests and scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

### Models that turn and spin

A model is a shape of your own put into the world on its own, not as a block: a shaft, a
cog, a wheel, a fan blade. It can stand any way and spin round an axle, smoothly, on both
editions, with nothing installed. Machines are made of a block that does the work and
models that show it moving.

Make the shape in [Blockbench](https://www.blockbench.net) as a Java block model and
export it (File, Export, Export Block/Item Model): boxes from `[0, 0, 0]` to
`[16, 16, 16]` for one block (-16 to 32 allowed), each face naming a picture as
`#key`. Declare it in `content` with the pictures by those keys:

```rust
.model(
    CustomModel::new("cog", include_str!("../assets/cog.json"))
        .texture("ruby", include_bytes!("../assets/ruby_block.png"))
        .texture("axle", include_bytes!("../assets/gem_cutter.png")),
)
```

Then put it where it goes and set it spinning:

```rust
// The middle of the model goes at `at`. Made lying flat (its axle up), it is turned to
// lie east-west, as a log placed against the side of a block does.
let at = Location { x: x as f64 + 0.5, y: y as f64 + 0.5, z: z as f64 + 0.5, ..location };
let cog = server::spawn_model("gems:cog", at, ModelPose::along(ModelAxis::X))?;
// 18 degrees a tick (a turn a second) round its own axle: the y of the shape as made.
server::spin_model(cog, ModelAxis::Y, 18.0)?;
// Later: a new pose, at once, keeping the spin; 0 stops it.
server::pose_model(cog, ModelPose::facing(Direction::Up))?;
server::spin_model(cog, ModelAxis::Y, 0.0)?;
```

- **The pose** turns the model as a block state turns its block model: `x` degrees round
  the east-west line (90 turns its north side down), then `y` round the vertical (90
  turns north to east). `ModelPose::along(axis)` lays a model made standing up along an
  axis, as a log; `ModelPose::facing(direction)` turns one made facing north to face a
  way, as a dispenser.
- **The spin** is degrees a tick (-360 to 360) round the model's own `x`, `y` or `z` as
  you made it, before the pose turns it. The model keeps spinning by itself until you
  stop it, also after a restart; a model that stops stands as it was posed.
- The model is an entity: `spawn_model` returns its id, `remove_entity` takes it away,
  `entities_near` finds it again (its kind is `minecraft:item_display`), and the world
  keeps it. Only the plugin that declared a model may put it into the world, pose it or
  spin it. Nothing collides with it and it cannot be hit.
- Java players see an item display holding the model (the server's resource pack has
  it), which the server turns; a spinning one is sent a few ticks ahead and the client
  glides there, so spinning costs one small packet every few ticks. Bedrock players see
  an entity type of the plugin's own (`gems:cog`) that the Bedrock pack draws, and their
  game spins it by itself from the speed the server gives it.
- A model may be drawn larger or smaller than a block: give it a scale with
  `merge_entity_data(id, "{transformation:{scale:[4f,4f,4f]}}")`. Bedrock's entities have one
  size for every direction, so they take the middle number (up and down). Players on both
  editions then see the same size, and one model can stand for a picture many blocks wide.
- It may also stand off its entity's place, and glide there: give it a translation and the
  ticks it takes, as for any Java display:
  `{start_interpolation:0,interpolation_duration:10,transformation:{translation:[0f,2f,0f]}}`.
  Both editions draw the way there by themselves, and the server does such a change quickly, so
  a plugin can keep many hundred models moving with a few changes a second each. Turn one at
  once with `Rotation` (without a `teleport_duration`). Bedrock leaves out other changes of the
  transformation (its own rotations, or a size that is not the same in every direction).
- Models whose names differ only in a number at the end (`wave0`, `wave1`, up to 64 of them) are
  one family: a model can go from one of them to another by getting the other's `item`
  (`entity_data` of one that shows it) without vanishing for a moment on Bedrock.
- Pictures may be half see-through, as water or coloured glass is; both editions blend them
  with what is behind.
- A model is lit by the block its middle is in. Inside a solid block it is drawn dark on
  Java, so make the block of a machine `unseen()` or `see_through()` when the model stands
  in its place (the gems example's drive shaft), or put the model beside it (its gem
  cutter's cog).
- Up to 512 models in all, with 256 boxes and 16 pictures each (square PNG, 8x8 to
  64x64). A box may be turned up to 45 degrees round one axis, as in Java models.
  Bedrock does not draw pictures turned by a quarter turn on a face.
- Checked so far with scripted clients of both editions: Java gets the display, the
  pack's files and rotations a quarter turn apart every five ticks; Bedrock gets the
  entity type in its list, the properties, the pack's files and the entity with its
  pose and spin. Seen in the real Java game, not yet in a real Bedrock game; the Bedrock geometry's
  directions follow Mojang's sample models and Blockbench's export. On Bedrock a spin
  that changes speed jumps to a new angle.

### Machines

A machine is a block of your own that does something to the world: `on_redstone` or a timer
starts it, a model shows it moving, and these calls do the work. A drill, for one, digs the
block in front of it and puts what it drops into the chest behind it:

```rust
let front = pos.next(facing); // facing: Direction::facing(&block), from the block's state
let there = server::get_block(front);
let Some(info) = server::get_block_info(&there) else { return };
if info.replaceable || info.hardness < 0.0 {
    return; // air, water or grass; or bedrock
}

// Each time the timer fires, a little further: everyone near sees the cracks grow.
self.progress += 4.0 / (info.hardness * 5.0).max(1.0);
if self.progress < 1.0 {
    server::show_cracks(front, Some(self.progress))?;
} else if server::break_block(front, true) {
    for lying in server::entities_near(front.center(), 0.8) {
        let Some(item) = lying.item else { continue };
        // Through the side of the chest that looks at the machine.
        let left = server::insert_item(pos.next(facing.opposite()), &item, Some(facing))?;
        server::set_item_entity(lying.id, &left.unwrap_or(ItemStack { count: 0, ..item }))?;
    }
}
```

- **What a block is like:** `get_block_info` gives the hardness (as vanilla counts it), the
  blast resistance, the light, the kind of tool that digs it and the least level that gets
  its drops, and whether it is solid, fills its whole space, or gives way to a block placed
  there. It takes any block id or state, a plugin's own too.
- **Cracks:** `show_cracks(pos, Some(progress))` with 0 to 1; there are ten steps, and calls
  in between send nothing. `None` takes them away, and so does the block changing. Without a
  call for 20 seconds they go too, so a machine that digs slowly should call now and then.
  They are only a look: `break_block` breaks the block.
- **Items in and out:** `insert_item(pos, &item, side)` puts items where a hopper would and
  returns what did not fit; `extract_item(pos, id, count, side)` takes up to a stack of one
  item out and returns it. `side` is the side of the block they go through, which matters
  for furnaces (ore from above, fuel from the sides, results out below), brewing stands and
  the like; `None` uses any slot. Double chests, and chest and hopper minecarts that stand
  there, work as well. With `None` a machine also does what a hand does and a hopper cannot:
  it puts food on a campfire and a book on a lectern, and takes them off again. A disc put
  into a jukebox plays. Both fail where nothing holds items.
- **Water, lava and [plugins' liquids](#liquids-of-your-own):** `get_fluid(pos)` tells which is there, whether it is a
  source, how high it stands and which way it pushes: a water wheel turns with
  `fluid.flow`, which has length 1 and is all 0 in still water. `take_fluid(pos)` takes a
  source as an empty bucket does and says what it was; `place_fluid(pos, "minecraft:water")`
  pours one out as a full bucket does, and answers `false` when there is no room or the place
  is full already. That is a pump, with nothing lost on the way:

  ```rust
  if let Some(fluid) = server::take_fluid(from) {
      if server::place_fluid(to, &fluid) != Ok(true) {
          let _ = server::place_fluid(from, &fluid); // no room: back where it was
      }
  }
  ```

  The water in a block that stands in water counts, a cauldron's does not (that is a block:
  `minecraft:water_cauldron[level=3]`).
- **Looking along a line:** `raycast` for a laser, a deployer or a sensor: it stops at
  blocks by their outline, at fluids, at entities by their hitbox, or at whichever of them
  comes first. `ignore` names one entity it goes through. For what a player points at use
  `Player::looking_at(range)`.
- `Direction` has `step()`, `opposite()` and `name()`, `BlockPos` has `next(direction)`, and
  a `BlockPos` can be the key of a map.
- Checked so far with tests on the server and scripted clients of both editions. A Bedrock
  game moves cracks on by itself, so the server tells it the pace the machine has kept;
  one whose speed changes a lot is up to a step ahead or behind for a moment.

#### Where your machines are

A machine gets into the world in many ways: a player places it, `/setblock` or `/fill` does, a building
or another plugin brings it along, a piston pushes it, it was there last year. And it goes in as many.
Instead of an event for each of these, follow the blocks:

```rust
fn enable() -> Result<Self, String> {
    server::follow_blocks(&["sprinkler:sprinkler"], true)?;
    Ok(Self::default())
}

fn on_followed_blocks(&mut self, blocks: Vec<FollowedBlock>) -> Outcome {
    for b in blocks {
        match b.news {
            // It is there now, or its chunk came into play. / Its state is another one (`true` above).
            BlockNews::Here | BlockNews::Turned => _ = self.machines.insert(b.pos, b.block),
            // It is not there any more. / Its chunk left play.
            BlockNews::Gone | BlockNews::Away => _ = self.machines.remove(&b.pos),
        }
    }
    Outcome::Allow
}
```

- That is all there is to it: `machines` holds every one of them in the land that is in play, with its
  state, after a restart and after `/plugins reload` too. A list in a file is not needed, and what a
  machine has to remember is best kept on its block (`BlockPos::set_data`).
- Kinds are ids of blocks, yours, the game's or another plugin's, and block tags (`#minecraft:beds`).
  Another call takes the place of the one before; with an empty list you hear of nothing any more.
- It is told at the beginning of the next tick, before the timers, as things are then: what came and
  went within one tick is not among it, and nothing is told twice. What you do yourself is told as
  well. With `false` you do not hear of a block that only turns into another state of its own: say so
  if your plugin changes the states of many machines all the time and has no use for it.
- It is for blocks that stand here and there, not for stone: a plugin can follow 100,000 at a time. One
  that has more is told of none from then on, and the log says so. While nobody follows blocks this costs
  nothing, and else next to nothing for all the other blocks that change.
- To *stop* something from changing a block, use the events that ask: `on_block_place`,
  `on_block_break`, `on_block_change`, `on_piston`, `on_explode`.

The example [`sprinkler`](examples/sprinkler/src/lib.rs) is a machine that keeps fields wet, in some
hundred lines.

### Structures that move

Blocks of the world can be picked up as one piece, moved and turned, and put down again: a
lift, a drawbridge, a door that swings open, a sail, a train. Any block goes, vanilla or a
plugin's own, and what it holds goes with it: a chest keeps its items, a machine its data.

```rust
// A platform goes up ten blocks in four seconds. `middle` is the block it turns round.
let id = server::lift_structure(&platform, middle)?; // platform: Vec<BlockPos>
let to = Vec3 { x: middle.x as f64 + 0.5, y: middle.y as f64 + 10.5, z: middle.z as f64 + 0.5 };
server::move_structure(id, to, Turn::NONE, 80)?;
```

```rust
fn on_structure_arrive(&mut self, id: i32) -> Outcome {
    if let Err(why) = server::land_structure(id) {
        info!("the platform cannot be put down: {why}"); // something is in its way
    }
    Outcome::Allow
}
```

- **Make one** with `lift_structure(blocks, middle)`, which takes blocks out of the world, or
  with `spawn_structure(blocks, at)`, which makes one out of nothing
  (`StructureBlock::new(0, 1, 0, "minecraft:oak_log[axis=x]")`, counted from the middle). Up to
  2048 blocks. What was fixed to a block that is picked up (a torch, a carpet) falls off unless
  it is picked up too, and water that stood in a block stays behind.
- **Send it somewhere** with `move_structure(id, to, turn, ticks)`: evenly, and the short way
  round. `on_structure_arrive` tells you when it is there. With 0 ticks it is there at once,
  and there is no event.
- **Keep it moving** with `drive_structure(id, motion)`:
  `StructureMotion::turning(Direction::Up, 2.0)` turns it two degrees a tick,
  `StructureMotion::going(Direction::East, 0.1)` takes it two blocks a second, and
  `StructureMotion { velocity, axis, degrees }` does both. `StructureMotion::STILL` stops it.
- **A turn** is `Turn::about(line, degrees)`, anticlockwise for who looks at it from where the
  line points to: `Turn::about(Direction::Up, 90.0)` turns north to west. `a.then(b)` is one
  turn and then another, `turn.apply(point)` turns a point. It is counted from how the blocks
  were picked up, not from how the structure stands now.
- **Put it down** with `land_structure(id)`. Each block goes to the nearest place, turned the
  nearest way it can stand: logs lie down, stairs and furnaces face the new way. Grass and
  water make way. When another block is in the way nothing is put down and the structure
  stays, so you can send it back, as the gems example does.
- It is one entity, so `remove_entity` takes it away (**with all it holds**), and the world
  keeps it. It goes on moving after a restart, but its id is a new one: keep the `uuid`
  that `get_entity` gives, and find it again among `structures()`. It waits where the
  world ahead of it is not loaded.
- **Players and mobs pass through it** unless you make it solid, see below. Its blocks do
  nothing by themselves until they are put down: no redstone, no hoppers, no screens. A plugin
  can make them do something, see [further below](#clicks-and-chests-on-the-way), and hoppers of
  the world can [fill and empty](#shots-and-hoppers) its chests.
- Java players see it move and turn smoothly, for one small packet every five ticks however
  many blocks it has, and one more for each block while it turns. Bedrock cannot show a block
  at any angle but its own: there each block goes round the middle but stands the nearest
  quarter turn, and every block is moved on its own, ten times a second, so keep the big
  ones for Java or for short ways.
- Only blocks one could see are sent (not those shut in on all six sides). Signs, chests, beds
  and other blocks that a game draws in a way of its own may show plain or not at all while
  they move.
- Seen in the official Java game: lifted, moved, turned and put down. On Bedrock checked with
  scripted clients only.

#### Lifts, ships and trains

`set_structure_solid(id, true)` makes a structure as solid as the world: players, mobs and
items stand on it, bump into it and go along as it moves.

```rust
let lift = server::lift_structure(&platform, middle)?;
server::set_structure_solid(lift, true)?;
server::move_structure(lift, up, Turn::NONE, 60)?;
```

```rust
// Off it goes once somebody is on board.
let aboard = server::structure_standing(ship).iter().any(|&id| server::get_player(id).is_some());
if aboard {
    server::drive_structure(ship, StructureMotion::going(Direction::North, 0.3))?;
}
```

- Players walk, jump and sneak on it as on the ground, however it goes: sideways, up, down,
  round, or all at once. One that comes up from below picks them up, and its walls push them. It
  carries players up by at most half a block a tick (ten blocks a second), and any other way as
  fast as it goes.
- Make it solid in the same event that lifts it: whoever stood on the blocks stands on the
  structure then, and on the blocks again once it is put down.
- `structure_standing(id)` says who is on it: the entity ids of players, mobs and items, also of
  who has just jumped.
- Whole blocks are solid as they are. Others are as solid as the halves of a block they fill (a
  slab, stairs, a chest), a fence or a wall is a block and a half high, and carpets, plates,
  torches and plants are not solid. While it turns, its blocks are upright cubes round where they
  are, so walls are a bit rough then, and it has to turn round an upright line for anyone to stay
  on it.
- A player's view does not turn with it. Mobs stay on it but find no way on it.
- What is shot or thrown [hits it](#shots-and-hoppers).
- It is saved with the structure, and costs little: each player near one gets an unseen box for
  each block close to them, up to 160, and nobody else gets any.
- **Java:** walked, jumped and ridden on in the official game, at up to ten blocks a second in
  each direction. **Bedrock:** its blocks are said to be as solid as boats, and players are taken
  along by their speed, so they may slip a little when it starts, stops or turns, and stay behind
  when they jump on a fast one. That was tried with scripted clients only.

#### Clicks and chests on the way

A `StructurePos` is one block of a structure: the structure's entity id, and the place as it
was before any turn, counted from the block the structure turns round. With it a plugin
changes the block, reaches into it, and knows it again in a click, wherever the structure is
by then and however it stands.

```rust
let lever = StructurePos::new(cart, 1, 1, 0);
let barrel = StructurePos::new(cart, -1, 1, 0);
server::set_structure_clicks(cart, &StructureClicks::These(vec![lever, barrel]))?;
barrel.insert(&ItemStack::new("minecraft:coal", 16))?;
```

```rust
fn on_structure_click(&mut self, player: Player, click: StructureClick) -> Outcome {
    let pos = click.target.pos;
    if click.target.block.starts_with("minecraft:lever") {
        // Off it goes, two blocks a second.
        let _ = pos.set_block("minecraft:lever[face=floor,facing=east,powered=true]");
        let _ = server::drive_structure(pos.structure, StructureMotion::going(Direction::East, 0.1));
    } else if let Ok(Some(item)) = pos.extract(None, 1) {
        let _ = player.give_stack(&item);
    }
    Outcome::Allow
}
```

- **Clicks:** `set_structure_clicks(id, ...)` says which blocks take them: `These(places)`,
  `All`, or `None` as for a new structure. It is saved with the structure. The event says
  which block and which side of it (`target.pos`, `target.face`, both before any turn), where
  in the world, how far away, which button (`attack`: the one that hits and digs) and which
  hand. A button that is held down clicks again and again, as on a lever in the world.
- A player reaches as far as for blocks of the world. What is behind a block of the world or
  behind another block of a structure is out of reach.
- A block that takes clicks takes them all: a player who looks at one from near can't eat,
  draw a bow or place a block behind it. So let only the ones that do something take them.
- **What a player looks at:** `player.target_structure(range)`, and
  `server::raycast_structures(start, direction, distance)` for any line. These find every
  block, whether it takes clicks or not.
- **Changes:** `pos.block()`, `pos.set_block("minecraft:lever[...]")`, which adds one where
  there is none, and `pos.remove_block()`. A block of the same kind keeps what it holds. A
  change of a block's state is one small packet; adding or removing one sends all of the
  blocks again, so do that seldom with big ones.
- **What they hold:** `pos.items()`, `pos.insert(&item)` and `pos.extract(kind, count)` work as
  `insert_item` and `extract_item` do in the world, by the rules hoppers follow, and with
  `server::structure_insert(pos, &item, Some(side))` from one side. `set_structure_slot` sets a slot,
  `structure_data` and `merge_structure_data` read and change the rest (the words on a sign).
  Your own data on blocks goes along: `pos.data("owner")`, `pos.set_data(...)`.
- **Where a point of it is** right now: `pos.center()`, or `server::structure_point(id, point)`
  for any point, to put particles or sounds there.
- For players of both editions each clickable block near them is an unseen entity just big
  enough to click on, for that player alone and only while the block is in reach. Structures
  with clicks nobody is near cost next to nothing.

#### Shots and hoppers

What is shot or thrown hits a solid structure as it hits blocks of the world: snowballs burst,
fireballs go off, an ender pearl takes its thrower there, and arrows and tridents stick in it, go
along and turn with it, and can be picked up. Its blocks do nothing of their own accord: a target
gives no signal, a bell does not ring, TNT is not lit. `on_structure_shot` says what was hit, and
your plugin what comes of it. Cancel the event and the shot flies on, through all of that
structure.

```rust
fn on_structure_shot(&mut self, projectile: Entity, shooter: Option<i32>, hit: StructureHit) -> Outcome {
    if hit.block.starts_with("minecraft:target") {
        let _ = server::drive_structure(hit.pos.structure, StructureMotion::STILL);
    }
    if projectile.kind == "minecraft:snowball" { Outcome::Cancel } else { Outcome::Allow }
}
```

`set_structure_hoppers(id, true)` lets hoppers, hopper carts, droppers and crafters of the world,
and `insert_item` and `extract_item`, reach the chests, barrels, furnaces and plugin blocks of a
structure while it stands beside them or goes past: a wagon that is loaded at one station and
unloaded at the other.

```rust
server::set_structure_hoppers(wagon, true)?;
```

- Each block of the structure counts as if it stood in the place of the world that its middle is
  in, upright. A block of the world in the same place that holds items comes first.
- A hopper beside a structure looks 8 ticks after its last look, as it does after each item.
  `on_hopper_move` tells of every item (`DataHolder::Structure`), and can be cancelled.
- It is off for a new structure, and saved with it. Hoppers that are blocks of a structure
  themselves do nothing.
- A structure of one barrel, which nobody needs to see move, is also a way to give an entity of
  yours something hoppers can feed.
- The example `wagon` does both. Tried with scripted clients of both editions.

### Recipes

Recipes go into `content` too, and work at the game's own crafting table (and the
inventory's small grid, for a recipe that fits it), furnaces, campfires, stonecutter,
smithing table and brewing stand, for players of both editions:

```rust
Content::new()
    // Nine rubies make a block of ruby, and the block makes nine rubies again.
    .recipe(CustomRecipe::shaped("ruby_block", &["###", "###", "###"]).key('#', "gems:ruby").makes("gems:ruby_block", 1))
    .recipe(CustomRecipe::shapeless("ruby", &["gems:ruby_block"]).makes("gems:ruby", 9))
    // Ruby ore smelts into a ruby, in a furnace (100 ticks) and a blast furnace (50).
    .recipe(
        CustomRecipe::cooking("ruby_from_ore", "gems:ruby_ore")
            .stations(&[CookingStation::Furnace, CookingStation::BlastFurnace])
            .cook_ticks(100)
            .experience(1.0)
            .makes("gems:ruby", 1),
    )
    // A ruby on a stick; planks of any wood would be "#minecraft:planks".
    .recipe(CustomRecipe::shaped("wand", &[" #", "/ "]).key('#', "gems:ruby").key('/', "minecraft:stick").makes("gems:wand", 1))
    .recipe(CustomRecipe::stonecutting("ruby_from_redstone", "minecraft:redstone_block").makes("gems:ruby", 2))
    // The smithing table: template, base and addition (the template and the addition
    // may be left out with None).
    .recipe(
        CustomRecipe::smithing("ruby_pickaxe_upgrade", Some("gems:ruby_upgrade"), "minecraft:diamond_pickaxe", Some("gems:ruby"))
            .makes("gems:ruby_pickaxe", 1),
    )
    // The brewing stand: a ruby brewed into an awkward potion makes a ruby tonic...
    .recipe(CustomRecipe::brewing("ruby_tonic", "minecraft:potion", Some("minecraft:awkward"), "gems:ruby").makes("gems:ruby_tonic", 1))
    // ...and an emerald turns a thick potion into a potion of luck.
    .recipe(CustomRecipe::brewing("luck", "minecraft:potion", Some("minecraft:thick"), "minecraft:emerald").makes_potion("minecraft:potion", "minecraft:luck"))
```

- An ingredient is a vanilla item (`minecraft:stick`), a vanilla item tag
  (`#minecraft:planks`, any item in it, plugins' items too) or a plugin item (`gems:ruby`, this
  plugin's or another's). Java players may mix the items of a tag as they like. So may Bedrock
  players where a recipe has few places for them (sticks, a crafting table); for a chest they take
  all of the game's planks or all of one plugin's. What a recipe makes is a vanilla item or a plugin item, up to its stack size.
- A shaped recipe is drawn in one to three rows of one to three characters, all as wide,
  with a space for an empty cell. It works anywhere in the grid, and mirrored too.
  A shapeless one takes one to nine ingredients.
- A cooking recipe names where it cooks: the furnace time is `cook_ticks` (200, ten
  seconds, is the game's usual), a blast furnace or a smoker takes half as long, a
  campfire three times.
- The stonecutter takes vanilla items and tags only: a Java game lists the stonecutter's
  choices itself and tells items apart only by their vanilla item, which all plugin items
  share. Crafting and cooking take plugin items: the server works those out.
- A smithing recipe works like the game's own: what it makes keeps the base item's
  enchantments, name and damage. Its three ingredients may be plugin items.
- A brewing recipe takes a bottle, which is a vanilla item (`minecraft:potion`,
  `minecraft:splash_potion` or `minecraft:lingering_potion`), with or without a
  particular potion in it (`None` takes any), and a reagent, which may be a plugin item.
  It makes one item: a plugin item, or with `makes_potion` a vanilla bottle with a
  potion in it. Each of the stand's three bottles brews on its own.
- A recipe the game already has for the same items keeps the game's result. A recipe that
  breaks a rule is left out with an error in the log.
- The recipe book has them on both editions. Bedrock's lists every recipe from the start.
  On Java a player learns a recipe, as with the game's own, when they first get something
  that goes into it: one of the plugins' items, if it takes any, or else any of its
  ingredients. A click in the book then lays it out. A plugin can teach a recipe itself
  (a scroll, a quest) and take it away again:
  `player.learn_recipe("gems:wand")?`, `forget_recipe`, `knows_recipe`; these work for the
  game's recipes too. A Java game guesses from vanilla items whether a recipe can be made,
  so it may show one in white when the player holds another plugin item; a click then
  shows what is missing.
- Checked with scripted clients of both editions (crafting in the inventory grid on both,
  Java's recipe book, a blast furnace, the stonecutter's list and cut, a smithing table and a brewing stand
  on Java, the smithing and brewing recipes a Bedrock game is sent). The recipe book and the
  inventory grid were seen in the real Java game.

A plugin can also look up what there is, for a recipe browser, a shop or a machine that
crafts:

```rust
for item in server::items() {
    // "minecraft:oak_planks", "Oak Planks", 64, Some(CreativeTab::Construction)
    log::info(&format!("{} is called {}", item.id, item.name));
}
for recipe in server::recipes_for("gems:wand") {
    // Each ingredient is a list of the items that will do.
    let cells = recipe.ingredients.iter().map(|any| any.first());
}
```

- `items` lists every item once: the game's in the order of the creative inventory, those in
  no tab (command blocks, barriers), then every plugin's own. The list stays the same while
  the server runs, so ask for it once and keep it.
- `recipes_for` gives the recipes that make an item, `recipes_using` those it goes into: the
  game's, data packs' and plugins', for the crafting grid, all furnaces, the campfire, the
  stonecutter, the smithing table and the brewing stand. Ask when a player looks something
  up, not every tick: each call goes through all the recipes.
- A recipe with a `width` has a shape: its `ingredients` are the cells row by row, empty
  lists where nothing goes. Recipes without a fixed result (fireworks, dyed armour, armour
  trims, copies of books and maps, banners on shields, repairs in the grid) are left out.
- `would_make` answers for all of them: what these things make in that place. A machine that
  crafts asks it once when what it holds has changed, takes one of each away and puts out what
  is made and what is `left` (the buckets of a cake):

  ```rust
  // A grid of nine, row by row, 3 wide. A furnace takes one item, a smithing table the
  // template, the base and the addition, a brewing stand the bottle and what goes into it.
  if let Some(cake) = server::would_make(RecipePlace::Crafting, &grid, 3)?.first() {
      log::info(&format!("{} makes {} {}", cake.recipe, cake.makes.count, cake.makes.id));
  }
  ```

  A stonecutter gives every cut there is to choose from, `cook_ticks` and `experience` are
  there for what cooks. Nothing is used up by asking.

### Where things come from

What mobs and blocks drop, what lies in chests and what traders sell can be read too:

```rust
for table in server::loot_with("minecraft:saddle") {
    for line in server::loot_of(&table)? {
        // minecraft:chests/nether_bridge: minecraft:saddle 1 to 1, 0.33
        log::info(&format!("{table}: {} {} to {}, {:.2}", line.item.id, line.least, line.most, line.chance));
    }
}
for trade in server::known_trades(Some("minecraft:librarian")) {
    log::info(&format!("level {}: {} for {} {}", trade.level, trade.gives.id, trade.wants.count, trade.wants.id));
}
```

- `loot_tables` lists every table: `minecraft:entities/zombie`, `minecraft:blocks/stone`,
  `minecraft:chests/simple_dungeon`, `minecraft:gameplay/fishing/treasure`, data packs' own and
  those of plugins' blocks (`gems:blocks/ruby_ore`).
- `loot_of` tells what a table gives, with every change plugins make to it and with what is in the
  tables it names: each item, how many come at once and how likely it is that any do. The chance is
  the one of somebody without luck or enchantments, for whom all of the line's `conditions` hold:
  `minecraft:killed_by_player`, `minecraft:tool/can_silk_touch`, with `not` where it must not be
  so. What a condition says in full is in its `json`.
- `loot_with` finds the tables that can give an item. The first call after a start or `/reload`
  looks through all of them (more than a thousand); after that it is quick.
- `loot_json` is the table itself, as data packs write it, for what `loot_of` leaves out: which
  enchantments, how much Fortune adds. `roll_loot` rolls it.
- `known_trades` tells what villagers of a profession may offer at each level, or wandering
  traders: the price (`wants`, up to `wants_most`), a second item, the goods, and how likely a
  villager learns it. What one villager sells is `villager_trades`.

### Loot

A plugin can change what the game's loot tables give: what mobs drop, what blocks drop,
what chests hold, fishing, archaeology and the rest. The changes go into `content` too:

```rust
Content::new()
    // Any chest may hold a few rubies (each chest rolls once, with a chance of 3 in 10).
    .loot(LootChange::table("minecraft:chests/*").add(LootPool::new().item("gems:ruby", 1..=3, 1).chance(0.3)))
    // Buried treasure always holds a block of ruby, on top of what it held before.
    .loot(LootChange::table("minecraft:chests/buried_treasure").add(LootPool::new().item("gems:ruby_block", 1..=1, 1)))
    // Zombies drop rubies instead of rotten flesh, half the time, when a player kills them.
    .loot(
        LootChange::table("minecraft:entities/zombie")
            .remove(&["minecraft:rotten_flesh"])
            .add(LootPool::new().item("gems:ruby", 1..=2, 1).chance(0.5).killed_by_player()),
    )
```

- A change names one table (`minecraft:entities/zombie`, `minecraft:blocks/stone`,
  `minecraft:gameplay/fishing/treasure`) or every table in a folder
  (`minecraft:chests/*`, which takes the folders inside it too).
- Its edits are done in order: `clear()` takes everything out, `remove(&[...])` takes
  out the entries for those items (wherever they are in the table), `add(pool)` adds a
  pool. A pool rolls `rolls(min, max)` times (once if not said) and picks an entry by
  weight each time; `chance` and `killed_by_player` decide whether it rolls at all.
- For what `LootPool` cannot say (enchanted items, conditions on tools or the weather,
  bonus from Fortune or Looting), `add_json` takes a pool written the way data packs write
  one, `{"rolls": 1, "entries": [...]}`. Its items may be plugin items too.
- Items are vanilla items or plugin items (this plugin's or another's), up to their stack
  size. A data pack's tables are changed the same way, and so are the tables a
  `/reload` brings. When several plugins change the same table, they take turns in the
  order of their ids.
- A change that breaks a rule is left out with an error in the log; a table the game does
  not have gets a warning (a data pack may add it).
- Checked with scripted clients of both editions (`/loot` from a chest table and from a
  zombie on Java, `/loot` on Bedrock); not yet in a real game.

### What is left behind

A loot table says what drops everywhere and always. A plugin that has to know who dug, or
where, decides on the spot:

```rust
fn on_block_drops(&mut self, player: Option<Player>, _pos: BlockPos, block: String, mut drops: Drops) -> DropsOutcome {
    // Iron ore comes out smelted. (Under the wrong tool `drops.items` is empty.)
    if player.is_some() && block == "minecraft:iron_ore" && !drops.items.is_empty() {
        drops.items = vec![ItemStack::new("minecraft:iron_ingot", drops.items.iter().map(|i| i.count).sum())];
        drops.experience += 1;
        return DropsOutcome::Change(drops);
    }
    DropsOutcome::Allow
}
```

- `drops` is what would fall now: tool, Fortune, Silk Touch and Looting are counted, and
  so are the changes to loot tables. When several plugins change it, each sees what the one
  before made of it.
- **`on_block_drops`** comes for blocks that players break, and for those that go by
  themselves: blown up, washed away, pushed off by a piston, with nothing to stand on any
  more (`player` is `None` then). For a player in survival mode it comes even when nothing
  would drop, so that glass can drop itself. Creative players' blocks drop nothing, and nobody
  asks. What was in a chest or a machine falls out by itself and is not told, and the game rule
  `block_drops` has the last word.
- **`on_entity_drops`** comes for mobs, with all they drop: their loot, what they wore and
  carried, and their experience. Add to it to have a mob drop something it never did. It does
  not come for one that leaves nothing at all.
- **`on_player_drops`** comes when a player dies, before `on_death`. `drops.items` is what is
  about to fall, `drops.keep` what they will have as they come back. Move something from the
  one to the other and it is back in the slot it was in; what is in neither is gone.
  `drops.keep_if(|item| ...)` does the moving. `keep_levels` lets them keep their levels, and
  `experience` is what falls. Where the game rule `keep_inventory` is on, all is in `keep`
  already.

```rust
fn on_player_drops(&mut self, _player: Player, drops: PlayerDrops) -> PlayerDropsOutcome {
    PlayerDropsOutcome::Change(drops.keep_if(|item| item.lore.iter().any(|line| line == "§7Soulbound")))
}
```

- An item you hand back as you were told it is the same item, with all that a plugin is not
  shown (a map's number, a banner's pattern). One with another name, line or enchantment is
  made anew from what you wrote.
- The [`graves`](examples/graves/src/lib.rs) example uses all of these: gravestones that hold
  what a dead player had, items bound to their owner, and ground where no tree grows.
- Checked with scripted clients of both editions; not yet in a real game.

### The game's own screens

Chests, crafting tables, anvils and the inventory itself stay the game's, and a plugin has a
say in them. Two examples from [`locks`](examples/locks/src/lib.rs):

```rust
// Others may leave something in a locked chest, but not take anything out of it.
fn on_move_items(&mut self, player: Player, _screen: String, block: Option<BlockPos>, _entity: Option<i32>, changes: Vec<SlotChange>, _dropped: Vec<ItemStack>) -> Outcome {
    let theirs = block.is_none_or(|b| self.owner(b) == Some(player.uuid));
    Outcome::allow_if(theirs || !changes.iter().any(SlotChange::takes_out))
}

// Swords say who made them.
fn on_prepare_result(&mut self, player: Player, _screen: String, _block: Option<BlockPos>, _inputs: Vec<Option<ItemStack>>, made: Made) -> MadeOutcome {
    if !made.item.id.ends_with("_sword") {
        return MadeOutcome::Allow;
    }
    let mut item = made.item;
    item.lore.push(format!("§7Made by {}", player.name));
    MadeOutcome::Change(Made::new(item).for_levels(made.levels))
}
```

- **`on_move_items`** comes before anything moves, however they do it: a click, a drag over
  several slots, a double click that gathers a stack, a number key, the recipe book, the button
  of an enchanting table. `changes` has every slot that will hold something else, with what is in
  it now (`before`) and what will be (`after`): `ScreenSlot::Inventory` is the player's own slot,
  numbered as in `inventory`, `ScreenSlot::Screen` one of the chest or the work block, and
  `ScreenSlot::Cursor` what hangs on the mouse pointer. `dropped` is what they throw out of the
  screen. `takes_out()` and `puts_in()` say which way things go in a slot of the screen.
- `screen`, `block` and `entity` are as in `on_open_container`; the inventory is
  `minecraft:inventory`, and what is in its small grid is `Screen(0)` to `Screen(3)`. In creative
  mode, what a player takes out of nowhere is told too. A plugin's own item menus and trade
  screens have events of their own, and do not come here.
- Cancel it and the player's screen is put right: for them the items jump back. The event comes
  for every click that moves something, so be quick, and look at `block` first.
- **`on_prepare_result`** comes when the game has something to make of what lies in a crafting
  grid (also the small one), an anvil, a smithing table, a grindstone, a stonecutter, a loom or
  a cartography table. `inputs` are the slots, `made.item` is the result and `made.levels` what an
  anvil takes for it. Change either, or cancel it and nothing comes out. When several plugins
  change it, each sees what the one before made of it.
- It is asked once for what lies there, not for each piece that is taken: how many of a thing
  lie in a slot does not matter. An anvil takes one level at least.
- It cannot make something of what the game makes nothing of: that is what
  [recipes](#recipes) are for.
- A Bedrock player's game works out the result by itself, and the screen shows that one until
  they take it: then they have yours. What you cancel, they cannot take.
- **`on_hopper_move`** has `from` and `to` as `DataHolder`s, the same that `server::get_data`
  takes: blocks, or entities for carts and for an item that lies on a hopper. A hopper that is
  kept from one thing tries the next it has, so this makes a filter too. It comes only when
  there is room for the item. What a plugin's own block may take and give at all is better said
  once, with `BlockHolds`.
- Checked with scripted clients of both editions; not yet in a real game.

### What the game does by itself

Furnaces cook, enchanting tables offer, tools wear down, mobs turn into others. A plugin is asked
before any of it happens. From [`smithy`](examples/smithy/src/lib.rs):

```rust
// A blast furnace makes two ingots of a raw one.
fn on_prepare_make(&mut self, _pos: BlockPos, block: String, _used: Vec<ItemStack>, mut made: Vec<ItemStack>) -> MachineOutcome {
    if !block.starts_with("minecraft:blast_furnace") {
        return MachineOutcome::Allow;
    }
    made.iter_mut().filter(|i| i.id.ends_with("_ingot")).for_each(|i| i.count *= 2);
    MachineOutcome::Change(made)
}

// An enchanting table takes sticks.
fn on_prepare_enchant(&mut self, _player: Player, _pos: Option<BlockPos>, item: ItemStack, _bookshelves: u32, _offers: Vec<EnchantOffer>) -> EnchantOutcome {
    if item.id != "minecraft:stick" || !item.enchantments.is_empty() {
        return EnchantOutcome::Allow;
    }
    EnchantOutcome::Change(vec![EnchantOffer::new(1, [("minecraft:knockback", 1)]), EnchantOffer::new(5, [("minecraft:knockback", 3)])])
}

// Nothing breaks: its last bit stays.
fn on_item_wear(&mut self, _player: Player, _item: ItemStack, amount: u32, left: u32) -> AmountOutcome {
    if amount < left { AmountOutcome::Allow } else { AmountOutcome::Change(left.saturating_sub(1)) }
}
```

- **`on_prepare_make`** comes from furnaces, smokers, blast furnaces, campfires, brewing stands and
  crafters, each time one is done. `used` is what goes into it and `made` what comes out: the
  bottles of a brewing stand in their order, a crafter's result before the buckets it leaves.
- What you put into `made` has to fit where the machine puts it. A furnace has one slot for it, so
  only the first item counts, and it waits while there is no room; a stand has its bottles, in the
  places they had. A campfire and a crafter throw out as many as you like.
- An empty list uses up what goes in and gives nothing. `Cancel` keeps it: a furnace or a campfire
  starts to cook the same again, a stand to brew, and a crafter clicks as it does for no recipe.
- **`on_prepare_enchant`** comes when an item is put into an enchanting table, and again when the
  number of bookshelves around it changes. `offers` are the three buttons from top to bottom, each with the
  level it asks for and all the enchantments it would give; `EnchantOffer::nothing()` is a button
  without an offer. The first enchantment is the one the button names to the player.
- The first button takes one level and one lapis lazuli, the second two, the third three, whatever level
  it asks for. An offer may have enchantments the item cannot have otherwise, and higher levels
  than the game gives. (An item of a plugin's own can be made to take enchantments by the game's
  rules: see [enchanting and repairing](#enchanting-and-repairing).)
- **`on_item_wear`** comes after Unbreaking had its say, at the player's next tick: what wore down
  several times since the last one comes once, with the sum. `server::wear_item` does not ask.
- **`on_transform`** does not come for slimes that split, nor for mobs a command changes. A
  villager who stays a villager was still killed by that zombie, and dies.
- **`BlockPos::portal_exit`** tells where a nether portal at that place would lead: the portal on
  the other side, or none if one would have to be built. (It loads land that exists there to look.)
- Checked with scripted clients of both editions; not yet in a real game.

### Ores and plants in the land

A plugin can put things into land as it is made: ore in the stone, flowers on the ground.
They go into `content` too:

```rust
Content::new()
    // Four small veins in each chunk of the overworld, most of them around height 8.
    .land(LandAddition::ore("ruby_ore").replaces("#minecraft:stone_ore_replaceables", "gems:ruby_ore").size(6).veins(4.0).heights_around_middle(-32, 48))
    // The same ore in the Nether, at every height alike.
    .land(LandAddition::ore("nether_ruby_ore").replaces("minecraft:netherrack", "gems:ruby_ore").dimension(Dimension::Nether).size(9).veins(6.0).heights(10, 117))
    // Now and then a lump of layered stone with ruby in it, 20 blocks across.
    .land(
        LandAddition::layers("ruby_beds")
            .size(20)
            .veins(0.05)
            .heights(-20, 50)
            .bed(OreBed::new(1, 3).weight(3).block("minecraft:calcite"))
            .bed(OreBed::new(1, 2).weight(2).stone())
            .bed(OreBed::new(1, 1).block("gems:ruby_ore").block("minecraft:diorite")),
    )
    // Pillars on the End's outer islands, written as a data pack writes them.
    .land(LandAddition::surface("ruby_pillar", include_str!("../assets/ruby_pillar.json")).dimension(Dimension::TheEnd).biomes(&["minecraft:end_highlands"]))
```

- **An ore** takes the place of a block or of every block in a `#tag`. Call `replaces` once
  for each kind of stone, to have a deepslate ore of its own for example
  (`"#minecraft:deepslate_ore_replaceables"`); up to 16. The block it puts there is the
  plugin's or one of the game's, always with its full id.
- `size` (1 to 64) counts like vanilla's: coal has 17, iron 9. `veins` is how many a chunk
  gets, up to 256; `0.25` is one in every four chunks. `heights(lowest, highest)` makes
  every height as likely, `heights_around_middle` puts most in the middle, as iron has it.
  `hidden(0.5)` leaves out half of the ore that would show in the walls of caves.
- **Stone in layers** (`LandAddition::layers`) comes in lumps: beds of several stones, one on
  another, level, at a slant or on end. Which bed comes next is chance (`weight`), but the same
  never lies on itself. `OreBed::new(thinnest, thickest)` says how thick one is, in blocks, and
  `block` what is in it: with several, each place gets one of them, so
  `.block(ore).block(stone).block(stone)` has ore in a third. `stone()` leaves the stone as it
  is, and `ore(block, &[(kind of stone, other block)])` has another look in deepslate, say. The
  lumps go into the overworld's stone and deepslate, or into what `within` names. `size` is how
  far one goes from end to end (4 to 32 blocks), `veins` how many a chunk gets (up to 16, and
  0.05 is one in twenty chunks: they are big).
- **Anything else** a data pack can describe goes in as JSON: a placed feature with its
  `feature` and its `placement`, as in the
  [data pack format](https://minecraft.wiki/w/Placed_feature), with plugin blocks by their
  full ids. `LandAddition::surface` is for what stands on the ground (it comes after
  vanilla's plants, before the snow), `LandAddition::underground` for the rest (it comes
  with vanilla's ores). In place of JSON, the name of one of the game's own features
  (`"minecraft:ore_diamond"`) puts that there once more.
- `dimension` is the overworld unless said; `in_dimension("mypack:moon")` names one that a
  data pack adds (in a world without it, the addition does nothing). `biomes` names the
  only biomes it is in, by id or `#tag`; without it, it is in all of them.
- Only land made from then on has it: chunks that were made before stay as they are. The
  same world seed always gives the same places, they depend on the addition's name, and
  vanilla's own ores stay where they are. Superflat worlds have it only when
  their settings turn features on.
- An addition that breaks a rule, or names a block, biome or feature there is none of, is
  left out with a warning in the log.
- Checked with unit tests, and the ore in the Nether with a scripted Java client;
  not yet in a real game.

### World generation and other data pack files

A plugin can bring everything a data pack can: terrain, biomes, features, carvers,
structures and their templates, dimensions, the loot in chests, tags. The files go into
`content`, by their path below a data pack's `data/`:

```rust
Content::new()
    // A file of its own, or one in place of the game's.
    .world_file("gems/worldgen/biome/ruby_cave.json", include_str!("../data/ruby_cave.json"))
    .world_file("gems/structure/shrine.nbt", include_bytes!("../data/shrine.nbt").as_slice())
    // Tags add to what is there, as in a data pack.
    .world_file("minecraft/tags/worldgen/biome/is_overworld.json", r#"{"values": ["gems:ruby_cave"]}"#)
    // Only a part of one of the game's files.
    .merge_world_file("minecraft/worldgen/noise_settings/overworld.json", r#"{"sea_level": 100}"#)
```

- `merge_world_file` takes a JSON merge patch: objects are merged key by key, `null` takes
  a key out, and anything else, a list too, takes the old value's place. So one plugin can
  shape the terrain (`noise_router`) while another lays its biomes over it (`material_rule`,
  the biome source), and they work together. It is for the files read at the start: world
  generation, dimensions and the other registries `/reload` leaves alone.
  Tags go in with `world_file`, which adds to them already, or in short with
  `tag(kind, tag, members)`: `.tag(TagKind::Biome, "minecraft:is_overworld", &["gems:ruby_cave"])`.
- Biomes look the same on both editions: Java players are told their colours, fog, sounds, music
  and what floats in the air, and for Bedrock players Flint writes the same into the resource
  pack it builds (their game has no other way to learn it): the colours of grass, leaves, sky and
  water, the fog, the ambient sounds, the music, ash and spores. A sound of your own can be among
  them, by its id (`gems:hum`). To say it better for Bedrock, add the biome's file yourself with
  `bedrock_file`, under `biomes/`: Flint leaves out its own then.
- To lay out biomes in the overworld, merge into `minecraft/dimension/overworld.json`:
  `{"generator": {"biome_source": {...}}}`. This changes what the world's own settings say
  for as long as the plugin is there, and is never saved in the world. (When the old source
  names a `preset`, take it out with `"preset": null`.) Superflat and debug worlds
  and worlds of a single biome are left alone.
- Each plugin's files are a data pack of their own, `plugin/<id>` in `/datapack list`,
  right above the vanilla one, in the order the plugins start: the files of a plugin that
  yours `needs` or `can_use` come before yours, so yours can build on them. The world's own
  data packs come after and win. A plugin's pack cannot be disabled: switch the plugin off
  instead.
- Flint compares the files. When two plugins bring the same file, or set the same key of one
  to different things, `/plugins` says which file and key, and whose counts. A plugin that
  names the other with `needs` or `can_use` means to, and nothing is said.
- Vanilla builds ocean monuments at y 39 however deep the sea is. Where a plugin makes it
  deeper, `"flint:on_sea_floor": true` in `minecraft/worldgen/structure/monument.json`
  (a key only Flint knows) sets them on its floor.
- `content` runs before the world opens, and can read the plugin's data folder: files can
  depend on its config. They are fixed until the server restarts.
- Land that was made before stays as it is, so a plugin that shapes terrain is best there
  from the start: new land will not fit the old at its edge. The log warns when a plugin is
  new to a world, and the log and `/plugins` when one the world was made with does not run.
  Without it the world still opens: biomes it does not know become plains.
- A file the game cannot use stops the server with a report that names it and the plugins
  that had a hand in it, as a data pack's does, because land made from half of the files
  would stay for good. The owner can start without the plugin (its id in `plugins/off.txt`),
  or with vanilla's files alone (`--safeMode`).

Nobody appears on top of a huge tree or a pillar of rock in such land: as soon as a plugin shapes it
(with files like these, with something that grows on the surface, or by making the land itself), Flint
looks for safe ground for new players and for those who come back without a bed. A plugin has nothing
to do for that. Trees are known by the tags `leaves` and `logs`, so put blocks of your own into them.

### Worlds of your own

A plugin can make a world while the server runs and everybody plays on: an arena for each
match, plots, a lobby, a mine that is new every Monday. It is a dimension like any other,
for both editions, and it is there at once:

```rust
let arena = NewWorld::empty("arena").open()?;                       // nothing in it
let plots = NewWorld::flat("plots", &[("bedrock", 1), ("dirt", 3), ("grass_block", 1)]).open()?;
let mine = NewWorld::like("mine", Dimension::Overworld).seed(monday).structures().open()?;
player.teleport(plots.at(0.5, -59.0, 0.5));
```

- **Its id** is the plugin's and the name: `arenas:plots`. Commands know it too
  (`/execute in arenas:plots run ...`), and `Dimension::named("arenas:plots")` finds it.
- **`open` gives back the world the plugin has of that name**, if there is one, and makes it
  only if there is not. Made worlds are saved with everything built in them and are there
  again after a restart (without the plugin too: the owner loses nothing by switching it
  off). So call `open` whenever you need the world, in `enable` for example, and keep no
  notes about it. What it was made of the first time stays.
- **What is in it:** `empty`; `flat` with layers from the lowest block up; `like` another
  dimension (its terrain, by another `seed`; with a `biome`, that one everywhere); `copy`
  of another ([below](#a-world-as-a-copy)); `own`, land the plugin makes itself
  ([below](#land-you-make-yourself)); or `generator`, the JSON a data pack would write into `dimension/<id>.json`, which can name
  noise settings and biomes the plugin brings as [files](#world-generation-and-other-data-pack-files).
  Villages and the like are built only with `structures()`, or of all structures some alone:
  `only_structures(&["villages", "mazes:towers"])` names the game's sets of structures, or a data pack's.
- **`dimension_type`** decides about the sky, the height, beds and water: the overworld's,
  unless the world is `like` another, `the_nether`, `the_end`, or one of a data pack. A
  type cannot be new while the server runs, because players' games are told of them when they
  join.
  Bedrock players see it as the one of their game's own three dimensions that it is like, so
  of a world taller than that one they see the part that fits (a data pack's dimensions,
  which their game is told of as they join, show their own heights).
- **`world.remove()`** throws the world away for good, at the end of the tick. Whoever is in
  it is put at the world spawn, and whoever left the server in it comes back there, also
  when a new world has the name by then. The name is free again a tick later:
  `server::schedule(1, 0)` and `open` make a fresh one.
  A plugin can only remove its own worlds, and none that has the world spawn in it.
- The clock, the weather and the game rules are the server's; the world border is the
  world's own.
- Making a world with terrain takes some tenths of a second, in the background: a plugin
  that sends players there in the same tick makes everybody wait for it. `hold_chunks` and
  `on_chunks_ready` (below) say when it is ready.
- Plugins can have 64 worlds in all. An empty one nobody is in costs next to nothing.

#### A world as a copy

```rust
let round = NewWorld::copy("round-7", Dimension::named("arenas:spleef").unwrap()).open()?;
```

`copy` makes a world with everything in it that is in another one at that moment: blocks and
what is in them, mobs, items lying about, the world border. Build an arena once, by hand if
you like, and give every match a copy that can be blown up and removed afterwards. Any
dimension can be copied, the overworld too, up to a gigabyte of saved land.

- The copying is done in the background, and players go on playing in the first world. Go on
  when `on_chunks_ready` says so, as with any new world. What is changed in the first world
  in the very moment it is being copied can be in the copy or not.
- The mobs in it are others than those in the first world: they have a `uuid` of their own,
  and scores or notes a plugin keeps by the old one are not theirs. What was put on them with
  `set_data` is copied. Players, raids and the dragon fight stay where they are.
- If it cannot be copied after all (the disk is full), the server's log says why, and the
  world is removed again.

#### Land you make yourself

A maze without an end, islands in the sky, a city by your own rules: with `NewWorld::own` the
game asks the plugin for each chunk as somebody comes near it, and saves it like any other.

```rust
let hills = NewWorld::own("hills", "gentle").biomes(&["meadow", "cherry_grove"]).features().open()?;

fn make_chunk(chunk: &mut LandChunk) -> Result<(), String> {
    let hills = Noise::new(chunk.seed(), 4);
    let stone = chunk.kind("stone");
    for (x, z) in chunk.columns() {
        let top = 70 + (hills.at(x as f64 / 200.0, z as f64 / 200.0) * 40.0) as i32;
        chunk.fill(x, z, ..=top, stone);
        chunk.biome(x, z, (top > 80) as usize);         // the second biome of the list, up there
    }
    chunk.dress();                                      // grass, earth, deepslate and bedrock
    Ok(())
}
```

- **`make_chunk` belongs to no running plugin**: there is no `self`. Several copies of the plugin
  make chunks on several cores at once, in any order, while the game goes on. The game is not
  there: no players, no other blocks, nothing to change. So everything has to come from what
  `chunk` says (its place, the `seed` and the `land` you gave with the world, a name or a
  few settings as text), and a chunk has to be the same whenever it is made. What takes long to
  work out can be kept in a `thread_local!`, since a copy is asked for one chunk after another,
  and the plugin's own folder can be read.
- **Blocks** go by their place in the world: `set`, `fill` for a column, `fill_box`. What lies
  outside the chunk is left out, so a house at the edge is simply built by every chunk that it
  stands in. A block is written as for `set_block`, one of the plugin's own too, and with what is
  in it: `chest{LootTable:"minecraft:chests/simple_dungeon"}`. `kind` looks a block up once, for
  those that are put down thousands of times.
- **`Noise`** gives smooth numbers for hills and caves, **`chunk.dice(salt)`** and `Dice::at`
  dice that always fall the same way in the same place: is there a tower in this square, how
  high is it, and the chunk beside it comes to the same answer.
- **`dress`** has the game put on the `stone` what belongs to the biome, down to snow, sand and
  bedrock; other blocks stay as they are. **`features()`** has it grow the biomes' trees and
  flowers and put their ores and other [additions](#ores-and-plants-in-the-land) into the
  land. Mobs come as in the biomes named.
- **`caves()`** has the game dig its caves through the ground, the wide ones and the winding ones,
  with the water and lava that is in them. They go through stone, earth, sand, ores and whole blocks
  of plugins' own; planks, bricks and whatever else you built stay, so a tunnel of bricks can run
  through a cave. `sea_level(y)` says how high the water of your seas stands, if that is not 63,
  so that caves under them are flooded and none of them runs dry; for a land without a sea, name
  something far below it.
- **`structures()`** (or `only_structures`) has the game build its villages, mineshafts, temples and
  whatever else there is in the biomes named, where it finds the ground, and it levels the ground
  under the houses as it does in its own land. A plugin's or a data pack's
  [structures](#world-generation-and-other-data-pack-files) come too. `/locate`, maps and
  [`find_place`](#records-borders-and-finding-places) find them, but no further away than eight times the distance there is
  between two of a kind, as the land has to be made to look at it. A plugin that changes what
  `make_chunk` does can end up with half a house where old land meets new.
- **It should take a few milliseconds** a chunk: a player who flies sees a hundred new ones in a
  few seconds. After ten seconds it is stopped. A chunk that failed (an `Err`, a block nobody knows,
  a crash) is empty and is not saved, so it is made after all when somebody comes by again after
  a minute or so; the log says what was wrong. After 16 failures in a row the plugin is not asked again until
  `/plugins reload`.
- **Without the plugin** the world stays, with all that was made of it, and new chunks are empty
  until the plugin is back. Change what `make_chunk` does, and what is made from then on is
  different while the rest stays: give the new land another name if they would not fit together.
- **The server's own worlds** can have such land from the first day: a data pack's, or the
  plugin's own, `minecraft/dimension/overworld.json` says so.

```json
{
  "type": "minecraft:overworld",
  "generator": {"type": "flint:plugin", "plugin": "hills", "land": "gentle", "biomes": ["meadow", "cherry_grove"], "features": true,
                "caves": true, "structures": ["minecraft:villages"], "sea_level": 63}
}
```

(`"structures": true` for all of them.)

The example [`realms`](examples/realms/src/lib.rs) makes a maze, islands in the sky, and hills with
the game's caves and villages in them.

#### Chunks that stay loaded

Blocks can only be read and changed where the land is loaded, and nobody is in a new world
yet. `hold_chunks` brings chunks in, made anew if need be, and keeps them loaded and running
as `/forceload` does; `on_chunks_ready` gives the same list back when all of them are there,
with the creatures and things that are in them:

```rust
fn enable() -> Result<Self, String> {
    let arena = NewWorld::empty("arena").open()?;
    server::hold_chunks(&arena.chunks((-20, -20), (20, 20)))?;      // the chunks of a box of blocks
    Ok(Arena)
}

fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) -> Outcome {
    let arena = chunks[0].dimension;
    server::fill_blocks(arena.block(-20, 64, -20), arena.block(20, 64, 20), "glass").ok();
    server::release_chunks(&chunks);                                // built: they may go
    Outcome::Allow
}
```

- It works in every dimension: for a machine that has to run while its owner is away, hold
  its chunk and do not release it. Up to 1,024 chunks for each plugin.
- Chunks stay held until `release_chunks` or until the plugin stops: ask again in
  `enable`. Two plugins, or a plugin and `/forceload`, can hold the same chunk; it goes
  when the last of them lets go.

### Icons in text

An icon is a small picture that goes wherever text goes: a chat line, a title, a boss
bar, the sidebar, a form, an item's name, an item menu's title. The plugin declares it in
`content` like an item, and `icon` gives the text that shows it.

```rust
fn content() -> Content {
    Content::new().icon(CustomIcon::new("coin", include_bytes!("../assets/coin.png")))
}

// Anywhere later. The plugin `gems` with an icon named `coin` makes `gems:coin`.
let coin = flint_plugin::icon("gems:coin");
player.send_message(&format!("You have 12 §f{coin}"));
player.set_sidebar("§6Bank", &[&format!("§f{coin} §e12")]);
```

- The picture is a PNG of at most 64x64, no wider than it is tall. It is shown as tall
  as a line of text, so 8x8 or 16x16 pixel art looks at home.
- Behind the scenes an icon is a character of its own (from a range no language uses),
  the same one for both editions, and each edition's pack gives it the picture: a font
  entry for Java, a glyph sheet for Bedrock. So the text a plugin builds is the same
  for everyone, and the icon also works in text a plugin keeps or passes on.
- An icon takes the colour of the text around it. Put `§f` (white) in front of it to
  show it as drawn.
- `icon` gives an empty text for an icon nobody declared, so a plugin may use another
  plugin's icons when that plugin is there. In `content` itself there are no icons yet.
- A player who turned the server's pack down sees an empty box instead. `require_pack`
  (see "Items of your own") keeps such players out.
- Up to 1,024 icons on a server. Like items, they are fixed until the server restarts.
- Checked so far by reading both packs back (the font entry and file for Java, the
  glyph sheet for Bedrock), and seen in the real Java game. Not yet looked at in a real Bedrock game.

### Several languages

Give the plugin's texts in as many languages as you like, each in a file as mods have them:

```json
{
  "item.ruby": "Rubin",
  "block.ruby_block": "Rubinblock",
  "entity.ruby_knight": "Rubinritter",
  "enchantment.leap": "Sprung",
  "welcome": "§aWillkommen, %s!"
}
```

```rust
fn content() -> Content {
    Content::new()
        .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
        .language("en_us", include_str!("../lang/en_us.json"))
        .language("de_de", include_str!("../lang/de_de.json"))
}

fn on_join(&mut self, player: Player) -> Outcome {
    player.send_translated("welcome", &[&player.name]);
    Outcome::Allow
}
```

- **Names** of what the plugin adds have the keys `item.<name>`, `block.<name>`, `entity.<name>`,
  `enchantment.<name>`, `song.<name>`, `horn.<name>` and `painting.<name>`; `name` is the plugin's
  own. Every player's game shows them in its own language: in inventories and chests, in death
  messages, in Bedrock's creative inventory. (Bedrock's games are told names of blocks and items;
  the others, and what stands in the chat, come in English there.) They are read as the server
  starts.
- **Texts of its own** have any other key. `player.translate(key, args)` gives one in the
  player's language, `player.send_translated` sends it, and `server::translate(key, args, language)`
  takes any language. `%s` is the next argument, `%2$s` the second one. A reload takes new ones.
- **What the game calls things:** `server::name_of(Named::Block, "minecraft:stone", "de_de")` is
  `Stein`; there are items, blocks, kinds of entities, effects, enchantments, biomes and attributes, the
  plugins' own too. `item.name_in(language)` is what players read as a stack's name, and
  `translate` knows the game's own keys (`death.attack.fall`).
- `player.language()` is `en_us`, `de_de`, `pt_br`, as Java names them, on both editions.
- Whoever speaks another language of the same tongue (`de_at`) gets the nearest one, and
  everybody else `en_us`, so have that one if you have any texts of your own.
- The game's words in a language come from Mojang the first time somebody who speaks it joins (half a
  megabyte, kept in `cache/`). Until they are there, a second or so later, they are in English; they
  stay so if the server cannot reach Mojang. In a [job](#work-on-other-cores) `translate`, `name_of` and `name_in`
  wait for them (ten seconds at most), so a plugin that is asked for a language nobody speaks here can
  answer once they have come, as the example's `/what ja_jp` does.

### Sounds of your own

```rust
fn content() -> Content {
    Content::new().sound(
        CustomSound::new("chime", include_bytes!("../assets/chime.ogg"))
            .subtitle("A gem rings")
            .range(24)
            .category(SoundCategory::Player),
    )
}
```

Play it like any of the game's: `server::play_sound("gems:chime", at, 1.0, 1.0, None)` for
everyone near, `player.play_sound("gems:chime")` for one player. `/playsound` and
`/stopsound` know it too, and `player.stop_sound("gems:chime")` ends it. The recordings
travel in the pack Flint sends to players of both editions.

- A recording is an **Ogg Vorbis** file with **one channel**, at most 4 MiB. With two
  channels it is as loud from everywhere, which only suits music. To make
  one from any other file: `ffmpeg -i in.wav -c:a libvorbis -ac 1 chime.ogg`. Neither game
  plays Opus, which many `.ogg` files are; Flint says so in the log.
- `or(...)` adds another recording. One of them is picked at random each time, so steps or
  hammer blows do not all sound the same.
- `range` is how many blocks away it is heard at volume 1: 16 like most of the game's
  sounds, up to 256.
- `category` is the volume slider it goes by, `long()` is for music and anything else that
  takes longer than a few seconds, and `subtitle` is what Java players with subtitles on
  read.

### Particles of your own

```rust
fn content() -> Content {
    Content::new().particle(
        CustomParticle::new("paper", include_bytes!("../assets/paper.png"))
            .size(0.18)
            .life(50, 90)
            .gravity(0.012)
            .drag(0.09)
            .spin(6.0),
    )
}
```

Show it like any of the game's:

```rust
// Twenty of them, spread out by half a block, that fly any way.
server::spawn_particle("party:paper", at, 20, Vec3 { x: 0.5, y: 0.5, z: 0.5 }, 0.05, None)?;
// With a count of 0 there is one, and it flies this way: half a block a tick, straight up.
server::spawn_particle("party:paper", at, 0, Vec3 { x: 0.0, y: 1.0, z: 0.0 }, 0.5, None)?;
// In red, and twice as large.
server::spawn_particle("party:paper{color:[1.0,0.2,0.2],scale:2.0}", at, 20, spread, 0.05, None)?;
```

`/particle party:paper ~ ~1 ~ 0.5 0.5 0.5 0.05 20` knows it too, so command blocks and data packs can
use it. (Java's own game marks the name in red while you type, as it only knows its own. It works.)

- The picture is a PNG as wide as it is high, at most 64x64. For one that **changes** put up to 32 such
  pictures below one another: they follow each other during the particle's life. Draw it in **white** or
  grey to give it a colour as it is spawned: the colours are multiplied.
- `size` is how wide it is in blocks (0.2 unless said, like most of the game's), `end_size` how wide it
  is at the end of its life. `life(16, 24)` is how many ticks it lives, up to 200: chance picks one
  between the two for each.
- `gravity` is what its fall gains each tick: 0.04 falls like a dropped item, 0.002 like a feather, and
  less than 0 rises like smoke. `drag` is how much of its speed the air takes each tick: 0.1 slows it down
  soon, and with both it sinks evenly.
- `spin` turns it by so many degrees a tick, some to the left and some to the right. `fades` has it
  fade away during its life, and `glows` makes it as bright at night as by day.
- They go through blocks, and nobody can touch them.
- A player is shown 64 of them at most from one call, and fewer where the game is set to fewer
  particles or the line is slow.

Bedrock's game draws them by itself. Java's knows no new particles, so Flint shows each one as a small
picture of its own that flies, which costs a Java player's line some 200 bytes: a fountain that never
stops is better made of a few than of hundreds a second. At most 512 are there for a Java player at the
same time. One who refused the server's pack sees dust in the particle's colour instead.

### Blocks that smoke, spark and hum

A torch flickers, a chimney smokes, a machine hums: say once what blocks give off, and Flint shows it
to whoever is near them, wherever they stand and whoever put them there.

```rust
fn enable() -> Result<Self, String> {
    // The flame and the smoke of the game's torches, while it burns.
    server::set_block_effects("rigging:signal_light[lit=true]", &BlockEffect::torch())?;
    // Smoke that leaves the back of the machine, whichever way it faces, and a hum.
    server::set_block_effects("works:engine[running=true]", &[
        BlockEffect::particles("minecraft:large_smoke").at(0.5, 0.8, 1.0).flies([0.0, 0.05, 0.1]).every(8),
        BlockEffect::sound("works:hum").volume(0.5).every(60),
    ])?;
    Ok(Works)
}
```

- The **blocks** are an id, a tag (`#minecraft:beds`) or all of a plugin's (`works:*`), the game's own
  too, and after it the values their properties must have, if not any: `[lit=true]`. What you say later
  for the very same text takes the place of this, and an empty list ends it. It ends with the plugin
  too, so all of it can change with a reload.
- **Particles** are those of `spawn_particle`: the game's or [your own](#particles-of-your-own), with
  their options. `many(5, [0.2, 0.0, 0.2])` shows five at once, spread out so far, and `speed` has them
  fly any way. `flies` is for one that goes this way, so many blocks a tick.
- **Sounds** are the game's or [your own](#sounds-of-your-own). A hum that never stops is a sound of
  three seconds that comes every 60 ticks: by chance, so the pauses differ, as with vanilla's fires.
- `at` is a point in the block, `0.5, 1.0, 0.5` the middle of its top, as its model stands as made: with
  its front to the north, z = 0. It turns with the block, and so does the way of `flies`. For a torch say
  where the flame is on one that stands on the ground.
- `every` is how many ticks go by on average, for one block and a player within 16 blocks. Particles come
  a quarter as often further away, and not at all past 32 blocks. Each player sees them at other moments.
- A player is shown 12 a tick at most, whatever stands around: of a hundred torches some flicker at a
  time. Vanilla's torch would be `every(8)` close by.
- The blocks of [structures that move](#structures-that-move) do it too, where they are and turned as
  they are. Those that only one player is shown give nothing off.

This costs you nothing while the game runs: no plugin is called for it. It costs players' lines some 50
bytes for each.

### Music discs, goat horns and paintings

```rust
fn content() -> Content {
    Content::new()
        .sound(CustomSound::new("waltz", include_bytes!("../assets/waltz.ogg")).category(SoundCategory::Record).long())
        .song(CustomSong::new("waltz", "waltz", "Flint - Waltz for Sparks").comparator(9))
        .item(CustomItem::new("waltz_disc", "Music Disc", include_bytes!("../assets/waltz_disc.png")).disc("waltz"))
        .sound(CustomSound::new("muster", include_bytes!("../assets/muster.ogg")).category(SoundCategory::Record))
        .horn(CustomHorn::new("muster", "muster", "Muster").seconds(3.0).range(128.0))
        .painting(CustomPainting::new("dawn", include_bytes!("../assets/dawn.png"), 4, 2).title("Dawn").author("Flint"))
}

player.give("gallery:waltz_disc", 1)?;
player.give_stack(&ItemStack::horn("gallery:muster"))?;
player.give_stack(&ItemStack::painting("gallery:dawn"))?;
```

All three work as the game's own do, for players of both editions.

- **A song** has a sound, one of the plugin's or any other by its id, and a title that players read as
  it starts. `.disc("waltz")` makes an item a music disc with it. Players put it into jukeboxes, and so
  do hoppers; everybody within 64 blocks hears it, the jukebox gives off redstone power until it is
  over, allays dance, and a comparator reads what `.comparator(...)` says. It plays as long as its
  recording is. For a sound that is not the plugin's say how long: `.seconds(95.0)`.
- An item can play a song of the game (`.disc("minecraft:cat")`) or of another plugin. Any other item
  becomes a disc by the component `{"minecraft:jukebox_playable":"gallery:waltz"}`.
- **A horn's call** has a sound, how long a player holds the horn up (and has to wait until any horn
  sounds for them again), and how far it carries. The item is the game's goat horn with that call.
- **A painting** has a picture with the painting's proportions, 16 pixels to a block like the game's or
  finer, and a size in blocks, up to 16 on a side. Only its own item becomes it, and that is what it
  drops. With `.common()` the game's painting items turn into it by chance too, and it drops one of
  those again.
- To put one of the last two into a recipe's result, a chest or an offer, use the stack
  `ItemStack::horn` and `ItemStack::painting` give.
- Titles can be in several [languages](#several-languages): `song.waltz`, `horn.muster` and
  `painting.dawn`.
- The paintings of a plugin that is switched off stay where they hang. Once the plugin is gone
  altogether, one of the game's own hangs there, for good, as with those of a data pack.

The [`gallery`](examples/gallery/src/lib.rs) example has one of each: `/gallery`.

### Files of your own in the resource packs

Anything a resource pack can change, a plugin can: other pictures for the game's own blocks, how
they take light, the colours of the sky. The two editions have packs of different kinds, so each
file is for one of them:

```rust
Content::new()
    // Below the pack's `assets/`.
    .java_file("minecraft/textures/block/stone.png", include_bytes!("../assets/stone.png"))
    // As it is in the pack.
    .bedrock_file("textures/blocks/stone.png", include_bytes!("../assets/stone.png"))
    .bedrock_file("lighting/global.json", include_str!("../assets/lighting.json"))
    // For Java players with the companion mod.
    .look("sun.strength", 3.0)
```

- Flint checks that JSON is JSON and a PNG is a PNG, and nothing more: what is in the files is
  between the plugin and the game.
- A file Flint makes itself (a plugin block's model, the list of its pictures) stays as it is, and
  of two plugins that bring the same file the first one counts. The log names what was left out.
- The pictures of a plugin block have fixed places: `gems:ruby_block` has its at
  `gems/textures/block/ruby_block.png` on Java and `textures/blocks/gems/ruby_block.png` on
  Bedrock, so files that belong next to them (`ruby_block_n.png`, `ruby_block.texture_set.json`)
  go there.
- The Bedrock pack says that it goes with Vibrant Visuals (`pbr`). Each player turns that on in
  the video settings; a server cannot.
- `look` settings are for shaders, which a plain Java game has none of. The
  [companion mod](../companion/README.md#the-servers-look) hands them to its own and lists them.
- Paths have small letters only. Consoles take at most 80 of them.

### Mobs of your own

```rust
fn content() -> Content {
    Content::new().mob(
        CustomMob::new("ruby_knight", "Ruby Knight", "minecraft:zombie")
            .person(include_bytes!("../assets/ruby_knight.png"))
            .health(40.0)
            .damage(4.0)
            .burns_in_daylight(false)
            .data(r#"{IsBaby:0b,equipment:{mainhand:{id:"gems:ruby_sword"}},drop_chances:{mainhand:0.0f}}"#)
            .drops("gems:ruby", 1, 3)
            .experience(12)
            .sounds("gems:chime", "minecraft:entity.iron_golem.hurt", "minecraft:entity.iron_golem.death")
            .spawns(&["#minecraft:is_forest"], 15, 1, 2)
            .egg(include_bytes!("../assets/ruby_knight_egg.png")),
    )
}
```

A mob of your own is one of the game's mobs underneath: it moves, thinks, fights, breeds and
is hit as the one it is made like, until you say otherwise. `server::spawn_entity`,
`/summon`, `/kill @e[type=gems:ruby_knight]`, spawners and trial spawners know it by its id,
events give that id as the entity's `kind`, and the world keeps it.

- **Its look** is that of the mob it is made like, or with `person` (`slim_person` for thin
  arms) a player's shape with a skin you draw, 64x64 pixels like any player's skin, or with
  `shape` one you make (below). A person holds and wears what it is given. Some zombies are young, which shows as a small person: say
  `{IsBaby:0b}` in its `data` to have grown ones only.
- **Its strengths** are attributes: `health`, `speed`, `damage`, `size`, or `attribute` with
  any the game's mob has (`"minecraft:follow_range"`, `"minecraft:armor"`).
- `data` is what every new one gets, written as for `/summon`: what it holds, a name over its
  head, `{PersistenceRequired:1b}`. What `/summon` or a plugin gives a single one goes first.
- `drops` replaces what the game's mob drops; say it once for each item. What it holds and
  wears still drops by the game's chances (`drop_chances`).
- `spawns` lets it turn up by itself in some biomes, in the light and on the ground the game's
  mob needs, counted against the same limit. Mobs that never do so in the game (golems,
  villagers) don't here either.
- It does not turn into another mob: no drowned zombie, no zombified piglin. Its young, and
  the zombies that come to help one, are of its own kind. It never turns up on another mob's back
  or with one on its own, as young zombies on chickens do.
- `egg` makes `gems:ruby_knight_spawn_egg`, an item for hands, dispensers and spawners.
- Without the plugin its mobs stay in the world as plain ones, and are themselves again when
  it is back.

**A shape of its own** is made in [Blockbench](https://www.blockbench.net), as a *Bedrock
Entity*. Export the geometry and the animations, and save the picture:

```rust
CustomMob::new("ruby_beetle", "Ruby Beetle", "minecraft:spider").shape(
    MobShape::new(include_str!("../assets/ruby_beetle.geo.json"), include_bytes!("../assets/ruby_beetle.png"))
        .animations(include_str!("../assets/ruby_beetle.animation.json"))
        .head("head"),
)
```

Players of both editions see it with nothing installed. It plays its animations by their
names (`walk` is what Blockbench writes as `animation.beetle.walk`):

| Name | When |
| --- | --- |
| `idle`, `walk` | all the time, one or the other |
| `attack` | it strikes a blow |
| `hurt` | something hurts it |
| `death` | it dies; without one it falls over, as the game's mobs do |

`entity.play("flutter")` plays any of them on top of `idle` or `walk`, before `attack` and
`hurt`, until it ends (one that loops, or stays as it ended, plays until
`entity.stop_playing()`). Whatever has no animation of that name is just not moved.
The bone named with `head` turns to where the mob looks.

- The mob underneath gives it its box (what one hits and bumps into) and its seats, so pick
  one of about the same size. `size` makes both larger, and its young are small.
- It is made of boxes: at most 64 bones and 512 boxes, within 32 blocks of its feet. Java
  players have an entity for every bone with boxes, so a mob that turns up in dozens should
  have few.
- Smooth and straight keyframes both work, up to 64 animations of at most ten minutes. When a
  bone is larger one way than another, bones on it that are turned look a little different on
  Java.
- The picture is a PNG, 16 to 512 pixels a side. Pixels that are half see-through work.
- What it wears is not drawn, though it counts. On Java it casts no shadow, players in
  spectator mode see the mob underneath as a ghost, and a name is over its head only when it is
  always to be seen (`CustomNameVisible`).
- The dead are gone after a second, so a `death` may take that long.

*What it holds* is in a bone called `rightItem` (its main hand) or `leftItem` (its off hand),
on the arm that is to move it. Such a bone needs no boxes. The game's own people have them at
`[-6, 15, 1]` and `[6, 15, 1]`, on arms that hang down from `[-5, 22, 0]` and `[5, 22, 0]`: an item is
three pixels below its bone and three before it, and points ahead. A shape without these bones
shows nothing in its hands. The ruby beetle carries the ruby you give it below its horn:

```rust
entity.set_equipment(EquipmentSlot::MainHand, Some(&ItemStack::new("gems:ruby", 1)))?;
```

*Formulas* (Molang) can stand for any number of an animation, as you type them into Blockbench:
`math.sin(query.anim_time * 180) * 20` swings a tail once every two seconds. Angles are in
degrees. An animation that is all formulas and has no length goes on for ever. The legs of the
game's own mobs go by how far they went, so that they keep step at any speed, and yours can too:

```json
"leg_left": { "rotation": ["math.cos(query.modified_distance_moved * 38.17) * 80 * query.modified_move_speed", 0, 0] }
```

| After `query.` or `q.` | What it is |
| --- | --- |
| `anim_time`, `life_time`, `delta_time` | seconds since the animation began, since the mob is there, since the last look |
| `modified_distance_moved`, `modified_move_speed` | how far it has walked, and how long its strides are (0 to 1) |
| `ground_speed`, `vertical_speed` | blocks a second |
| `target_x_rotation`, `target_y_rotation` | where its head looks, in degrees |
| `health`, `max_health` | half hearts |
| `is_on_ground`, `is_moving`, `is_in_water`, `is_on_fire`, `is_baby`, `is_alive`, `is_riding`, `has_rider` | 1 or 0, as in `query.is_on_fire ? 30 : 0` |

All of `math.` is there but what is random (`random`, `die_roll`): the players around it are to see the
same. There are no variables. `anim_time_update` can make an animation's time go by
something else than time, such as `"query.modified_distance_moved * 0.1"`. The plugin's log says
which formula cannot be read, and why.

**Telling mobs what to do** works for every mob, the game's too:

```rust
let id = server::spawn_entity("gems:ruby_knight", at, None)?;
let there_is_a_way = server::walk_to(id, player.location.point(), 1.2)?;
server::set_attack_target(id, Some(intruder.id))?;
```

- `walk_to` sends it somewhere, 1.2 times as fast as it usually walks. It finds the way
  itself and forgets about wandering until it is there or gets no closer (`is_walking` says
  whether it is still on its way). `stop_walking` calls it off. A mob with somebody to fight
  does that first and goes on afterwards. Slimes, squid, bats, shulkers, phantoms, ghasts and
  vexes find no ways, so it fails for them. The order does not outlast a restart; a
  [task](#guards-and-companions) does.
- `set_attack_target` sets it on a player or mob, or has it let go (`None`), and
  `attack_target` says whom it is after. What cannot fight only looks.
- `look_at` turns its head; call it each tick to keep it there.
- `attribute` and `set_attribute` read and change strengths of players and mobs
  (`"minecraft:scale"`, `"minecraft:attack_damage"`). The world keeps them.

### People who are no players

A shopkeeper, a guide, a guard at the gate: `Npc` is a person who looks like a player on both
editions and is none.

```rust
Content::new().skin("keeper", include_bytes!("../assets/keeper.png"), false) // a player's skin

let otto = Npc::new("§6Otto")
    .described("§7Click to trade")             // a line under the name
    .skin(NpcSkin::Custom("keeper".into()))    // or Player("Notch"), Textures(..), Default
    .watching(8.0)                             // looks at the nearest player in 8 blocks
    .movable()                                 // can walk, fall and be pushed
    .spawn(at)?;                               // `at` says where they look as well
server::set_equipment(otto.id, EquipmentSlot::MainHand, Some(&coin), None)?;
otto.walk_to(player.location, 1.0)?;           // at 1.0 as fast as a player walks
otto.swing_arm(Hand::MainHand)?;
```

- Without `movable` and `vulnerable` nothing moves them and nobody hurts them but players in
  creative mode. `posed` has them crouch, sleep, swim or glide; for one who sits, `mount` them
  on something, such as a display.
- A click on them is `on_interact_entity` and a blow `on_blow`, for both hands and also when
  nothing can hurt them. On phones there is a [button](#clicks-on-a-phone) for the click. To know them again, look at what they are like (`entity.npc()`), or
  keep their UUID.
- `NpcSkin::Player` is the skin that player wears now. The games ask Mojang for it, so it can
  take a moment to appear, and a player who is not found leaves one of the game's own skins.
  Your own skins come with the resource pack on Java; Bedrock players are sent them.
- In the game they are mannequins (`minecraft:mannequin`): `/kill` and `/data` know them, and
  the world keeps them, also when your plugin is gone. With `server::set_saved(id, false)`
  they go when the server stops, for plugins that put them back themselves.
- `entity.set_npc(&npc)` changes them where they stand. Start from `entity.npc()`.

The [`market`](examples/market/src/lib.rs) example has somebody who sells its things.

### Clicks on a phone

With a mouse or a controller one button hits and another uses. On a touch screen a tap on somebody is a
blow. To use them players press a button on the screen, which Bedrock's game shows only while the server
says what stands on it. Flint says it for all that the game does with a mob ("Milk", "Trade", "Feed"), and
"Talk" for people who are no players as soon as a plugin has `on_interact_entity`. For everybody else with
whom a click does something because of your plugin, say it, or nobody can click on them on a phone:

```rust
let cow = server::spawn_entity("minecraft:cow", at, None)?;
server::set_touch_button(cow, Some("Ask the oracle"))?;
npc.set_touch_button(Some("action.interact.opencontainer"))?; // "Open", in each player's language
player.set_touch_button(Some("Trade with me"))?;              // for a click on another player
```

- Your word takes the place of the game's own. An empty one takes the button away, `None` leaves it to
  the game again.
- It is one line of up to 64 characters, better one or two words. The keys of Bedrock's own texts
  work as well: `action.interact.talk`, `action.interact.trade`, `action.interact.ride.horse` ("Ride"),
  `action.interact.use` ("Use Item"), `action.interact.read`, `action.interact.give`.
- A mob keeps it when it is saved, a player until they leave.
- Nobody else sees any of it, and nobody else needs it: `on_interact_entity` is the same for all.

The [`watchman`](examples/watchman/src/lib.rs) example has one who is asked for news, and tests that say
what the button shows. The words were checked with scripted clients, not on a real phone yet.

### Raids

```rust
let raid = Raid::start(player.block_pos(), 2)?; // as an omen of level 2 does; it needs a village
for raid in Raid::all(Dimension::Overworld) {
    server::broadcast(&format!("Wave {} of {}: {} raiders", raid.wave, raid.waves, raid.raiders.len()));
}
raid.stop();
```

`on_raid` tells of each step. A raid that a player's omen is about to bring (`RaidStep::Starts`) can be
cancelled there. `raid.raiders` are entities of the wave that are still in it, to make them glow or to give
them something; `raid.heroes` are the UUIDs of the players who killed one. The example
[`watchman`](examples/watchman/src/lib.rs) announces the waves and rewards the heroes.

### Pets, young ones and leads

`entity.mob()` tells what a mob is like: whose it is, whether it sits, how old it is, whether it looks for a
mate, what its lead is tied to, whom it is angry at, its saddle and what it wears. All of that can be
changed too:

```rust
let wolf = Entity { .. };                               // of an event, `entities_near` or `target_entity`
if wolf.belongs_to(&player) {
    wolf.set_sitting(true)?;
}
wolf.set_owner(Some(&friend.uuid))?;                    // the friend need not be here; None: wild again
foal.set_baby(Some(24_000))?;                           // grown up in 20 minutes; None: now
cow.set_in_love(600, Some(&player))?;                   // as if the player had fed it
horse.set_saddle(Some(&ItemStack::new("minecraft:saddle", 1)))?;
horse.set_body_gear(Some(&ItemStack::new("minecraft:diamond_horse_armor", 1)))?;
horse.set_lead(Some(LeadEnd::Fence(post)))?;            // or LeadEnd::Entity(player.id); None: off it
statue.set_thinks(false)?;                              // stands still, looks at nobody
boss.set_stays(true)?;                                  // does not vanish when nobody is near
```

- A pet that gets an owner is tamed as with bones or fish, with the health that comes with it. From one
  owner to the next it stays as it is, sitting or hurt.
- The game's own rules hold, and an error says which one is in the way: a horse does not sit, a
  villager goes on no lead, a cow that had a calf rests, a lead reaches no further than twelve blocks.
- Zombies and piglins stay babies, whatever the number.
- `on_lead` asks before a player puts something on a lead, ties it or takes it off, `on_lightning`
  before a bolt strikes. What plugins do themselves is not asked.

The example [`kennel`](examples/kennel/src/lib.rs) keeps pets and horses safe from everybody but their
owner, and lightning away from them; `/pets` calls them, has them stay and gives them away.

### Fights

What a fight feels like is made of three things, and plugins have a say in each: how far a blow throws
somebody, how soon the next one counts, and what happens when nothing is left.

```rust
fn on_dying(&mut self, entity: Entity, _cause: String, _attacker: Option<i32>, totem: Option<ItemStack>) -> DyingOutcome {
    if entity.kind == "minecraft:player" && totem.is_none() && self.falls(entity.id) {
        return DyingOutcome::Save(2.0);                     // knocked out: they live, with one heart
    }
    DyingOutcome::Allow                                     // `Die` would not even let a totem help
}

fn on_knockback(&mut self, _entity: Entity, push: Vec3, cause: KnockbackCause, _by: Option<i32>) -> KnockbackOutcome {
    match cause {
        KnockbackCause::Shot => KnockbackOutcome::Cancel,   // arrows throw nobody
        _ => KnockbackOutcome::Change(Vec3 { x: push.x * 0.5, y: push.y, z: push.z * 0.5 }),
    }
}

player.set_rest_after_hurt(Some(0))?;                       // every blow counts; None: as the game has it
player.set_absorption(8.0)?;                                // four golden hearts, until harm uses them up
player.set_breath(300)?;                                    // and `breath()` says how much is left
```

- `push` is all that belongs to one blow, whichever way the server's rules of combat work it out:
  sprinting, Knockback, Punch, the resistance of armour. It is asked about once, and the same on both
  editions. What a player does themselves (jump, run) is not in it.
- After a blow the game lets nobody be hurt for half a second, except by something stronger, and then
  only by as much as it is stronger. That time is what `set_rest_after_hurt` changes: 0 for fights with
  fast blows, longer for calmer ones. A mob keeps it, a player has it until they leave.
- Whoever is saved is saved where they are: in the void or in lava they are asked about again soon, so
  put them somewhere else. `/kill` and what plugins do themselves ask nobody, and neither do the ender
  dragon and armour stands.
- `on_ignite` is about the burning, not about the flames: who stands in them is hurt by them anyway
  (`on_damage`, `minecraft:in_fire`).

The example [`brawl`](examples/brawl/src/lib.rs) has players knocked out until a friend helps them up, and
`/brawl` changes the rules: combos, sumo, or a last round in which no totem helps.

### Guards and companions

`walk_to` sends a mob somewhere once. A **task** is what it does until it is told something else, and a
**fighter** is whom it fights meanwhile, and how. Both work for the game's mobs, for a plugin's own and
for [people who are no players](#people-who-are-no-players), on both editions:

```rust
let guard = Npc::new("Guard").movable().vulnerable().spawn(gate)?;
guard.set_equipment(EquipmentSlot::MainHand, Some(&ItemStack::new("minecraft:iron_sword", 1)))?;
guard.set_task(PatrolTask::back_and_forth([gate, tower]).resting(100))?;
guard.set_fighter(Some(&Fighter::against(["#flint:monsters"]).striking_back().blows(6.0)))?;
```

| Task | |
|---|---|
| `FollowTask::after(&player.uuid)` | after a player, a mob or a person. They set out when it is 6 blocks and stand when it is 3 (`between(3.0, 6.0)`). With `jumping(12.0)` they appear next to whom they lost, as pets do |
| `StayTask::near(at, 8.0)` | they do as they like within so many blocks of a place. With less than 1.0 they stand there, and come back when they are pushed off |
| `PatrolTask::round(places)` | from place to place and from the last to the first; with `back_and_forth` the way they came. `resting(100)` is how many ticks they stand at each. `on_arrive` tells of each place |
| `AvoidTask::from(["#flint:monsters"], 10.0)` | they do as they like, and run when one of these comes nearer than so many blocks |

- A fight comes first, then `walk_to`, then the task, which goes on where it was. It takes the place of
  their wandering and of nothing else: a sheep that follows still eats.
- `at_speed(1.3)` makes them hurry. Pets that sit, mobs on a lead and those who ride something wait.
- Whom they follow may be away for a while, or in another dimension: they do as they like until they meet
  again.

A `Fighter` goes after whom you say, and after nobody else: `Fighter::default()` is a zombie that leaves
everybody alone.

- `Fighter::against` takes kinds of creatures (`minecraft:creeper`, `minecraft:player`, `gems:ruby_knight`,
  `minecraft:mannequin` for persons), tags (`#minecraft:raiders`), and `#flint:monsters` and
  `#flint:animals` for all that the game counts as such. They have to see them, within 16 blocks or what
  `seeing` says.
- `striking_back`: also whoever hurts them. `guarding(&player.uuid)`: also those who hurt that player, and
  those that player hurts, as a wolf does. `and_natural_foes`: also those their kind goes after.
- They fight as their kind does: a skeleton with its bow, a creeper with a bang. With `blows(6.0)` they
  walk up to them and hit for so much damage (2.0 is a heart), with `arrows(4.0)` they shoot from up to 15
  blocks away, `every(20)` ticks. So pigs, villagers and persons can fight, who by nature do not. A bow in
  the hand is drawn; without one the arrows come all the same.
- They spare whom they guard and follow, and everybody on their own team: put guards into one
  ([teams](#scores-and-teams)), and none is hit back for an arrow that went astray. Players in creative and
  spectator mode, and all players on peaceful, are safe from them.
- One with a task does not leave it far behind: after as many blocks as they see they give up, and go back.
- `on_target` tells of each fight, and can call it off. `set_attack_target` sets a fighter on somebody of
  whatever kind.

Tasks and fighters are saved with the mob. They go on after a restart, and without your plugin, until
`end_task` and `set_fighter(None)`. Monsters vanish as ever when nobody is near (`set_stays`).

The example [`garrison`](examples/garrison/src/lib.rs) has guards with swords and bows who stand, walk their
rounds or come with you, and a baker who runs from monsters: `/guard`.

### Protecting land

Land that strangers cannot change is asked of plugins more than anything else, and it has many doors: a
bucket, a boat, a bow from afar, a bed whose other half lies across the border, bone meal, a piston or
water from next door. The example [`claims`](examples/claims/src/lib.rs) shuts them all. Flint's own
tests have a stranger try every item on every kind of block and creature in such a claim, and all sorts
of things next door, so it is a good place to start from. What it hears of:

- **What players do with their hands:** `on_block_break`, `on_block_hit`, `on_block_place`, `on_interact`,
  `on_interact_entity`, `on_plate_press`, `on_mount`. In `on_interact` look at the clicked block and at the
  one in front of the clicked side (`server::clicked()`): a painting or fire goes there.
  `server::other_half(pos, &block)` is where the head of a bed, the upper part of a door or the second chest of
  a large one is, which may lie on the other side of the border.
- **What they do from afar:** `on_projectile_hit`, `on_entity_damage` (`attacker`), `on_push`.
- **What the world does:** `on_block_change`, `on_piston`, `on_dispense`, `on_hopper_move`,
  `on_tree_grow`, `on_portal_open`, `on_lightning`. Here the question is where it comes from:

```rust
fn on_block_change(&mut self, pos: BlockPos, _old: String, _new: String, cause: BlockCause) -> Outcome {
    let from = server::get_origin();
    if let Some(player) = from.entity.and_then(|e| server::get_player(e.id)) {
        return Outcome::allow_if(self.may(&player, pos)); // jumps on the crops, freezes the pond, has bone meal
    }
    // Water, fire and sculk from outside stay outside.
    Outcome::allow_if(from.block.is_none_or(|block| self.reaches(block, pos)))
}
```

A block that is kept does nothing else either: TNT does not light, sand does not fall, a bucket stays empty.

Give Flint the land that is protected with `server::hear_changes` whenever it changes, as the example does. Then
nothing waits for your plugin where nobody's land is (see [only the changes you need](#only-the-changes-you-need)).

### Disguises

A mask that makes a fox of whoever puts it on, a king among his people whom nobody knows, a game of
hide and seek in which everybody is a barrel: a disguised player looks like something else to
everybody but themself, on both editions.

```rust
player.disguise(&Disguise::of("minecraft:fox").nameless())?;
player.disguise(&Disguise::of("minecraft:sheep").data("{Color:14b}"))?; // as /summon takes it
player.disguise(&Disguise::of("ruby_knight").name("§cSir Ruby"))?;     // a mob of this plugin's
player.disguise(&Disguise::person(NpcSkin::Custom("stranger".into())).nameless())?;
player.undisguise();

player.disguised_as(); // Option<Disguise>: also one that another plugin made
```

- What others see goes where the player goes and looks where they look. It swings its arm, crouches,
  burns, glows, sits in a boat, is hurt and dies with them, and holds and wears what they do, where
  games draw that on its kind: a zombie wears their helmet, a cow does not. Mobs with a shape of their
  own play their movements for walking, attacking, being hurt and dying.
- A click or a blow on it is one on the player, for the game and for your events. What can be clicked
  and hit is as large as the kind they are seen as, though they are as large as ever for walls
  and arrows.
- Over its head is the name that is over the player's without it (`set_name_tag`'s too), another one
  (`name`) or none (`nameless`). Chat, death messages and the player list still name the player.
- `Disguise::person` has a skin of yours, a player's or the game's own, as
  [people](#people-who-are-no-players) do.
- A `minecraft:block_display` or `minecraft:item_display` stands there as a block or a thing
  (`.data("{block_state:\"minecraft:barrel\"}")`). It hangs from its corner, so give it
  a `transformation` that moves it half a block back; and games let nobody click on a display or hit it.
- It cannot be anything that is not alive (a boat, an arrow) nor the ender dragon.
- It stays through death and other worlds, and goes when the player leaves or your plugin
  stops: put it on again in `on_join`, as the example does.
- Players do not see their own disguise, so tell them of it.

The [`masks`](examples/masks/src/lib.rs) example has two masks to wear, and `/mask as <what>` for
operators.

### Skins for players

A uniform for each team, a costume from a shop, the skin of a friend: a plugin can give players
another skin while they play. It is on their body, in their hand, in the menus and on the player list,
for everybody and for themself, on both editions.

```rust
player.set_skin(NpcSkin::Player("Notch".into()))?;      // anybody who has the game
player.set_skin(NpcSkin::Custom("knight".into()))?;     // one of your `Content::skin`s
player.set_skin(NpcSkin::Textures((value, Some(signature))))?; // one that a skin service signed
player.reset_skin();

player.skin();         // Option<NpcSkin>: what a plugin gave them, also another one
player.signed_skin();  // Option<NpcSkin>: what they wear now, to keep or give to somebody else
```

- What the server has is on them at once: your own skins, signed ones and those of players who are
  here. The skin of anybody else is asked for at Mojang, which takes a moment. `on_skin(player, skin,
  problem)` tells you when it is on them, or why it cannot be had.
- **Java games show only skins that Mojang signed on a player**, and your own are not. Flint has them
  signed if the server's owner has a free key for it (`mineskin_key`, see [skins](../docs/skins.md)):
  once for each skin, for all players and for good. Without a key, or in the few seconds until it is
  back, other Java players see a person with your skin in the player's place, much as with a
  [disguise](#disguises), and the player sees their old skin on themself. Bedrock games take any skin.
- A Java player's own game has to make their body anew to show it to them: they see the screen
  *Loading terrain* for a blink. It waits until they are neither dead, asleep, riding, eating nor
  in a screen.
- It stays through death and other worlds, and goes when the player leaves or your plugin stops. So
  write down who wears what, and put it on again in `on_join`, as the example does.
- A disguise goes before it, and brings it back when it ends.

The [`wardrobe`](examples/wardrobe/src/lib.rs) example has three skins in a menu, and
`/skin of <player>`.

### Animations for players

A plugin can move the bodies of players too: a slash from below, a roll, a bow before the king. Draw
the animations in Blockbench (*Bedrock Entity*, with the bones `root`, `waist`, `head`, `rightArm`,
`leftArm`, `rightLeg` and `leftLeg`), hand over the exported file, and play them by the last word of
their names:

```rust
// In content():
Content::new().player_animations(
    include_str!("moves.animation.json"),
    // What a Java game without the companion mod shows in place of them.
    &[("slash", PlainMove::Whack), ("roll", PlainMove::Spin)],
)

// Later:
player.play("slash")?;
```

A bone the animation has stands as it says, whatever else the player does; the others go on walking,
sneaking or holding a shield. The head goes on looking where the player looks, turned by that much
more. An animation fades in and out by itself, and the next one takes over from where the last one
is, so blows of a combo flow into each other. (It takes 0.15 seconds to fade out: have a whole turn
of the body done by then, or it turns back.) One that loops, or stays at its end, goes on until
`Player::stop_playing`. Formulas work as in mobs' animations if they ask for the time only
(`query.anim_time`) and the animation has a length.

- **Bedrock** players see it on others and on themselves from outside. Through their own eyes they
  see the game's own blow.
- **Java** players with the [companion mod](../companion/README.md) see the same, and through their own
  eyes what the bone `view` does: their hand and the item in it.
- **Java** players without it see the movement named for it, if any: a blow (`Whack`), a thrust
  (`Stab`), or a body that lies flat and spins (`Spin`; on others only, since the game would make
  their own player small).

Only looks change: the player's box, reach and speed stay. `on_blow` says when a player strikes, at
somebody or at nothing, and how far the weapon had recharged. The
[`duel`](examples/duel/src/lib.rs) example has a greatsword with three blows that follow each other.

### Players see their own body

Through their own eyes the game shows players a hand and nothing else. With one line in `content()`
they look down and see themselves, with what they wear, walking, sneaking and sitting as they do:

```rust
Content::new().own_body()
```

- **Bedrock** players need nothing for it. A character creator's skin has a layout that the server's
  pack cannot know: such a body is drawn in the colours of its shirt, trousers and shoes. Patterns on
  armour (trims) do not show.
- **Java** players see it with the [companion mod](../companion/README.md); without it nothing changes.
- Head and arms are left out: the hand and what it holds are the game's own, as ever. While somebody
  swims, crawls, glides or sleeps there is no body to see.
- `player.show_own_body(false)` turns it off for one player, until they leave. Write down who wants
  that, and say it again in `on_join`.

### Fog for one Bedrock player

A fog file in the pack is the same for everybody. `set_fogs` lays one over the biome's for a single
player, such as clearer water for who wears a diver's helmet:

```rust
Content::new().bedrock_file("fogs/clear_water.json", CLEAR_WATER)  // "identifier": "diver:clear_water"
player.set_fogs(&["diver:clear_water"])?;                          // and set_fogs(&[]) to take it back
```

What the file does not say stays as the biome has it. Java players notice nothing of it.

### Menus and the screen

A plugin says what it wants on a player's screen, never how. Flint shows it with what
each game has: a form is a Bedrock form for one player and a Java dialog for the next,
and the answer comes back the same from both.

```rust
// A menu of buttons.
let form = Form::menu("Starter kits", "Pick the kit you want.")
    .button("Miner").with_item("minecraft:iron_pickaxe")    // a picture beside its words
    .button("Farmer").with_item("minecraft:wheat_seeds");
let number = player.show_form(&form)?;

// A yes-or-no question.
player.show_form(&Form::confirm("Leave your kit?", "Its items are taken away.", "Yes", "No"))?;

// Fields to fill in.
let form = Form::input("Your profile")
    .label("Tell the others who you are.")
    .text("Nickname", "Steve", "")              // label, hint, what it starts with
    .toggle("Show my nickname", true)
    .dropdown("Favourite colour", &["Red", "Green", "Blue"], 1)
    .slider("Level", 1.0, 10.0, 1.0, 3.0)       // min, max, step, start
    .submit("Save");
player.show_form(&form)?;
```

`show_form` returns a number, and the answer arrives with it:

```rust
fn on_form_response(&mut self, player: Player, form: u32, response: FormResponse) -> Outcome {
    match response {
        FormResponse::Button(n) => { /* the n-th button of a menu, from 0 */ }
        FormResponse::Confirmed(yes) => { /* a question */ }
        FormResponse::Values(values) => { /* one FormValue for each field, in order */ }
        FormResponse::Closed => { /* closed without an answer */ }
    }
    Outcome::Allow
}
```

- A field's value is `FormValue::Text`, `Toggle`, `Choice` (the option's number, from 0)
  or `Number`; a label's is `FormValue::Empty`, so the values line up with the fields.
- `with_item` puts the picture of an item beside the words of the button before it: one of the game's,
  or a plugin's (`gems:ruby`), blocks among them. `with_icon` does the same with an icon of a plugin's
  own (`gems:coin`, see [Icons in text](#icons-in-text)). Java draws it as high as the words, Bedrock
  larger, on the left. The game's own blocks show one side, as neither game can draw them turned
  there; a plugin's block with a model is seen as in a slot. An item nobody has is an error. Players on
  Java versions before 1.21.9 see the words alone.
- A player has one form at a time. A new one closes the one before, whose plugin hears
  `Closed`. Closing a question counts as "no", and closing a menu with a single button
  counts as that button. A player who leaves the server answers nothing.
- On Bedrock a form also closes the chest or menu that was open (`on_menu_close`), because
  the game shows no form over one. Java shows it over the menu, which stays open.
- Flint checks every answer against the form it showed: a button the form does not
  have, a choice outside the list, a number outside the slider or an answer to a form
  that is no longer open never reach the plugin. Text is cut at the field's length.
- Limits: 32 buttons or fields in a form, 64 options in a dropdown, 64 characters in a
  text line (a longer one, up to 256, is a `TextField` with its own `max_length`). `show_form` returns an error
  that says what is wrong with a form.

An item menu is a screen like a chest's whose items are buttons: a shop, a kit
selector, a list of warps. Nobody can take what it shows or put anything in, except in
slots the plugin [opens for that](#menus-to-put-things-into).

```rust
let menu = ItemMenu::new("§8Shop", 3)                       // title, rows (1 to 6)
    .item(11, ItemStack::new("minecraft:bread", 1).named("§eBread").lore("§7Click to buy"))
    .item(26, ItemStack::new("minecraft:barrier", 1).named("§cClose"))
    .fill(ItemStack::new("minecraft:gray_stained_glass_pane", 1).named(" "));
let number = player.show_menu(&menu)?;

fn on_menu_click(&mut self, player: Player, menu: u32, slot: u32, click: MenuClick) -> Outcome {
    match slot {
        11 => { let _ = player.give("minecraft:bread", if click == MenuClick::Shift { 16 } else { 1 }); }
        26 => player.close_menu(),
        _ => {}
    }
    // The menu is the plugin's to change while it is open.
    player.set_menu_item(13, Some(&ItemStack::new("minecraft:clock", 1).named("§bSold!")));
    Outcome::Allow
}

fn on_menu_close(&mut self, player: Player, menu: u32, items: Vec<MenuItem>) -> Outcome { Outcome::Allow }
```

- Slots count from 0 at the top left, nine to a row. Any item works, a plugin's own
  too, with a name, lore and enchantments as its label.
- A click is `MenuClick::Primary` (a click or a tap), `Secondary` (a right click),
  `Shift` or `Other` (number keys, the middle button, the drop key). Nothing moves by
  itself, and the player's own items stay where they are while the menu is open.
- A player has one screen at a time: a menu closes the chest or menu that was open,
  and `on_menu_close` says when a menu is gone, whoever closed it (also when the
  player leaves, before `on_quit`).
- Java players get a chest screen of exactly the rows asked for. Bedrock chests have
  three or six rows, so a Bedrock player sees a menu of up to three rows as three and a
  bigger one as six, with the extra slots empty. A Bedrock game opens a chest screen
  only on a chest it can see, so Flint shows that one player a chest above their head
  while the menu is open and the world's real block again afterwards; other players
  never see it.
- Bedrock tells a right click from a click only on a stack of two or more (it picks up
  half). On a touch screen an item is tapped and then sent to the inventory, which
  arrives as `Shift`; a menu that treats every kind of click alike works everywhere.
  For a plain list of choices a form (`Form::menu`) is the more comfortable screen on
  a phone.

#### Menus to put things into

A menu can have *open* slots, which players use as they do a chest's: a backpack, a trade
window, a workbench, a bin. All its other slots stay buttons.

```rust
// A backpack: 27 slots that keep what is in them, one for each player.
player.show_menu(&ItemMenu::new("Backpack", 3).open(0..27).stash(&player.uuid))?;

// A workbench: a sword here, gold there, and what comes out of it.
let bench = ItemMenu::new("Gilding bench", 3)
    .open_for([11], &["#minecraft:swords"], 1)            // which items, and how many at most
    .open_for([13], &["minecraft:gold_ingot"], 0)         // (0: a whole stack)
    .take_only([15])                                      // to take from, not to put into
    .fill(ItemStack::new("minecraft:gray_stained_glass_pane", 1).named(" "));
player.show_menu(&bench)?;

/// Something was put in or taken out: work out what the bench makes now.
fn on_menu_change(&mut self, player: Player, menu: u32, slots: Vec<u32>) -> Outcome {
    player.set_menu_item(15, gilded(&player).as_ref());   // reads player.menu_item(11) and (13)
    Outcome::Allow
}

/// The player is about to take the result: take what it costs, or say no.
fn on_menu_take(&mut self, player: Player, menu: u32, slot: u32, item: ItemStack) -> Outcome {
    if gilded(&player) != Some(item) { return Outcome::Cancel; }
    player.set_menu_item(11, None);
    /* four ingots less in slot 13 */
    Outcome::Allow
}
```

- `.open(slots)` takes every item; `.open_for(slots, only, most)` those with an id or a
  `#tag` of the list, a plugin's own items and data packs' tags too. Everything players
  know from chests works: shift-clicks, dragging, number keys, a tap on a phone.
- What a `.take_only(slots)` slot holds is always taken as a whole (what a shift-click finds
  no room for falls at the player's feet), after the plugin said yes in `on_menu_take`. What
  lies on the bench can have changed since `on_menu_change` last came (that comes once a
  tick), so look again there, as above.
- What is in the open slots when the menu closes goes back to the player, and what has no
  room is dropped at their feet, as from a crafting table. With `.hand_over()` it is the
  plugin's instead: `on_menu_close` brings the `items` (a sale, an offering, a mail). If
  the plugin stops while the menu is open they go back to the player.
- With `.stash(name)` the slots show a *stash*: 54 slots under a name that the server keeps
  for the plugin and saves with the world. The same slots can be on any number of screens
  at once, and everybody sees what the others move, so one stash is a guild's vault. A
  player's `uuid` is a good name for one of their own.
- `stash::items(name)`, `stash::set(name, slot, item)`, `stash::add(name, slots, item)`,
  `stash::remove(name)` and `stash::names()` reach stashes without a menu: hand out a
  reward to somebody who is not there, empty a vault. Whoever looks at it sees it change.
- Bedrock's bigger chest screens (see above) take nothing in the rows the menu does not have.

#### Trade screens

The screen villagers trade on, with offers of the plugin's own. The game does the trading: it
takes the payment, hands over the goods, and crosses out what is sold out.

```rust
let offers = [
    TradeOffer::new(ItemStack::new("minecraft:emerald", 1), ItemStack::new("market:coin", 4)),
    TradeOffer::new(ItemStack::new("market:coin", 12), sword).and(ItemStack::new("minecraft:stick", 1)).times(2).experience(),
];
let menu = player.open_trades("The Market", &offers)?;

fn on_offer_taken(&mut self, player: Player, menu: u32, offer: u32) -> Outcome {
    // They have paid and have what they bought; `offer` is its place in the list.
    Outcome::Allow
}
```

- Costs and goods can be plugins' items. An item with a name, enchantments or components as a
  cost takes only items that have the same.
- An offer without `.times(n)` never runs out. `uses` says how often it was taken: the screen
  counts for itself, so a plugin that has two swords for everybody counts in `on_offer_taken`
  and gives the others who look at the screen the new list with `player.set_trades(&offers)`.
- `on_menu_close` says when the screen is gone, and `player.close_menu()` closes it. A payment
  that was left lying goes back to the player.
- **Villagers:** `entity.trades()` is what a villager or a wandering trader sells, and
  `entity.set_trades(&trades)` changes it: add an offer, take one away, set `uses` to 0. They keep
  them until they take up another profession, and with each new level a villager learns the offers
  of that level too. `.villager(experience, price_multiplier)` says what they learn from a trade
  and how much its price moves. What players buy from them comes as `on_trade`.
- Bedrock's trade screen needs somebody to trade with, so a Bedrock player is sent a villager too
  small to see, three blocks below them, while a plugin's trade screen is open. That is what the
  Geyser proxy does too; Flint's tests check what is sent, not yet a real Bedrock client.

A toast is a short notice that slides in at the top of the screen and leaves by
itself; a book is pages of text to read:

```rust
player.show_toast(&Toast::new("§6Kit ready").message("Type /kits to pick it").icon("minecraft:chest"))?;

let book = Book::new("Server rules", "The staff")
    .page("§lRules§r\n\n1. Be kind.\n2. No griefing.")
    .page("Have fun.");
player.show_book(&book)?;
```

- A toast has a title, an optional second line and an item pictured beside it (any
  item by id, a plugin's own too; a bell when none is named). Bedrock shows the two
  lines and no picture. Java has no toast of its own for servers, so Flint shows it the
  way the game shows an advancement: the picture, and the text under the heading
  "Notice" (in the player's language); with a second line that heading shows first and
  the text takes its place. The heading is in the pack Flint makes of what plugins add: a
  player without it, and everybody on a server whose plugins add nothing, reads
  "Advancement Made!" there. Nothing is added to the player's advancements.
- A book opens on the player's screen and gives them nothing. Java opens a real
  written book: for the moment the game needs, the player's hand is shown the book,
  then again what it holds. Bedrock can open a book only from the player's own hand,
  so there the pages come one below the other in a window to scroll, under the book's
  title.
- A book has 1 to 100 pages of at most 1024 characters, and a title of at most 32. A
  page of a Java book holds about 14 short lines; `\n` starts a new line. Opening a
  book closes the form, chest or menu the player had open.
- `show_toast` and `show_book` return an error that says what is wrong (an unknown
  item, too many pages, a player who is not online).

A boss bar, a sidebar and the player list:

```rust
let bar = BossBar::new("§bCharging", 0.4).color(BarColor::Blue).style(BarStyle::Notched10);
player.set_boss_bar("charge", &bar);      // the same name again changes the bar
player.remove_boss_bar("charge");

player.set_sidebar("§6§lFlint", &["Player: §aAlex", "Coins: 12", "", "play.example.org"]);
player.clear_sidebar();

player.set_tab_list("§6My server", "§7Have fun");   // "" and "" takes it away
```

- Each call is for one player, so every player can see something different. Call it
  again to change what shows; only what changed is sent.
- The sidebar has a title and up to 15 lines, top down. It takes the place of the
  scoreboard's sidebar for that player until it is cleared, and then the scoreboard's
  comes back. Bedrock shows a number next to each line; Java shows the lines alone.
- Bedrock shows one boss bar at a time (the newest) and has no notches; Java shows
  them all.
- The text around the player list is Java's alone: Bedrock has no such place, and the
  call does nothing for its players.
- What a plugin put on a screen goes away when the plugin stops or is reloaded.
- Checked so far with scripted clients of both editions, and Java's dialogs, menu
  screens, toasts and books were read with the game's own code and seen in the
  real Java game. Not yet looked at in a real Bedrock game. Some details rest on how the games are known to behave, not
  on a test: how a Java game writes a switch and a slider into its answer (Flint reads
  the plausible forms), whether a Bedrock game leaves labels out of its answer (Flint
  reads both), the chest a Bedrock item menu opens on (the method Geyser uses for
  Java's chest menus), and that a Java game shows a toast for an advancement that is
  taken away again in the next packet (the method plugins for other servers use).

### Pictures and maps

A plugin can draw. On a player's screen, over the game like the hotbar:

```rust
fn content() -> Content {
    Content::new().pictures()      // the resource pack then carries what draws them
}

if server::can_show_pictures(p.id) {
    let picture = ScreenPicture { width: 64, height: 64, pixels, corner: ScreenCorner::TopRight, x: 4, y: 4 };
    server::show_picture(p.id, "map", &picture)?;      // the same name again changes it
}
server::hide_picture(p.id, "map");
```

and on maps, for everyone:

```rust
let id = server::new_map()?;       // once: keep the id in `storage`
server::draw_map(id, 0, 0, 128, 128, &pixels)?;
server::set_map_markers(id, &[MapMarker { icon: "minecraft:player".into(), x: 64.0, y: 64.0, rotation: p.location.yaw, label: None }])?;
let item = ItemStack::new("minecraft:filled_map", 1).components(&format!("{{\"minecraft:map_id\":{id}}}"));
server::give_item(p.id, &item)?;
```

- A pixel is `0xAARRGGBB`, row by row from the top left, see-through where the alpha is
  below `0x80` and solid elsewhere.
- A picture on the screen is at most 96x96 pixels of the game's interface and 128 colours,
  in the top left, the top middle or the top right, at most 64 pixels down; a player has
  at most four. It needs the server's resource pack, which a player may refuse:
  `can_show_pictures` says who has it (from a moment after joining on). The corners are
  those of a 16:9 window at the GUI scale the game picks by itself; in a wider window the
  picture stands a little further in.
- The whole picture travels with every change (a map of 64x64 pixels is some 5 to 15 KB
  before packing), so change it a few times a second at most, and draw long runs of one
  colour where you can.
- No game has a call for it, so Flint draws the picture as text, with characters from the
  server's pack. On Java they are small blocks, in the title of a boss bar whose bar is blank. For that the
  yellow boss bar is given up: players with such a pack see yellow bars as white ones. The
  blank bar is always the first, so pictures stay in place whatever bars come and go;
  while there are pictures, the bars one sees start 19 pixels lower.
- On Bedrock each pixel is a character, in a title that the pack keeps in the corner and
  never shows as a title. Each pixel is shown in the nearest of some 2000 colours, in the
  true corner of the window, at most 96 pixels from the side. The game has one title at a
  time: while a real one shows (`send_title`, `/title`), the picture stays as it is, and
  changes again after it.
- A map's picture is 128x128 pixels in the some 240 colours maps have (each pixel gets the
  nearest), with up to 64 of the game's own markers on it. Only what changed is sent, to
  those who carry the map, and the game itself draws nothing on it. The map is kept in the
  world for good, so make few and use them again.
- Checked with the code of the Java client that lays out text and boss bars, and with
  scripted clients, and seen in the Java game. On Bedrock what a scripted client is sent has
  been drawn again from the pack's files; it has not been seen in a real game yet.

A picture can also fill the screen: a map to look over, a board to play on.

```rust
let (width, height, scale) = if p.edition == Edition::Java { (480, 240, 1) } else { (160, 90, 2) };
server::show_full_picture(p.id, &FullPicture { width, height, scale, pixels })?;   // again: changes it
p.hold_still(true);                                    // so that their keys are free for it
// ... server::held_keys(p.id), on_hold_slot (the mouse wheel), and where they look
server::hide_full_picture(p.id);
p.hold_still(false);
```

- Its pixels are solid (`0xRRGGBB`), at most 128 colours, each `scale` pixels of the interface wide.
  Chat, titles, forms and menus stay above it, all else is covered.
- Java: up to 480x240 pixels of the interface, from the top of the screen. Windows are 427 to 480
  of them wide, most of them, so what matters should stay 30 away from the sides. A full
  picture in much detail is 100 KB and more before packing: show a coarser one (`scale` 2) while
  it moves.
- Changes are not queued up: a player on a slow line is sent the newest picture whenever there is room
  for one, and never sees what is in between. So how often you change it is for the eye alone.
- Bedrock: a `scale` of 2 and up to 240x135 pixels, in the middle; phones have room for some 160x90.
  It changes six times a second at most.
- **Give everyone a way out.** The picture covers the hotbar, and nobody has tried yet how well the
  buttons on a phone's screen can be seen above it. So let anything close it that a player may press:
  sneaking (`on_toggle_sneak`), jumping (`held_keys`), another slot (`on_hold_slot`); say so in
  the picture itself or in chat; and close it when they die or go to another dimension. The example `atlas`
  (`/atlas full`) does all this. If your plugin crashes, the server takes its pictures away and
  lets go of those it held still.
- Checked as the small pictures are.

### Marks on the locator bar

The locator bar stands above the hotbar and shows which way others are. A plugin can put marks of
its own there, for one player at a time: where a quest leads, the place somebody died, a friend.

```rust
player.set_mark("home", &Mark::at(home))?;                              // the game's dot
player.set_mark("quest", &Mark::at(cave).icon("quests:star"))?;         // a picture of yours
player.set_mark("friend", &Mark::on(friend.id).color(0x55_ffff))?;      // goes along with them
player.remove_mark("quest");
```

- The name is the plugin's own: the same name again moves the mark or changes its look, and only
  what changed is sent. A player has at most 64 marks.
- A mark on a block is there while the player is in the block's dimension. One on an entity or a
  player goes along, and is not there while they are in another dimension or unloaded; take it away
  when it is no longer wanted.
- It shows the direction however far away the place is, with an arrow when it is above or below the
  screen. The game's dot gets smaller with the distance; an icon does not.
- An icon is one of `Content::icon`, of this plugin or another (see "Icons in text"). It is drawn
  9 by 9 pixels of the game's interface, so a square picture of 9x9 or 18x18 is sharpest. `color`
  tints it: draw it white where the colour should show. A Java player who turned the server's
  pack down sees the game's dot instead (Bedrock does not tell the server), and so does everybody
  while no plugin has that icon (one that came with `/plugins reload` waits for the next start).
- Marks stay through deaths and journeys, and go when the plugin stops or the player leaves. The game
  rule `locator_bar` is about players and mobs only.
- The example [`scout`](examples/scout/src/lib.rs) leads players to what `/find` finds, and to one
  another. Checked with scripted clients of both editions and in the real
  Java game, not yet in a real Bedrock game.

### Scenes: the camera and the dark

A plugin can take a player's camera away from their eyes and fly it from place to place: the opening
of a story, a flight over the new arena, a look at the boss that has just woken up. And it can cover
their screen with a colour, slowly, so that nobody sees how the camera comes and goes.

```rust
let gate = Location::new(120.5, 80.0, -40.5);
player.move_camera(&[
    CameraShot::cut(&gate.facing(throne)).stay(20),                     // there at once, for a second
    CameraShot::fly(&gate.offset(0.0, 10.0, 30.0).facing(throne), 80),  // four seconds on the way
    CameraShot::fly(&above_throne, 60).ease(Ease::SlowDown),
])?;
// ... and when it is over:
player.release_camera();

player.fade_screen(0x000000, 10, 20, 10);   // black in half a second, for a second, and clear again
```

- A shot is a place, the way the camera looks there, how many ticks it takes to fly there from the
  last one (0: a cut), and how many it stays. `Location::facing` turns a place to look at a point.
  `Ease` says how it gathers speed: `CameraShot::fly` starts and ends slowly (`Smooth`), and flights
  that go on into one another without a stop are `Linear`. After the last shot the camera stays
  until `release_camera`; a second `move_camera` sends it on from where it is.
- Meanwhile the player's body stands where it stood: it does not walk, hit, use or drop anything,
  and their hotbar, hearts and hand are off the screen. Chat, titles, the line above the hotbar, boss
  bars and the sidebar stay, so a scene can speak. `on_toggle_sneak` and `server::held_keys` still
  tell what they press: let them sneak to leave. They can be hurt as ever: cancel `on_damage` if a
  scene takes long, or hide them from mobs (`set_unnoticed_by`).
- A game only has the land and the mobs round its player, not round the camera. If the scene is
  further away than they see, teleport them there first.
- A Bedrock player sees their own body standing there. A Java player does not; a person who looks
  like them can stand in (`spawn_npc` with the skin `NpcSkin::Player`).
- A scene ends by itself when the player dies, leaves or goes to another dimension, and when the
  plugin stops; `Player::camera` is then `None`.
- `fade_screen` is above everything but titles, chat and the sidebar. To begin a scene in the dark,
  cover the screen for longer than you need, move the camera, and call it again with 0 ticks to come
  and 0 to stay. Bedrock's game does this by itself. Java's takes it from the server's resource pack,
  and for that some plugin has to have asked for pictures (`Content::pictures`, see "Pictures and
  maps"); `fade_screen` returns false for a Java player who turned the pack down.
- The example [`cinema`](examples/cinema/src/lib.rs) makes scenes in the game: stand somewhere,
  `/scene add intro`, stand somewhere else, `/scene add intro 5s`, and `/scene play intro`.
  Checked with scripted clients of both editions and in the real Java game,
  not yet in a real Bedrock game.

### Many blocks at once

A `BlockArea` is a box of blocks with what is in its chests. Read one from the world, change it,
and put it down there or anywhere else:

```rust
let before = BlockArea::read(corner, other_corner)?;     // up to 1,048,576 blocks
let mut after = before.clone();
after.replace("oak_planks", "birch_planks");             // whatever way they lie
after.set(0, 0, 0, "lantern");                           // counted from its lowest corner
after.place(corner)?;                                    // says how many blocks changed
before.place(corner)?;                                   // as if nothing had been

let mut wall = BlockArea::new(30, 6, 1);                 // nothing in it yet
let [stone, moss] = ["stone_bricks", "mossy_stone_bricks"].map(|b| wall.kind(b));
wall.fill_with(|x, y, _, _| if (x * 7 + y * 5) % 11 == 0 { moss } else { stone });
wall.place_as(at, AreaPlacing::turned(TemplateTurn::Right))?;
```

- This is the way to change thousands of blocks: an arena that is as it was before each round, a
  world editor, a house that grows. Only what is different is changed, and where much of a chunk is,
  players are sent the chunk again rather than its blocks. Where `fill_blocks` takes 1.5 to 4.7
  millionths of a second for a block, this takes 0.02 to 0.25, the light included (longest where the
  open sky is covered or comes back).
- Nobody hears of it: water stays where it was put, sand hangs, a torch without its wall stays, until
  something else touches them, and `on_block_change` is not called. `with_updates()` has the blocks and
  those around them react as after `set_block`; it takes as long as that, too.
- A block without a name (`""`) leaves what is there: a new area is full of those. To paste
  something without its air, clear that name: `area.palette.iter_mut().filter(|b| *b ==
  "minecraft:air").for_each(|b| b.clear())`.
- `at` is where the corner with the smallest x, y and z goes, however it is turned; `size_turned`
  says how far it goes then. `server::turned_block` turns a single block.
- The chunks have to be loaded ([how](#chunks-that-stay-loaded)). A tick has 50 thousandths of a
  second for everything, so change some 50,000 to 100,000 blocks in one and go on in the next
  (`schedule`); a million at once is a jolt everybody feels. Mobs, items
  and frames are not blocks: a [building](#buildings-from-other-programs) can have them.

The example [`mason`](examples/mason/src/lib.rs) is a small world editor made of this.

### Buildings from other programs

A `Building` is an area with what lives in it: mobs, item frames, armor stands. It comes out of the
files that other programs write, and goes into them:

```rust
let file = std::fs::read(flint_plugin::data_dir().join("castle.schem")).map_err(|e| e.to_string())?;
let castle = Building::read(&file)?;                     // Flint sees by itself which kind it is
castle.place(corner)?;                                   // up to 1,048,576 blocks at a time
for (at, part) in castle.parts(corner, how) {            // or in parts, a few each tick
    part.place_as(at, how)?;
}
let house = Building::copy(corner, other_corner)?;       // out of the world
let file = house.write(BuildingFormat::Bedrock)?;        // for a structure block on Bedrock
```

| File | Whose | Read | Write |
|---|---|---|---|
| `.schem` | WorldEdit, FastAsyncWorldEdit (Sponge schematics 1 to 3) | yes | `Schematic` |
| `.litematic` | Litematica; all its regions become one | yes | `Litematic` |
| `.nbt` | Java's structure blocks and data packs | yes | `Structure` |
| `.mcstructure` | Bedrock's structure blocks | yes | `Bedrock` |
| `.schematic` | MCEdit and WorldEdit before 1.13 | yes | no |

- **Old files:** blocks, items, signs and mobs become what they are called today, numbered blocks
  included. Where a file does not say how fences, walls, panes and stairs join (before 1.13, and on
  Bedrock), Flint works it out from what stands beside them.
- Blocks the server does not have (those of mods) are left out, and `unknown` counts them by name.
  A plugin's own blocks keep their names (`gems:ruby_block`) in every format.
- `offset` is where the lowest corner was from whoever copied it, as WorldEdit keeps it: paste at
  the player's feet plus `offset`, and it lies as it did.
- `parts` cuts it along the lines between chunks. The parts that come last hold who lives there, once
  the walls are up. Use the same `how` for all of them.
- **Large files:** the server waits while one is read or written. A million blocks took 10 to 20 ms
  as `.schem` and `.litematic`, but half a second to a second as `.nbt` and `.mcstructure`. For
  such files, `read_building` and `write_building` work in a [job](#work-on-other-cores) as well,
  away from the game. 16,777,216 blocks are the most.
- `Building::of_template` turns a [template](#templates-trees-and-structures) into one, and
  `save("castle")` keeps one as the template `<plugin>:castle`, for structure blocks and saplings.
- Where players may give files, trust none of them: a file can hold chests full of diamonds,
  command blocks and any mob. Look through `area.palette` and `entities` first.

`/mason load castle.schem` in [`mason`](examples/mason/src/lib.rs) reads one from its folder to paste it,
`/mason save castle.litematic` writes what was copied.

### Whole chunks

Asking for blocks one by one is slow when it is thousands of them. `read_chunk` hands
over a chunk at once: every block (as places in a list of block states, each with the
colour maps give it), light, the highest block of each column and the biomes there.

```rust
if let Some(chunk) = server::read_chunk(ChunkPos { dimension: Dimension::Overworld, x: 0, z: 0 }) {
    let top = chunk.surface[z * 16 + x];
    info!("{} in {}", chunk.block(x, top, z), chunk.biomes[chunk.surface_biomes[z * 16 + x] as usize]);
}
let news = server::changed_chunks(Dimension::Overworld, self.seen);      // since the last call
self.seen = news.upto;
```

- A chunk that is not in memory is read from the world's files; one that was never made
  gives `None` and stays that way.
- `saved_regions` and `saved_chunks` list what the files hold, to go through a whole
  world a few chunks at a time (a chunk takes a millisecond or so). Going through many is work
  for a [job](#work-on-other-cores), which reads them the same way.
- `changed_chunks` lists the chunks that were made or had a block changed since the last
  call, whatever changed them. The count begins again when the server starts: do not store
  it, begin with 0 in `enable`.

**Land nobody has seen yet** can be looked at too, for a map of it or for a mod that draws it:
`server::look_from_afar(&chunks)`, in a [job](#work-on-other-cores), gives up to 64 chunks as they look
from far away. What is loaded or saved is as it is. Of the rest Flint makes the surface alone from the
seed, with trees, structures and what plugins and data packs do to the land, much faster than real chunks,
and saves none of it. The ground is as high as it will be, but a tree may stand elsewhere. Chunks side by
side are quicker than scattered ones. The Nether and the End have no surface to stop at (one sees them from
inside and from below), so there it is the whole land and takes longer. Flat and empty worlds, land that a
plugin makes and other dimensions than these three are an error.

Of land that is very far away not every block shows, and `server::look_from_farther(&chunks, step)` makes
only the columns that do: with a step of 8 one chunk stands for 8 by 8, its columns 8 blocks apart, and
takes about as long as one instead of 64. Ground, biomes, structures and what is loaded or saved are the
real ones; trees are fewer and wider, and cover as much of the land.

### Work on other cores

A plugin's events run on the game's own thread, so what takes long there makes everybody wait.
Drawing a map, searching the world, counting or planning goes into a job, which runs on another
core of the machine while the game goes on:

```rust
fn on_command(&mut self, _sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
    match server::start_job("count-chests", b"12 -3") {                   // a name, and any bytes
        Ok(job) => info!("job {job} is under way"),
        Err(why) => warn!("{why}"),
    }
    Outcome::Allow
}

/// On another core, in a fresh copy of the plugin: no `self`.
fn run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
    let text = String::from_utf8(input).map_err(|e| e.to_string())?;
    let (x, z) = text.split_once(' ').ok_or("not a chunk")?;
    let (x, z) = (x.parse().map_err(|_| "no x")?, z.parse().map_err(|_| "no z")?);
    let chunk = server::read_chunk(ChunkPos { dimension: Dimension::Overworld, x, z }).ok_or("nothing there yet")?;
    let chests = chunk.palette.iter().map(|b| b.starts_with("minecraft:chest[")).collect::<Vec<_>>();
    let n = chunk.blocks.iter().filter(|&&b| chests[b as usize]).count();
    Ok(n.to_string().into_bytes())
}

fn on_job_done(&mut self, job: u32, name: String, end: Result<Vec<u8>, String>) -> Outcome {
    match end {
        Ok(found) => info!("{name}: {}", String::from_utf8_lossy(&found)),
        Err(why) => warn!("job {job} failed: {why}"),
    }
    Outcome::Allow
}
```

- Each job gets a fresh copy of the plugin, made in a moment and gone when the job is done.
  Nothing the plugin keeps in memory is there, neither its fields nor a `static`: `input` says all
  the job needs to know. Input and result are bytes, up to 64 MiB each; text, JSON or numbers,
  as the plugin likes.
- **What a job can do:** read whole chunks (`read_chunk`, `look_from_afar`, `look_from_farther`, `saved_regions`,
  `saved_chunks`, `changed_chunks`), ask what there is (`items`, `recipes_for`, `would_make`, `loot_of`, `tag_members`,
  `name_of`, `dimensions`...), use the plugin's folder and its database, change pages of its web
  site, write to the log. A long query is no trouble there. A job that writes a lot into the database
  does so in short transactions, since the plugin has to wait for them.
- **What it cannot:** see players or change the world. There is no game in a job: such calls find
  nobody and nothing or return an error, and so do `storage_set`, `http_send` and `start_job`. That is
  for `on_job_done`.
- `server::job_progress(&bytes)` in a job tells the plugin how far it is, or a first part of what it
  found, which comes to `on_job_progress`. `server::cancel_job(number)` stops one.
- Several jobs run at once: as many as `job_threads` in `flint.toml` allows (half as many as the
  machine has cores), and the plugins take turns. The rest wait, up to 256 for each plugin. So cut
  big work into parts: a map into tiles, the land into squares.
- The game comes first: when the machine is busy, jobs get what it leaves.
- A job may take a minute (`job_seconds`). One that takes longer, crashes or runs out of memory
  (`max_memory_mb`, for each job) fails, and the plugin runs on. All of a plugin's jobs end
  with it, at a reload too.
- The example `survey` counts every block of the land around a player with them. Tested with
  scripted clients of both editions.

### Mods in players' games

A Java player may have mods in their game, and some of those talk with servers: maps, voice, far
land. They do it with the game's custom payload packets, on a channel that has a name. A plugin can be
the other end:

```rust
fn enable() -> Result<Self, String> {
    server::open_mod_channel("example:hello")?;
    Ok(Self)
}

fn on_mod_message(&mut self, player: Player, channel: String, data: Vec<u8>) -> Outcome {
    info!("{}'s game says {} bytes on {channel}", player.name, data.len());
    if let Err(why) = player.send_to_mod(&channel, b"hello yourself") {
        warn!("{why}");
    }
    Outcome::Allow
}
```

- What the bytes mean is up to the mod. They come from a player's machine, so check them like
  anything from outside.
- `player.has_mod("example:hello")` says whether the game told the server that a mod listens there. Not
  every mod says so, and in the first moments after joining none has. Sending to a game without the
  mod does no harm.
- One message holds up to 1 MiB from the server, and what the game allows from the player (32 KiB).
- Up to 32 channels for each plugin; those of `minecraft` and `flint` are the server's. A plugin hears
  only of the channels it opened, and they close when it stops.
- Bedrock players have no mods: nothing comes from them, and sending is an error. Nobody needs a mod to
  play, so give the others another way to the same thing where there is one.

### A database

Every plugin has a SQL database of its own (SQLite), made the first time it is used:
tables, indexes, joins, transactions, full-text search (`fts5`) and JSON functions, for
data that is too big or too connected for the key-value store, such as an economy, land
claims or a log of who did what. Nothing is installed: SQLite is built into Flint.

```rust
use flint_plugin::prelude::*;

db::batch("CREATE TABLE IF NOT EXISTS homes (player TEXT PRIMARY KEY, x REAL, y REAL, z REAL)")?;
db::execute("INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?)", &[p.uuid.as_str().into(), x.into(), y.into(), z.into()])?;
let rows = db::query("SELECT x, y, z FROM homes WHERE player = ?", &[p.uuid.as_str().into()])?;
if let Some(row) = rows.rows.first() {
    let x = row[0].as_f64();
}
// Both changes or neither: an `Err` from the closure undoes them.
db::transaction(|| {
    db::execute("UPDATE accounts SET coins = coins - 10 WHERE uuid = ?", &[payer.into()])?;
    db::execute("UPDATE accounts SET coins = coins + 10 WHERE uuid = ?", &[payee.into()])?;
    Ok(())
})?;
```

- `db::execute` runs one statement that changes something and says how many rows it
  changed; `db::query` returns `DbRows` (`columns`, and `rows` of `DbValue`s:
  `Null`, `Integer`, `Real`, `Text`, `Blob`); `db::query_value` gives just the first
  value; `db::batch` runs several statements without values (a schema, a migration);
  `db::last_insert_id` gives the row id of the last insert. Values for `?` come from
  most Rust values with `.into()` (numbers, `&str`, `String`, `bool`, bytes, `Option`).
- Statements always take values through `?`: never paste player text into SQL.
- Statements run at once on the game thread, so keep them small and indexed. One that
  runs out of the plugin's `timeout_ms` is stopped with an error, a little before the
  plugin itself would be.
- A write is safe from a server crash as soon as the call returns; after a power cut the
  last few may be missing, but never half of one. A transaction the plugin leaves open
  when its event returns is rolled back. Flint moves what was written into the file beside the
  game, so a slow disk does not hold the game up.
- The database may grow to `database_max_mb` (256 MB unless the owner changes it). A query
  that returns more than 4 MiB of rows fails: ask for fewer with `LIMIT`.
- Flint keeps the file in `plugins/sqlite.databases/<id>.sqlite`, outside the plugin's
  own folder, and no other plugin can open it. `ATTACH`, `VACUUM`, temporary tables,
  loading extensions and the `PRAGMA`s that change how the file is kept are refused;
  `user_version`, `foreign_keys`, `table_info` and the other everyday `PRAGMA`s work.

### Web requests

A plugin cannot open connections itself. It can ask Flint to make a web request (HTTP or
HTTPS) or to open a [web socket](#web-sockets) or a [TCP line](#tcp-lines), and only to hosts
the server's owner listed for that plugin in `flint.toml`:

```toml
[plugins.network]
bank = ["discord.com"]                  # this plugin id may reach discord.com (port 443/80)
stats = ["api.example.org:8443", "*.example.net"]
"*" = ["status.example.com"]            # every plugin
```

Without a line for it, every request a plugin makes is refused before it leaves, so a
plugin that needs the network should say in its description which hosts to allow. A
plain host allows the scheme's usual port only; `host:8080`, `host:*` and
`*.example.org` (the hosts under that name, not the name itself) work too. A pattern with
`*` never reaches the server's own machine or its local network, even through a name
that points there: to allow one of those, write the host out in full.

```rust
let number = HttpRequest::post("https://discord.com/api/webhooks/…")
    .json(r#"{"content": "The server is up"}"#)
    .timeout_ms(5000)
    .send()?;

fn on_http_response(&mut self, request: u32, response: Result<HttpResponse, String>) -> Outcome {
    match response {
        Ok(r) if r.ok() => info!("posted: {}", r.text()),
        Ok(r) => warn!("refused: {} {}", r.status, r.text()),
        Err(e) => warn!("no answer: {e}"),
    }
    Outcome::Allow
}
```

- A request travels in the background while the game goes on; its answer comes to
  `on_http_response` with the number `send` returned, also while nobody is online.
  An error status (404, 500) is still an answer; `Err` means there is none (the host
  could not be reached, it took too long, the answer was too big).
- `GET`, `POST`, `PUT`, `PATCH`, `DELETE` and `HEAD`, any headers but the few Flint
  sets itself (`Host`, `Content-Length` and the like), a body of up to 1 MiB, a timeout
  of up to 60 seconds (10 unless set), at most 8 requests under way per plugin, answers
  of up to 4 MiB. Redirects are not followed: a redirect comes back as the answer it is,
  with its `location` header, and following it is a new request that is checked again.
- `http::allowed(url)` says whether the owner allowed an address, so a plugin can warn
  about a missing line when it starts instead of when it first needs the network.
- Requests leave with the user agent `Flint-plugin/<id>`, and through the proxy the
  server's environment names (`HTTPS_PROXY`), if any.

### Web sockets

A web socket is a line that stays open and carries messages both ways: what a chat bot
listens to, a panel that shows what happens as it happens, a link between two servers.

```rust
fn enable() -> Result<Self, String> {
    Ok(Link { line: WebSocket::open("wss://chat.example.org/room")? })
}

fn on_socket(&mut self, socket: WebSocket, event: SocketEvent) -> Outcome {
    match event {
        SocketEvent::Open => { let _ = socket.send("hello"); }
        SocketEvent::Message(SocketMessage::Text(words)) => server::broadcast(&words),
        SocketEvent::Message(SocketMessage::Data(bytes)) => info!("{} bytes", bytes.len()),
        SocketEvent::Closed(end) => {
            info!("closed: {} {}", end.code, end.reason);
            server::schedule(20 * 10, 0); // try again in ten seconds, in `on_timer`
        }
    }
    Outcome::Allow
}
```

- It may go where the plugin's web requests may go (`[plugins.network]`), to `wss://`
  addresses (port 443 unless given) and `ws://` ones (80, not encrypted). `open_with` sends
  headers of your own along, such as `Authorization`.
- `open` returns at once and the line is built in the background. `on_socket` tells when it is
  open and, as the last thing, when it is over: also if nobody answered, with code 1006 and
  why in `reason`. What you `send` before it is open goes out then.
- Messages are text or data, up to 1 MiB each out and 4 MiB in. Up to 256 may wait to go out;
  after that `send` fails. If your plugin is slower than the other side, the other side waits.
- `close` says goodbye once everything is out. A service's own codes (4000 and up) come in
  `end.code`; `server::socket_close` sends one.
- Flint keeps a quiet line alive and notices when it is dead (it asks for a sign of life every
  30 seconds). It does not open a line again by itself: wait a while first, and longer
  each time, or a service that is down is flooded when it comes back.
- A plugin has at most 4 sockets. They close when it stops, also for `/plugins reload` and a live
  update of the server; `enable` opens them again. Sockets do not go through `HTTPS_PROXY`.

The [`bridge`](examples/bridge/src/lib.rs) example links the chat with any such service.

### TCP lines

For protocols that are neither: the database of a network, the console of another server, a
program of your own beside this one. A plugin calls services, and listens on ports for whoever
calls it. The server's owner allows both, host by host and port by port:

```toml
[plugins.network]
votes = ["listen 8192"]                       # it may listen on this port of the server's machine
panel = ["listen 127.0.0.1:9000"]             # the same for programs on this machine only
ranks = ["db.example.org:3306"]               # it may call this port of this host
```

```rust
fn enable() -> Result<Self, String> {
    tcp::listen(9000)?;                                   // `tcp::stop_listening(9000)`
    let db = TcpLine::connect("db.example.org", 3306)?;   // `connect_tls`: encrypted
    Ok(Panel { db, inboxes: HashMap::new() })
}

fn on_tcp(&mut self, line: TcpLine, event: TcpEvent) -> Outcome {
    match event {
        TcpEvent::Open => info!("the database is there"),
        TcpEvent::Caller(who) => {
            info!("{} calls port {}", who.address, who.port);
            self.inboxes.insert(line, TcpInbox::default());
            let _ = line.send("who is there?\n");
        }
        TcpEvent::Data(bytes) => {
            let inbox = self.inboxes.entry(line).or_default();
            inbox.push(&bytes);
            while let Some(words) = inbox.line() {
                let _ = line.send(format!("you said {words}\n"));
            }
        }
        TcpEvent::Closed(why) => { self.inboxes.remove(&line); }
    }
    Outcome::Allow
}
```

- TCP keeps the order of bytes, but knows no messages: one can come in two pieces, or two in
  one. A `TcpInbox` puts them together: `push` what comes, then ask it for a whole `line()` of
  text, or `take(n)` bytes once they are all there.
- `connect` returns at once. `on_tcp` tells when the line is through and, as the last thing,
  why it is over: also if nobody answered. What you `send` before it is through goes out then,
  and `close` hangs up once everything is out.
- **Whoever can reach the machine can call a port.** Believe nobody who does not prove who they
  are, put no name that came through a line into a command, and do not let an inbox grow for ever.
  A port on `127.0.0.1` can be called by programs on the same machine only; use it when that is
  enough.
- At most 4 ports and 64 lines a plugin, callers included. When they are all taken and somebody
  else calls, the caller who was quiet for the longest is hung up on. At most 1 MiB goes out at a
  time, and up to 256 pieces may wait. If your plugin is slower than the other side, the other
  side waits.
- `tcp::allowed(host, port)` says whether the owner allowed a host. `listen` fails when the port
  is not allowed or something else has it, and says so in words for the owner.
- Lines and ports close when the plugin stops, also for `/plugins reload` and a live update of the
  server; `enable` opens them again.

The [`votes`](examples/votes/src/lib.rs) example listens for the lists of servers that tell of
players' votes, and rewards them.

### A web site

A plugin can show web pages: a map of the world, a shop, statistics. The server answers
the browsers itself, away from the game, with pages the plugin set and files from its
folder; a visitor never makes the plugin run. It listens only where the owner says so:

```toml
[plugins.web]
atlas = "0.0.0.0:8123"        # this plugin's site, for everyone who can reach port 8123
```

```rust
server::web_page("/", "text/html; charset=utf-8", Some(include_bytes!("index.html")))?;
server::web_folder("/tiles", "web/tiles")?;       // plugins/atlas/web/tiles/a.png is /tiles/a.png
server::web_page("/live.json", "application/json", Some(json.as_bytes()))?;      // again whenever it changes
if server::web_address().is_none() {
    warn!("give the site an address: [plugins.web] atlas = \"0.0.0.0:8123\" in flint.toml");
}
```

- A page comes before a file at the same path. `None` as its text takes it away, and all
  of it goes when the plugin stops. Pages hold 16 MiB in all (files as much as you like),
  and text is sent compressed.
- Paths have letters, digits and `-_.~+@,=` between slashes. Files whose name starts with
  a dot are not shown, nor anything outside the folder.
- Browsers ask again each time and are told when nothing changed, so changes show at once
  and cost little otherwise.
- `GET` and `HEAD` only: a page cannot send anything to the plugin. There is no
  encryption either; for `https` the owner puts a web server such as Caddy or nginx in
  front and gives the plugin `127.0.0.1:8123`.
- Everyone who can reach the address can read all of it, so leave out what is not theirs
  to know.

### Examples

The [`examples/`](examples) folder shows all of this.

- [`hello`](examples/hello/src/lib.rs) is the smallest plugin.
- [`showcase`](examples/showcase/src/lib.rs) has commands with tab completion, a chat
  filter, protected blocks, timers, kits and saved files. Falls do not hurt, cactuses
  half as much, fish bite twice as fast, and cod comes out of the water cooked. Glass drops
  itself, iron ore an ingot, and birches do not grow.
- [`warden`](examples/warden/src/lib.rs) works with the world: homes kept in the store,
  pets that nothing can hurt (falls and fire included), tougher iron golems, named and enchanted items,
  containers, refused logins, mobs that may not spawn, TNT that breaks nothing and that
  dispensers will not fire, fire that does not spread, emerald blocks that pistons
  cannot move, items kept out of portals, a sign filter, secret books that stay
  unsigned, counts of projectile hits and chunks, and messages to other plugins.
- [`gems`](examples/gems/src/lib.rs) adds items and blocks of its own: a ruby, a magic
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
  in Blockbench, which spreads its wings for a ruby. `/gems note` leaves words on the pedestal, chest or mob you look at and
  reads them again. The grate, the rod and the pedestal can stand in water. Who may hand out
  gems is a permission of its own, and its recipes turn rubies into blocks and back,
  smelt ruby ore, make the wand, the tools, the helmet and the sweets, cut rubies
  from redstone, upgrade a diamond pickaxe at the smithing table and brew a ruby tonic.
  It puts rubies into chests and buried treasure, and zombies drop rubies instead of
  rotten flesh.
- [`menus`](examples/menus/src/lib.rs) puts things on the screen: a menu of kits, a
  yes-or-no question, a profile form that remembers what was filled in, a shop made of
  items to click, a backpack, a gilding bench and a donation box to put things into, a
  toast, a book of rules, and a boss bar, a sidebar and player list text that a timer
  keeps moving.
- [`bank`](examples/bank/src/lib.rs) keeps coins in its database (accounts, payments
  in a transaction, the richest players, each player's history) and posts every payment
  to a web address, such as a Discord webhook, once the owner allows its host.
- [`bakery`](examples/bakery/src/lib.rs) sells bread for those coins: a plugin that needs
  another one, and asks it for the coins. Those for an order are set aside until it is baked.
- [`atlas`](examples/atlas/src/lib.rs) draws the land around a player from whole chunks:
  in a corner of the screen or over all of it, where the movement keys move the map (`/atlas full`),
  on a map in anyone's hand and on a web page.
- [`staff`](examples/staff/src/lib.rs) looks after players: flying, vanishing (and staying
  so after coming back), other players' inventories, workstations and a trash chest
  anywhere, what players who are away carry and where they are (`/peek`, `/seen`, `/bring`),
  what the anti-cheat finds wrong with somebody (`/suspects`, `/trust`), a
  sky of one's own, fire and frost, names in the player list, ranks above heads,
  a call for help with words to click on, another text in the server list, its own lines for
  joining, leaving and dying, and switching plugins on and off.
- [`herald`](examples/herald/src/lib.rs) tells whoever listens (`/herald listen`) what
  players and their animals get up to, from a bed to a storm, and `/herald forbid containers` (or `sleeping`, `riding`,
  `pressing`, `hunting`...) keeps it from happening: a short example of each of those events.
- [`arena`](examples/arena/src/lib.rs) makes worlds while the server runs: an arena with a
  floor of glass that `/arena new` throws away and makes afresh, `/match`, which has
  everybody in it fight in two teams in a copy of it and counts who struck down whom, and
  `/wild <seed>`, a world like the overworld with another seed.
- [`hunt`](examples/hunt/src/lib.rs) hides gold that only the player who typed `/hunt` sees,
  under words that only they can read.
- [`cinema`](examples/cinema/src/lib.rs) flies players' cameras along places that somebody chose in the
  game, with the screen dark before and after: scenes made without a line of code.
- [`masks`](examples/masks/src/lib.rs) makes a fox or a stranger of whoever puts on one of its masks.
- [`wardrobe`](examples/wardrobe/src/lib.rs) gives players another skin: one of its own from a menu, or
  anybody's with `/skin of <player>`.
- [`sheriff`](examples/sheriff/src/lib.rs) keeps order: warnings, timeouts, a list of bans, a server closed
  to guests, and word to the staff of every ban and new operator.
- [`gallery`](examples/gallery/src/lib.rs) has a music disc with a waltz of its own, a goat horn that
  musters, and two paintings.
- [`hub`](examples/hub/src/lib.rs) takes players from one server of a network to another, from a menu
  or with `/server <name>`.
- [`scout`](examples/scout/src/lib.rs) is for explorers: the way to the nearest village, with a flag
  on the locator bar, marks that go along with friends, a record of what one has done, a camp to come back to, and a border that closes in on one player only.
- [`duel`](examples/duel/src/lib.rs) has a greatsword that lies larger in the hand than the game's
  swords do, three blows of its own that follow each other, and a bow to greet the other.
- [`market`](examples/market/src/lib.rs) sells on the game's own trade screen for coins of its
  own, has villagers take them too, puts somebody there who sells, and puts up stalls from a
  template.
- [`graves`](examples/graves/src/lib.rs) puts up a gravestone where a player dies, with all in it
  that they had, for them alone for an hour; `/soulbound` has them keep the item in their hand.
- [`locks`](examples/locks/src/lib.rs) has chests that only give to their owner (`/lock`), hoppers
  that take one thing only (`/filter`), tools that say who made them, and anvils at half price.
- [`smithy`](examples/smithy/src/lib.rs) has blast furnaces that give two ingots of one, an enchanting
  table that takes sticks, tools that stop before they break, villagers who never turn, and
  diamonds that do not vanish; `/beyond` tells where a portal leads.
- [`runes`](examples/runes/src/lib.rs) has enchantments of its own: tools that smelt what they dig,
  boots that leap, blades that heal who swings them, a curse, and one for its own wand.
- [`vats`](examples/vats/src/lib.rs) has two liquids: honey that holds on to who is in it, and acid that
  hurts, eats what is thrown in and makes two ingots of a piece of raw ore.
- [`rigging`](examples/rigging/src/lib.rs) has ropes to climb that are let down block by block and come
  down when they are cut, an iron ladder, a dim lantern, gauges that show how full a chest is, a brass
  button that rings, a belaying pin that is a lever, and a signal light that a click puts out.
- [`tongues`](examples/tongues/src/lib.rs) speaks to everybody in the language of their game, and
  `/what` tells what that calls the thing in front of you.
- [`almanac`](examples/almanac/src/lib.rs) knows where things come from: `/from` tells what makes,
  drops and sells an item, `/loot-in` what is in a loot table, and `/mix` what the things in your
  hotbar would make.
- [`realms`](examples/realms/src/lib.rs) makes worlds chunk by chunk: a maze of hedges without an end,
  islands in the sky that the game puts grass, trees and ores on, and hills with its caves and villages.
- [`claims`](examples/claims/src/lib.rs) gives players land of their own, on which strangers can change
  nothing, from inside or from next door (see [protecting land](#protecting-land)).
- [`kennel`](examples/kennel/src/lib.rs) keeps pets and horses safe from everybody but their owner: `/pets`
  tells whose one is, `/pets come` and `stay` call them, `/pets give` gives one away
  (see [pets and leads](#pets-young-ones-and-leads)).
- [`brawl`](examples/brawl/src/lib.rs) has players knocked out instead of dead until a friend helps them up, and
  has rules of its own for the ring: `/brawl combos`, `sumo` and `final` (see [fights](#fights)).
- [`garrison`](examples/garrison/src/lib.rs) has guards for a town: `/guard sword` and `bow` hire one, who stands
  at a post, walks a round (`/guard mark`, `round`) or comes with you (`follow`)
  (see [guards and companions](#guards-and-companions)).
- [`watchman`](examples/watchman/src/lib.rs) keeps watch over a village: a person with news and a button for
  phones, `/siege` for a raid with waves told to all, a bell that calls everybody but not all the time, and
  note blocks that are silent at night.
- [`mason`](examples/mason/src/lib.rs) is a small world editor: mark a box with an axe, then `/mason set`,
  `replace`, `walls`, `copy`, `paste right` and `undo`; `load` and `save` for the files of WorldEdit,
  Litematica and structure blocks of both editions.
- [`board`](examples/board/src/lib.rs) shows a sidebar, texts around the player list, names and lines
  of chat as the owner writes them in `plugins/board/board.txt`, with [words](#words-that-stand-for-something)
  such as `{bank.balance}` that any other plugin fills in.
- [`parlour`](examples/parlour/src/lib.rs) is furniture larger than a block and seats: a table, a sofa,
  a wardrobe, a statue, and `/invite` has the nearest creature sit down beside you.
- [`party`](examples/party/src/lib.rs) has [particles of its own](#particles-of-your-own): party poppers that
  shoot confetti, and `/party lights` for lights that dance around you.
- [`sprinkler`](examples/sprinkler/src/lib.rs) is a machine that keeps the field around it wet, and
  knows of every sprinkler however it got there (see [where your machines are](#where-your-machines-are)).
- [`survey`](examples/survey/src/lib.rs) counts what the ground around you is made of, thousands of
  chunks if you like, on other cores while the game goes on.
- [`outlook`](examples/outlook/src/lib.rs) shows land from far away, before anyone was there: to a mod in
  the player's game, or in the chat.
- [`votes`](examples/votes/src/lib.rs) rewards players who vote for the server on a list of servers:
  it listens on a port and speaks version 2 of the Votifier protocol, checks what comes against a
  token it made up, and keeps the rewards of those who are away.
- [`wagon`](examples/wagon/src/lib.rs) makes freight wagons, moving structures that hoppers load at
  one end and unload at the other, and that stop when an arrow hits their target.
- [`bridge`](examples/bridge/src/lib.rs) links the chat with another service through a web
  socket, and opens the line again when it breaks off.
- [`flood`](examples/flood/src/lib.rs) raises the sea of new land to y 100: the smallest
  plugin that changes world generation.
- [`fortune`](js/examples/fortune/plugin.js) is written in JavaScript: fortune cookies with a recipe, a
  form to write fortunes on, and a database that keeps them.
- [`quiz`](python/examples/quiz/plugin.py) is written in Python: questions in the chat, a trophy for whoever
  knows the answer first, and how high the land is as a riddle.
- [`contest`](java/examples/contest/src/main/java/contest/ContestPlugin.java) is written in Java: digging contests with
  a medal to win, settings and a bar across the screen.
- [`homes`](java/examples/homes/src/main/kotlin/homes/HomesPlugin.kt) is written in Kotlin: `/home`, with a database and a
  menu to choose from.
- [`misbehave`](examples/misbehave/src/lib.rs) breaks the rules on purpose and is used by
  Flint's tests.

Build all those in Rust with:

```sh
cd plugin-sdk
cargo build --release --target wasm32-wasip2 --workspace
```

### Not in the API yet

Other pictures of a held item for Bedrock players, pictures in the lower half of the screen,
brewing in a bottle of a plugin's own, entity selectors for players below level 2
(`minecraft.command.selector`), furniture over several blocks in buildings that are pasted mirrored
(turned ones have it) and UDP.

## Limits and the sandbox

Server owners set these in `flint.toml`:

```toml
[plugins]
enabled = true
folder = "plugins"     # *.wasm files, and each plugin's data folder plugins/<id>/
max_memory_mb = 64     # memory cap per plugin
timeout_ms = 1000      # longest a single event may run (`enable`: five times as long)
job_threads = 0        # how many jobs run at once (0: half as many as the machine has cores)
job_seconds = 60       # longest a job may run
require_pack = false   # see "Items of your own" and "Blocks of your own"
java_pack_url = ""
database_max_mb = 256  # how big each plugin's database may grow
downloads = "console"  # see "Getting plugins and newer versions"

[plugins.network]      # the hosts each plugin may reach, and ports it may listen on (none by default)
# bank = ["discord.com"]
# votes = ["listen 8192"]

[plugins.web]          # where each plugin may show its web site (nowhere by default)
# atlas = "0.0.0.0:8123"
```

- A plugin that panics, runs out of memory or runs longer than `timeout_ms` in one event is
  stopped and disabled. Its commands disappear, the error is logged, and the server and
  other plugins carry on. What it did to players' screens and the like is put right.
  `/plugins reload <plugin>` starts it again.
  What the server does for it in between (a command, a structure to build, another plugin's
  answer) is not held against it, up to 20 times `timeout_ms`, nor is what its database waits
  for a slow disk (on Windows only while the database is opened).
- Plugins cannot set each other off without an end, nor themselves. When commands of plugins
  run commands of plugins, such a chain may be 32 long: one more is not run, `run_command` says why, and
  the log names the command and its plugin. Of events that come of what plugins do when they hear of
  others (a mob dies, and the plugin kills the next one), the game takes 64 in a row, then has a tick
  of its own before it goes on.
- Plugins see only their own data folder and their own database. They have no network
  access beyond the web requests and the web site the owner allows them, no environment variables and no
  other files.
- Plugins run on the game thread between ticks and must not wait. `std::thread::sleep`
  returns at once. Use `server::schedule` to do something later, and a
  [job](#work-on-other-cores) for what takes long.
- A plugin built for an older version of the API runs on newer servers without being built
  again (see [Versions of the API](#versions-of-the-api)). One built for a newer version than the
  server's is refused with a message that says so.

## Versions of the API

The API has a version (`package flint:plugin@...` in [`wit/flint.wit`](wit/flint.wit)), and a
plugin is built for the one its SDK has. **Flint runs plugins built for 0.51 and every version
since**: as a plugin is loaded, Flint sees what it was built for and puts a small translator round
it. The plugin has all that there was when it was built, and works as it did. Build it again when
you want to use something newer. `/plugins <name>` says which version a plugin was built for when
that is an older one.

What is new since then looks like this to an older plugin: it does not see new fields and
functions, it is not asked about new events, and it is told the nearest thing it knows in place of
a new case (an `enum` or `variant` in the API).

If you change the API in Flint itself:

1. Only add: functions, events, types, fields and cases, each where it belongs. Take nothing away,
   and give nothing another name or type.
2. Give the package the next number (in `wit/flint.wit`, `Cargo.toml` here, and `API_VERSION` in
   `src/plugin/runtime.rs`). A version that has been on `main` never changes.
3. To older plugins a new field is off, none or empty. If that would be wrong for it, or if it is a
   number or one of several cases, say in its comment what it is to them: `@older: 1.0`,
   `@older: stone`, or `@older: from plant.picture` for one that was elsewhere before. In the
   comment of a new case that plugins are told, name the one that older plugins see:
   `@older: arrow`. What a number or a choice is when a new plugin leaves it out goes into
   [`defaults.json`](defaults.json), for the SDKs of Java, JavaScript and Python.
4. `FLINT_KEEP_API=1 cargo test this_version_is_kept` writes the new version into
   [`older/`](older), where it stays. Commit that file too.
5. `cargo test plugin::older` makes a plugin of every version since 0.51 that uses all there was
   in it, and fits each one to the server. If your change leaves older plugins behind, it names the
   function and the field.

## Other languages

**Java and Kotlin** have an SDK of their own, with events and names that you may know from other servers, IntelliJ IDEA or
any other editor, and `flint --new-plugin my-plugin java` (or `kotlin`) to begin with: see [its page](java/README.md). It makes
files of less than 1 MB, compiled like Rust's: no interpreter comes along in them.

```java
@Override
public Outcome onJoin(Player player) {
    player.sendMessage("§eWelcome, " + player.name() + "!");
    return Outcome.ALLOW;
}
```

**JavaScript and TypeScript** have one too, with `async` and `await`, types for editors and an
example: see [its page](js/README.md). It makes files of about 3 MB.

```js
export default plugin({
  onJoin(player) {
    server.sendMessage(player, `§eWelcome, ${player.name}!`)
  },
})
```

**Python** has one as well, with all that and most of Python's standard library: see [its page](python/README.md). It makes
files of about 25 MB.

```python
@on.join
def welcome(player):
    server.send_message(player, f"§eWelcome, {player.name}!")
```

Beyond that, a plugin is a WebAssembly component (WASI 0.2) that targets the `plugin` world in
[`wit/flint.wit`](wit/flint.wit). Any language with component tooling can produce one, for
example C and C++ (`wit-bindgen c`), C# (`componentize-dotnet`) or Go (TinyGo). The world
exports `info`, `content`, `enable`, `disable` and the `events` interface, and imports `server`.
Nobody has tried those yet. An event that a plugin answers with `unhandled` is not sent to
it again, so answer `allow` for one that is none of its business this time.

## License

Your plugin can have any license, open or closed, and you may sell it. This folder (the interface,
the SDKs and the examples) is under your choice of the MIT ([`LICENSE-MIT`](LICENSE-MIT)) or Apache 2.0
([`LICENSE-APACHE`](LICENSE-APACHE)) license. The server is under the GNU AGPL, with a written permission that
its license does not reach plugins: see [Licensing](../LICENSING.md).
