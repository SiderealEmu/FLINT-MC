namespace Flint;

/// <summary>
/// A command of the plugin's:
///
/// <code>
/// new Command("warp")
///     .Description("Places to go to")
///     .Form(Part.Word("go"), Part.Text("place"))
///     .Form(Part.Word("go"), Part.Text("place"), Part.Players("who"))
///     .Run(call => Go(call.Text("place"), call.Has("who") ? call.Players("who") : [call.Player!]));
/// </code>
///
/// Both editions show the forms and complete them, and only what fits one of them reaches the plugin. Without a form a
/// command takes any words (<see cref="CommandCall.Args"/>).
/// </summary>
public sealed class Command(string name)
{
    private static readonly Dictionary<string, Command> all = [];
    private static readonly Dictionary<string, Command> aliases = [];

    private CommandSpec spec = new(name);
    private Func<CommandCall, Task?> run = _ => null;
    private Func<CommandCall, IEnumerable<string>>? complete;

    /// <summary>One line about what it does.</summary>
    public Command Description(string description) => With(spec with { Description = description });

    /// <summary>How to use it, shown when it is used wrongly. (One with a form needs none.)</summary>
    public Command Usage(string usage) => With(spec with { Usage = usage });

    /// <summary>Other names for it.</summary>
    public Command Aliases(params string[] aliases) => With(spec with { Aliases = aliases });

    /// <summary>The operator level needed; 0, for everyone, if this is not said.</summary>
    public Command OpLevel(int level) => With(spec with { OpLevel = level });

    /// <summary>A permission that is needed instead of the level: the plugin's id, a dot, then a name.</summary>
    public Command Permission(string node) => With(spec with { Permission = node });

    /// <summary>One way to write it. Without any parts it is the name alone.</summary>
    public Command Form(params CommandPart[] parts) => With(spec with { Forms = [.. spec.Forms, parts] });

    private Command With(CommandSpec changed)
    {
        spec = changed;
        return this;
    }

    /// <summary>The words that could stand where the last of <see cref="CommandCall.Args"/> is, for commands without a form.</summary>
    public Command Complete(Func<CommandCall, IEnumerable<string>> words)
    {
        complete = words;
        return this;
    }

    /// <summary>What it does. This is what adds the command to the game.</summary>
    public void Run(Action<CommandCall> does) => Run(call =>
    {
        does(call);
        return null;
    }, true);

    /// <summary>What it does, if it has to wait for something: <c>.Run(async call => ...)</c>.</summary>
    public void Run(Func<CommandCall, Task> does) => Run(does, true);

    private void Run(Func<CommandCall, Task?> does, bool _)
    {
        run = does;
        Server.RegisterCommand(spec);
        if (all.Count == 0)
        {
            Events.Command += Typed;
            Events.Complete += Completed;
        }
        all[spec.Name.ToLowerInvariant()] = this;
        foreach (string alias in spec.Aliases) aliases[alias.ToLowerInvariant()] = this;
    }

    /// <summary>The command somebody typed: a command's own name comes before another's alias.</summary>
    private static Command? Of(string name) => all.GetValueOrDefault(name) ?? aliases.GetValueOrDefault(name);

    private static Outcome Typed(CommandSender sender, string name, IReadOnlyList<string> args)
    {
        if (Of(name) is not { } command) return Outcome.Unhandled;
        var call = new CommandCall(sender, name, args, command.spec.Forms.Count > 0);
        try
        {
            var work = command.run(call);
            if (work is { IsCompleted: false }) After(work, call);
            else work?.GetAwaiter().GetResult();
        }
        catch (Exception e)
        {
            call.Failed(e);
        }
        finally
        {
            call.Over();
        }
        return Outcome.Allow;
    }

    /// <summary>Something went on after the command was done.</summary>
    private static async void After(Task work, CommandCall call)
    {
        try
        {
            await work;
        }
        catch (Exception e)
        {
            call.Failed(e);
        }
    }

    private static IReadOnlyList<string>? Completed(CommandSender sender, string name, IReadOnlyList<string> args)
    {
        if (Of(name) is not { complete: not null } command) return null;
        string typed = args.Count > 0 ? args[^1] : "";
        return [.. command.complete(new CommandCall(sender, name, args, false)).Where(w => w.StartsWith(typed, StringComparison.OrdinalIgnoreCase))];
    }
}

/// <summary>A command that somebody runs.</summary>
public sealed class CommandCall
{
    private readonly Dictionary<string, CommandValue> given = [];
    private bool now = true;

    internal CommandCall(CommandSender sender, string command, IReadOnlyList<string> args, bool forms)
    {
        Sender = sender;
        Command = command;
        Args = args;
        if (!forms) return;
        foreach (var part in Server.CommandValues()) given[part.Name] = part.Value;
    }

    public CommandSender Sender { get; }

    /// <summary>The player who runs it, or null if it is the console, a command block or the like.</summary>
    public Player? Player => Sender.AsPlayer;

    /// <summary>The command's name, or the one of its aliases that was typed.</summary>
    public string Command { get; }

    /// <summary>The words after the command's name.</summary>
    public IReadOnlyList<string> Args { get; }

    /// <summary>One of the words after the command's name, from 0, or something else if there are fewer.</summary>
    public string Arg(int i, string otherwise = "") => i < Args.Count ? Args[i] : otherwise;

    /// <summary>Answers whoever ran it, also later.</summary>
    public void Reply(string message)
    {
        if (now) Server.Reply(message);
        else if (Player is { } player) Server.SendMessage(player, message);
        else Log.Info(message);
    }

