using System.Text;

namespace Flint.Tool;

/// <summary>What a function of WebAssembly does.</summary>
sealed class Code
{
    public List<byte> Bytes { get; } = [];

    /// <summary>With locals of these kinds besides what it takes.</summary>
    public Code(params byte[] locals)
    {
        Number(locals.Length);
        foreach (byte kind in locals) Number(1).Op(kind);
    }

    public Code Op(byte op)
    {
        Bytes.Add(op);
        return this;
    }

    public Code End() => Op(0x0B);

    public Code Number(int n)
    {
        Module.Number(Bytes, (uint)n);
        return this;
    }

    public Code Signed(int n)
    {
        while (true)
        {
            byte low = (byte)(n & 0x7F);
            n >>= 7;
            if (n == 0 && (low & 0x40) == 0 || n == -1 && (low & 0x40) != 0) return Op(low);
            Op((byte)(low | 0x80));
        }
    }

    /// <summary>One of a row of <c>long</c>s, whose address is on the stack. (Smaller numbers are its lower bytes.)</summary>
    public Code Load(char kind, int i) => (kind switch { 'i' => Op(0x28).Op(2), 'l' => Op(0x29).Op(3), 'f' => Op(0x2A).Op(2), _ => Op(0x2B).Op(3) }).Number(i * 8);

    /// <summary>The other way round: the address is on the stack, then the number. (A smaller one is as if it had no sign.)</summary>
    public Code Store(char kind, int i = 0) =>
        (kind switch { 'i' => Op(0xAD).Op(0x37).Op(3), 'l' => Op(0x37).Op(3), 'f' => Op(0xBC).Op(0xAD).Op(0x37).Op(3), _ => Op(0x39).Op(3) }).Number(i * 8);
}

/// <summary>
/// A module of WebAssembly to which things are added. Its functions are known by their numbers, and what it imports has the
/// first ones: so with every import more, all others have another number, wherever they are called.
/// </summary>
sealed class Module
{
    private const int Page = 65536;

    private readonly SortedDictionary<int, byte[]> sections = [];
    private readonly List<byte[]> types = [];
    private readonly List<(string Module, string Name, int Type)> imports = [];
    private readonly List<int> functions = [];
    private readonly List<(string Name, byte Kind, int Index)> exports = [];
    private readonly List<byte[]> bodies = [];
    private readonly List<(int At, byte[] Bytes)> data = [];
    private readonly List<(string Name, byte[] Content)> custom = [];
    /// <summary>How many functions the module had from others, and how many imports of all kinds.</summary>
    private readonly int imported, importedAll;
    private readonly byte[] importsBefore, dataBefore;
    private readonly int own, dataCount;
    private int pages;
    /// <summary>Functions that do something else now.</summary>
    private readonly HashSet<int> replaced = [];

    public Module(byte[] file)
    {
        if (!file.AsSpan().StartsWith("\0asm\x01\0\0\0"u8)) throw new WrongException("the runner is no WebAssembly module");
        importsBefore = dataBefore = [];
        for (int at = 8; at < file.Length;)
        {
            int id = file[at++], length = (int)Number(file, ref at);
            // (Names of functions are of no use, and no longer right.)
            if (id != 0) sections[id] = file[at..(at + length)];
            at += length;
        }
        var s = sections.GetValueOrDefault(1, [0]);
        int i = 0;
        for (uint n = Number(s, ref i); n > 0; n--)
        {
            int start = i++;
            for (int part = 0; part < 2; part++)
            {
                int kinds = (int)Number(s, ref i);
                i += kinds;
            }
            types.Add(s[start..i]);
        }
        s = sections.GetValueOrDefault(2, [0]);
        i = 0;
        importedAll = (int)Number(s, ref i);
        importsBefore = s[i..];
        for (int n = 0; n < importedAll; n++)
        {
            for (int part = 0; part < 2; part++)
            {
                int text = (int)Number(s, ref i);
                i += text;
            }
            if (s[i++] != 0) throw new WrongException("the runner imports something that is no function");
            Number(s, ref i);
            imported++;
        }
        s = sections[3];
        i = 0;
        for (uint n = Number(s, ref i); n > 0; n--) functions.Add((int)Number(s, ref i));
        s = sections[5];
        i = 1;
        if (s[0] != 1 || s[i++] != 0) throw new WrongException("the runner has a memory of another kind than it should");
        pages = (int)Number(s, ref i);
        s = sections[7];
        i = 0;
        for (uint n = Number(s, ref i); n > 0; n--)
        {
            int text = (int)Number(s, ref i);
            string name = Encoding.UTF8.GetString(s, i, text);
            i += text;
            byte kind = s[i++];
            exports.Add((name, kind, (int)Number(s, ref i)));
        }
        s = sections[10];
        i = 0;
        for (uint n = Number(s, ref i); n > 0; n--)
        {
            int length = (int)Number(s, ref i);
            bodies.Add(s[i..(i + length)]);
            i += length;
        }
        own = bodies.Count;
        s = sections.GetValueOrDefault(11, [0]);
        i = 0;
        dataCount = (int)Number(s, ref i);
        dataBefore = s[i..];
    }

