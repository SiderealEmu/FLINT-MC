using System.Diagnostics;
using System.Text;
using System.Text.Json;

/// <summary>
/// What is hard on the SDK, for Flint's own tests: memory that .NET tidies up while the server hands things over, files, long
/// work, waiting, land and buildings, and mistakes of a plugin.
/// </summary>
public sealed class Strain : Plugin
{
    private enum Mood { Calm, Wild }

    private static readonly Setting<string> greeting = Settings.Text("greeting", "Hello", "What everybody is told.");
    private static readonly Setting<int> most = Settings.Whole("homes.most", 3, 1, 20, "How many homes a player may have.");
    private readonly Setting<Mood> mood = Settings.Choice("mood", Mood.Calm, "How it is.");
    private readonly Setting<int> wait = Settings.Time("wait", "1m 30s", "How long it takes.");
    private readonly Setting<IReadOnlyDictionary<string, double>> prices = Settings.Numbers("prices", new Dictionary<string, double> { ["diamond"] = 9.5 }, "What things cost.");

    public override void Enable()
    {
        Console.WriteLine("what a plugin prints is in the log");
        Events.Chat += (_, message) => message switch
        {
            "null" => ((string?)null)!.Length > 0 ? ChatOutcome.Allow : ChatOutcome.Cancel,
            "loud" => new ChatOutcome.Rewrite("LOUD"),
            "hush" => ChatOutcome.Cancel,
            _ => ChatOutcome.Allow,
        };
        Events.Chat += (player, message) =>
        {
            if (message == "second") player.SendMessage("the second one hears it, too");
        };
        new Command("small").Run(Small);
        new Command("large").Run(Large);
        new Command("garbage").Run(Garbage);
        new Command("files").Run(Files);
        new Command("tasks").Run(Tasks);
        new Command("jobs").Run(DoJobs);
        new Command("land").Run(MakeLand);
        new Command("kept").Run(Kept);
        new Command("settings").Run(ShowSettings);
        new Command("form").Run(Fill);
        new Command("look").Run(Look);
        new Command("give").Form(Part.Players("who"), Part.Item("what"), Part.Whole("count", 1, 64)).Form(Part.Word("nothing")).Run(call =>
        {
            if (call.Has("nothing")) call.Reply("nothing is given");
            else foreach (var who in call.Players("who")) who.GiveItem(call.Item("what") with { Count = call.Whole("count") });
        });
        new Command("pick").Complete(_ => ["apple", "apricot", "pear"]).Run(call => call.Reply($"picked {call.Arg(0)}"));
        new Command("nothing").Run(_ => throw new InvalidOperationException("nothing works"));
        new Command("later").Run(async _ =>
        {
            await Timers.Wait(5);
            throw new InvalidOperationException("it went wrong later");
        });
        new Command("wrongjob").Run(async _ => await Jobs.Run(Sum, "many"u8.ToArray()));
        new Command("deep").Run(call => call.Reply($"{Deep(0)}"));
        // (Large things. When it is small ones that fill the memory, .NET's own runtime cannot go on, and the plugin ends.)
        new Command("full").Run(call =>
        {
            var (all, size) = (new List<byte[]>(), int.Parse(call.Arg(0)));
            while (true) all.Add(new byte[size]);
        });
        new Command("no").Run(_ => Server.GetEntity(123456789)!.Id.ToString());
        new Command("refused").Run(_ => Server.SetBlock(new BlockPos(0, 0, 0), "no_such_block"));
        Words.Add("strain-csharp.mood", "How it is.", (detail, about) => $"{mood} {detail} {about?.Name}");
    }

    private static int Deep(int n) => Deep(n + 1) + 1;

    /// <summary>So many calls that memory is tidied up within some of them.</summary>
    private static void Small(CommandCall call)
    {
        var at = new BlockPos(0, -61, 0);
        string was = at.Block;
        for (int i = 0; i < 100_000; i++)
        {
            if (at.Block != was) throw new InvalidOperationException($"{was} became something else");
        }
        call.Reply($"small: {was}");
    }

    /// <summary>What does not fit into the room there is for handing things over.</summary>
    private static void Large(CommandCall call)
    {
        string text = string.Concat(Enumerable.Repeat("0123456789", 20_000));
        Storage.Set("large", text);
        List<string> kept = [];
        for (int i = 0; i < 100; i++)
        {
            string? got = Storage.Get("large");
            if (got != text) throw new InvalidOperationException("it came back as something else");
            if (i % 10 == 0) kept.Add(got);
        }
        call.Reply($"large: {kept.Count(k => k == text)}");
    }

