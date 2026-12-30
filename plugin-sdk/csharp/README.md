# Flint plugins in C#

A plugin written in C# is a `.wasm` file like any other: it runs on every system Flint runs on, for Java Edition and
Bedrock Edition players, and nobody installs anything but that file. .NET's runtime is in it, with as much of .NET's
libraries as the plugin uses, so a small plugin has about 3 MB.

Everything in the [plugin guide](../README.md) goes for these plugins too: what there is to know about items, blocks,
events, menus and so on is written there once, with examples in Rust. This page says how the same things look in C#.

## A first plugin

You need the [.NET SDK](https://dotnet.microsoft.com/download) 10 or newer, and nothing else. Visual Studio, Rider and VS Code
open the folder as any other project.

```sh
flint --new-plugin my-plugin csharp
cd my-plugin
dotnet build
```

That makes `bin/my-plugin.wasm`. Put it into the server's `plugins/` folder and type `/plugins reload changed`.
`dotnet watch build` builds it again after every change. `flint --test-plugin` in the plugin's folder plays its tests, without
a game: files in `tests` that say in plain words what players do and see
([Testing a plugin](../README.md#testing-a-plugin)).

The folder has a copy of this SDK in `flint-plugin`. `flint --new-plugin my-plugin` with a newer Flint renews it, for what
newer versions of the API have. Plugins go on running on newer servers without that. The first build fetches .NET's runtime
for WebAssembly and writes the API's C# code: until then your editor does not know what is there.

This is what a plugin can look like:

```csharp
public sealed class Rubies : Plugin
{
    public override Content Content() => new()
    {
        Items = [new CustomItem("ruby", "Ruby", Resources.Bytes("ruby.png")) { Traits = new() { Rarity = Rarity.Rare } }],
    };

    public override void Enable()
    {
        Events.Join += player =>
        {
            int visits = Storage.Get(player.Uuid, 0) + 1;
            Storage.Set(player.Uuid, visits);
            player.SendMessage($"§eWelcome, {player.Name}! Visit number {visits}.");
        };
        Events.BlockBreak += (player, pos, block) => block == "minecraft:gold_block" ? Outcome.Cancel : Outcome.Allow;

        new Command("ruby").Description("A ruby for whoever dares").Run(async call =>
        {
            if (call.Player is not { } player) call.Refuse("Only a player can dare");
            else if (await Forms.Confirm(player, "Do you dare?")) player.GiveItem(new ItemStack("rubies:ruby", 1));
        });
    }
}
```

The project file is an ordinary one that imports the SDK. Its name is the plugin's id, and it says the rest that the server is to know:

```xml
<Project Sdk="Microsoft.NET.Sdk">
  <Import Project="flint-plugin/Flint.Plugin.targets" />
  <PropertyGroup>
    <Title>Rubies</Title>
    <Version>0.1.0</Version>
    <Description>Rubies for the brave</Description>
    <Authors>You</Authors>
    <FlintImpact>1</FlintImpact>
  </PropertyGroup>
</Project>
```

Which number to take for `FlintImpact` stands in [How heavy your plugin is](../README.md#how-heavy-your-plugin-is). What else there
is to say about the plugin goes into `Info`: `public override PluginInfo Info(PluginInfo about) => about with { Needs = [...] }`,
with `Clashes`, `Offers` ([Plugins that go together](../README.md#plugins-that-go-together)) and where
[newer versions](../README.md#newer-versions-of-your-plugin) are. The files in the folder `resources` are inside the plugin:
`Resources.Bytes("ruby.png")`, `Resources.Text("texts/rules.txt")`.

One class is the plugin. `Enable` is for what is to happen when the server starts (or the plugin is loaded again): events,
commands, tables of the database, timers. If it throws something, the plugin does not run, and the log says why.

A whole plugin: [`examples/auction`](examples/auction/AuctionPlugin.cs), an auction house with a menu, a database, settings and what
waits for players who are away.

## How things are named and written

Names are those of [`flint.wit`](../wit/flint.wit) and of the guide, the way C# writes them. Everything has its description where
your editor shows it.

| In the guide | In C# |
| --- | --- |
| `server::send_message(&player, ..)` | `player.SendMessage(...)`, or `Server.SendMessage(player, ...)`. What is about a player, an entity or a block's place is a method there too. |
| `CustomItem::new("ruby", "Ruby", png).max_stack(16)` | `new CustomItem("ruby", "Ruby", png) { MaxStack = 16 }`. What has to be said comes first, the rest in braces. |
| `player.name`, `item.count` | `player.Name`, `item.Count` |
| `Direction::North`, `Rarity::Epic` | `Direction.North`, `Rarity.Epic` |
| `ItemBehaviour::Food(FoodSpec::new(2, 0.4))` | `new FoodSpec(2, 0.4f)`: what only one kind of something can hold says which kind it is |
| `ChatOutcome::Rewrite(text)` | `new ChatOutcome.Rewrite(text)` |
| `match event { TcpEvent::Data(bytes) => .. }` | `switch (said) { case TcpEvent.Data data: ... data.Value ... }` |
| `Option<String>`: `None`, `Some(name)` | `string?`: `null`, or the text |
| `Vec<u8>`, `include_bytes!("ruby.png")` | `byte[]`, `Resources.Bytes("ruby.png")` |
| `Result<T, Error>` | the `T`. What went wrong is a `ServerException`, with its `Kind`. |
| `Result<(), Error>` | `true`; `false` if the player or the entity is not there any more; anything else is a `ServerException` |
| `Some(&[player.id])` for who hears a sound | as many as you like at the end: `Server.PlaySound(sound, at, 1, 1, player, other)`, or `[.. players]`. Nobody named is everybody. |

- What the server gives are records: `item with { Count = 3 }` is another one, and two that say the same are equal.
  A `Player` or an `Entity` is equal to every other of the same one, also after they left and came back: `playing.Contains(player)`,
  `wins[player]`. What it says is how they were when it was made.
- Where a player or an entity is asked for, a `Player`, an `Entity` and an `EntityId` all do.
- `Server.GetPlayer(player)` says how they are now (`null` if they left).
- What is as usual can be left out at the end of a call: `player.SendTitle("Go!")`. Your editor shows what it is then.
- `new Location(8, 64, -3)` and `new BlockPos(8, 64, -3)` are places in the overworld, `... { Dimension = Dimension.Named("the_nether")! }`
  one elsewhere. They have `Offset`, `Next`, `Center`, `Block` and `Distance`.

## Events

`Events.Join`, `Events.BlockBreak`, `Events.Chat`: there is one for each of [the events](../guide/events.md#events), and any number
may listen with `+=`. Most only tell of what has happened. Where the plugin has a say, who returns nothing lets it happen, and
who returns an answer decides:

- `Outcome.Allow`: it happens, as if the plugin were not there;
- `Outcome.Cancel`: it does not;
- for those that take more, that or what they take: `new ChatOutcome.Rewrite(message.ToUpper())`,
  `new LoginOutcome.Deny("Closed today")`.

Several can listen to the same event: each is asked until one does not allow it. `-=` hears no more of it. A plugin is not even
asked about events that nobody listens to, so they cost nothing.

If something is thrown, the log says so with the places in your code it came through, and the event goes on.

## When something does not work

A call that cannot be done throws a `ServerException`. Its `Message` says what is wrong, for the log or for whoever ran the
command, and its `Kind` what kind of thing it is:

- `ErrorKind.Gone`: the player or the entity is not there any more. Calls that return nothing else say `false` for it and throw
  nothing, as it is seldom worth a word: `player.SendMessage(...)` to somebody who has just left does nothing. `Damage` says `false`
  too, and `Teleport` null;
- `ErrorKind.NotLoaded`: the place is in land that is not loaded;
- `ErrorKind.NotAllowed`: the server's owner does not let the plugin do it;
- `ErrorKind.Other`: everything else, such as a block that there is none of.

```csharp
try
{
    Server.SetBlock(pos, "stone");
}
catch (ServerException error) when (error.Kind == ErrorKind.NotLoaded)
{
    player.SendMessage("Nobody is near enough to that place.");
}
```

## Commands

`Form` is a way to write a command, part by part. The game reads each part as what it is said to be, both editions show
and complete it, and a line that does not fit never gets to the plugin:

```csharp
new Command("reward")
    .Description("Gives somebody diamonds")
    .OpLevel(2)
    .Form(Part.Player("who"), Part.Whole("count", 1, 64))
    .Form(Part.Word("everyone"))
    .Run(call =>
    {
        if (call.Has("everyone"))
        {
            foreach (var player in Server.OnlinePlayers()) player.GiveItem(new ItemStack("diamond"));
        }
        else call.PlayerOf("who").GiveItem(new ItemStack("diamond", call.Whole("count")));
    });
```

| Part | Typed | Read with |
| --- | --- | --- |
| `Part.Word("set")` | the word itself | `call.Has("set")` |
| `Part.Choice("mode", "on", "off")` | one of these words | `call.Text("mode")` |
| `Part.Whole("count", 1, 64)`, `Part.Number(...)`, `Part.YesNo("loud")` | a number, `true` or `false` | `call.Whole`, `call.Number`, `call.YesNo` |
| `Part.Time("time")` | `90s`, `2d` or ticks | `call.Whole`: the ticks |
| `Part.Player("who")`, `Part.Players("who")` | somebody who is here; `@a[distance=..5]` | `call.PlayerOf("who")`, `call.Players("who")` |
| `Part.Entity("what")`, `Part.Entities("what")` | `@n[type=cow]` | `call.Entity`, `call.Entities` |
| `Part.Position("at")`, `Part.BlockPosition("at")` | `10 64 -3.5`, `~ ~1 ~` | `call.Position`, `call.BlockPosition` |
| `Part.Item("item")`, `Part.Block("block")`, `Part.Dimension("world")` | `gems:ruby`, `oak_stairs[facing=east]`, `the_nether` | `call.Item`, `call.Text`, `call.Dimension` |
| `Part.Name("home", "homes")` | a word, completed from the list that `Server.SetCommandNames("homes", ...)` keeps | `call.Text` |
| `Part.Text("title")`, `Part.Rest("message")` | a word or `"several words"`; the rest of the line | `call.Text` |

A command without forms gets its words as they are, in `call.Args` and `call.Arg(0, otherwise)`, and `Complete` can say which words
could come next (Java Edition only). `call.Player` is who ran it, or `null` for the console and command blocks. `call.Reply`
answers them, `call.Refuse` tells them in red why not, and the command has failed.

## Things that take a while

The game stands still while a plugin does something. What takes longer is awaited, as anywhere in C#:

```csharp
new Command("start").Run(async call =>
{
    for (int i = 3; i > 0; i--)
    {
        foreach (var player in Server.OnlinePlayers()) player.SendTitle($"{i}", "", 0, 20, 0);
        await Timers.Wait(20);
    }
    call.Reply("§aGo!");
});
```

| | |
| --- | --- |
| `await Timers.Wait(20)` | waits a second (20 ticks) |
| `await Forms.Ask(player, form)`, `Forms.Choose(...)`, `Forms.Confirm(...)`, `Forms.Fill(...)` | shows a [form](../guide/screens.md#menus-and-the-screen) and waits for what they say: which button, yes or no, or what each field holds |
| `while (await shop.Click() is { } click)` | the clicks in an [item menu](../guide/screens.md#menus-and-the-screen), which `var shop = Menus.Open(player, menu)` shows, until it is closed |
| `await Http.Get(url)`, `Http.Send(request)` | a [web request](../guide/data.md#web-requests) to the hosts the owner allows |
| `await Jobs.Run(Count, input)` | long work [on another core](../guide/events.md#work-on-other-cores): a static method that makes bytes of bytes |
| `await Places.Find(near, PlaceKind.Biome, "desert")` | the nearest [biome, structure or point of interest](../guide/players.md#records-borders-and-finding-places) |

- After an `await` the world has moved on, and a player may have left.
- Everything a plugin does happens on one thread, the game's, also after an `await`: no locks are needed.
- `Task.Run` and `Task.Delay` work, but on that same thread. Nothing may block it: `task.Wait()` or `task.Result` for something that is
  not done yet, or `Thread.Sleep`, cannot work. For long work use `Jobs.Run`.

`Timers.After(20, () => ...)` does something later and `Timers.Every(20, () => ...)` again and again, until `Cancel()` is called on
what they return. [Web sockets](../guide/data.md#web-sockets) and [TCP lines](../guide/data.md#tcp-lines) are there as in the guide:
`Server.TcpConnect(...)`, then `Events.Tcp` hears of each line.

## Settings for the server's owner

A setting is a static field of a class. Flint writes `plugins/<id>/config.toml` with all of them, checks what is put there, and shows
operators forms for it in the game ([the guide](../guide/server.md#settings-for-the-servers-owner) has the rest):

```csharp
static readonly Setting<bool> welcome = Settings.Toggle("welcome", true, "Greet players who join.");
static readonly Setting<int> most = Settings.Whole("homes.most", 3, 1, 20, "How many homes a player may have.");
static readonly Setting<int> wait = Settings.Time("homes.wait", "3s", "How long to stand still before going home.");

if (welcome) player.SendMessage($"You may have {most} homes.");
```

There are `Toggle`, `Whole`, `Number`, `Text`, `Secret` (a password or a token, which nobody is shown), `Choice` (words, or an enum
of yours), `Time` (in ticks), `Texts` (a list), `Numbers` and `Words` (names with a number or a text each). `welcome.Value = false`
changes one, in the owner's file, too, and `Events.SettingsChange` hears of what the owner changed.

## Keeping things

`Storage` keeps small things under names, also when the server stops: `Storage.Set("motto", "Be kind")`, then
`Storage.Get("motto")`. For more, there is the [database](../guide/data.md#a-database). What stands in braces goes to it as a value,
so nobody can slip in SQL of their own:

```csharp
Db.Batch("CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, x REAL, PRIMARY KEY (owner, name))");
Db.Execute($"INSERT OR REPLACE INTO homes VALUES ({player.Uuid}, {"home"}, {at.X})");

foreach (var home in Db.Query($"SELECT name, x FROM homes WHERE owner = {player.Uuid}"))
{
    player.SendMessage($"{home.Text("name")}: {home.Number("x")}");
}
```

The plugin's folder on the server is `/` to it: `File.ReadAllText("/words.txt")` reads the file there. No other files are to be seen.

An owner writes `Hello {player}, you have {bank.balance|no} coins` in your plugin's settings, and `Words.FillIn(text, player)`
fills it in, with the game's words and those of other plugins
([the guide](../guide/texts.md#words-that-stand-for-something) has the rules). `Words.Add` makes a word of your own.

## Land, many blocks at once, buildings

A world whose land your plugin makes needs `MakeChunk`, and an `OwnLand` as its ground:

```csharp
public override void MakeChunk(LandChunk chunk)
{
    var hills = new Noise(chunk.Seed, 4);
    foreach (var (x, z) in chunk.Columns)
    {
        chunk.Fill(x, z, chunk.MinY, 70 + (int)(hills.At(x / 200.0, z / 200.0) * 40), "stone");
    }
    chunk.Dress(); // grass, earth, deepslate and bedrock
}

var world = Server.CreateWorld(new NewWorld("hills", new OwnLand("gentle") { Biomes = ["meadow", "cherry_grove"], Features = true }));
```

It runs in fresh copies of the plugin on several cores, without the game: everything comes from the chunk, its `Seed` and its
`Land`, the text you gave. `chunk.Dice(salt)` falls the same way each time. [The guide](../guide/land.md#land-you-make-yourself)
says what else is to be known.

`Server.ReadBlocks` takes up to a million blocks at once into a `BlockArea`, which can be changed and put down again, turned or not:

<!-- code: let plot: BlockPos -->
```csharp
var house = Server.ReadBlocks(corner, otherCorner);
house.Replace("oak_planks", "birch_planks");
int changed = house.Place(plot, new AreaPlacing { Turn = TemplateTurn.Right });
```

`Server.CopyBuilding` takes who lives there along, and `Server.ReadBuilding` reads a `.schem`, `.litematic`, `.nbt` or
`.mcstructure` file; `building.Write(BuildingFormat.Schematic)` makes one. What is large goes down in `building.Parts(at)`,
one each tick, so that nobody notices.

## What there is of .NET

- .NET 10's libraries, but for what a plugin cannot do: there are no processes, windows or threads of its own. `HttpClient` and
  sockets reach nobody: use `Http` and the guide's TCP lines. The compiler warns of some of that (`CA1416`), the rest throws when it is reached.
- What nobody uses of .NET is left out of the plugin's file. Code that finds types by their names while it runs may miss some:
  `[DynamicDependency]` keeps them, or `<FlintLinkerOption Include="-a System.Text.Json all" />` in the project a whole library.
- `System.Text.Json` works. With a `JsonSerializerContext` it starts faster, as [the auction house](examples/auction/AuctionPlugin.cs) has it.
- Packages from NuGet work if they are plain .NET, without parts for one system.
- Texts and numbers are written the same way on every server (`InvariantGlobalization`).
- `Console.WriteLine` writes into the server's log, as `Log.Info` does. `Log.Warn` and `Log.Error` say how bad it is.
- A plugin may have 64 MB of memory (`max_memory_mb` in the server's `flint.toml`), some 40 of them for its objects. When those are
  full, `new` for something large throws an `OutOfMemoryException`. Many small objects that fill it end the plugin.
- `DateTime.Now` is the real time in UTC; ticks are what the game goes by.
- .NET runs plugins without its compiler for the processor (it interprets them), so long sums take many times as long as in Rust. What
  plugins mostly do, calling the server now and then, is not noticed. `/plugins times <plugin> 10` on the console shows what takes long.
- .NET's runtime and libraries are [MIT licensed](https://github.com/dotnet/runtime/blob/main/LICENSE.TXT), and so may be given on with your plugin.