    /// <summary>Tells them in red why it cannot be done. It has failed, for command blocks too.</summary>
    public void Refuse(string why)
    {
        if (now) Server.Refuse(why);
        else Reply("§c" + why);
    }

    internal void Over() => now = false;

    internal void Failed(Exception e)
    {
        // (The server's refusals, such as "no such item", are for whoever typed it.)
        if (e is ServerException)
        {
            Refuse(e.Message);
            return;
        }
        Entry.Failed("/" + Command, e);
        Refuse("An error occurred trying to execute that command");
    }

    // ----- what the parts of its form were given -----

    /// <summary>Whether a part was typed.</summary>
    public bool Has(string part) => given.ContainsKey(part);

    private T Of<T>(string part) where T : CommandValue =>
        given.GetValueOrDefault(part) as T ?? throw new ArgumentException($"/{Command} {(Has(part) ? "has something else for" : "was typed without")} {part}");

    /// <summary>What was typed for a <see cref="Part.Text"/>, <see cref="Part.Choice"/>, <see cref="Part.Name"/>, <see cref="Part.Rest"/> or <see cref="Part.Block"/>.</summary>
    public string Text(string part) => given.GetValueOrDefault(part) is CommandValue.Block block ? block.Value : Of<CommandValue.Text>(part).Value;

    /// <summary>What was typed for a <see cref="Part.Whole"/>, or the ticks of a <see cref="Part.Time"/>.</summary>
    public int Whole(string part) => Of<CommandValue.Whole>(part).Value;

    public double Number(string part) => Of<CommandValue.Number>(part).Value;

    public bool YesNo(string part) => Of<CommandValue.YesNo>(part).Value;

    public Player PlayerOf(string part) => Of<CommandValue.Player>(part).Value;

    public IReadOnlyList<Player> Players(string part) => Of<CommandValue.Players>(part).Value;

    public Entity Entity(string part) => Of<CommandValue.Entity>(part).Value;

    public IReadOnlyList<Entity> Entities(string part) => Of<CommandValue.Entities>(part).Value;

    public Location Position(string part) => Of<CommandValue.Position>(part).Value;

    public BlockPos BlockPosition(string part) => Of<CommandValue.BlockPosition>(part).Value;

    public ItemStack Item(string part) => Of<CommandValue.Item>(part).Value;

    public Dimension Dimension(string part) => Of<CommandValue.Dimension>(part).Value;
}

/// <summary>
/// The parts commands are made of (<see cref="Flint.Command.Form"/>). Each has a name, by which <see cref="CommandCall"/> knows
/// it and which players see: <c>/gems give &lt;to&gt; &lt;count&gt;</c>.
///
/// Selectors such as <c>@a</c> are for operators of level 2 and up, as in the game's own commands.
/// </summary>
public static class Part
{
    private static CommandPart Made(string name, CommandTakes takes) => new(name) { Takes = takes };

    /// <summary>This word itself.</summary>
    public static CommandPart Word(string word) => new(word);

    /// <summary>One of these words.</summary>
    public static CommandPart Choice(string name, params string[] words) => Made(name, new CommandTakes.Choice(words));

    /// <summary><c>true</c> or <c>false</c>.</summary>
    public static CommandPart YesNo(string name) => Made(name, CommandTakes.YesNo);

    /// <summary>A whole number.</summary>
    public static CommandPart Whole(string name, int least = int.MinValue, int most = int.MaxValue) => Made(name, new CommandTakes.Whole((least, most)));

    /// <summary>A number.</summary>
    public static CommandPart Number(string name, double least = double.MinValue, double most = double.MaxValue) => Made(name, new CommandTakes.Number((least, most)));

    /// <summary>A length of time: <c>90s</c>, <c>2d</c> or a number of ticks. <see cref="CommandCall.Whole"/> has the ticks.</summary>
    public static CommandPart Time(string name) => Made(name, CommandTakes.Time);

    /// <summary>One player who is here (<see cref="CommandCall.PlayerOf"/>).</summary>
    public static CommandPart Player(string name) => Made(name, CommandTakes.Player);

    /// <summary>Players who are here: one by name, or those a selector finds.</summary>
    public static CommandPart Players(string name) => Made(name, CommandTakes.Players);

    /// <summary>One entity.</summary>
    public static CommandPart Entity(string name) => Made(name, CommandTakes.Entity);

    public static CommandPart Entities(string name) => Made(name, CommandTakes.Entities);

    /// <summary>A place: <c>10 64 -3</c>, <c>~ ~1 ~</c> or <c>^ ^ ^5</c>.</summary>
    public static CommandPart Position(string name) => Made(name, CommandTakes.Position);

    /// <summary>The place of a block.</summary>
    public static CommandPart BlockPosition(string name) => Made(name, CommandTakes.BlockPosition);

    /// <summary>An item: <c>diamond_sword</c>, or one of a plugin's.</summary>
    public static CommandPart Item(string name) => Made(name, CommandTakes.Item);

    /// <summary>A block, with its properties if they are typed: <c>oak_stairs[facing=east]</c>.</summary>
    public static CommandPart Block(string name) => Made(name, CommandTakes.Block);

    public static CommandPart Dimension(string name) => Made(name, CommandTakes.Dimension);

    /// <summary>A word out of a list that <see cref="Server.SetCommandNames"/> says and can change.</summary>
    public static CommandPart Name(string name, string list) => Made(name, new CommandTakes.Name(list));

    /// <summary>One word, or several in quotes.</summary>
    public static CommandPart Text(string name) => Made(name, CommandTakes.Text);

    /// <summary>All the rest of the line. Only the last part can be this.</summary>
    public static CommandPart Rest(string name) => Made(name, CommandTakes.Rest);
}