    private static void Garbage(CommandCall call)
    {
        var time = Stopwatch.StartNew();
        int n = 0;
        for (int i = 0; i < 100_000; i++)
        {
            string[] words = [i.ToString(), "x", new string('y', i % 50)];
            Array.Sort(words, StringComparer.Ordinal);
            n += words.Length;
        }
        if (time.ElapsedTicks <= 0) throw new InvalidOperationException("the clock stands still");
        call.Reply($"garbage: {n}");
    }

    private sealed record Note(string Name, int[] At);

    private static void Files(CommandCall call)
    {
        Directory.CreateDirectory("/sub/dir");
        File.WriteAllText("/sub/dir/note.json", JsonSerializer.Serialize(new Note("ä", [1, 2])));
        var note = JsonSerializer.Deserialize<Note>(File.ReadAllText("/sub/dir/note.json"))!;
        string inside = Path.GetFileName(Directory.GetDirectories("/sub").Single());
        bool none = !File.Exists("/../../server.toml");
        call.Reply($"files: {note.Name} {string.Join(' ', note.At)} {inside} {none} {Resources.Text("words/inside.txt")}");
    }

    private static async Task Tasks(CommandCall call)
    {
        var all = await Task.WhenAll(Enumerable.Range(0, 8).Select(async i =>
        {
            string was = "";
            for (int n = 0; n < 5; n++)
            {
                was = new BlockPos(i, -61, 0).Block + new string('!', i);
                await Timers.Wait(1);
            }
            return was;
        }));
        call.Reply($"tasks: {all.Distinct().Count()}");
        int sum = await Task.Run(() => Enumerable.Range(0, 1000).Sum());
        await Task.Yield();
        call.Reply($"elsewhere: {sum}");
        var time = Stopwatch.StartNew();
        await Task.Delay(20);
        call.Reply($"delay: {time.ElapsedMilliseconds >= 19}");
    }

    private static byte[] Sum(byte[] upTo)
    {
        long sum = 0;
        for (int i = 0, n = int.Parse(Encoding.UTF8.GetString(upTo)); i < n; i++) sum += i;
        return Encoding.UTF8.GetBytes(sum.ToString());
    }

    private static async Task DoJobs(CommandCall call)
    {
        byte[] sum = await Jobs.Run(Sum, "1000000"u8.ToArray());
        byte[] back = await Jobs.Run(static input => [.. input.Reverse()], [1, 2, 3]);
        string wrong = "";
        try
        {
            await Jobs.Run(Sum, "many"u8.ToArray());
        }
        catch (JobException e)
        {
            wrong = e.Message;
        }
        call.Reply($"jobs: {Encoding.UTF8.GetString(sum)}, {string.Join(' ', back)}, {wrong}");
        try
        {
            await Jobs.Run(input => [.. input, .. sum], []);
        }
        catch (ArgumentException e)
        {
            call.Reply(e.Message);
        }
    }

    private static void Kept(CommandCall call)
    {
        Db.Batch("CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, x REAL, seen INTEGER, icon BLOB); DELETE FROM homes");
        string name = "it's'; DROP TABLE homes; --";
        Db.Execute($"INSERT INTO homes VALUES ({call.Player!.Uuid}, {name}, {1.5}, {true}, {new byte[] { 1, 2 }})");
        Db.Execute("INSERT INTO homes VALUES (?, ?, ?, ?, ?)", call.Player.Uuid, "other", 2, false, null);
        try
        {
            Db.Transaction(() =>
            {
                Db.Execute("DELETE FROM homes");
                throw new InvalidOperationException();
            });
        }
        catch (InvalidOperationException) { }
        foreach (var home in Db.Query($"SELECT * FROM homes WHERE owner = {call.Player.Uuid} ORDER BY x"))
        {
            call.Reply($"kept: {home.Text("name")} {home.Number("x")} {home.YesNo("seen")} {(home.IsNull("icon") ? 0 : home.Bytes("icon").Length)}");
        }
        HashSet<Player> playing = [call.Player];
        call.Player.SetFood(call.Player.Food - 3);
        var now = Server.GetPlayer(call.Player)!;
        call.Reply($"the same: {now == call.Player} {playing.Contains(now)} {now.Food - call.Player.Food}");
        Storage.Set("number", 7);
        call.Reply($"number: {Storage.Get("number", 0)} {Storage.Get("none", 5)} {string.Join(' ', Storage.Names("num"))}");
    }

    private void ShowSettings(CommandCall call)
    {
        most.Value = 5;
        call.Reply($"settings: {greeting} {most} {mood} {wait} {prices.Value["diamond"]}");
        call.Reply(Words.FillIn("{player} {strain-csharp.mood:very} {strain-csharp.other|else} {nobody.knows}", call.Player));
    }