    // ----- what is added -----

    private int Type(byte[] takes, byte[] gives)
    {
        List<byte> type = [0x60];
        foreach (byte[] kinds in (byte[][])[takes, gives])
        {
            Number(type, (uint)kinds.Length);
            type.AddRange(kinds);
        }
        int same = types.FindIndex(t => t.AsSpan().SequenceEqual(type.ToArray()));
        if (same >= 0) return same;
        types.Add([.. type]);
        return types.Count - 1;
    }

    /// <summary>Asks for a function of somebody else's. Returns its number.</summary>
    public int Import(string from, string name, byte[] takes, byte[] gives)
    {
        imports.Add((from, name, Type(takes, gives)));
        return imported + imports.Count - 1;
    }

    /// <summary>The number that a function of the module had before anything was added.</summary>
    public int Exported(string name)
    {
        int at = exports.FindIndex(e => e.Name == name && e.Kind == 0);
        return at >= 0 ? exports[at].Index : throw new WrongException($"the runner has no {name}: it is of another version than this tool");
    }

    /// <summary>The number that a function has when all is added. (So no more may be imported after this.)</summary>
    public int Function(int before) => before < imported ? before : before + imports.Count;

    /// <summary>Gives a function of the module something else to do.</summary>
    public void Replace(string name, Code code)
    {
        int i = Exported(name) - imported;
        bodies[i] = [.. code.Bytes];
        replaced.Add(i);
    }

    /// <summary>Gives an export of the module another name, unless there is one called that.</summary>
    public void Rename(string name, string to)
    {
        int at = exports.FindIndex(e => e.Name == name);
        if (at >= 0 && !exports.Exists(e => e.Name == to)) exports[at] = (to, exports[at].Kind, exports[at].Index);
    }

    /// <summary>Which of the module's own exports others see. (This is asked for before others are added.)</summary>
    public void Keep(params string[] names) => exports.RemoveAll(e => e.Index < imported + own && e.Kind == 0 && !names.Contains(e.Name) || e.Kind != 0 && !names.Contains(e.Name));

    public void Export(string name, byte[] takes, byte[] gives, Code code)
    {
        functions.Add(Type(takes, gives));
        bodies.Add([.. code.Bytes]);
        exports.Add((name, 0, imported + bodies.Count - 1));
    }

    /// <summary>Puts something into memory, after all that is there from the beginning. Returns where it is.</summary>
    public int Data(byte[] bytes)
    {
        int at = pages * Page;
        data.Add((at, bytes));
        pages += (bytes.Length + Page - 1) / Page;
        return at;
    }

    public void Section(string name, byte[] content) => custom.Add((name, content));

    // ----- the whole -----

    public byte[] Whole()
    {
        List<byte> all = [.. "\0asm\x01\0\0\0"u8];
        void Put(int id, IEnumerable<byte> content)
        {
            byte[] of = [.. content];
            all.Add((byte)id);
            Number(all, (uint)of.Length);
            all.AddRange(of);
        }

        Put(1, Counted(types.Count, types.SelectMany(t => t)));
        List<byte> part = [.. importsBefore];
        foreach (var (from, name, type) in imports)
        {
            Text(part, from);
            Text(part, name);
            part.Add(0);
            Number(part, (uint)type);
        }
        Put(2, Counted(importedAll + imports.Count, part));
        part = [];
        foreach (int type in functions) Number(part, (uint)type);
        Put(3, Counted(functions.Count, part));
        if (sections.TryGetValue(4, out byte[]? tables)) Put(4, tables);
        // (It may grow as it likes: Flint says how far.)
        part = [1, 0];
        Number(part, (uint)pages);
        Put(5, part);
        if (sections.TryGetValue(6, out byte[]? globals)) Put(6, globals);
        part = [];
        foreach (var (name, kind, index) in exports)
        {
            Text(part, name);
            part.Add(kind);
            Number(part, (uint)(kind == 0 ? Function(index) : index));
        }
        Put(7, Counted(exports.Count, part));
        if (sections.ContainsKey(8)) throw new WrongException("the runner starts by itself");
        if (sections.TryGetValue(9, out byte[]? elements)) Put(9, Elements(elements));
        Put(12, Counted(dataCount + data.Count, []));
        part = [];
        for (int i = 0; i < bodies.Count; i++)
        {
            // (What was added knows the numbers already, and so does what was replaced.)
            byte[] body = i < own && !replaced.Contains(i) ? Moved(bodies[i]) : bodies[i];
            Number(part, (uint)body.Length);
            part.AddRange(body);
        }
        Put(10, Counted(bodies.Count, part));
        part = [.. dataBefore];
        foreach (var (at, bytes) in data)
        {
            part.Add(0);
            part.AddRange(new Code().Op(0x41).Signed(at).End().Bytes[1..]);
            Number(part, (uint)bytes.Length);
            part.AddRange(bytes);
        }
        Put(11, Counted(dataCount + data.Count, part));
        foreach (var (name, content) in custom)
        {
            part = [];
            Text(part, name);
            part.AddRange(content);
            Put(0, part);
        }
        return [.. all];
    }

