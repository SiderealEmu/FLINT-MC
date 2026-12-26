using System.Reflection;

namespace Flint;

/// <summary>Things to do later, or again and again. Times are in ticks: 20 are a second.</summary>
public static class Timers
{
    private static readonly Dictionary<int, Scheduled> running = [];

    static Timers() => Events.Timer += Due;

    /// <summary>
    /// Goes on after so many ticks: <c>await Timers.Wait(20);</c>. The world has moved on by then, and a player may have left.
    /// </summary>
    public static Task Wait(int ticks)
    {
        var done = new TaskCompletionSource();
        After(ticks, done.SetResult);
        return done.Task;
    }

    /// <summary>Does something once, after so many ticks.</summary>
    public static Scheduled After(int ticks, Action run) => Add(new(Server.Schedule(ticks, 0), false, run));

    /// <summary>Does something again and again, every so many ticks.</summary>
    public static Scheduled Every(int ticks, Action run) => Add(new(Server.Schedule(ticks, Math.Max(ticks, 1)), true, run));

    private static Scheduled Add(Scheduled one)
    {
        running[one.Task] = one;
        return one;
    }

    private static Outcome Due(int task)
    {
        if (!running.TryGetValue(task, out var due)) return Outcome.Unhandled;
        if (!due.Again) running.Remove(task);
        due.Run();
        return Outcome.Allow;
    }

    internal static void Cancel(int task)
    {
        if (running.Remove(task)) Server.CancelTask(task);
    }
}

/// <summary>Something that is to be done later, or again and again (<see cref="Timers"/>).</summary>
public sealed class Scheduled : IDisposable
{
    internal Scheduled(int task, bool again, Action run) => (Task, Again, Run) = (task, again, run);

    internal int Task { get; }
    internal bool Again { get; }
    internal Action Run { get; }

    /// <summary>It is not done any more.</summary>
    public void Cancel() => Timers.Cancel(Task);

    void IDisposable.Dispose() => Cancel();
}

/// <summary>Questions whose answers come in a later event.</summary>
internal sealed class Asked<T>
{
    private readonly Dictionary<int, TaskCompletionSource<T>> waiting = [];

    public Task<T> For(int number)
    {
        var answer = new TaskCompletionSource<T>();
        waiting[number] = answer;
        return answer.Task;
    }

    public Outcome Arrived(int number, T answer)
    {
        if (!waiting.Remove(number, out var asked)) return Outcome.Unhandled;
        asked.SetResult(answer);
        return Outcome.Allow;
    }
}

/// <summary>Forms that wait for their answers: <c>if (await Forms.Confirm(player, "Sell it?")) ...</c></summary>
public static class Forms
{
    private static readonly Asked<FormResponse> asked = new();
    /// <summary>Who has which form open.</summary>
    private static readonly List<(int Player, int Form)> open = [];

    static Forms()
    {
        Events.FormResponse += (player, form, response) =>
        {
            open.Remove((player.Id, form));
            return asked.Arrived(form, response);
        };
        Events.Quit += player =>
        {
            // (Who left answers no more.)
            var left = open.Where(o => o.Player == player.Id).ToList();
            open.RemoveAll(o => o.Player == player.Id);
            foreach (var (_, form) in left) asked.Arrived(form, FormResponse.Closed);
        };
    }

    /// <summary>Shows a form. The answer is <see cref="FormResponse.Closed"/> if they closed it, or left.</summary>
    public static Task<FormResponse> Ask(EntityId player, Form form)
    {
        int number = Server.ShowForm(player, form);
        open.Add((player, number));
        return asked.For(number);
    }

    /// <summary>A form with buttons. The answer is the number of the one that was pressed, from 0, or null if none was.</summary>
    public static async Task<int?> Choose(EntityId player, ButtonForm form) => (await Ask(player, form) as FormResponse.Button)?.Value;

