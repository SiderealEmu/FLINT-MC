using System.Diagnostics;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;

namespace Flint;

/// <summary>Where the server's calls arrive. (Nothing here is for plugins: it is public so that nothing leaves it out.)</summary>
public static unsafe partial class Entry
{
    internal delegate void Called(long* numbers);

    /// <summary>Who brings an event to those who listen. (The first are what the plugin is asked for itself.)</summary>
    private static readonly Called?[] heard = new Called?[InMemory.Length];
    /// <summary>Events that the server heard "unhandled" for: it tells of them no more until it is asked to.</summary>
    private static readonly bool[] silent = new bool[InMemory.Length];
    /// <summary>What nobody hears is answered with zeros.</summary>
    private static readonly byte* nothing = Nothing();
    private static readonly Turns turns = new();
    private static Plugin? plugin;
    /// <summary>Why there is no plugin. It is told when it is to be enabled.</summary>
    private static Exception? broken;

    private static byte* Nothing() => (byte*)System.Runtime.InteropServices.NativeMemory.AllocZeroed(256);

    /// <summary>The server calls the function with this number, whose arguments are at <paramref name="numbers"/>.</summary>
    public static void Call(int which, nint numbers)
    {
        var n = (long*)numbers;
        Room.Back(default);
        plugin ??= Made();
        switch (which)
        {
            case 0:
                Answer(n, Asked(p => p.Info(About()), About));
                break;
            case 1:
                Answer(n, Asked(p => p.Content(), () => new Content()));
                break;
            case 2:
                Enable(n);
                break;
            case 3:
                Disable();
                break;
            default:
                if (heard[which] is { } called)
                {
                    called(n);
                }
                else
                {
                    silent[which] = true;
                    n[0] = InMemory[which] ? (uint)nothing : 0;
                }
                break;
        }
        turns.Run();
    }

    /// <summary>Somebody wants to know of an event.</summary>
    internal static void Listen(int which, string name, Called called)
    {
        heard[which] = called;
        if (!silent[which]) return;
        silent[which] = false;
        Server.Hear(name, true);
    }

    /// <summary>The plugin's own code.</summary>
    internal static Assembly Own { get; } = Assembly.Load(Host.Main());

    private static Plugin Made()
    {
        SynchronizationContext.SetSynchronizationContext(turns);
        try
        {
            Type[] types = Own.GetTypes();
            // Static settings are made when their class is used first, which could be after the server asked for them.
            foreach (var type in types.Where(t => !t.ContainsGenericParameters))
            {
                if (type.GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic).Any(f => f.FieldType is { IsGenericType: true } of && of.GetGenericTypeDefinition() == typeof(Setting<>)))
                {
                    RuntimeHelpers.RunClassConstructor(type.TypeHandle);
                }
            }
            Events.RunJob += Jobs.Do;
            Events.MakeChunk += wanted => plugin!.Chunk(wanted);
            var own = types.Where(t => t.IsSubclassOf(typeof(Plugin)) && !t.IsAbstract).ToList();
            if (own.Count != 1) throw new InvalidOperationException(own.Count == 0 ? "no class of it is a Flint.Plugin" : $"both {own[0]} and {own[1]} are a Flint.Plugin");
            return (Plugin)Activator.CreateInstance(own[0], true)!;
        }
        catch (Exception e)
        {
            // (Then nobody hears of the events.)
            broken = e is TargetInvocationException { InnerException: { } inner } ? inner : e;
            return new None();
        }
    }

    private sealed class None : Plugin;

    private static PluginInfo About()
    {
        var about = Own.GetCustomAttribute<AboutAttribute>();
        if (about == null) return new PluginInfo(Own.GetName().Name!, Own.GetName().Name!, "0.1.0") { Settings = Settings.All };
        return new PluginInfo(about.Id, about.Name, about.Version)
        {
            Description = about.Description,
            Authors = about.Authors.Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries),
            Settings = Settings.All,
        };
    }

    private static T Asked<T>(Func<Plugin, T> what, Func<T> otherwise)
    {
        try
        {
            return what(plugin!);
        }
        catch (Exception e)
        {
            broken ??= e;
            return otherwise();
        }
    }

    /// <summary><c>result&lt;_, string&gt;</c></summary>
    private static void Enable(long* n)
    {
        byte* back = Room.Take(12, 4);
        n[0] = (uint)back;
        *back = 0;
        try
        {
            if (broken == null) plugin!.Enable();
        }
        catch (Exception e)
        {
            broken = e;
        }
        if (broken == null) return;
        *back = 1;
        Room.Put(back + 4, Told(broken));
    }

    private static void Disable()
    {
        try
        {
            plugin!.Disable();
        }
        catch (Exception e)
        {
            Failed("Disable", e);
        }
    }

    /// <summary>Something in the plugin threw what nobody caught. The server goes on.</summary>
    internal static void Failed(string where, Exception e) => Server.Log(LogLevel.Error, $"{where}: {Told(e)}");

    /// <summary>What went wrong and where, and because of what, without the parts of the way there that say nothing.</summary>
    internal static string Told(Exception e)
    {
        var told = new StringBuilder();
        for (Exception? one = e; one != null; one = one.InnerException)
        {
            if (one != e) told.Append("\ncaused by ");
            // (The server says why in words for everybody.)
            told.Append(one is ServerException or JobException ? one.Message : $"{one.GetType().FullName}: {one.Message}");
            told.Append((one as JobException)?.There);
            foreach (var frame in new StackTrace(one, true).GetFrames())
            {
                if (DiagnosticMethodInfo.Create(frame) is not { } method || method.DeclaringTypeName is not { } type) continue;
                // (How the server got here, and how .NET goes on after an `await`.)
                if (type.StartsWith("Flint.") && method.DeclaringAssemblyName.StartsWith("Flint.Plugin,") || type.StartsWith("System.Runtime.")) continue;
                told.Append($"\n    at {Named(type, method.Name)}");
                if (frame.GetFileName() is { } file) told.Append($" ({file}:{frame.GetFileLineNumber()})");
            }
        }
        return told.ToString();
    }

    /// <summary>A method as its author knows it: the compiler gives lambdas and what waits names such as <c>Homes+&lt;>c+&lt;&lt;Enable>b__6_6>d.MoveNext</c>.</summary>
    private static string Named(string type, string method)
    {
        int made = type.IndexOf("+<");
        string all = made < 0 ? method : type[made..] + method;
        for (int from = all.IndexOf('<'); from >= 0; from = all.IndexOf('<', from + 1))
        {
            int to = all.IndexOfAny(['<', '>'], from + 1);
            if (to < 0 || all[to] == '<' || to == from + 1) continue;
            method = all[(from + 1)..to];
            break;
        }
        return $"{(made < 0 ? type : type[..made]).Replace('+', '.')}.{method}";
    }
}

