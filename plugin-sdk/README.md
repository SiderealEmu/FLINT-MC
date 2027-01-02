# Flint plugins

A Flint plugin is one WebAssembly file (`.wasm`). Drop it into the server's `plugins/`
folder and it runs. Plugins run **only on the server**: Java and Bedrock players connect
with their normal, unmodified game and the plugin works for both. Flint turns everything a
plugin does into each edition's own packets. Messages, titles, commands in the command
list, items and blocks (including [items](guide/items.md#items-of-your-own) and
[blocks](guide/blocks.md#blocks-of-your-own) of the plugin's own), mobs, sounds and particles all work
this way.

The same `.wasm` file runs on Windows, macOS and Linux, on x86 and ARM. Each plugin runs in
its own sandbox, so a broken or hostile plugin cannot crash the server or read its files,
and reaches the network only where the server's owner allows it (see
[Limits](#limits-and-the-sandbox)).

The format is defined in [`wit/flint.wit`](wit/flint.wit) (API version 0.163.0). This folder
also holds the Rust SDK (`flint-plugin`), one for [Java and Kotlin](java/README.md), one for
[JavaScript and TypeScript](js/README.md), one for [Python](python/README.md), one for
[Go](go/README.md), one for [C#](csharp/README.md), and example plugins.

Flint's official plugins are in their own repository,
[FLINT-MC-PLUGINS](https://github.com/SiderealEmu/FLINT-MC-PLUGINS).

## Running plugins

(A plugin can also be a single file of JavaScript, which the server runs as it is, with nothing to
install or build: see [Scripts](js/README.md#scripts). A resource pack for Java's game, a `.zip` file, can lie there too, and
[players of both editions see it](guide/packs.md#resource-packs-for-java). It can hold a
[data pack as well](guide/packs.md#data-packs-and-packs-that-are-both). Flint runs what is made for its own API: plugins for Paper or
Fabric and add-ons for Bedrock are none, and `/plugins` says so if one lies there.)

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
| `/plugins remove <plugin>` | takes its file out of the folder. It is kept, and `/plugins back <plugin>` puts it back |
| `/plugins stopped` | which plugin kept something from happening lately, such as a block that would not break |
| `plugins times`, `plugins times <plugin>` | only on the server's console: how much of each tick the plugins took in the last minute, or one of them, what for, and how long it took to start |
| `plugins times <plugin> 10` | only there too: look at a plugin closely for 10 seconds (60 at most), and see which calls to the server and which of its own functions take the time |
| `/plugins settings`, `/plugins settings <plugin>` | what you can [set about the plugins](#settings), in forms; also `/plugins settings <plugin> <setting> <value>`, on the console too |
| `/plugins room` | how many blocks, items and pictures the plugins add, and [how many more there can be](#room-for-more-blocks) |
| `/plugins updates` | asks which plugins there is a newer version of |
| `/plugins update <plugin>`, `/plugins update all` | gets the newer version and puts it to use |
| `/plugins back <plugin>` | puts the version back that was there before; once more, and the newer one is back |
| `/plugins find <words>` | [looks for plugins](#getting-plugins-and-newer-versions) on GitHub; with an address, says what is there |
| `/plugins get <address> [<plugin>]` | installs a plugin from the network |
| `/plugins words`, `/plugins words <text>` | lists the [words](guide/texts.md#words-that-stand-for-something) texts can hold, such as `{player.health}`, or says what becomes of a text |
| `/plugins forbid <plugin> <what>`, `/plugins allow <plugin> <what>` | what a plugin may not do, such as ban players, and that it may again |

Both editions complete these, and `/perm` below, word by word: the plugins you have, groups and
permissions included. `/give`, `/setblock` and the like complete plugins' items and blocks.

`flint --check-plugins`, with the server's program and in its folder, says whether that Flint
runs the plugins that are there, without starting the server: ask a new version before you
update to it. It also reads the data packs, those among the plugins and those of the world, and
names each file that this version of the game does not take: every Minecraft version
changes something about them. `flint --check-plugins shop.wasm` says the same of a file anywhere, with the plugin's name, version and
what it may do.

### Looking after plugins in the game

`/plugins menu` puts the plugins before you as buttons, those that need a look first, with what is wrong
above them. Behind each plugin is what `/plugins <plugin>` says, and buttons to change its settings, choose
what it may do, get its newest version, put the version from before back, restart it, switch it off or
on, or remove it. When others need a plugin that you switch off or remove, you are told which and asked first. "Find new plugins" looks for
more of them. What takes a moment, such as getting a newer version, says there how it went. Close the form instead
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
  you are told so. Functions, recipes and loot in [data packs](guide/packs.md#data-packs-and-packs-that-are-both) are there at once.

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
release has the plugin's file, or the web address of a plugin's file (`.wasm`, `.js` or `.ts` for a
[script](js/README.md#scripts), or `.zip` for a [pack](guide/packs.md)). Where several plugins live in one place, name the one you want after it:

```
plugins get github:someone/shop
plugins get github:someone/many-plugins shop
plugins get https://example.org/shop.wasm
```

`/plugins find` looks for them. With a few words, or none, it lists the projects on GitHub that say they have
plugins for Flint, those with the most stars first; with an address, the plugins that are there:

```
plugins find shop
plugins find github:someone/many-plugins
```

In the game a click on a line goes on from there, and `/plugins menu` has the same on buttons. Anybody can put a
project there, and nobody has looked at them for you: get plugins from people you trust.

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
- What a plugin is able to ask for is read from its file, by the calls it names. One in JavaScript or Python that
  puts such names together as it runs (`server[name]`, `getattr(server, name)`) asks for everything, and its file
  does not tell. For those, `/plugins <plugin>` says what they have done of it since they started.
- A plugin that decides who may log in (`on_login`) sees the addresses too, until you forbid it. It can
  still turn somebody away then.
- This keeps a plugin to what you got it for. It does not make a plugin harmless that means harm: any
  plugin can change the land and what players carry. Get plugins from people you trust.

### When the game stutters

`plugins times`, typed on the server's console, says whether a plugin is behind it:

```
In the last minute the plugins took 6.41 ms of each tick, 12.8% of what it has
guards 5.92 ms (11.8%), the longest call 31.4 ms: on_move, on_timer
shop 0.48 ms (1.0%), the longest call 2.10 ms: on_timer
Next to nothing: homes, chatter
Besides the game, on other cores: guards 12 jobs in 3204 ms
```

The game has 20 ticks a second, so 50 ms for each. The time of a plugin is that of its own code
and of what it has the server do. `plugins times guards` has a line for each kind of call, and
says how long the plugin took to start. The log tells you without being asked when a plugin takes
15 ms of every tick, or keeps the game waiting for 150 ms at once.

To see what in a plugin is slow, look at it closely for some seconds while the game is busy:
`plugins times guards 10`, on the console again.

```
guards took 5.87 ms of each tick: on_move 91%, on_timer 9%
38% of that was the server at work for it: entities_near 29%, get_block 7%
62% was its own code
  41% guards::path::Finder::step
  12% <str as core::fmt::Display>::fmt
With all that they call:
  88% guards::path::Finder::find
  9% guards::Guards::look_around
The longest call took 21.4 ms, for on_move: entities_near 12%, its own code 88%, guards::path::Finder::step 71%
```

Flint looks a thousand times a second at what the plugin is in the middle of, so the numbers are close
but not exact, and what takes less than 2% is left out. The longest call has a line when it kept the
game waiting for 5 ms or more. The names are those in the plugin's file:
`strip = true` in a `Cargo.toml` takes them out, `strip = "debuginfo"` leaves them in, for a
file that is a little larger. The calls to the server have their names in any case. Work on other
cores (`run_job`, making land) is not looked at.

If a plugin's author says how heavy it is, `/plugins <plugin>` and `/plugins menu` show that as its impact on the
server: a number from 1 (next to nothing) to 10 (very heavy).

### Room for more blocks

Java's game takes no new blocks from a server. Flint shows each plugin block as a state of one of the
game's own blocks that nobody would miss, and there are only so many of those: about 1,300 for
solid blocks, fewer for see-through ones, and few for plants, stairs or doors. A block takes one for
each way it turns and looks. `/plugins room` says how many are taken, kind by kind, and which plugins
add the most.

Past the last one there can be more blocks of every kind. The ones with the most looks are then
drawn for Java players by an entity each, which they cannot tell from a block but for small things
(the cracks while they are dug lie on their outline). It takes more of their computers, though: a few thousand of
them in sight are fine, a mountain range of them is not. `/plugins room` names these blocks. Bedrock
players get real blocks, however many there are. (Only [liquids](guide/blocks.md#liquids-of-your-own) have an end:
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
(`flint-plugin/`), the settings that make `cargo` build WebAssembly, what
[lets GitHub build and publish it](#let-github-build-test-and-publish-it), and `AGENTS.md`, which tells
coding agents how all this goes and where the API is written down. With a newer Flint,
`flint --new-plugin my-plugin` renews the SDK in the folder and touches nothing else. The folder's name is the plugin's
id: lowercase letters, digits, `-` and `_`.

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
strip = "debuginfo"
```

`src/lib.rs`:

```rust
use flint_plugin::prelude::*;

struct MyPlugin;

impl Plugin for MyPlugin {
    fn enable() -> Result<Self, String> {
        Command::new("hello").description("Say hello").usage("/hello [name]").run(|_: &mut MyPlugin, call| {
            let who = call.args.first().map_or(call.sender.name(), String::as_str);
            server::reply(&format!("§eHello, {who}!"));
        })?;
        flint_plugin::info!("ready");
        Ok(MyPlugin)
    }

    fn on_join(&mut self, player: Player) {
        player.send_message(&format!("§aWelcome, {}!", player.name));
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
| The same happens to another plugin | nothing, or [`on_plugin_stop`](guide/data.md#when-another-plugin-stops) if it goes on | |
| A [live update](../docs/live-updates.md) of Flint | `on_quit` of everybody, then `disable` | `enable`, then `on_join` of everybody |

- What a plugin has in its memory goes with it. What is to stay belongs in a file, a
  [database](guide/data.md#a-database) or on the [player, mob or block](guide/blocks.md#blocks-of-your-own) it is about. Whoever saves
  something for a player when they leave does it in `on_quit` and, for everybody who is still
  online, in `disable`.
- What it has put on players' screens goes too: sidebars, boss bars, open menus and the like. Put it
  back in `on_join`, and for a reload in `enable`: `for player in server::online_players()`. So does
  what it did to players, such as [hiding them](guide/players.md#looking-after-players), unless another plugin did the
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
| `Alex glides` | from a jump, if they stand, with what they wear for it |
| `Alex selects minecraft:stick` | takes it into the hand, from the hotbar; also `slot 3` |
| `Alex uses` | what is in the hand; `Alex releases` lets go of it (a bow) |
| `Alex uses 2 -60 0 on the west` | a side of a block (its `top`, if none is named), with whatever is in the hand |
| `Alex uses @e[type=pig]` | the nearest one, or a player by name |
| `Alex hits @e[type=pig]`, `Alex hits 2 -60 0` | |
| `Alex breaks 2 -60 0` | for as long as that takes |
| `Alex drops`, `Alex drops all` | what is in the hand |
| `Alex writes "[Buy]" "16 bread"` | on the sign that they placed or used just now, up to four lines. `check block 2 -60 0 oak_sign{front_text:{messages:["§1[Buy]","16 bread","",""]}}` tells what it says then |
| `Alex respawns` | |

**Forms and menus**

| Line | |
|---|---|
| `Alex presses "Miner"` | a button of a form |
| `Alex fills "Nickname" with "Lex"` | a field: a text, `on` or `off`, one of the choices, or a number |
| `Alex sends` | a form with fields |
| `Alex clicks "Free bread"` | an item of the open menu by the name it shows, `Alex clicks minecraft:bread` by what it is, `Alex clicks slot 11` by its place |
| | after it: `with shift`, `with the right button`, and `in the inventory` for what the player has |
| `Alex buys "Bread"` | what a merchant sells, once: the price is taken from the inventory. Also `Alex buys minecraft:bread 3 times` |
| `Alex closes` | the form or the menu |

**What is to be so**

| Line | |
|---|---|
| `Alex sees "You have * coins"` | `*` stands for anything. Behind it, where: `in chat`, `in the action bar`, `sidebar`, `boss bar`, `form`, `menu` (of a villager too: `20 Wheat for 1 Emerald`), `book`, `player list`, `death screen`, `goodbye` (why they were sent away), `world` ([words drawn there](guide/screens.md#drawing-into-the-world)), `as a title`, `subtitle`, `toast`, `on the button` ([what phones show](guide/players.md#clicks-on-a-phone) for whom a Bedrock player looks at) |
| `Alex does not see "coins"` | |
| `Alex hears minecraft:block.bell.use` | and `does not hear` |
| `Alex sees minecraft:flame particles` | and `does not see`; [your own](guide/sounds.md#particles-of-your-own) go by their id too |
| `Alex sees the drawing "claim"` | and `does not see`: what is [drawn into the world](guide/screens.md#drawing-into-the-world) for them |
| `Alex has 3 minecraft:emerald` | that many; `Alex has minecraft:emerald` some, `Alex has no minecraft:emerald` |
| `Alex holds gems:wand` | or `nothing` |
| `Alex is at 5 -60 5` | also `online`, `offline`, `alive`, `dead`, `standing`, `sitting` (on whatever), `lying`, `crawling` |
| `check block 2 -60 0 minecraft:chest` | any condition of `/execute if`; `check not entity @e[type=cow]` |
| `console sees "Hello"` | in the answers to its commands, and in the log |

**Everything else**: `console runs /give Alex minecraft:apple`, `wait 3 seconds` (or `5 ticks`, `2 minutes`),
`the server restarts` (everybody is gone after it, and what was saved is there), `the server is
updated` (a new version of Flint takes over while everybody stays), and `#` before a remark. The clock on the wall,
for [what is to happen at a time of the day](guide/events.md#times-of-the-day): `it is 19:59`, `it is fri 19:59`,
`it is 2026-12-31 23:59`, `it is 3 days later`. It goes on from there with the game.

What to know:

- A line that looks waits for it, up to five seconds of the game, and longer while a job or an answer
  from the web is still to come. `does not see` looks for one second. What players see counts from the
  last line in which something was done.
- The world is flat, and the grass is at `y = -61`. Players join in the middle, at `0 -60 0`; what is
  32 blocks around it is there before anybody joins. It is noon, the weather is fine, and no animals or
  monsters come by themselves.
- Who joins `speaking de_de` sees the words of plugins and packs in German. The game's own (`Diamond`) stay
  English in tests, whatever is spoken.
- Time does not take its time: a test goes as fast as it can, and a minute of the game takes a
  fraction of a second. Only while the plugin waits for the web, a job or a line does it go at the
  game's own speed.
- An error in the log fails a test, and so does a command of the console that fails, unless
  `console sees "..."` names it. So a plugin that crashes on the way is noticed. What plugins only
  warned of (`warn!`) is told when a test fails, as it may be why.
- Other plugins that yours needs, settings (`flint.toml`, `plugins/<id>/config.toml`), data packs
  and whatever else the server should have go into `tests/server`: every server begins as a copy of
  that folder. The tests run side by side, so a port that a plugin opens is free for only one of
  them.
- The players are not whole games. They are told what a game is told and answer as one of their
  edition would, but nothing is drawn: look at models, pictures and sounds in the game. To have others look
  too, on devices that you don't have, make them [a tour](guide/examples.md#a-tour-of-your-own-plugin).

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
[asking another plugin](guide/data.md#asking-another-plugin) and the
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

### Let GitHub build, test and publish it

What `flint --new-plugin` makes, in any language, has a file for GitHub, `.github/workflows/plugin.yml`. Put the
folder on GitHub as a project of its own, and there is nothing to set up:

- After every push, and for every pull request, GitHub builds the plugin and plays its tests with the newest Flint,
  for Java and for Bedrock. The built file is on the page of that run, under Artifacts.
- To publish a version, raise it in the plugin, push, and push a tag of the same number:

  ```sh
  git tag v1.4.0
  git push origin v1.4.0
  ```

  If the tests pass and the plugin says that it is 1.4.0, too, it is under Releases a few minutes later, and
  `/plugins get` and `/plugins update` find it. A tag such as `v1.4.0-beta.1` makes a pre-release, which they leave
  out.

A script (one `.js` or `.ts` file) needs no build and has no such file. A plugin whose folder was made before
there was one gets it from a new folder in the same language: only the plugin's id in it has to be changed.

### Let others find your plugin

`/plugins find` lists the projects on GitHub that have the topic `flint-mc-plugin`. Give it to yours (the wheel beside
"About" on the project's page), and describe there in a line what your plugin is for: people look for words of that
line and of the project's name. What they can get is what your releases have, as above: a release that is no draft
or pre-release, with the plugin's `.wasm` file.

### How heavy your plugin is

Say it with a number from 1 to 10, once, anywhere in the plugin, and owners see it with everything else about
the plugin:

```rust
flint_plugin::impact!(4);
```

So that plugins can be compared, each number is for twice as much as the one before. Measure yours with
`plugins times <plugin>` on the server's console while many players do what it is made for:

| | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ms of each tick, less than | 0.05 | 0.1 | 0.2 | 0.4 | 0.8 | 1.6 | 3.2 | 6.4 | 12.8 | |

Work on other cores counts a tenth, since the game does not wait for it. The number does not go by the API's version.

A plugin in another language says it where the rest about its project is: `"flint": { "impact": 4 }` in the
`package.json` of one in JavaScript, `impact = 4` under `[tool.flint]` in the `pyproject.toml` of one in Python, and
`impact = 4` in `flint { }` in the `build.gradle.kts` of one in Java or Kotlin. (In the WebAssembly file it is a custom
section named `flint:impact` with the number as text.)

## What a plugin can do

The guide goes on in chapters, one for each row of this table; they are in the folder [`guide`](guide).
Everything in them works the same for Java and Bedrock players. Names are vanilla Java
names (`minecraft:oak_stairs[facing=east]`, `minecraft:zombie`,
`minecraft:entity.enderman.teleport`), and Flint translates them for Bedrock.

| About | Read |
| --- | --- |
| [Hear of things and act](guide/events.md) | [Events](guide/events.md#events), [Only the changes you need](guide/events.md#only-the-changes-you-need), [Calls](guide/events.md#calls), [When a call fails](guide/events.md#when-a-call-fails), [Later, and waiting for an answer](guide/events.md#later-and-waiting-for-an-answer), [Times of the day](guide/events.md#times-of-the-day), [Many blocks at once](guide/events.md#many-blocks-at-once), [Whole chunks](guide/events.md#whole-chunks), [Breaking blocks for a player](guide/events.md#breaking-blocks-for-a-player), [Work on other cores](guide/events.md#work-on-other-cores), [Players far apart, on several cores](guide/events.md#players-far-apart-on-several-cores) |
| [Commands and texts](guide/texts.md) | [Commands with parts](guide/texts.md#commands-with-parts), [Colours](guide/texts.md#colours), [Words to click on](guide/texts.md#words-to-click-on), [Words that stand for something](guide/texts.md#words-that-stand-for-something), [Icons in text](guide/texts.md#icons-in-text), [Several languages](guide/texts.md#several-languages) |
| [What players see](guide/screens.md) | [Menus and the screen](guide/screens.md#menus-and-the-screen), [The server's menu](guide/screens.md#the-servers-menu), [What only one player sees](guide/screens.md#what-only-one-player-sees), [Marks on the locator bar](guide/screens.md#marks-on-the-locator-bar), [Scenes: the camera and the dark](guide/screens.md#scenes-the-camera-and-the-dark), [Pictures and maps](guide/screens.md#pictures-and-maps), [Fog for one Bedrock player](guide/screens.md#fog-for-one-bedrock-player), [Fog and sky for one Java player](guide/screens.md#fog-and-sky-for-one-java-player), [The server list](guide/screens.md#the-server-list) |
| [Players](guide/players.md) | [Looking after players](guide/players.md#looking-after-players), [What the anti-cheat finds](guide/players.md#what-the-anti-cheat-finds), [Scores and teams](guide/players.md#scores-and-teams), [Records, borders and finding places](guide/players.md#records-borders-and-finding-places), [All that they carry](guide/players.md#all-that-they-carry), [Fights](guide/players.md#fights), [Protecting land](guide/players.md#protecting-land), [Disguises](guide/players.md#disguises), [Models on their bodies](guide/players.md#models-on-their-bodies), [Skins for players](guide/players.md#skins-for-players), [Animations for players](guide/players.md#animations-for-players), [Sitting, lying down, crawling](guide/players.md#sitting-lying-down-crawling), [Players see their own body](guide/players.md#players-see-their-own-body), [Clicks on a phone](guide/players.md#clicks-on-a-phone) |
| [Items](guide/items.md) | [Items of your own](guide/items.md#items-of-your-own), [The game's own pictures](guide/items.md#the-games-own-pictures), [Food, tools, armour and shields](guide/items.md#food-tools-armour-and-shields), [Items held in use](guide/items.md#items-held-in-use), [Larger in the hand](guide/items.md#larger-in-the-hand), [What an item is good for, and what its tooltip says](guide/items.md#what-an-item-is-good-for-and-what-its-tooltip-says), [What else an item has](guide/items.md#what-else-an-item-has), [Enchanting and repairing](guide/items.md#enchanting-and-repairing), [Enchantments of your own](guide/items.md#enchantments-of-your-own), [Recipes](guide/items.md#recipes), [Where things come from](guide/items.md#where-things-come-from) |
| [Blocks](guide/blocks.md) | [Blocks of your own](guide/blocks.md#blocks-of-your-own), [Pictures that move](guide/blocks.md#pictures-that-move), [Redstone](guide/blocks.md#redstone), [Blocks light goes through](guide/blocks.md#blocks-light-goes-through), [Models and shapes](guide/blocks.md#models-and-shapes), [Stairs and slabs](guide/blocks.md#stairs-and-slabs), [Doors, trapdoors and fence gates](guide/blocks.md#doors-trapdoors-and-fence-gates), [Fences, walls and panes](guide/blocks.md#fences-walls-and-panes), [What lies flat: rugs, pressure plates and rails](guide/blocks.md#what-lies-flat-rugs-pressure-plates-and-rails), [What hangs, and what one climbs: ladders, chains, lanterns and boards](guide/blocks.md#what-hangs-and-what-one-climbs-ladders-chains-lanterns-and-boards), [Buttons, levers and torches](guide/blocks.md#buttons-levers-and-torches), [What a block sounds like](guide/blocks.md#what-a-block-sounds-like), [Blocks that stand in water](guide/blocks.md#blocks-that-stand-in-water), [Blocks that hold items](guide/blocks.md#blocks-that-hold-items), [Blocks that keep data](guide/blocks.md#blocks-that-keep-data), [Blocks with properties of their own](guide/blocks.md#blocks-with-properties-of-their-own), [The optional companion mod](guide/blocks.md#the-optional-companion-mod), [Furniture: blocks larger than a block, and seats](guide/blocks.md#furniture-blocks-larger-than-a-block-and-seats), [Plants and crops](guide/blocks.md#plants-and-crops), [Trees](guide/blocks.md#trees), [Liquids of your own](guide/blocks.md#liquids-of-your-own) |
| [Machines and structures](guide/machines.md) | [Models that turn and spin](guide/machines.md#models-that-turn-and-spin), [Machines](guide/machines.md#machines), [Structures that move](guide/machines.md#structures-that-move) |
| [Mobs and people](guide/mobs.md) | [Mobs of your own](guide/mobs.md#mobs-of-your-own), [Guards and companions](guide/mobs.md#guards-and-companions), [Pets, young ones and leads](guide/mobs.md#pets-young-ones-and-leads), [People who are no players](guide/mobs.md#people-who-are-no-players), [Raids](guide/mobs.md#raids) |
| [The land](guide/land.md) | [Worlds of your own](guide/land.md#worlds-of-your-own), [with rules of their own](guide/land.md#a-world-with-rules-of-its-own), [Land as it was the first time](guide/land.md#land-as-it-was-the-first-time), [Ores and plants in the land](guide/land.md#ores-and-plants-in-the-land), [Weather in one place](guide/land.md#weather-in-one-place), [Templates, trees and structures](guide/land.md#templates-trees-and-structures), [Buildings from other programs](guide/land.md#buildings-from-other-programs), [World generation and other data pack files](guide/land.md#world-generation-and-other-data-pack-files), [The Nether without a loading screen](guide/land.md#the-nether-without-a-loading-screen), [Biomes that look different for a time](guide/land.md#biomes-that-look-different-for-a-time) |
| [Changing the game itself](guide/game.md) | [Loot](guide/game.md#loot), [What is left behind](guide/game.md#what-is-left-behind), [The game's own screens](guide/game.md#the-games-own-screens), [How many mobs there are, and the dragon](guide/game.md#how-many-mobs-there-are-and-the-dragon), [What the game does by itself](guide/game.md#what-the-game-does-by-itself) |
| [Sound and looks](guide/sounds.md) | [Sounds of your own](guide/sounds.md#sounds-of-your-own), [Changing what players hear](guide/sounds.md#changing-what-players-hear), [Music discs, goat horns and paintings](guide/sounds.md#music-discs-goat-horns-and-paintings), [Particles of your own](guide/sounds.md#particles-of-your-own), [Blocks that smoke, spark and hum](guide/sounds.md#blocks-that-smoke-spark-and-hum), [Files of your own in the resource packs](guide/sounds.md#files-of-your-own-in-the-resource-packs), [Mods in players' games](guide/sounds.md#mods-in-players-games) |
| [The server and its owner](guide/server.md) | [Settings for the server's owner](guide/server.md#settings-for-the-servers-owner), [Permissions](guide/server.md#permissions), [Running the server](guide/server.md#running-the-server) |
| [Data, other plugins and the network](guide/data.md) | [A database](guide/data.md#a-database), [Asking another plugin](guide/data.md#asking-another-plugin), [Web requests](guide/data.md#web-requests), [A web site](guide/data.md#a-web-site), [Web sockets](guide/data.md#web-sockets), [TCP lines](guide/data.md#tcp-lines) |
| [Ready to read and to copy](guide/examples.md) | [Examples](guide/examples.md), and what each of them shows; [a tour of your own plugin](guide/examples.md#a-tour-of-your-own-plugin) for people with real devices |
| [Data packs and resource packs](guide/packs.md) | [Resource packs for Java](guide/packs.md#resource-packs-for-java), [data packs, and packs that are both](guide/packs.md#data-packs-and-packs-that-are-both), [dialogs](guide/packs.md#dialogs-of-data-packs), [menus in the chat](guide/packs.md#menus-in-the-chat) and [advancements](guide/packs.md#advancements-of-data-packs) for Bedrock players, [items with a look of their own](guide/packs.md#items-with-a-look-of-their-own), [signs in texts](guide/packs.md#signs-in-texts) |
| [Coming from Paper](guide/paper.md) | for who knows Bukkit's plugins: [What is different](guide/paper.md#what-is-different), [Where the well-known plugins' work is](guide/paper.md#where-the-well-known-plugins-work-is), [Events by their names there](guide/paper.md#events-by-their-names-there), [Calls by their names there](guide/paper.md#calls-by-their-names-there) |

## Not in the API yet

Other pictures of a held item for Bedrock players, pictures in the lower half of the screen,
brewing in a bottle of a plugin's own, furniture over several blocks in buildings that are pasted
mirrored (turned ones have it) and UDP.

## Limits and the sandbox

Server owners set these in `flint.toml`:

```toml
[plugins]
enabled = true
folder = "plugins"     # *.wasm files, and each plugin's data folder plugins/<id>/
max_memory_mb = 64     # memory cap per plugin
timeout_ms = 1000      # longest a single event may run (`enable`: five times as long)
restarts = 3           # how often in ten minutes a plugin that stopped by itself starts again (0: never)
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
  It starts again by itself after 5 seconds, with those that need it, then after 30 and
  after 60. If it stops more often than `restarts` allows, it stays off until
  `/plugins reload <plugin>`. One that stops in `enable` is not tried again.
  What the server does for it in between (a command, a structure to build, another plugin's
  answer) is not held against it, up to 20 times `timeout_ms`, nor is what it waits for a slow
  disk or a machine that has others to serve first.
- Plugins cannot set each other off without an end, nor themselves. When commands of plugins
  run commands of plugins, such a chain may be 32 long: one more is not run, `run_command` says why, and
  the log names the command and its plugin. Of events that come of what plugins do when they hear of
  others (a mob dies, and the plugin kills the next one), the game takes 64 in a row, then has a tick
  of its own before it goes on.
- Plugins see only their own data folder and their own database. They have no network
  access beyond the web requests and the web site the owner allows them, no environment variables and no
  other files.
- Plugins run on the game thread between ticks and must not wait. `std::thread::sleep`
  returns at once. Use [tasks](guide/events.md#later-and-waiting-for-an-answer) to do something later, and a
  [job](guide/events.md#work-on-other-cores) for what takes long.
- A few calls need the whole world in one piece, and so stop all cores for a moment. See [Players far
  apart, on several cores](guide/events.md#players-far-apart-on-several-cores) before you use one again and again.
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

1. Only add: functions, events, types, fields and cases, each where it belongs, and new parameters
   as options. Take nothing away, and give nothing another type but where the translator can make
   the old one of it (`src/plugin/older.rs` says when). What gets another name says in its comment
   what it was: `@was: get-block`. The SDKs keep that name too.
2. Give the package the next number (in `wit/flint.wit`, `Cargo.toml` here, and `API_VERSION` in
   `src/plugin/runtime.rs`). A version that has been on `main` never changes.
3. To older plugins a new field is off, none or empty. If that would be wrong for it, or if it is a
   number or one of several cases, say in its comment what it is to them: `@older: 1.0`,
   `@older: stone`, or `@older: from plant.picture` for one that was elsewhere before. In the
   comment of a new case that plugins are told, name the one that older plugins see:
   `@older: arrow`. What a number or a choice is when a new plugin leaves it out goes into
   [`defaults.json`](defaults.json), for the SDKs of the other languages, and so does what the last
   values of a call are most of the time (`calls`). What is counted in ticks is named there under
   `times`: JavaScript and Python then take `'10s'` for it. If plugins name a block or an item
   with something they bring, let `src/plugin/short_names.rs` see it, so that `ruby` is theirs.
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
public void onJoin(Player player) {
    player.sendMessage("§eWelcome, " + player.name() + "!");
}
```

**JavaScript and TypeScript** have one too, with `async` and `await`, types for editors and an
example: `flint --new-plugin my-plugin js` (or `ts`), and see [its page](js/README.md). It makes files of about 3 MB.

```js
export default plugin({
  onJoin(player) {
    player.sendMessage(`§eWelcome, ${player.name}!`)
  },
})
```

**Python** has one as well, with all that and most of Python's standard library: `flint --new-plugin my-plugin python`, and
see [its page](python/README.md). It makes files of about 25 MB.

```python
@on.join
def welcome(player):
    player.send_message(f"§eWelcome, {player.name}!")
```

**Go** has one, too, for the ordinary Go compiler and with most of Go's library: `flint --new-plugin my-plugin go`, and see
[its page](go/README.md). It makes files of about 5 MB.

```go
func init() {
	flint.OnJoin(func(player flint.Player) {
		player.SendMessage("§eWelcome, " + player.Name + "!")
	})
}
```

**C#** has one, too, for the ordinary .NET SDK: `flint --new-plugin my-plugin csharp`, and see [its page](csharp/README.md). .NET's
runtime is inside its files, which makes them about 3 MB.

```csharp
public override void Enable()
{
    Events.Join += player => player.SendMessage($"§eWelcome, {player.Name}!");
}
```

Beyond that, a plugin is a WebAssembly component (WASI 0.2) that targets the `plugin` world in
[`wit/flint.wit`](wit/flint.wit). Any language with component tooling can produce one, for
example C and C++ (`wit-bindgen c`), which nobody has tried yet. The world
exports `info`, `content`, `enable`, `disable` and the `events` interface, and imports `server`. An event that a plugin answers with `unhandled` is not sent to
it again, so answer `allow` for one that is none of its business this time.

A compiler that knows nothing of components will do as well: Flint takes a plain WebAssembly module, too, with functions named as
the component model's canonical ABI has them, and with WASI's first version (`wasi_snapshot_preview1`) if it needs that. Add the
text of `flint.wit` to it as a custom section called `flint-wit`, so that Flint knows what it was built for.

## License

Your plugin can have any license, open or closed, and you may sell it. This folder (the interface,
the SDKs and the examples) is under your choice of the MIT ([`LICENSE-MIT`](LICENSE-MIT)) or Apache 2.0
([`LICENSE-APACHE`](LICENSE-APACHE)) license. The server is under the GNU AGPL, with a written permission that
its license does not reach plugins: see [Licensing](../docs/LICENSING.md).
