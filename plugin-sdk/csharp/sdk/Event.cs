namespace Flint;

/// <summary>Something the plugin can be told of: <c>Events.Tick += () => ...</c>, and <c>-=</c> to hear no more of it.</summary>
public class Event<THandler> where THandler : Delegate
{
    /// <summary>Who listens. (Another one each time that changes: somebody may be telling them something.)</summary>
    internal Delegate[] All { get; private set; } = [];

    private readonly int which;
    private readonly string name;
    private readonly Entry.Called called;

    internal Event(int which, string name, Entry.Called called) => (this.which, this.name, this.called) = (which, name, called);

    private protected void Add(Delegate one)
    {
        All = [.. All, one];
        Entry.Listen(which, name, called);
    }

    private protected void Remove(Delegate one) => All = [.. All.Where(d => d != one)];

    public static Event<THandler> operator +(Event<THandler> e, THandler hears)
    {
        e.Add(hears);
        return e;
    }

    public static Event<THandler> operator -(Event<THandler> e, THandler hears)
    {
        e.Remove(hears);
        return e;
    }
}

/// <summary>
/// Something the plugin can be told of and has a say in. Who returns nothing lets it go on:
/// <c>Events.Join += player => player.SendMessage("Hello!")</c>. Who returns an answer says what comes of it:
/// <c>Events.BlockBreak += (player, pos, block) => Outcome.Cancel</c>.
/// </summary>
public sealed class Event<THandler, TAnswer> : Event<THandler> where THandler : Delegate where TAnswer : Delegate
{
    internal Event(int which, string name, Entry.Called called) : base(which, name, called) { }

    public static Event<THandler, TAnswer> operator +(Event<THandler, TAnswer> e, THandler hears)
    {
        e.Add(hears);
        return e;
    }

    public static Event<THandler, TAnswer> operator +(Event<THandler, TAnswer> e, TAnswer says)
    {
        e.Add(says);
        return e;
    }

    public static Event<THandler, TAnswer> operator -(Event<THandler, TAnswer> e, THandler hears)
    {
        e.Remove(hears);
        return e;
    }

    public static Event<THandler, TAnswer> operator -(Event<THandler, TAnswer> e, TAnswer says)
    {
        e.Remove(says);
        return e;
    }
}