/// <summary>What the plugin's project says about it. (The build writes this.)</summary>
[AttributeUsage(AttributeTargets.Assembly)]
public sealed class AboutAttribute(string id, string name, string version, string description, string authors) : Attribute
{
    public string Id => id;
    public string Name => name;
    public string Version => version;
    public string Description => description;
    public string Authors => authors;
}

/// <summary>What goes on after an <c>await</c> does so in the game's own thread, when the server's call is done otherwise.</summary>
internal sealed class Turns : SynchronizationContext
{
    private readonly Queue<(SendOrPostCallback, object?)> next = [];

    public override void Post(SendOrPostCallback d, object? state) => next.Enqueue((d, state));

    public override void Send(SendOrPostCallback d, object? state) => d(state);

    public void Run()
    {
        do
        {
            while (next.TryDequeue(out var one))
            {
                try
                {
                    one.Item1(one.Item2);
                }
                catch (Exception e)
                {
                    Entry.Failed("after an await", e);
                }
            }
        }
        while (Elsewhere.Run(this));
    }
}

/// <summary>
/// What .NET would do in other threads: <c>Task.Run</c>, <c>Task.Delay</c>. There are none, so that is done at the end of a
/// call, too. (.NET's own way for that would wait for the system.)
/// </summary>
internal static unsafe class Elsewhere
{
    private const BindingFlags Any = BindingFlags.Static | BindingFlags.NonPublic | BindingFlags.Public;

    private static readonly long* wake = Host.Wake();
    private static readonly Func<bool> dispatch = Type.GetType("System.Threading.ThreadPoolWorkQueue, System.Private.CoreLib")!.GetMethod("Dispatch", Any)!.CreateDelegate<Func<bool>>();
    private static readonly Action<object?> timers = Type.GetType("System.Threading.TimerQueue, System.Private.CoreLib")!.GetMethod("TimerHandler", Any)!.CreateDelegate<Action<object?>>();
    private static readonly System.Collections.IList waiting = Waiting();

    private static System.Collections.IList Waiting()
    {
        var loop = Type.GetType("System.Threading.WasiEventLoop, System.Private.CoreLib")!;
        // (So that it does not look for what is due itself, again and again.)
        loop.GetField("s_checkScheduled", Any)!.SetValue(null, true);
        return (System.Collections.IList)loop.GetField("s_pollables", Any)!.GetValue(null)!;
    }

    /// <summary>Returns whether there was something.</summary>
    public static bool Run(SynchronizationContext own)
    {
        if (*wake >= 0)
        {
            int ticks = (int)Math.Min((*wake + 49_999_999) / 50_000_000, int.MaxValue);
            *wake = -1;
            waiting.Clear();
            Timers.After(ticks, () => timers(null));
        }
        if (ThreadPool.PendingWorkItemCount == 0) return false;
        dispatch();
        SynchronizationContext.SetSynchronizationContext(own);
        return true;
    }
}