    // ----- the numbers of functions -----

    /// <summary>What a function does, with the numbers that all functions have now.</summary>
    private byte[] Moved(byte[] body)
    {
        List<byte> to = new(body.Length + 64);
        int at = 0, done = 0;
        for (uint n = Number(body, ref at); n > 0; n--)
        {
            Number(body, ref at);
            at++;
        }
        while (at < body.Length)
        {
            byte op = body[at++];
            switch (op)
            {
                case 0x10 or 0x12 or 0xD2:
                    to.AddRange(body[done..at]);
                    Number(to, (uint)Function((int)Number(body, ref at)));
                    done = at;
                    break;
                // Blocks, jumps, what is held under a number, memory's size, a constant.
                case 0x02 or 0x03 or 0x04 or 0x0C or 0x0D or >= 0x20 and <= 0x26 or 0x3F or 0x40 or 0x41 or 0x42 or 0xD0:
                    Skip(body, ref at);
                    break;
                case 0x11 or 0x13 or >= 0x28 and <= 0x3E:
                    Skip(body, ref at, 2);
                    break;
                case 0x0E:
                    Skip(body, ref at, (int)Number(body, ref at) + 1);
                    break;
                case 0x1C:
                    at += (int)Number(body, ref at);
                    break;
                case 0x43:
                    at += 4;
                    break;
                case 0x44:
                    at += 8;
                    break;
                case 0xFC:
                    uint more = Number(body, ref at);
                    Skip(body, ref at, more switch { < 8 => 0, 8 or 10 or 12 or 14 => 2, <= 17 => 1, _ => throw Unknown(op, more) });
                    break;
                case 0x00 or 0x01 or 0x05 or 0x0B or 0x0F or 0x1A or 0x1B or >= 0x45 and <= 0xC4 or 0xD1:
                    break;
                default:
                    throw Unknown(op, 0);
            }
        }
        to.AddRange(body[done..]);
        return [.. to];
    }

    private static WrongException Unknown(byte op, uint more) => new($"the runner does something that this tool does not know: {op:x2} {more}");

    private static void Skip(byte[] body, ref int at, int numbers = 1)
    {
        for (; numbers > 0; numbers--)
        {
            while (body[at++] >= 0x80) { }
        }
    }

    /// <summary>The functions that are called by where they are in a table.</summary>
    private byte[] Elements(byte[] of)
    {
        List<byte> to = [];
        int at = 0;
        uint parts = Number(of, ref at);
        Number(to, parts);
        for (; parts > 0; parts--)
        {
            int start = at;
            if (Number(of, ref at) != 0 || of[at++] != 0x41) throw new WrongException("the runner's table is of a kind that this tool does not know");
            Skip(of, ref at);
            at++;
            uint n = Number(of, ref at);
            to.AddRange(of[start..at]);
            for (; n > 0; n--) Number(to, (uint)Function((int)Number(of, ref at)));
        }
        return [.. to];
    }

    // ----- how things are written -----

    private static uint Number(byte[] from, ref int at)
    {
        uint n = 0;
        for (int bits = 0; ; bits += 7)
        {
            byte next = from[at++];
            n |= (uint)(next & 0x7F) << bits;
            if (next < 0x80) return n;
        }
    }

    public static void Number(List<byte> to, uint n)
    {
        for (; n >= 0x80; n >>= 7) to.Add((byte)(n | 0x80));
        to.Add((byte)n);
    }

    private static void Text(List<byte> to, string text)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        Number(to, (uint)bytes.Length);
        to.AddRange(bytes);
    }

    private static IEnumerable<byte> Counted(int n, IEnumerable<byte> all)
    {
        List<byte> count = [];
        Number(count, (uint)n);
        return count.Concat(all);
    }
}
