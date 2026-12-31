# Flint plugins in Go

A plugin written in Go is a `.wasm` file like any other: it runs on every system Flint runs on, for Java Edition and
Bedrock Edition players, and nobody installs anything but that file. Go itself makes it (the ordinary compiler, not TinyGo),
so all of the language is there, and nearly all of its library.

Everything in the [plugin guide](../README.md) goes for these plugins too: what there is to know about items, blocks,
events, menus and so on is written there once, with examples in Rust. This page says how the same things look in Go.

## A first plugin

You need [Go](https://go.dev/dl/) 1.24 or newer, and nothing else.

```sh
flint --new-plugin my-plugin go
cd my-plugin
go tool flint-plugin build
```

That makes `my-plugin.wasm`. Put it into the server's `plugins/` folder and type `/plugins reload changed`. With `--watch` it is
built again after every change, and `--out ../server/plugins/my-plugin.wasm` says where the file goes.
`flint --test-plugin` in the plugin's folder plays its tests, without a game: files in `tests` that say in plain words what
players do and see ([Testing a plugin](../README.md#testing-a-plugin)). What needs no server can have ordinary tests for
`go test`.

The folder has a copy of this SDK in `flint-plugin`. `flint --new-plugin my-plugin` with a newer Flint renews it, for what
newer versions of the API have. Plugins go on running on newer servers without that. The first build writes the API's Go code
into it: until then your editor does not know what is there (`go tool flint-plugin generate` does only that).

This is what a plugin can look like:

```go
package main

import (
	_ "embed"
	"fmt"

	"github.com/SiderealEmu/FLINT-MC/plugin-sdk/go/flint"
)

//flint:impact 1

//go:embed ruby.png
var ruby []byte

func init() {
	flint.Register(flint.Plugin{
		Info:    flint.NewPluginInfo("rubies", "Rubies", "0.1.0"),
		Content: content,
		Enable:  enable,
	})
	flint.OnJoin(func(player flint.Player) {
		visits := flint.Storage.Number(player.UUID, 0) + 1
		flint.Storage.SetNumber(player.UUID, visits)
		player.SendMessage(fmt.Sprintf("§eWelcome, %s! Visit number %d.", player.Name, visits))
	})
	flint.OnBlockBreak(func(player flint.Player, pos flint.BlockPos, block string) flint.Outcome {
		if block == "minecraft:gold_block" {
			return flint.Cancel
		}
		return flint.Allow
	})
}

func main() {}

func content() flint.Content {
	item := flint.NewCustomItem("ruby", "Ruby", ruby, func(item *flint.CustomItem) {
		item.Traits = &flint.ItemTraits{Rarity: flint.RarityRare}
	})
	return flint.NewContent(func(all *flint.Content) { all.Items = []flint.CustomItem{item} })
}

func enable() error {
	flint.AddCommand(flint.Command{
		Name:        "ruby",
		Description: "A ruby for whoever dares",
		Run: func(call *flint.Call) error {
			player, err := call.Me()
			if err != nil {
				return err
			}
			if flint.Choose(player, "Do you dare?", "", "Yes", "No") != 0 {
				return nil
			}
			return player.GiveItem(flint.Item("rubies:ruby", 1))
		},
	})
	return nil
}
```

Which number to take for `flint:impact` stands in [How heavy your plugin is](../README.md#how-heavy-your-plugin-is). What else there
is to say about the plugin, such as `Needs`, `Clashes` and `Offers`
([Plugins that go together](../README.md#plugins-that-go-together)) or where
[newer versions](../README.md#newer-versions-of-your-plugin) are, goes into its `PluginInfo`.

`init` says who the plugin is and what it hears of. `Enable` is for what is to happen when the server starts (or the plugin is
loaded again): commands, tables of the database, timers. If it gives back an error, the plugin does not run. `main` stays
empty: nobody calls it.

A whole plugin: [`examples/course`](examples/course/main.go), races against the clock with best times, settings, a command with
parts and a word for other plugins' texts.

## How things are named and written

Names are those of [`flint.wit`](../wit/flint.wit) and of the guide, the way Go writes them. Everything has its description where
your editor shows it.

| In the guide | In Go |
| --- | --- |
| `server::send_message(&player, ..)` | `player.SendMessage(...)`, or `flint.SendMessage(player, ...)`. What is about a player or an entity is a method there too. |
| `CustomItem::new("ruby", "Ruby", png).max_stack(16)` | `flint.NewCustomItem("ruby", "Ruby", png, func(item *flint.CustomItem) { item.MaxStack = 16 })`. `New...` takes what has to be said, and functions that change the rest. |
| `player.name`, `item.count` | `player.Name`, `item.Count` |
| `Direction::North`, `Rarity::Epic` | `flint.DirectionNorth`, `flint.RarityEpic` |
| `ItemBehaviour::Food(FoodSpec::new(2, 0.4))` | the `flint.NewFoodSpec(2, 0.4)` itself: what only one kind of something can hold says which kind it is |
| `ChatOutcome::Rewrite(text)` | `flint.ChatOutcomeRewrite(text)` |
| `match event { TcpEvent::Data(bytes) => .. }` | `switch event := event.(type) { case flint.TCPEventData: ... }` |
| `Option<String>`: `None`, `Some(name)` | `nil`, `flint.Some(name)`: a pointer. Lists, and what is one of several kinds, are `nil` by themselves. |
| `Vec<u8>`, `include_bytes!("ruby.png")` | `[]byte`, `//go:embed ruby.png` |
| `Result<T, Error>` | the `T` and an `error` |
| `&[player]` for who hears a sound | as many as you like at the end: `flint.PlaySound(sound, at, 1, 1, player, other)`, or `flint.Beings(players)...` of a list. Nobody named is everybody. |

- Where a player or an entity is asked for, a `Player`, an `Entity` and an `ID` all do.
- Make values with `New...` where there is one. A plain `flint.CustomItem{...}` has 0 and `""` for all that is not said, which is
  seldom what the guide says is there by itself.
- A `Player` says how they were when it was made, so it cannot be compared with `==` or be the key of a map (Go says so when it is
  built). Keep `player.UUID` or `player.ID`, and ask `flint.GetPlayer(id)` how they are now (`nil` if they left).
- `flint.At(8, 64, -3)` is a place in the overworld; places have `Offset`, `Next`, `Center`, `Block` and `Distance`.

## Events

`flint.OnJoin(func...)`, `flint.OnBlockBreak(func...)`, `flint.OnChat(func...)`: there is one for each of
[the events](../guide/events.md#events). Most only tell of what has happened, and such a function returns nothing. Where the
plugin has a say, what the function returns decides:

- `flint.Allow`: it happens, as if the plugin were not there;
- `flint.Cancel`: it does not;
- for those that take more, that or what they take: `flint.ChatOutcomeRewrite(strings.ToUpper(message))`,
  `flint.LoginOutcomeDeny("Closed today")`.

Several functions can hear of the same event: each is asked until one does not allow it. A plugin is not even asked about events
that no function hears of, so they cost nothing.

If a function panics, the log says so with the places in your code it came through, and the event goes on.

## When something does not work

What can fail returns an `error`, also where there is nothing else to return: `err := player.Teleport(home)`. You may leave it
unread, as with a message to a player who has just left. Its text says what is wrong, and its kind what kind of thing it is:

```go
if err := flint.SetBlock(pos, "stone"); errors.Is(err, flint.ErrorKindNotLoaded) {
	player.SendMessage("Nobody is near enough to that place.")
} else if err != nil {
	return err
}
```

The kinds are `flint.ErrorKindGone` (the player or the entity is not there any more), `flint.ErrorKindNotLoaded` (the land is not),
`flint.ErrorKindNotAllowed` (the server's owner does not let the plugin do it) and `flint.ErrorKindOther`. `flint.Refused("Not now")`
is an error of your own.

## Commands

`Forms` are the ways to write a command, part by part. The game reads each part as what it is said to be, both editions show
and complete it, and a line that does not fit never gets to the plugin:

```go
flint.AddCommand(flint.Command{
	Name:        "reward",
	Description: "Gives somebody diamonds",
	OpLevel:     2,
	Forms: [][]flint.CommandPart{
		{flint.PartPlayer("who"), flint.PartWhole("count", 1, 64)},
		{flint.PartWord("everyone")},
	},
	Run: func(call *flint.Call) error {
		if call.Has("everyone") {
			for _, player := range flint.OnlinePlayers() {
				player.GiveItem(flint.Item("minecraft:diamond", 1))
			}
			return nil
		}
		return call.Player("who").GiveItem(flint.Item("minecraft:diamond", uint8(call.Whole("count"))))
	},
})
```

| Part | Typed | Read with |
| --- | --- | --- |
| `PartWord("set")` | the word itself | `call.Has("set")` |
| `PartChoice("mode", "on", "off")` | one of these words | `call.Text("mode")` |
| `PartWhole("count", 1, 64)`, `PartNumber(...)`, `PartYesNo("loud")` | a number, `true` or `false` | `call.Whole`, `call.Number`, `call.YesNo` |
| `PartTime("time")` | `90s`, `2d` or ticks | `call.Whole`: the ticks |
| `PartPlayer("who")`, `PartPlayers("who")` | somebody who is here; `@a[distance=..5]` | `call.Player("who")`, `call.Players("who")` |
| `PartEntity("what")`, `PartEntities("what")` | `@n[type=cow]` | `call.Entity`, `call.Entities` |
| `PartPosition("at")`, `PartBlockPosition("at")` | `10 64 -3.5`, `~ ~1 ~` | `call.Position`, `call.BlockPosition` |
| `PartItem("item")`, `PartBlock("block")`, `PartDimension("world")` | `gems:ruby`, `oak_stairs[facing=east]`, `the_nether` | `call.Item`, `call.Text`, `call.Dimension` |
| `PartName("home", "homes")` | a word, completed from the list that `flint.SetCommandNames("homes", ...)` keeps | `call.Text` |
| `PartText("title")`, `PartRest("message")` | a word or `"several words"`; the rest of the line | `call.Text` |

A command without forms gets its words as they are, in `call.Args` and `call.Arg(0, otherwise)`, and `Complete` can say which words
could come next (Java Edition only). `call.Reply` answers whoever ran it. An error that `Run` gives back is told to them in red,
and the command has failed. `call.Me()` is the player, or an error for the console and command blocks.

## Things that take a while

The game stands still while a plugin does something. What waits for something else goes into a task, which `flint.Go` begins; what
a command runs is in one already:

```go
flint.Go(func() {
	for i := 3; i > 0; i-- {
		player.SendTitle(fmt.Sprint(i), "", 0, 20, 0)
		flint.Sleep(20)
	}
	player.SendTitle("§aGo!", "", 0, 20, 10)
})
```

| In a task | |
| --- | --- |
| `flint.Sleep(20)` | waits a second (20 ticks) |
| `flint.AskForm(player, form)`, `flint.Choose(player, title, text, "Yes", "No")` | shows a [form](../guide/screens.md#menus-and-the-screen) and waits for what they say: which button, yes or no, or what each field holds |
| `for click := range shop.Clicks()` | the clicks in an [item menu](../guide/screens.md#menus-and-the-screen), which `shop, err := flint.OpenMenu(player, menu)` shows, until it is closed; `shop.Click()` is the next one |
| `flint.Fetch(flint.NewHTTPRequest(url))` | a [web request](../guide/data.md#web-requests) to the hosts the owner allows |
| `flint.RunJob("count", input)` | long work [on another core](../guide/events.md#work-on-other-cores), which `flint.OnJob("count", func(input []byte) ([]byte, error) {...})` in an `init` says how to do |
| `flint.FindNearest(near, flint.PlaceKindBiome, "minecraft:desert")` | the nearest [biome, structure or point of interest](../guide/players.md#records-borders-and-finding-places) |

- After a wait the world has moved on, and a player may have left.
- Only one task runs at a time, and it is not interrupted until it waits: no mutexes are needed.
- Do not wait in Go's own ways (`time.Sleep`, a channel nobody has filled yet): the game would wait too. `go func() {...}()` works,
  but such a function goes on only while the server calls the plugin. For long work use `RunJob`.

`flint.After(20, func() {...})` does something later and `flint.Every(20, func() {...})` again and again, until `Stop()` is called on
what they return. [Web sockets](../guide/data.md#web-sockets) and [TCP lines](../guide/data.md#tcp-lines) are there as in the guide:
`flint.TCPConnect(...)`, then `flint.OnTCP` hears of each line.

## Settings for the server's owner

A setting is a variable of the plugin. Flint writes `plugins/<id>/config.toml` with all of them, checks what is put there, and shows
operators forms for it in the game ([the guide](../guide/server.md#settings-for-the-servers-owner) has the rest):

```go
var (
	welcome = flint.SettingToggle("welcome", true, "Greet players who join.")
	most    = flint.SettingWhole("homes.most", 3, 1, 20, "How many homes a player may have.")
	wait    = flint.SettingTime("homes.wait", "3s", "How long to stand still before going home.")
)

if welcome.Get() {
	player.SendMessage(fmt.Sprintf("You may have %d homes.", most.Get()))
}
```

There are `SettingToggle`, `SettingWhole`, `SettingNumber`, `SettingText`, `SettingSecret` (a password or a token, which nobody is
shown), `SettingChoice`, `SettingTime` (in ticks), `SettingTexts` (a list), `SettingNumbers` and `SettingWords` (names with a
number or a text each). `welcome.Set(false)` changes one, in the owner's file, too, and `flint.OnSettingsChange` hears of what
the owner changed.

## Keeping things

`flint.Storage` keeps small things under names, also when the server stops: `flint.Storage.Set("motto", "Be kind")`, then
`flint.Storage.Get("motto")`. For more, there is the [database](../guide/data.md#a-database):

```go
flint.DB.Batch("CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, x REAL, PRIMARY KEY (owner, name))")
flint.DB.Execute("INSERT OR REPLACE INTO homes VALUES (?, ?, ?)", player.UUID, "home", at.X)

rows, err := flint.DB.Query("SELECT name, x FROM homes WHERE owner = ?", player.UUID)
for _, row := range rows {
	var name string
	var x float64
	if err := row.Scan(&name, &x); err != nil {
		return err
	}
}
```

The plugin's folder on the server is `/` to it: `os.ReadFile("/words.txt")` reads the file there. No other files are to be seen.

An owner writes `Hello {player}, you have {bank.balance|no} coins` in your plugin's settings, and `flint.Fill(text, &player)`
fills it in, with the game's words and those of other plugins
([the guide](../guide/texts.md#words-that-stand-for-something) has the rules). `flint.AddWord` makes a word of your own.

## Land, many blocks at once, buildings

A world whose land your plugin makes needs `OnMakeChunk`, said in an `init`, and an `OwnLand` as its ground:

```go
func init() {
	flint.OnMakeChunk(func(chunk *flint.LandChunk) error {
		hills := flint.NewNoise(chunk.Seed, 4)
		for x, z := range chunk.Columns() {
			chunk.Fill(x, z, chunk.MinY, 70+int32(hills.At(float64(x)/200, float64(z)/200)*40), "stone")
		}
		chunk.Dress() // grass, earth, deepslate and bedrock
		return nil
	})
}

world, err := flint.CreateWorld(flint.NewNewWorld("hills", flint.NewOwnLand("gentle", func(land *flint.OwnLand) {
	land.Biomes, land.Features = []string{"meadow", "cherry_grove"}, true
})))
```

It runs in fresh copies of the plugin on several cores, without the game: everything comes from the chunk, its `Seed` and its
`Land`, the text you gave. `chunk.Dice(salt)` falls the same way each time. [The guide](../guide/land.md#land-you-make-yourself)
says what else is to be known.

`flint.ReadBlocks` takes up to a million blocks at once into a `BlockArea`, which can be changed and put down again, turned or not:

<!-- code: let plot: BlockPos -->
```go
house, err := flint.ReadBlocks(corner, otherCorner)
house.Replace("oak_planks", "birch_planks")
changed, err := house.PlaceAs(plot, flint.AreaPlacing{Turn: flint.TemplateTurnRight})
```

`flint.CopyBuilding` takes who lives there along, and `flint.ReadBuilding` reads a `.schem`, `.litematic`, `.nbt` or
`.mcstructure` file; `building.Write(flint.BuildingFormatSchematic)` makes one. What is large goes down in `building.Parts(at, how)`,
one each tick, so that nobody notices.

## What there is of Go

- All of the language, and the library but for what a plugin cannot do: `net` and `net/http` build but reach nobody (use `flint.Fetch`),
  and there are no processes to start.
- Other modules work if they are plain Go, without cgo.
- `fmt.Println` and `log` write into the server's log, as `flint.Info` does. `flint.Warn` and `flint.Error` say how bad it is.
- `time.Now()` is the real time; ticks are what the game goes by.