    /// <summary>A form with these buttons. The answer is the number of the one that was pressed, from 0, or null if none was.</summary>
    public static Task<int?> Choose(EntityId player, string title, string body, params string[] buttons) =>
        Choose(player, new ButtonForm(title) { Body = body, Buttons = buttons });

    /// <summary>A question to say yes or no to. Closing it is a no.</summary>
    public static async Task<bool> Confirm(EntityId player, string title, string body = "", string yes = "Yes", string no = "No") =>
        await Ask(player, new ConfirmForm(title) { Body = body, Yes = yes, No = no }) is FormResponse.Confirmed { Value: true };

    /// <summary>A form to fill in. The answer is what is in its fields, one after another, or null if it was closed.</summary>
    public static async Task<IReadOnlyList<FormValue>?> Fill(EntityId player, InputForm form) => (await Ask(player, form) as FormResponse.Values)?.Value;
}

/// <summary>A click on a slot of an item menu. Slots count from 0 at the top left.</summary>
public readonly record struct SlotClick(int Slot, MenuClick Click);

/// <summary>Item menus whose clicks can be waited for.</summary>
public static class Menus
{
    private static readonly Dictionary<int, OpenMenu> shown = [];

    static Menus()
    {
        Events.MenuClick += (_, menu, slot, click) => Told(menu, open => open.Clicked(new(slot, click)));
        Events.MenuClose += (_, menu, items) => Told(menu, open =>
        {
            shown.Remove(menu);
            open.Closed(items);
        });
    }

    /// <summary>
    /// Shows a player an item menu: <c>var shop = Menus.Open(player, menu); while (await shop.Click() is { } click) ...</c>
    /// </summary>
    public static OpenMenu Open(EntityId player, ItemMenu menu)
    {
        var open = new OpenMenu(player, Server.ShowMenu(player, menu));
        shown[open.Number] = open;
        return open;
    }

    private static Outcome Told(int menu, Action<OpenMenu> tell)
    {
        if (!shown.TryGetValue(menu, out var open)) return Outcome.Unhandled;
        tell(open);
        return Outcome.Allow;
    }
}

/// <summary>An item menu on a player's screen (<see cref="Menus.Open"/>).</summary>
public sealed class OpenMenu
{
    private readonly EntityId player;
    private readonly Queue<SlotClick> clicks = [];
    private readonly Queue<TaskCompletionSource<SlotClick?>> waiting = [];
    private IReadOnlyList<MenuItem>? left;

    internal OpenMenu(EntityId player, int number) => (this.player, Number) = (player, number);

    /// <summary>What <see cref="Events.MenuTake"/> and <see cref="Events.MenuChange"/> know it by.</summary>
    public int Number { get; }

    /// <summary>What is in its open slots, or was as it went from the screen.</summary>
    public IReadOnlyList<MenuItem> Items => left ?? Server.MenuItems(player);

    /// <summary>
    /// The next click, or null once the menu is gone from the screen: they closed it or left, another took its place, or
    /// <see cref="Close"/>. Clicks that nobody waits for yet are kept.
    /// </summary>
    public Task<SlotClick?> Click()
    {
        if (clicks.TryDequeue(out var click)) return Task.FromResult<SlotClick?>(click);
        if (left != null) return Task.FromResult<SlotClick?>(null);
        var next = new TaskCompletionSource<SlotClick?>();
        waiting.Enqueue(next);
        return next.Task;
    }

    /// <summary>Takes it from the screen.</summary>
    public void Close()
    {
        if (left == null) Server.CloseMenu(player);
    }

    internal void Clicked(SlotClick click)
    {
        if (waiting.TryDequeue(out var next)) next.SetResult(click);
        else clicks.Enqueue(click);
    }

    internal void Closed(IReadOnlyList<MenuItem> items)
    {
        left = items;
        while (waiting.TryDequeue(out var next)) next.SetResult(null);
    }
}