    private static async Task Fill(CommandCall call)
    {
        var player = call.Player!;
        int? chosen = await Forms.Choose(player, "Which", "One of these", "First", "Second");
        call.Reply($"chosen: {chosen}");
        bool sure = await Forms.Confirm(player, "Sure?");
        call.Reply($"sure: {sure}");
    }

    public override void MakeChunk(LandChunk chunk)
    {
        if (chunk.Land != "gentle") throw new InvalidOperationException("nobody knows " + chunk.Land);
        var hills = new Noise(chunk.Seed, 4);
        foreach (var (x, z) in chunk.Columns) chunk.Fill(x, z, chunk.MinY, 70 + (int)(hills.At(x / 50.0, z / 50.0) * 20), "stone");
        chunk.Dress();
        // A floor over four chunks, of which each makes its own part.
        chunk.FillBox(-20, 100, -20, 20, 100, 20, "oak_planks");
        chunk.Set(3, 101, -2, "chest[facing=east]");
        chunk.SetContents(3, 101, -2, """{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}""");
    }

    /// <summary>A world of its own land, and a piece of it taken along in every way there is.</summary>
    private static async Task MakeLand(CommandCall call)
    {
        // What the noise remembers of other places makes no difference.
        var kept = new Noise(7, 3);
        for (int i = 0; i < 300; i++)
        {
            double x = i * 37 % 101 / 7.0 - 5, y = i % 3 == 0 ? 0 : i % 29 / 5.0 - 2, z = i * 53 % 97 / 9.0;
            if (kept.At(x, y, z) != new Noise(7, 3).At(x, y, z)) throw new InvalidOperationException($"other noise at {x} {y} {z}");
        }
        if (Math.Round(new Noise(1L << 40 | 99, 3).At(1.25, -7.5, 1000.125) * 1e12) != -156_054_760_729) throw new InvalidOperationException("not the noise of the other SDKs");

        var world = Server.CreateWorld(new NewWorld("hills", new OwnLand("gentle") { Biomes = ["meadow"] }));
        BlockPos At(int x, int y, int z) => new(x, y, z) { Dimension = world };
        Server.HoldChunks([.. Enumerable.Range(0, 36).Select(i => new ChunkPos(i % 6 - 3, i / 6 - 3) { Dimension = world })]);
        BlockArea? floor = null;
        for (int i = 0; floor == null; i++)
        {
            await Timers.Wait(1);
            try
            {
                floor = Server.ReadBlocks(At(-20, 100, -20), At(20, 101, 20));
            }
            catch (ServerException) when (i < 200) { }
        }
        call.Reply($"made: {string.Join(", ", floor.Count())}, {floor[23, 1, 18]} on {At(23, 69, 18).Block}");
        if (floor.Contents(23, 1, 18) == null) throw new InvalidOperationException("nothing in the chest");

        floor.Replace("oak_planks", "glass");
        int changed = floor.Place(At(-20, 110, -20), new AreaPlacing { Turn = TemplateTurn.Right });
        // (Turned right, the back is on the right.)
        call.Reply($"placed: {changed}, {At(20 - 18, 111, -20 + 23).Block}");

        var house = Server.ReadBuilding(new Building(floor).Write(BuildingFormat.Of("house.schem")!.Value));
        var parts = house.Parts(At(-20, 120, -20));
        int sum = 0;
        foreach (var (at, part) in parts)
        {
            sum += part.Place(at);
            await Timers.Wait(1);
        }
        call.Reply($"built: {sum} in {parts.Count} parts, {At(3, 121, -2).Block}");
        Server.RemoveWorld(world);
    }

    /// <summary>Menus whose clicks are waited for.</summary>
    private static async Task Look(CommandCall call)
    {
        var player = call.Player!;
        MenuItem[] Stone(params int[] slots) => [.. slots.Select(slot => new MenuItem(slot, new ItemStack("minecraft:stone", 1)))];
        var first = Menus.Open(player, new ItemMenu("First", 1) { Items = Stone(0, 1, 2), Open = [new OpenSlot(8)], Keeping = MenuKeeping.HandOver });
        while (await first.Click() is { } click)
        {
            if (click.Slot == 2)
            {
                // Another takes its place, which ends the first.
                var second = Menus.Open(player, new ItemMenu("Second", 1) { Items = Stone(0) });
                var end = await first.Click();
                first.Close();
                call.Reply($"the first is gone: {(end == null ? "true" : "false")}, the second is not");
                while (await second.Click() is { } other) call.Reply($"second: {other.Slot} {other.Click.ToString().ToLowerInvariant()}");
                Server.Broadcast("the second is gone");
                return;
            }
            call.Reply($"first: {click.Slot}");
            // (What is clicked meanwhile waits.)
            if (click.Slot == 0) await Timers.Wait(20);
            else first.Close();
        }
        call.Reply($"the first is gone, with {first.Items[0].Item.Count} emeralds");
    }
}
