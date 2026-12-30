using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Flint;

/// <summary>What the plugin's file itself does (<c>../runner</c>).</summary>
internal static unsafe class Host
{
    /// <summary>Calls the server's function with this number.</summary>
    [MethodImpl(MethodImplOptions.InternalCall)]
    public static extern void Call(int which, long* numbers);

    /// <summary>A text that the server handed over.</summary>
    [MethodImpl(MethodImplOptions.InternalCall)]
    public static extern string Text(byte* at, int length);

    /// <summary>Writes a text as the server wants it, into room for 3 bytes for each of its characters. Returns how many it took.</summary>
    [MethodImpl(MethodImplOptions.InternalCall)]
    public static extern int Utf8(char* text, int length, byte* to);

    /// <summary>What the server handed over is not needed any more: it was made C#'s own.</summary>
    [MethodImpl(MethodImplOptions.InternalCall)]
    public static extern void Release();

    /// <summary>Where it says in how many nanoseconds .NET wants to go on with something. Below 0: with nothing.</summary>
    [MethodImpl(MethodImplOptions.InternalCall)]
    public static extern long* Wake();

    /// <summary>The name of the plugin's own assembly.</summary>
    [MethodImpl(MethodImplOptions.InternalCall)]
    public static extern string Main();

    /// <summary>The server's words on why it did not do something.</summary>
    public static ServerException Refused(byte* at)
    {
        var kind = (ErrorKind)(*at);
        string why = Text(*(byte**)(at + 4), *(int*)(at + 8));
        Release();
        return new ServerException(kind, why);
    }

    /// <summary>False if the call was for somebody who is not there. Everything else is thrown.</summary>
    public static bool Gone(byte* at)
    {
        var error = Refused(at);
        return error.Kind == ErrorKind.Gone ? false : throw error;
    }

    public static int[]? Numbers(IReadOnlyList<EntityId>? of) => of?.Select(one => one.Value).ToArray();
}

/// <summary>
/// The memory in which a plugin puts what the server is to have. C#'s objects are elsewhere, so nothing in it is needed for
/// longer than one call.
/// </summary>
internal static unsafe class Room
{
    private const int Usual = 64 << 10;
    private static readonly byte* start = (byte*)NativeMemory.Alloc(Usual);
    private static int used;
    /// <summary>What did not fit in there.</summary>
    private static readonly List<nint> large = [];

    public static (int Used, int Large) Mark() => (used, large.Count);

    /// <summary>All that came after this is not needed any more.</summary>
    public static void Back((int Used, int Large) mark)
    {
        used = mark.Used;
        while (large.Count > mark.Large)
        {
            NativeMemory.Free((void*)large[^1]);
            large.RemoveAt(large.Count - 1);
        }
    }

    public static byte* Take(int size, int align)
    {
        int at = used + align - 1 & -align;
        if (size <= Usual - at)
        {
            used = at + size;
            return start + at;
        }
        var own = (byte*)NativeMemory.Alloc((nuint)size);
        large.Add((nint)own);
        return own;
    }

    private static int Place(string text, out byte* at)
    {
        at = Take(text.Length * 3, 1);
        int length;
        fixed (char* from = text) length = Host.Utf8(from, text.Length, at);
        // (Most of it is not needed.)
        if (at == start + used - text.Length * 3) used -= text.Length * 3 - length;
        return length;
    }

    private static byte* Place<T>(T[] all) where T : unmanaged
    {
        byte* at = Take(all.Length * sizeof(T), sizeof(T));
        all.CopyTo(new Span<T>(at, all.Length));
        return at;
    }

    public static void Put(byte* to, string text)
    {
        *(int*)(to + 4) = Place(text, out byte* at);
        *(byte**)to = at;
    }

    public static void Put(long* to, string text)
    {
        to[1] = Place(text, out byte* at);
        to[0] = (uint)at;
    }

    public static void Put<T>(byte* to, T[] all) where T : unmanaged
    {
        *(byte**)to = Place(all);
        *(int*)(to + 4) = all.Length;
    }

    public static void Put<T>(long* to, T[] all) where T : unmanaged
    {
        to[0] = (uint)Place(all);
        to[1] = all.Length;
    }

    /// <summary>Numbers that the server handed over.</summary>
    public static T[] Numbers<T>(byte* at, int length) where T : unmanaged => new ReadOnlySpan<T>(at, length).ToArray();
}

/// <summary>The server did not do what it was asked for. The message says why, and the kind what a plugin can do about it.</summary>
public sealed class ServerException(ErrorKind kind, string why) : Exception(why)
{
    public ServerException(string why) : this(ErrorKind.Other, why) { }

    public ErrorKind Kind { get; } = kind;
}

/// <summary>What came out of something: a value, or why there is none.</summary>
public sealed record Result<T>(T Value, string? Error)
{
    /// <summary>The value. If there is none, this is an exception that says why.</summary>
    public T Get() => Error == null ? Value : throw new ServerException(Error);
}

/// <summary>
/// A player or another entity, by the number the server knows it by. Whatever asks for one takes a <see cref="Player"/>, an
/// <see cref="Entity"/> or the number.
/// </summary>
public readonly record struct EntityId(int Value)
{
    public static implicit operator EntityId(int id) => new(id);

    public static implicit operator EntityId(Player player) => new(player.Id);

    public static implicit operator EntityId(Entity entity) => new(entity.Id);

    public static implicit operator int(EntityId id) => id.Value;
}