/// <summary>Requests to web services (those that the server's owner allows, see "The web" in the guide).</summary>
public static class Http
{
    private static readonly Asked<Result<HttpResponse>> asked = new();

    static Http() => Events.HttpResponse += (request, response) => asked.Arrived(request, response);

    /// <summary>Sends a request and waits for the answer. If there is none, this is a <see cref="ServerException"/> that says why.</summary>
    public static async Task<HttpResponse> Send(HttpRequest request) => (await asked.For(Server.HttpSend(request))).Get();

    /// <summary>What an address has.</summary>
    public static Task<HttpResponse> Get(string url) => Send(new HttpRequest(url));
}

/// <summary>Looking for the nearest village, biome and the like.</summary>
public static class Places
{
    private static readonly Asked<FoundPlace?> asked = new();

    static Places() => Events.PlaceFound += (request, found) => asked.Arrived(request, found);

    /// <summary>Looks for the nearest place of a kind, as <c>/locate</c> does. Null: there is none.</summary>
    public static Task<FoundPlace?> Find(BlockPos near, PlaceKind kind, string what) => asked.For(Server.FindPlace(near, kind, what));
}

/// <summary>
/// Long work, on another core than the game's: <c>byte[] made = await Jobs.Run(Carve, seed);</c>.
///
/// Another copy of the plugin does it, so <c>Carve</c> is a static method (or a <c>static</c> lambda), which sees nothing of
/// what this copy has in its variables but what it is given: bytes, and bytes come back. It cannot touch the world.
/// </summary>
public static class Jobs
{
    private static readonly Asked<Result<byte[]>> asked = new();
    private static bool listens;
    /// <summary>What stands between why a job went wrong and where.</summary>
    private const string Where = "\n  in a job:\n";

    /// <summary>Does the work and waits for what it made. What goes wrong there is a <see cref="JobException"/> here.</summary>
    public static async Task<byte[]> Run(Func<byte[], byte[]> work, byte[] input)
    {
        if (!listens)
        {
            listens = true;
            Events.JobDone += (job, _, end) => asked.Arrived(job, end);
        }
        var method = work.Method;
        if (work.Target?.GetType().GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic).Length > 0 || !method.IsStatic && !IsLambda(method))
        {
            throw new ArgumentException($"{method.Name} is no static method: a job is done by another copy of the plugin, which has other variables");
        }
        var end = await asked.For(Server.StartJob($"{method.DeclaringType!.FullName}/{method.Name}", input));
        if (end.Error?.Split(Where, 2) is [var why, var where]) throw new JobException(why, where);
        return end.Get();
    }

    /// <summary>(The compiler makes lambdas methods of a class without anything in it.)</summary>
    private static bool IsLambda(MethodInfo method) => method.DeclaringType!.Name.StartsWith('<');

    /// <summary>What the other copy is asked for.</summary>
    internal static JobEnd Do(string name, byte[] input)
    {
        string[] parts = name.Split('/');
        const BindingFlags any = BindingFlags.Static | BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        if (parts.Length != 2 || Entry.Own.GetType(parts[0])?.GetMethod(parts[1], any, [typeof(byte[])]) is not { } method) return JobEnd.Unhandled;
        try
        {
            var on = method.IsStatic ? null : Activator.CreateInstance(method.DeclaringType!, true);
            return new JobEnd.Done(method.CreateDelegate<Func<byte[], byte[]>>(on)(input));
        }
        catch (Exception e)
        {
            // (Whoever waits for it is told, and tells it if nobody there knows better.)
            return new JobEnd.Failed(e.Message + Where + Entry.Told(e).Split('\n', 2).ElementAtOrDefault(1));
        }
    }
}

/// <summary>A job went wrong (<see cref="Jobs"/>). The message is that of what was thrown there.</summary>
public sealed class JobException : Exception
{
    internal JobException(string why, string there) : base(why) => There = there;

    /// <summary>Where in the other copy of the plugin.</summary>
    internal string There { get; }
}
